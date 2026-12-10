// M5 cabling in the running app (French UI): on the residential preset (with a catalogue
// module), an inverter of the
// library is added and the strings built automatically; at step « 4. Raccordement » the
// cabling panel assumes the default run, then « Placer au pied du bâtiment » gives routed
// lengths; the string table, AC line, cable totals and protections are shown, and one undo
// takes the position back; the report has a cabling section. Screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m5-cabling.mjs <output directory>
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');

const [inverter] = await invoke(page, 'library_search', {
  query: { text: 'SUN2000-30KTL', family: 'inverter', includeArchived: false, limit: 1 },
});
check(inverter, `inverter ${inverter?.label}`);
// The preset's module is generic (no electrical data): give the fields a catalogue module.
const [module] = await invoke(page, 'library_search', {
  query: { text: 'LR7-54HVH-490M', family: 'module', includeArchived: false, limit: 1 },
});
for (const a of (await summary(page)).arrays) {
  await invoke(page, 'assign_components', {
    arrayId: a.array.id,
    module: module.id,
    mounting: a.array.mounting ?? null,
  });
}
await hook(() => window.__pv.project.getState().reload());
check(true, `module ${module.label}`);
await page.getByRole('button', { name: '4. Raccordement' }).click();
await page.getByPlaceholder(/Rechercher un onduleur/).fill('SUN2000-30KTL');
await page.getByRole('button', { name: 'Ajouter', exact: true }).first().click();
await page.getByRole('button', { name: 'Répartition automatique' }).click();
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.strings.length > 0 ? s : null;
  },
  'strings',
  60000,
);
check(true, `${s1.wiring.strings.length} strings`);

const c0 = await invoke(page, 'cabling_report');
check(
  c0.strings.length === s1.wiring.strings.length && c0.strings.every((c) => !c.placed),
  'default run assumed',
);
check(
  c0.issues.some((i) => i.key === 'wiring.issues.inverterNotPlaced'),
  'asks to place the inverter',
);

await page.getByRole('button', { name: 'Placer au pied du bâtiment' }).click();
const c1 = await waitFor(
  page,
  async () => {
    const c = await invoke(page, 'cabling_report');
    return c.strings.every((x) => x.placed) ? c : null;
  },
  'placed',
);
const lengths = c1.strings.map((c) => c.lengthM);
check(
  lengths.every((l) => l > 0) && new Set(lengths).size > 1,
  `routed lengths ${Math.min(...lengths)}–${Math.max(...lengths)} m`,
);
const ac = c1.ac[0];
const worstDc = Math.max(...c1.strings.map((c) => c.dropPct));
check(
  worstDc <= 3 && (ac?.dropPct ?? 0) <= 4,
  `DC ≤ 3 % (worst ${worstDc.toFixed(2)} %), AC ≤ 4 % (${ac?.dropPct} %)`,
);
check(
  c1.strings.every((c) => Math.abs(c.annualLossPct - c.dropPct * 0.5) < 0.011),
  'real annual loss = half the STC loss',
);
check(
  ac && ac.breakerA >= ac.currentA,
  `AC ${ac.currentA} A, breaker ${ac.breakerA} A, ${ac.sectionMm2} mm²`,
);
check(
  c1.totals.some((t) => t.kind === 'dc'),
  'DC cable to order',
);
check(c1.recommendations.length === 5, 'protections listed');

// Limits on the real (annual) loss: never larger sections, then one undo.
await page
  .getByLabel('Base des limites de pertes')
  .selectOption({ label: 'Perte réelle sur l’année' });
const cA = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.cabling.lossBasis === 'annual' ? invoke(page, 'cabling_report') : null;
  },
  'annual basis',
);
const total = (r) => r.strings.reduce((a, c) => a + c.sectionMm2, 0);
check(
  total(cA) <= total(c1) && cA.strings.every((c) => c.annualLossPct <= 3 + 1e-9),
  `annual basis: sections ${total(c1)} → ${total(cA)} mm² in all`,
);
await invoke(page, 'undo');
await waitFor(
  page,
  async () => ((await summary(page)).wiring.cabling.lossBasis === 'stc' ? true : null),
  'back to STC',
);

const table = page.getByRole('table').filter({ hasText: 'ΔU' }).first();
await table.waitFor();
check((await table.locator('tbody tr').count()) === c1.strings.length, 'one row per string');
await page.getByText('Câbles à commander').scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'm5-cabling.png') });

await invoke(page, 'undo');
const s2 = await summary(page);
check(!s2.wiring.inverters[0].position, 'one undo clears the position');

// Placement by clicking the ground in the 3D view.
await page.getByRole('button', { name: 'Placer en cliquant dans la vue 3D' }).click();
check(await page.getByText(/Cliquez dans la vue 3D/).isVisible(), 'placing hint shown');
const canvas = page.locator('canvas').first();
const box = await canvas.boundingBox();
await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.85);
const s3 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.inverters[0].position ? s : null;
  },
  'clicked position',
);
const at = s3.wiring.inverters[0].position;
const z0 = s3.buildings[0]?.origin[2] ?? 0;
check(
  Math.abs(at[2] - (z0 + 1.5)) < 1e-6,
  `placed by click at ${at.map((v) => v.toFixed(1)).join(', ')}`,
);
check(!(await page.getByText(/Cliquez dans la vue 3D/).isVisible()), 'placing mode ends');
await page.screenshot({ path: path.join(out, 'm5-click.png') });
const y = await invoke(page, 'simulate_yield').catch(() => null);
check(
  !y || y.balance.acCableKwh > 0,
  y ? `AC cable loss ${y.balance.acCableKwh.toFixed(0)} kWh` : 'no weather: AC loss not simulated',
);
await invoke(page, 'undo');

// The report has the cabling section.
await page.getByRole('button', { name: 'Rapport' }).click();
const heading = page.locator('.report-overlay').getByRole('heading', { name: 'Câblage' });
await heading.waitFor({ timeout: 60000 });
await heading.scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'm5-report.png') });
check(true, 'report: cabling section');
await browser.close();

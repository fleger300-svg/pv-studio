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
check(
  c1.strings.every((c) => c.dropPct <= 1),
  `drops ≤ 1 % (max ${Math.max(...c1.strings.map((c) => c.dropPct))} %)`,
);
const ac = c1.ac[0];
check(
  ac && ac.breakerA >= ac.currentA,
  `AC ${ac.currentA} A, breaker ${ac.breakerA} A, ${ac.sectionMm2} mm²`,
);
check(
  c1.totals.some((t) => t.kind === 'dc'),
  'DC cable to order',
);
check(c1.recommendations.length === 5, 'protections listed');

const table = page.getByRole('table').filter({ hasText: 'ΔU' }).first();
await table.waitFor();
check((await table.locator('tbody tr').count()) === c1.strings.length, 'one row per string');
await page.getByText('Câbles à commander').scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'm5-cabling.png') });

await invoke(page, 'undo');
const s2 = await summary(page);
check(!s2.wiring.inverters[0].position, 'one undo clears the position');

// The report has the cabling section.
await page.getByRole('button', { name: 'Rapport' }).click();
const heading = page.locator('.report-overlay').getByRole('heading', { name: 'Câblage' });
await heading.waitFor({ timeout: 60000 });
await heading.scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'm5-report.png') });
check(true, 'report: cabling section');
await browser.close();

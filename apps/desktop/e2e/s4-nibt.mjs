// NIBT protections and single-line diagram in the running app (French UI): on the residential
// preset with a catalogue module, a Huawei inverter and automatic strings, the « Schéma NIBT »
// view lists the protective devices, draws the diagram, and follows the site facts (a
// lightning protection system without separation makes the DC surge protection type 1; an
// EV charger adds its circuit). The facts survive another wiring change; one undo takes the
// EV charger back. DXF and SVG are written. Screenshots.
//
//   node apps/desktop/e2e/s4-nibt.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const reload = () => hook(() => window.__pv.project.getState().reload());

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');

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
await reload();
await page.getByRole('button', { name: '4. Raccordement' }).click();
await page.getByPlaceholder(/Rechercher un onduleur/).fill('SUN2000-10KTL');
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
check(true, `${s1.wiring.strings.length} strings on ${s1.wiring.inverters[0]?.name}`);

const date = '10.12.2026';
const r0 = await invoke(page, 'nibt_report', { date });
check(r0.evaluation.devices.length > 0, `${r0.evaluation.devices.length} devices`);
check(r0.skipped.length === 0, 'no inverter left out');
check(
  r0.inverters[0]?.[1]?.fromList === true,
  `inverter facts from the list (${r0.inverters[0]?.[1]?.model})`,
);
const dcSpd0 = r0.evaluation.devices.find((d) => d.id === 'dcSpd');
check(dcSpd0, `DC SPD ${dcSpd0?.status} type ${dcSpd0?.spd ?? '—'}`);
check(r0.diagram.items.length > 50, `${r0.diagram.items.length} drawing items`);

await page.getByRole('button', { name: 'Schéma NIBT' }).click();
await page.getByRole('heading', { name: 'Protections NIBT et schéma unifilaire' }).waitFor();
await page.locator('.nibt__drawing svg').waitFor();
check(
  (await page.locator('.nibt__devices tbody tr').count()) === r0.evaluation.devices.length,
  'device table',
);
check(
  !(await page.locator('.nibt__drawing').innerHTML()).includes('nibt.'),
  'every text translated',
);
await page.screenshot({ path: path.join(out, 's4-nibt-1-view.png') });

// Lightning protection without separation distance: DC surge protection type 1.
await page
  .getByLabel('Protection contre la foudre')
  .selectOption({ label: 'Paratonnerre, distance non respectée' });
await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.nibt?.lightning === 'separationNotKept' ? s : null;
  },
  'lightning saved',
);
const r1 = await invoke(page, 'nibt_report', { date });
const dcSpd1 = r1.evaluation.devices.find((d) => d.id === 'dcSpd');
check(dcSpd1?.status === 'mandatory' && dcSpd1?.spd === '1', `DC SPD with LPS: ${dcSpd1?.spd}`);

// An EV charger adds its circuit.
await page.getByRole('switch', { name: 'Borne de recharge', exact: true }).click();
await waitFor(page, async () => ((await summary(page)).wiring.nibt?.ev ? true : null), 'ev saved');
const r2 = await invoke(page, 'nibt_report', { date });
check(
  r2.evaluation.circuits.some((c) => c.kind.kind === 'ev') &&
    r2.evaluation.devices.some((d) => d.id === 'evRcd'),
  'EV circuit and RCD',
);
// One undo takes the EV charger back; it is added again.
await invoke(page, 'undo');
await reload();
check((await summary(page)).wiring.nibt?.ev == null, 'undo removes the EV charger');
await page.getByRole('switch', { name: 'Borne de recharge', exact: true }).click();
await waitFor(page, async () => ((await summary(page)).wiring.nibt?.ev ? true : null), 'ev again');
await page.waitForTimeout(800);
await page.screenshot({ path: path.join(out, 's4-nibt-2-lps-ev.png') });

// RCD of the inverter circuits chosen by hand, meter number in the title of the origin.
await page.getByLabel("DDR des circuits d'onduleurs").selectOption('B:300');
await waitFor(
  page,
  async () => ((await summary(page)).wiring.nibt?.inverterRcd?.[0] === 'B' ? true : null),
  'rcd saved',
);
const meter = page.getByLabel('Numéro de compteur');
await meter.fill('12345678');
await meter.press('Enter');
await waitFor(
  page,
  async () => ((await summary(page)).wiring.nibt?.meterNumber === '12345678' ? true : null),
  'meter saved',
);
await page.waitForTimeout(800);
check(
  (await page.locator('.nibt__drawing').innerHTML()).includes('12345678'),
  'meter number on the diagram',
);
check(
  (await page.locator('.nibt__drawing').innerHTML()).includes('DDR B 300 mA'),
  'inverter RCD type B 300 mA on the diagram',
);
await page.getByLabel("DDR des circuits d'onduleurs").selectOption('__auto__');
await waitFor(
  page,
  async () => ((await summary(page)).wiring.nibt?.inverterRcd == null ? true : null),
  'rcd back to the datasheet',
);

// Another wiring change keeps the NIBT facts.
await page.getByRole('button', { name: 'Fermer' }).click();
await page.getByRole('button', { name: 'Répartition automatique' }).click();
await page.waitForTimeout(1500);
const s3 = await summary(page);
check(
  s3.wiring.nibt?.lightning === 'separationNotKept' && s3.wiring.nibt?.ev,
  'facts kept by another wiring change',
);

// Exports without the dialog.
await page.getByRole('button', { name: 'Schéma NIBT' }).click();
await page.locator('.nibt__drawing svg').waitFor();
const dxf = path.join(out, 's4-nibt.dxf');
const svg = path.join(out, 's4-nibt.svg');
await hook((p) => window.__pvNibtSave('dxf', p), dxf);
await hook((p) => window.__pvNibtSave('svg', p), svg);
const dxfText = fs.readFileSync(dxf, 'utf8');
check(
  dxfText.startsWith('0\nSECTION') &&
    dxfText.includes('SLD_DC') &&
    dxfText.trimEnd().endsWith('EOF'),
  `DXF ${Math.round(dxfText.length / 1024)} kB`,
);
check(fs.readFileSync(svg, 'utf8').startsWith('<svg'), 'SVG');
await browser.close();

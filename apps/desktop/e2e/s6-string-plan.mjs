// House string plan in the running app (French UI): on the residential preset with a
// catalogue module, a Huawei inverter and automatic strings, the « Plan de string » view
// draws the A3 sheet (modules coloured per string, wires, + / − terminals, inverter table,
// title block), lists the strings with their colours, takes the title-block fields, and
// writes DXF and SVG. Screenshots.
//
//   node apps/desktop/e2e/s6-string-plan.mjs <output directory>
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
const nStrings = s1.wiring.strings.length;
check(true, `${nStrings} strings on ${s1.wiring.inverters[0]?.name}`);

// Inverter placed at a corner of the building: the plan draws the DC runs to it.
const b = s1.buildings[0];
const corner = b.footprint[0] ?? [0, 0];
const placedAt = [b.origin[0] + corner[0], b.origin[1] + corner[1], 0];
await invoke(page, 'apply_command', {
  cmd: {
    type: 'SetWiring',
    wiring: {
      ...s1.wiring,
      inverters: s1.wiring.inverters.map((i) => ({ ...i, position: placedAt })),
    },
  },
});
await reload();

const plan = await invoke(page, 'string_plan', {
  title: { date: '10.12.2026', author: 'e2e', projectNo: 'P-1', index: 'A', description: '' },
});
check(plan.width === 420 && plan.height === 297, 'A3 sheet');
check(plan.strings.length === nStrings, `${plan.strings.length} strings drawn`);
check(plan.strings[0]?.label === '1.1.1', `first string ${plan.strings[0]?.label}`);
const strung = s1.wiring.strings.reduce((n, s) => n + s.modules.length, 0);
const fills = plan.items.filter((i) => i.type === 'poly' && i.layer === 'PV-STRING-COLOR');
check(fills.length === strung, `${fills.length} modules coloured`);
check(new Set(plan.strings.map((s) => s.color)).size === nStrings, 'one colour per string');
const wires = plan.items.filter((i) => i.type === 'poly' && i.layer === 'PV-STRING-WIRING');
check(wires.length === nStrings, 'one wire per string');
const runs = plan.items.filter((i) => i.type === 'poly' && i.layer === 'PV-DC-CABLES');
check(runs.length === 2 * nStrings, `${runs.length} DC runs (+ and − per string)`);
check(
  plan.items.some((i) => i.layer === 'PV-DIMENSIONS' && i.type === 'text'),
  'dimensions',
);

await page.getByRole('button', { name: 'Plans', exact: true }).click();
await page.getByRole('heading', { name: 'Plans' }).waitFor();
await page.getByRole('button', { name: 'Plan de string', exact: true }).click();
await page.locator('.nibt__drawing svg').waitFor();
const html = await page.locator('.nibt__drawing').innerHTML();
check(!html.includes('stringPlan.'), 'every text translated');
check(html.includes('Plan de string') && html.includes('kWc'), 'title block');
check(html.includes('Liaisons positives'), 'legend');
check((await page.locator('.string-plan__chip').count()) === nStrings, 'string list');

// Title-block field: the project number reaches the sheet.
const field = page.getByLabel('N° de projet');
await field.fill('YS-2026-042');
await field.press('Enter');
await waitFor(
  page,
  async () =>
    (await page.locator('.nibt__drawing').innerHTML()).includes('YS-2026-042') ? 1 : null,
  'project number on the sheet',
);
check(true, 'project number on the sheet');
// Layers: switching « Câbles DC » off hides them in the preview and switches the layer off
// in the DXF.
const cables = page.getByRole('switch', { name: 'Câbles DC', exact: true });
check((await cables.getAttribute('aria-checked')) === 'true', 'DC cables shown');
const redRuns = async () =>
  ((await page.locator('.nibt__drawing').innerHTML()).match(/stroke="#D21414"/g) ?? []).length;
const before = await redRuns();
await cables.click();
await waitFor(page, async () => ((await redRuns()) < before ? 1 : null), 'cables hidden');
check(true, 'DC cables hidden in the preview');
// « Align on the roof »: remembered for the project, the sheet drawn again (the preset's
// roof is already square with north, so the sheet keeps its look).
const align = page.getByRole('switch', { name: 'Aligner sur le toit (nord tourné)', exact: true });
await align.click();
check((await align.getAttribute('aria-checked')) === 'true', 'align on the roof: on');
const stored = await page.evaluate(() =>
  Object.keys(localStorage)
    .filter((k) => k.startsWith('pv.stringPlan.title.'))
    .map((k) => JSON.parse(localStorage.getItem(k) ?? '{}').alignRoof),
);
check(stored.includes(true), 'align on the roof remembered');
await align.click();
check((await align.getAttribute('aria-checked')) === 'false', 'align on the roof: off again');
await page.screenshot({ path: path.join(out, 's6-string-plan-1-view.png') });
await page
  .locator('.nibt__drawing')
  .screenshot({ path: path.join(out, 's6-string-plan-2-sheet.png') });

const dxf = path.join(out, 's6-string-plan.dxf');
const svg = path.join(out, 's6-string-plan.svg');
await hook((p) => window.__pvStringPlanSave('dxf', p), dxf);
await hook((p) => window.__pvStringPlanSave('svg', p), svg);
const dxfText = fs.readFileSync(dxf, 'utf8');
check(dxfText.startsWith('0\nSECTION') && dxfText.endsWith('0\nEOF\n'), 'DXF structure');
check(
  (dxfText.match(/0\nSOLID\n8\nPV-STRING-COLOR\n/g) ?? []).length === strung,
  'one SOLID fill per strung module',
);
check(dxfText.includes('YS-2026-042'), 'DXF title block');
check(dxfText.includes('2\nPV-DC-CABLES\n70\n0\n62\n-7\n'), 'DXF: cables layer switched off');
check(
  (dxfText.match(/0\nPOLYLINE\n8\nPV-DC-CABLES\n/g) ?? []).length === 2 * nStrings,
  'DXF keeps the cables',
);
await cables.click();
check((await cables.getAttribute('aria-checked')) === 'true', 'DC cables shown again');
check(fs.readFileSync(svg, 'utf8').startsWith('<svg'), 'SVG');
await browser.close();

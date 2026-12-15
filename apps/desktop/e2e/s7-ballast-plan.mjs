// House ballast plan in the running app (French UI): on the industrial preset's flat roof,
// an east-west ballasted field (K2 D-Dome) is created; « Plans » → « Plan de lestage » draws
// the A3 sheet with one marker per ballast position, the hatched edge zone and the field
// table; its total equals the statics' blocks. DXF and SVG are written. Screenshots.
//
//   node apps/desktop/e2e/s7-ballast-plan.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Industriel/ }).click();
await waitFor(
  page,
  () => hook(() => window.__pv?.project.getState().summary?.arrays.length),
  'preset',
  120000,
);
const s0 = await summary(page);
const face = s0.roofFaces[0].face;
const before = s0.arrays.filter((a) => a.array.roofFaceId === face.id).map((a) => a.array.id);

await page.getByRole('button', { name: '3. Calepinage' }).click();
await hook(
  ([f, b]) => window.__pv.selection.getState().selectFace(f, b),
  [face.id, s0.buildings[0].id],
);
const create = page.getByRole('button', { name: 'Créer le champ est-ouest' });
await create.waitFor({ timeout: 20000 });
await create.click();
await waitFor(
  page,
  async () => {
    const s = await summary(page);
    const on = s.arrays.filter((a) => a.array.roofFaceId === face.id);
    return on.length === 2 && on.every((a) => !before.includes(a.array.id)) ? s : null;
  },
  'east-west field',
  120000,
);

const sheet = await waitFor(
  page,
  async () => {
    const r = await invoke(page, 'ballast_plan', { title: { date: '10.12.2026' } });
    return r.fields.length > 0 ? r : null;
  },
  'ballast computed',
  120000,
);
check(sheet.width === 420 && sheet.height === 297, 'A3 sheet');
check(sheet.totalBlocks > 0, `${sheet.totalBlocks} blocks, ${Math.round(sheet.totalMassKg)} kg`);
// The statics' own count (background computation of every field).
const statics = await waitFor(
  page,
  async () => {
    const snap = await invoke(page, 'get_statics_snapshot');
    if (snap.busy) return null;
    const n = [...JSON.stringify(snap).matchAll(/"ballastBlocks":(\d+)/g)].reduce(
      (a, m) => a + Number(m[1]),
      0,
    );
    return n > 0 ? n : null;
  },
  'statics',
  180000,
);
check(statics === sheet.totalBlocks, `total equals the statics (${statics})`);
const field = sheet.fields[0];
const positions = field.positions.reduce((n, [, k]) => n + k, 0);
const markers = sheet.items.filter((i) => i.type === 'poly' && i.layer === 'PV-BALLAST' && i.fill);
check(
  markers.length === positions + 4,
  `${positions} markers, 0 blocks included (+4 in the legend)`,
);
check(
  field.positions.reduce((n, [b, k]) => n + b * k, 0) === field.blocks,
  `blocks per count: ${field.positions.map(([b, k]) => `${b}×${k}`).join(', ')}`,
);
check(
  sheet.items.some((i) => i.layer === 'PV-EDGE-ZONE'),
  'edge zone hatched',
);

await page.getByRole('button', { name: 'Plans', exact: true }).click();
await page.getByRole('heading', { name: 'Plans' }).waitFor();
await page.getByRole('button', { name: 'Plan de lestage', exact: true }).click();
await waitFor(
  page,
  async () =>
    (
      await page
        .locator('.nibt__drawing')
        .innerHTML()
        .catch(() => '')
    ).includes('Plan de lestage')
      ? 1
      : null,
  'ballast sheet shown',
);
const html = await page.locator('.nibt__drawing').innerHTML();
check(!html.includes('stringPlan.'), 'every text translated');
check(html.includes('Zone de bord') && html.includes('3 pierres et plus'), 'legend');
check(html.includes('>E<') && html.includes('>O<'), 'sections marked E / O');
// Dimensions are a layer: off, then on again.
const dims = page.getByRole('switch', { name: 'Cotes (cm)', exact: true });
await dims.click();
check((await dims.getAttribute('aria-checked')) === 'false', 'dimensions hidden');
await dims.click();
await page.screenshot({ path: path.join(out, 's7-ballast-plan-1-view.png') });
await page
  .locator('.nibt__drawing')
  .screenshot({ path: path.join(out, 's7-ballast-plan-2-sheet.png') });

const dxf = path.join(out, 's7-ballast-plan.dxf');
const svg = path.join(out, 's7-ballast-plan.svg');
await hook((p) => window.__pvStringPlanSave('dxf', p), dxf);
await hook((p) => window.__pvStringPlanSave('svg', p), svg);
const dxfText = fs.readFileSync(dxf, 'utf8');
check(dxfText.startsWith('0\nSECTION') && dxfText.endsWith('0\nEOF\n'), 'DXF structure');
check(
  (dxfText.match(/0\nSOLID\n8\nPV-BALLAST\n/g) ?? []).length ===
    field.positions.reduce((n, [b, k]) => n + (b > 0 ? k : 0), 0) + 3,
  'one SOLID per coloured marker (white is the paper)',
);
check(fs.readFileSync(svg, 'utf8').includes('Plan de lestage'), 'SVG');
await browser.close();

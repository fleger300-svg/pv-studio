// East-west ballasted field from the arrays panel (French UI): on the industrial preset's
// flat roof, the face's fields are replaced by one east-west field with a ballasted system
// of the library (K2 D-Dome); both halves are paired, at ±90°, with as many modules each,
// and undo brings the old fields back. Screenshot.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m4-east-west.mjs <output directory>
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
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
const systems = await invoke(page, 'east_west_systems');
check(systems.length > 0, `ballasted systems: ${systems.map((s) => s.label).join(', ')}`);
await create.click();

const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    const on = s.arrays.filter((a) => a.array.roofFaceId === face.id);
    return on.length === 2 && on.every((a) => !before.includes(a.array.id)) ? s : null;
  },
  'east-west field',
  120000,
);
const halves = s1.arrays.filter((a) => a.array.roofFaceId === face.id);
const [a, b] = halves.map((h) => h.array);
check(a.layout.pairedWith === b.id && b.layout.pairedWith === a.id, 'halves paired');
check(
  a.azimuthOffsetDeg + b.azimuthOffsetDeg === 0,
  `offsets ${a.azimuthOffsetDeg} / ${b.azimuthOffsetDeg}`,
);
check(
  halves[0].moduleCount > 0 && halves[0].moduleCount === halves[1].moduleCount,
  `${halves[0].moduleCount} pairs`,
);
// Bill of materials: K2 D-Dome counts BasicRail 22 bars and a FlatConnector per joint.
const qty = (bom, no) =>
  bom.total.lines.filter((l) => l.articleNo === no).reduce((n, l) => n + l.quantity, 0);
const bom = await waitFor(
  page,
  async () => {
    const r = await invoke(page, 'get_bom');
    const b = r?.outcome.status === 'ok' ? r.outcome.bom : null;
    return b && qty(b, '2004125') > 0 ? b : null;
  },
  'D-Dome bill of materials',
  120000,
);
const [peak, rails, flat] = ['2004125', '2004278', '1006039'].map((n) => qty(bom, n));
check(rails > 0, `BasicRail 22 4.80 m: ${rails} bars (Peak ${peak})`);
check(flat > 0 && rails > flat / 2, `Dome FlatConnector: ${flat}`);
await page.waitForTimeout(1500);
await page.screenshot({ path: path.join(out, 'm4-east-west.png') });

await invoke(page, 'undo');
const s2 = await summary(page);
check(
  s2.arrays.filter((x) => x.array.roofFaceId === face.id).every((x) => before.includes(x.array.id)),
  'one undo restores the old fields',
);

await browser.close();

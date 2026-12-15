// M9 roof model from a survey provider (Airteam OBJ) in the running app (French UI): a
// project located at the model's address gets its building from swisstopo, then imports
// the model: placed on swissSURFACE3D, it replaces that building with the model's exact
// faces and the obstacles seen on its texture (one undo step). Screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m9-roof-model.mjs <output directory> <model.obj> "<address>"
//
// The model is only read (its texture beside it, or in a PV*SOL project of its folder).
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const file = process.argv[3];
const address = process.argv[4];
if (!file || !address) throw new Error('usage: m9-roof-model.mjs <out> <model.obj> "<address>"');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
const s0 = await summary(page);
const places = await invoke(page, 'site_search', { text: address });
check(places.length > 0, `located: ${places[0]?.label}`);
await invoke(page, 'site_locate', { place: places[0] });
for (const b of s0.buildings) {
  await invoke(page, 'apply_command', { cmd: { type: 'RemoveBuilding', id: b.id } });
}
await invoke(page, 'site_add_surveyed_building', { at: null });
await hook(() => window.__pv.project.getState().reload());
const s1 = await summary(page);
const faceRows = (sum, buildingId) =>
  sum.roofFaces
    .map((f) => f.face)
    .filter((f) => f.buildingId === buildingId)
    .sort((a, b) => a.azimuthDeg - b.azimuthDeg);
const before = faceRows(s1, s1.buildings[0].id);
check(before.length > 0, `building from swisstopo: ${before.length} faces`);

const t0 = Date.now();
const r = await invoke(page, 'site_import_roof_model', { path: file });
await hook(() => window.__pv.project.getState().reload());
const s2 = await summary(page);
check(
  r != null && r.spreadM < 0.1,
  `model placed in ${((Date.now() - t0) / 1000).toFixed(1)} s: turn ${r.turnDeg.toFixed(1)}°, mean gap ${(100 * r.spreadM).toFixed(0)} cm, ${r.faces} faces, ${r.obstacles} obstacles`,
);
check(
  s2.buildings.length === 1 && s2.buildings[0].id !== s1.buildings[0].id,
  'the swisstopo building is replaced by the model’s',
);
const b = s2.buildings[0];
const after = faceRows(s2, b.id);
const verts = (f) => f.outline?.verticesUv ?? [];
const polyArea = (uv) =>
  Math.abs(
    uv.reduce(
      (a, p, i) => a + p[0] * uv[(i + 1) % uv.length][1] - uv[(i + 1) % uv.length][0] * p[1],
      0,
    ) / 2,
  );
for (const f of after) {
  const twin = before.find((g) => Math.abs(((g.azimuthDeg - f.azimuthDeg + 540) % 360) - 180) < 20);
  check(
    true,
    `  ${f.name}: model ${f.tiltDeg.toFixed(1)}° / ${f.azimuthDeg.toFixed(1)}° / ${polyArea(verts(f)).toFixed(1)} m²` +
      (twin
        ? ` — swisstopo ${twin.tiltDeg.toFixed(1)}° / ${twin.azimuthDeg.toFixed(1)}° / ${polyArea(verts(twin)).toFixed(1)} m²`
        : ''),
  );
  for (const o of f.outline?.obstacles ?? []) {
    check(true, `    ${o.name}: ${o.heightM.toFixed(2)} m high`);
  }
}
check(after.length === r.faces, `${after.length} faces in the project`);
check(true, `eave ${b.eaveHeightM.toFixed(2)} m, ridge ${b.ridgeHeightM.toFixed(2)} m`);

// One undo step: the swisstopo building is back.
await invoke(page, 'undo');
await hook(() => window.__pv.project.getState().reload());
const s3 = await summary(page);
check(
  s3.buildings.length === 1 && s3.buildings[0].id === s1.buildings[0].id,
  'undo brings the swisstopo building back',
);
await invoke(page, 'redo');
await hook(() => window.__pv.project.getState().reload());

await page.getByRole('button', { name: '1. Bâtiment' }).click();
await page.getByRole('button', { name: 'Importer un modèle de toit (OBJ)' }).waitFor();
check(true, 'site panel offers the roof model import');
await page.screenshot({ path: path.join(out, 'm9-model-panel.png') });
await page.getByRole('button', { name: '3. Calepinage' }).click();
await page.waitForTimeout(1500);
const look = async (name, [dx, dy, dz]) => {
  await hook(
    ([b, d]) => {
      const st = window.__pv.three();
      const [x, y] = b.origin;
      const z = b.origin[2] + b.ridgeHeightM - 2;
      st.camera.position.set(x + d[0], y + d[1], z + d[2]);
      st.controls.target.set(x, y, z);
      st.controls.update();
      st.invalidate();
    },
    [b, [dx, dy, dz]],
  );
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, name) });
};
// The model itself, textured, over its building.
check(
  (await invoke(page, 'roof_models')).includes(b.id),
  'the textured model is kept for the building',
);
const shown = await hook(() => {
  let n = 0;
  window.__pv.three().scene.traverse((o) => {
    if (o.name === 'survey-model' && o.children.length > 0) n++;
  });
  return n;
});
check(shown === 1, `textured model drawn in the 3D view (${shown})`);
const toggle = page.getByRole('switch', { name: 'Modèle 3D texturé du relevé' });
check(await toggle.isVisible(), 'display panel offers the textured model toggle');
await look('m9-model-roof.png', [10, -22, 18]);
await look('m9-model-top.png', [0, -0.5, 30]);
await toggle.click();
await look('m9-model-plain.png', [10, -22, 18]);
await toggle.click();
await browser.close();

// M9 drone photogrammetry in the running app (French UI): a project located at the drone
// flight's address imports the folder of drone photos (COLMAP + OpenMVS, then registration
// on swissSURFACE3D), and the textured model shows in the 3-D view. The building at the
// address, surveyed again, has its faces measured on the drone's surface model (compared
// with the swisstopo-only faces). Screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m9-drone.mjs <output directory> <photo folder> "<address>"
//
// The photos are only read. A first import takes about an hour; the reconstruction is kept
// in the application's data, so importing the same folder again only registers it.
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const folder = process.argv[3];
const address = process.argv[4];
if (!folder || !address) throw new Error('usage: m9-drone.mjs <out> <photo folder> "<address>"');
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

const t0 = Date.now();
await invoke(page, 'drone_import', { folder });
await hook(() => window.__pv.project.getState().reload());
const s = await summary(page);
const d = s.drone;
check(d != null, `drone model in ${((Date.now() - t0) / 1000).toFixed(0)} s`);
check(
  d.photosUsed >= 20,
  `${d.photosUsed} of ${d.photos} photos, flight of ${d.flightDate ?? '?'}`,
);
check(
  d.spreadM < 0.5,
  `registered: shift ${d.shiftEastM.toFixed(2)} / ${d.shiftNorthM.toFixed(2)} m, level ${d.level[2].toFixed(2)} m, typical gap ${(100 * d.spreadM).toFixed(0)} cm`,
);

// The building again, now measured on the drone's surface model.
const faceRows = (sum, buildingId) =>
  sum.roofFaces
    .map((f) => f.face)
    .filter((f) => f.buildingId === buildingId)
    .sort((a, b) => a.azimuthDeg - b.azimuthDeg);
const before = faceRows(s, s.buildings[0].id);
await invoke(page, 'apply_command', { cmd: { type: 'RemoveBuilding', id: s.buildings[0].id } });
const t1 = Date.now();
await invoke(page, 'site_add_surveyed_building', { at: null });
await hook(() => window.__pv.project.getState().reload());
const s2 = await summary(page);
const after = faceRows(s2, s2.buildings[0].id);
check(
  after.length === before.length,
  `building measured on the drone model in ${((Date.now() - t1) / 1000).toFixed(1)} s: ${after.length} faces`,
);
const area = (f) => f.outline?.vertices_uv ?? f.outline?.verticesUv;
const polyArea = (uv) =>
  Math.abs(
    uv.reduce(
      (a, p, i) => a + p[0] * uv[(i + 1) % uv.length][1] - uv[(i + 1) % uv.length][0] * p[1],
      0,
    ) / 2,
  );
for (let i = 0; i < after.length; i++) {
  const [a, b] = [before[i], after[i]];
  check(
    Math.abs(a.tiltDeg - b.tiltDeg) < 8,
    `  ${b.name}: tilt ${a.tiltDeg.toFixed(1)}° → ${b.tiltDeg.toFixed(1)}°, azimuth ${a.azimuthDeg.toFixed(0)}° → ${b.azimuthDeg.toFixed(1)}°, area ${polyArea(area(a)).toFixed(1)} → ${polyArea(area(b)).toFixed(1)} m²`,
  );
}
const obstacles = after.flatMap((f) =>
  (f.outline?.obstacles ?? []).map((o) => ({ ...o, face: f.name })),
);
const byKind = {};
for (const o of obstacles) byKind[o.kind] = (byKind[o.kind] ?? 0) + 1;
check(obstacles.length > 0, `obstacles seen by the drone: ${JSON.stringify(byKind)}`);
for (const o of obstacles) {
  const us = o.footprintUv.map((p) => p[0]);
  const vs = o.footprintUv.map((p) => p[1]);
  const size = `${(Math.max(...us) - Math.min(...us)).toFixed(2)} × ${(Math.max(...vs) - Math.min(...vs)).toFixed(2)} m`;
  check(true, `  ${o.face}: ${o.name} ${size}, ${o.heightM.toFixed(2)} m high`);
}
// The measured faces, for offline checks (example drone_obstacles).
fs.writeFileSync(
  path.join(out, 'm9-drone-faces.json'),
  JSON.stringify({ location: s2.location, drone: s2.drone, faces: after }),
);
const b2 = s2.buildings[0];

// The same building from the drone alone (as for a building the roof survey does not
// know): faces found on the drone's surface model by region growing.
const t2 = Date.now();
await invoke(page, 'site_add_surveyed_building', { at: null, droneOnly: true });
await hook(() => window.__pv.project.getState().reload());
const s3 = await summary(page);
const alone = s3.buildings.find((b) => !s2.buildings.some((o) => o.id === b.id));
const aloneFaces = faceRows(s3, alone.id);
check(
  aloneFaces.length >= after.length,
  `from the drone alone in ${((Date.now() - t2) / 1000).toFixed(1)} s: ${aloneFaces.length} faces (attached houses included)`,
);
for (const f of after) {
  const twin = aloneFaces.find(
    (g) =>
      Math.abs(((g.azimuthDeg - f.azimuthDeg + 540) % 360) - 180) < 3 &&
      Math.abs(g.tiltDeg - f.tiltDeg) < 1.5,
  );
  check(
    twin != null,
    `  ${f.name} ${f.tiltDeg.toFixed(1)}° / ${f.azimuthDeg.toFixed(0)}° found alone: ${twin ? `${twin.tiltDeg.toFixed(1)}° / ${twin.azimuthDeg.toFixed(0)}°` : 'no'}`,
  );
}
await invoke(page, 'undo');
await hook(() => window.__pv.project.getState().reload());
check(true, `eave ${b2.eaveHeightM.toFixed(2)} m, ridge ${b2.ridgeHeightM.toFixed(2)} m`);

await page.getByRole('button', { name: '1. Bâtiment' }).click();
await page.getByText('Modèle 3D du drone').first().waitFor();
const panelText = await page.locator('aside.app__right').innerText();
check(
  /vol du \d{4}-\d{2}-\d{2}, \d+ photos sur \d+/.test(panelText) && !/\{\{?\w+\}/.test(panelText),
  'site panel shows the drone model (flight, photos)',
);
// The plan: the drone's orthophoto over SWISSIMAGE.
const droneOrtho = await invoke(page, 'drone_ortho');
check(
  droneOrtho?.dataUrl.startsWith('data:image/png') && droneOrtho.sideM > 50,
  `drone orthophoto ${droneOrtho.sideM.toFixed(0)} m wide, ${(droneOrtho.dataUrl.length / 1e6).toFixed(1)} MB (${droneOrtho.attribution})`,
);
await page.getByText(/Drone \d{4}/).waitFor({ timeout: 30000 });
check(true, 'plan credits the drone photo');
await page.waitForTimeout(1000);
await page.screenshot({ path: path.join(out, 'm9-drone-panel.png') });
await page.getByRole('button', { name: '3. Calepinage' }).click();
// The model and its texture load from the app's drone: protocol.
await waitFor(
  page,
  () =>
    hook(() => {
      let meshes = 0;
      window.__pv.three().scene.traverse((o) => {
        if (o.isMesh && o.geometry?.attributes.position?.count > 50000) meshes += 1;
      });
      return meshes > 0;
    }),
  'drone mesh in the scene',
  60000,
);
check(true, 'textured model loaded in the 3-D view');
await page.waitForTimeout(2000);
await page.screenshot({ path: path.join(out, 'm9-drone-3d.png') });
// Close on the roof: the measured faces' outlines over the photographed one.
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
    [b2, [dx, dy, dz]],
  );
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, name) });
};
await look('m9-drone-roof.png', [10, -22, 18]);
await look('m9-drone-top.png', [0, -0.5, 35]);
// The measured faces alone (drone model hidden).
const droneToggle = page.getByRole('switch', { name: 'Modèle 3D du drone' });
await droneToggle.click();
await page.waitForTimeout(1500);
await page.screenshot({ path: path.join(out, 'm9-drone-faces.png') });
await droneToggle.click();
await browser.close();

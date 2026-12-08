// M9 drone photogrammetry in the running app (French UI): a project located at the drone
// flight's address imports the folder of drone photos (COLMAP + OpenMVS, then registration
// on swissSURFACE3D), and the textured model shows in the 3-D view. Screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m9-drone.mjs <output directory> <photo folder> "<address>"
//
// The photos are only read. A first import takes about an hour; the reconstruction is kept
// in the application's data, so importing the same folder again only registers it.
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

await page.getByRole('button', { name: '1. Bâtiment' }).click();
await page.getByText('Modèle 3D du drone').first().waitFor();
check(true, 'site panel shows the drone model');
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
await browser.close();

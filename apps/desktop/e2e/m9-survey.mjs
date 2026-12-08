// M9 3-D survey in the running app (French UI): the residential preset is located on a
// public place (Bern federal square), its surroundings are surveyed from swisstopo's surface
// model (swissSURFACE3D Raster) from the site panel: the project's own building is cut out,
// the neighbours stand around it, the modules' shading grows; one undo step. Screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m9-survey.mjs <output directory>
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');

const places = await invoke(page, 'site_search', { text: 'Bundesplatz Bern' });
check(places.length > 0, `search: ${places[0]?.label}`);
await invoke(page, 'site_locate', { place: places[0] });
// A hazy clear-sky weather year (the shading is weighted by the irradiation).
const location = (await summary(page)).location;
const lat = (location.latDeg * Math.PI) / 180;
const ghi = [];
for (let h = 0; h < 8760; h++) {
  const day = Math.floor(h / 24) + 1;
  const decl = ((23.45 * Math.PI) / 180) * Math.sin((2 * Math.PI * (284 + day)) / 365);
  const hourAngle = (((h % 24) + 0.5 - 12) * 15 * Math.PI) / 180;
  const cz = Math.sin(lat) * Math.sin(decl) + Math.cos(lat) * Math.cos(decl) * Math.cos(hourAngle);
  ghi.push(cz > 0 ? Math.round(0.6 * 1361 * cz) : 0);
}
await invoke(page, 'apply_command', {
  cmd: {
    type: 'SetSite',
    site: {
      location,
      weather: {
        source: 'synthetic',
        latDeg: location.latDeg,
        lonDeg: location.lonDeg,
        altitudeM: location.altitudeM,
        ghiWM2: ghi,
        dhiWM2: [],
        tempC: Array(8760).fill(10),
      },
      objects: [],
    },
  },
});
await hook(() => window.__pv.project.getState().reload());
const bare = await invoke(page, 'module_shading');

await page.getByRole('button', { name: '1. Bâtiment' }).click();
const button = page.getByRole('button', { name: 'Relever l’environnement' });
await button.waitFor();
const t0 = Date.now();
await button.click();
await waitFor(
  page,
  async () => (await summary(page)).surroundingsSource != null,
  'surroundings surveyed',
  180000,
);
const s = await summary(page);
check(
  /swissSURFACE3D/.test(s.surroundingsSource),
  `${s.surroundingsSource} in ${((Date.now() - t0) / 1000).toFixed(1)} s`,
);
await page.getByText('Environnement proche').waitFor();
check(true, 'panel shows the surroundings');

const v = await invoke(page, 'surroundings_view');
const heights = v.heightsCm;
const cut = heights.filter((h) => h == null).length;
const known = heights.filter((h) => h != null);
const tall = known.filter((h) => h > 1000).length;
check(v.cols === 400 && v.rows === 400, `grid ${v.cols} × ${v.rows} cells of ${v.cellM} m`);
check(cut > 100, `own building cut out: ${cut} cells (${(cut * v.cellM * v.cellM).toFixed(0)} m²)`);
check(tall > 1000, `neighbours above 10 m: ${(tall * v.cellM * v.cellM).toFixed(0)} m²`);
const sorted = [...known].sort((a, b) => a - b);
const ground = sorted[Math.floor(sorted.length * 0.1)] / 100;
check(Math.abs(ground) < 5, `ground near the building's foot: ${ground.toFixed(1)} m`);

const shaded = await invoke(page, 'module_shading');
const pct = (x) => (100 * x).toFixed(1);
check(
  shaded.near > bare.near,
  `near shading of the modules ${pct(bare.near)} % → ${pct(shaded.near)} %`,
);

await page.screenshot({ path: path.join(out, 'm9-panel.png') });
await page.getByRole('button', { name: '3. Calepinage' }).click();
await page.waitForTimeout(2500);
await page.screenshot({ path: path.join(out, 'm9-3d.png') });

await invoke(page, 'undo');
await waitFor(page, async () => (await summary(page)).surroundingsSource == null, 'undone');
check(true, 'one undo removes the survey');

await browser.close();

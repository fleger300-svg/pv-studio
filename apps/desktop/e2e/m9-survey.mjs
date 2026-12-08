// M9 3-D survey in the running app (French UI): the residential preset is located on a
// public place (Bern federal square), its surroundings are surveyed from swisstopo's surface
// model (swissSURFACE3D Raster) from the site panel: the project's own building is cut out,
// the neighbours stand around it, the modules' shading grows; one undo step. The building
// at the address is surveyed from the panel, then by a click on the plan. Screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m9-survey.mjs <output directory> [project.pvprj]
//
// With a PV*SOL project (a client file: read, never copied), it is also imported and its
// surroundings surveyed: the scene is first registered on swisstopo's surface model (the
// location moves by the registration's shift).
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const pvsol = process.argv[3];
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

// The building at the address, from the solar cadastre and the surface model.
await page.getByRole('button', { name: '1. Bâtiment' }).click();
const before = await summary(page);
await page.getByRole('button', { name: 'Créer le bâtiment depuis swisstopo' }).click();
await waitFor(
  page,
  async () => (await summary(page)).buildings.length === before.buildings.length + 1,
  'surveyed building',
  180000,
);
const after = await summary(page);
const nb = after.buildings.find((b) => !before.buildings.some((o) => o.id === b.id));
const faces = after.roofFaces.filter((f) => f.face.buildingId === nb.id).map((f) => f.face);
check(faces.length > 0, `${nb.name}: ${faces.length} faces, roof ${nb.roofKind}`);
check(
  nb.eaveHeightM > 2 && nb.eaveHeightM < 40 && nb.ridgeHeightM >= nb.eaveHeightM,
  `eave ${nb.eaveHeightM.toFixed(1)} m, ridge ${nb.ridgeHeightM.toFixed(1)} m, foot ${nb.origin[2].toFixed(1)} m`,
);
for (const f of faces.slice(0, 6)) {
  check(
    true,
    `  ${f.name}: tilt ${f.tiltDeg}°, azimuth ${f.azimuthDeg}°, ${f.widthM.toFixed(1)} × ${f.heightM.toFixed(1)} m`,
  );
}
await page.screenshot({ path: path.join(out, 'm9-building-plan.png') });
await page.getByRole('button', { name: '3. Calepinage' }).click();
await page.waitForTimeout(2500);
await page.screenshot({ path: path.join(out, 'm9-building-3d.png') });
await invoke(page, 'undo');
await waitFor(
  page,
  async () => (await summary(page)).buildings.length === before.buildings.length,
  'building undone',
);
check(true, 'one undo removes the building and its faces');

// The same from the plan: the survey tool, a click on the address.
await page.getByRole('button', { name: '1. Bâtiment' }).click();
await page.getByRole('button', { name: /Relever un bâtiment/ }).click();
await page.waitForTimeout(1000);
const t = await hook(() => window.__pv.plan.getState().transform);
const box = await page.locator('.plan-view').boundingBox();
await page.mouse.click(box.x + t.x, box.y + t.y);
await waitFor(
  page,
  async () => (await summary(page)).buildings.length === before.buildings.length + 1,
  'building picked on the plan',
  180000,
);
const picked = (await summary(page)).buildings.find(
  (b) => !before.buildings.some((o) => o.id === b.id),
);
await page.waitForTimeout(500);
check(
  (await hook(() => window.__pv.selection.getState().buildingId)) === picked.id &&
    (await hook(() => window.__pv.plan.getState().tool)) === 'select',
  `picked on the plan: ${picked.name}, selected, back to editing`,
);
await invoke(page, 'undo');

if (pvsol) {
  const target = path.join(out, `m9-${Date.now()}.pvproj`);
  await hook(([s, t]) => window.__pv.project.getState().importPvsol(s, t), [pvsol, target]);
  const report = page.getByRole('dialog', { name: 'Import PV*SOL' });
  await report.waitFor({ timeout: 120000 });
  await report.getByRole('button', { name: 'Fermer' }).click();
  await waitFor(page, async () => (await report.count()) === 0, 'report closed');
  const s0 = await summary(page);
  check(/PV\*SOL/.test(s0.surroundingsSource ?? ''), `imported with ${s0.surroundingsSource}`);
  const before = await invoke(page, 'module_shading');
  await invoke(page, 'site_fetch_surroundings');
  const s1 = await summary(page);
  const shift = Math.hypot(
    s1.location.eastM - s0.location.eastM,
    s1.location.northM - s0.location.northM,
  );
  check(/swissSURFACE3D/.test(s1.surroundingsSource), `${s1.surroundingsSource}`);
  check(true, `location moved by ${shift.toFixed(1)} m (registration on PV*SOL's surface model)`);
  const after = await invoke(page, 'module_shading');
  const pct = (x) => (100 * x).toFixed(1);
  check(true, `near shading ${pct(before.near)} % (PV*SOL map) → ${pct(after.near)} % (swisstopo)`);
  await page.getByRole('button', { name: '3. Calepinage' }).click();
  await page.waitForTimeout(2500);
  await page.screenshot({ path: path.join(out, 'm9-pvsol-3d.png') });
}

await browser.close();

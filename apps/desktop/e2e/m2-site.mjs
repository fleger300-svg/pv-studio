// M2 site data in the running app (French UI): a residential preset is located at a public
// place (Bern federal square), the building's SIA altitude follows the location's, and the
// plan and the 3-D ground show the SWISSIMAGE aerial photo (toggle, attribution), and the
// SIA values of nearby K2 reports are suggested and applied; screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m2-site.mjs <output directory>
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');

// Give the building SIA site data first, at a wrong altitude.
const s0 = await summary(page);
const b0 = s0.buildings[0];
const site = {
  altitudeM: 100,
  snowAltitudeCorrectionM: 400,
  windReferencePressureKnM2: 0.9,
  terrain: 'III',
  snowExposure: 'normal',
  thermalCoefficient: 1,
  serviceLifeYears: 50,
  consequenceClass: 'CC2',
  serviceLifeModel: { kind: 'en1991' },
};
await invoke(page, 'apply_command', {
  cmd: { type: 'UpsertBuilding', building: { ...b0, site }, at: null },
});

const places = await invoke(page, 'site_search', { text: 'Bundesplatz Bern' });
check(places.length > 0, `search: ${places[0]?.label}`);
await invoke(page, 'site_locate', { place: places[0] });
const s1 = await summary(page);
check(s1.location, `located at ${Math.round(s1.location.altitudeM)} m`);
const b1 = s1.buildings.find((b) => b.id === b0.id);
check(
  Math.abs(b1.site.altitudeM - s1.location.altitudeM) < 1e-6,
  `building SIA altitude follows: ${b1.site.altitudeM.toFixed(1)} m`,
);
check(b1.site.windReferencePressureKnM2 === 0.9, 'q_p0 kept');

// The front-end store learns of the new location (the panel does it after a locate).
await hook(() => window.__pv.project.getState().reload());
// The plan is shown at the building step.
await page.getByRole('button', { name: '1. Bâtiment' }).click();
const credit = page.getByText('© swisstopo (SWISSIMAGE)');
await credit.waitFor({ timeout: 60000 });
check(true, 'aerial photo shown with its credit');
await page.screenshot({ path: path.join(out, 'm2-ortho-on.png') });
// The same photo lies on the ground of the 3-D view (step 3 shows the 3-D view alone).
await page.getByRole('button', { name: '3. Calepinage' }).click();
await page.waitForTimeout(1500);
await page.screenshot({ path: path.join(out, 'm2-ortho-3d.png') });
await page.getByRole('button', { name: '1. Bâtiment' }).click();

const toggle = page.getByRole('button', { name: 'Photo aérienne (SWISSIMAGE)' });
await toggle.click();
await waitFor(page, async () => (await credit.count()) === 0, 'photo hidden');
check((await toggle.getAttribute('aria-pressed')) === 'false', 'toggle off');
await page.screenshot({ path: path.join(out, 'm2-ortho-off.png') });
await toggle.click();
await credit.waitFor();
check(true, 'photo back (from the cache)');

// SIA suggestion from nearby K2 reports, applied from the building's site section.
await hook((id) => window.__pv.selection.getState().selectBuilding(id), b0.id);
const note = page.getByRole('note').filter({ hasText: 'Suggestion' });
await note.waitFor({ timeout: 20000 });
check(true, `suggestion: ${(await note.innerText()).replace(/\s+/g, ' ')}`);
await page.screenshot({ path: path.join(out, 'm2-sia-suggestion.png') });
const suggested = await invoke(page, 'site_sia_suggestion');
await note.getByRole('button', { name: 'Appliquer la suggestion' }).click();
await waitFor(
  page,
  async () => {
    const b = (await summary(page)).buildings.find((x) => x.id === b0.id);
    return (
      b.site.windReferencePressureKnM2 === suggested.qp0KnM2 &&
      b.site.snowAltitudeCorrectionM === suggested.snowAltitudeCorrectionM
    );
  },
  'suggestion applied',
);
check(true, 'suggestion applied to the building');

await browser.close();

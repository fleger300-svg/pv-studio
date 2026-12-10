// NIBT cable sizing and cable routes in the running app (French UI): residential preset with a
// catalogue module, a SUN2000-30KTL, automatic strings, inverter at the foot of the building.
// The cabling gives per inverter the tube that takes its DC circuits and an earth cable, the
// bunched-circuit derating, the cross-section drawing; switching to a mesh tray changes the
// route and the cable to order; the NIBT diagram shows at least the ordered sections.
// Screenshots.
//
//   node apps/desktop/e2e/s5-cable-routes.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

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
await hook(() => window.__pv.project.getState().reload());
await page.getByRole('button', { name: '4. Raccordement' }).click();
await page.getByPlaceholder(/Rechercher un onduleur/).fill('SUN2000-30KTL');
await page.getByRole('button', { name: 'Ajouter', exact: true }).first().click();
await page.getByRole('button', { name: 'Répartition automatique' }).click();
await waitFor(
  page,
  async () => ((await summary(page)).wiring.strings.length > 0 ? true : null),
  'strings',
  60000,
);
await page.getByRole('button', { name: 'Placer au pied du bâtiment' }).click();
const c1 = await waitFor(
  page,
  async () => {
    const c = await invoke(page, 'cabling_report');
    return c.strings.length > 0 && c.strings.every((x) => x.placed) ? c : null;
  },
  'placed',
);
const route = c1.containments[0];
check(c1.containments.length === 1, `${c1.containments.length} route`);
check(
  route.fit.kind === 'tube' && route.fit.fits && route.fit.circuits === c1.strings.length,
  `tube Ø ${route.fit.size.outerMm} mm for ${route.fit.circuits} circuits, fill ${route.fit.fillPct} %`,
);
check(
  route.fit.fillPct <= route.fit.fillLimitPct &&
    route.fit.cables.length === 2 * route.fit.circuits + 1,
  'cables + earth within the fill limit',
);
check(
  route.fit.iZA >= route.fit.iBA,
  `derated ${route.fit.iZA} A ≥ ${route.fit.iBA} A (k ${route.fit.kGroup})`,
);
check(
  ['tube', 'earth'].every((k) => c1.totals.some((t) => t.kind === k)),
  'tube and earth cable to order',
);
check(!c1.issues.some((i) => i.key === 'wiring.issues.cableOverloaded'), 'no overloaded cable');

await page.getByText('Chemin de câbles DC').scrollIntoViewIfNeeded();
await page.locator('.containment__section').first().waitFor();
await page.screenshot({ path: path.join(out, 's5-tube.png') });

// A mesh tray instead of the tube.
await page
  .getByLabel('Chemin des câbles DC jusqu’à l’onduleur')
  .selectOption({ label: 'Chemin de câbles grillagé' });
const c2 = await waitFor(
  page,
  async () => {
    const c = await invoke(page, 'cabling_report');
    return c.containments[0]?.fit.kind === 'meshTray' ? c : null;
  },
  'tray',
);
check(
  c2.totals.some((t) => t.kind === 'meshTray') && !c2.totals.some((t) => t.kind === 'tube'),
  `tray ${c2.containments[0].fit.size.outerMm} mm, k ${c2.containments[0].fit.kGroup}`,
);
await page.waitForTimeout(600);
await page.getByText('Chemin de câbles DC').scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 's5-tray.png') });

// The diagram shows at least the sections the cabling orders.
const r = await invoke(page, 'nibt_report', { date: '10.12.2026' });
const ordered = Math.max(...c2.strings.map((s) => s.sectionMm2));
const drawn = r.evaluation.generators[0]?.stringCable.sectionMm2;
check(drawn >= ordered, `diagram string cable ${drawn} mm² ≥ ordered ${ordered} mm²`);
const acOrdered = c2.ac[0].sectionMm2;
const acDrawn = r.evaluation.circuits.find((c) => c.kind.kind === 'inverter')?.cable?.sectionMm2;
check(acDrawn >= acOrdered, `diagram AC ${acDrawn} mm² ≥ ordered ${acOrdered} mm²`);
check(
  (drawn > ordered || acDrawn > acOrdered) ===
    r.evaluation.warnings.some((w) => w.key === 'nibt.warn.sectionAboveOrder'),
  'a larger section on the diagram is flagged',
);

await invoke(page, 'undo');
const s3 = await summary(page);
check(s3.wiring.cabling.containment === 'tube', 'one undo restores the tube');
await browser.close();

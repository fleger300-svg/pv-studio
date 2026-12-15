// Cable routes in the running app (French UI): on the residential preset with a catalogue
// module and an auto-strung inverter, placing the inverter gives a proposed DC route (dashed
// in the 3D view) that the string lengths follow; the board placed by click gives a proposed
// AC line; a DC route drawn by clicks in the 3D view (Enter to finish) ends at the inverter
// and replaces the proposal; « Effacer le tracé » goes back to it; the string plan draws the
// routes on PV-CABLE-ROUTES. Screenshots.
//
//   node apps/desktop/e2e/c1-cable-routes.mjs <output directory>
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
  async () => ((await summary(page)).wiring.strings.length > 0 ? 1 : null),
  'strings',
);
const c0 = await invoke(page, 'cabling_report');
check(c0.routes.length === 0, 'no inverter placed: no route');

// Inverter at the foot of the building: the DC route is proposed.
await page.getByRole('button', { name: 'Placer au pied du bâtiment' }).click();
const c1 = await waitFor(
  page,
  async () => {
    const c = await invoke(page, 'cabling_report');
    return c.routes.some((r) => r.kind === 'dc') ? c : null;
  },
  'proposed DC route',
);
const dc1 = c1.routes.find((r) => r.kind === 'dc');
const s1 = await summary(page);
const inv = s1.wiring.inverters[0].position;
const last = dc1.points.at(-1);
check(!dc1.drawn && dc1.points.length >= 3, `proposed DC route, ${dc1.lengthM} m`);
check(
  last.every((v, i) => Math.abs(v - inv[i]) < 1e-6),
  'the proposal ends at the inverter',
);
check(
  c1.strings.every((c) => c.placed && c.lengthM > 0),
  'string lengths along the route',
);
await page
  .getByText(/proposition automatique/)
  .first()
  .waitFor({ timeout: 20000 });
check(true, 'panel: « proposition automatique »');
await page.screenshot({ path: path.join(out, 'c1-routes-1-proposed.png') });

const canvas = page.locator('canvas').first();
const box = await canvas.boundingBox();
const at = (x, y) => [box.x + box.width * x, box.y + box.height * y];

// The main board placed by click: the AC line is proposed to it.
await page.getByRole('button', { name: 'Placer le tableau en cliquant dans la vue 3D' }).click();
check(await page.getByText(/à l’endroit du tableau/).isVisible(), 'board placing hint');
await page.mouse.click(...at(0.3, 0.9));
const s2 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.cabling?.boardPosition ? s : null;
  },
  'board placed',
);
const c2 = await invoke(page, 'cabling_report');
const ac2 = c2.routes.find((r) => r.kind === 'ac');
check(ac2 && !ac2.drawn, `proposed AC line, ${ac2?.lengthM} m`);
check(c2.ac[0].routed, 'the AC line length is the route');
check(s2.wiring.cabling.boardPosition[2] > s2.buildings[0].origin[2], 'board at wall height');

// A DC route drawn by hand: three clicks, Enter.
await page.locator('[data-route="dc"]').getByRole('button', { name: 'Dessiner' }).click();
await page.getByText(/Aucun point/).waitFor({ timeout: 10000 });
for (const [x, y] of [
  [0.45, 0.45],
  [0.55, 0.5],
  [0.7, 0.88],
]) {
  await page.mouse.click(...at(x, y));
  await page.waitForTimeout(250);
}
const drafted = await hook(() => window.__pv?.cabling?.getState().draft?.points.length ?? null);
check(drafted === null || drafted >= 3, `draft points: ${drafted ?? 'n/a'}`);
await page.screenshot({ path: path.join(out, 'c1-routes-2-drawing.png') });
await page.keyboard.press('Enter');
const s3 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return (s.wiring.routes ?? []).some((r) => r.kind === 'dc') ? s : null;
  },
  'drawn DC route',
);
const drawn = s3.wiring.routes.find((r) => r.kind === 'dc');
check(drawn.points.length >= 3, `drawn route, ${drawn.points.length} points`);
check(
  drawn.points.at(-1).every((v, i) => Math.abs(v - inv[i]) < 1e-6),
  'the drawn route ends at the inverter',
);
const c3 = await invoke(page, 'cabling_report');
const dc3 = c3.routes.find((r) => r.kind === 'dc');
check(dc3.drawn, `report: drawn route ${dc3.lengthM} m`);
await page
  .getByText(/: dessiné, /)
  .first()
  .waitFor({ timeout: 20000 });
check(true, 'panel: « dessiné »');
await page.screenshot({ path: path.join(out, 'c1-routes-3-drawn.png') });

const plan = await invoke(page, 'string_plan', { title: { date: '15.12.2026' } });
const routeItems = plan.items.filter((i) => i.layer === 'PV-CABLE-ROUTES');
check(routeItems.length >= 3, `string plan: ${routeItems.length} items on PV-CABLE-ROUTES`);
check(
  plan.items.some((i) => i.type === 'text' && i.text.key === 'stringPlan.dcRoute'),
  'string plan: legend',
);

// Erased: back to the proposal.
await page.getByRole('button', { name: /Effacer le tracé/ }).click();
await waitFor(
  page,
  async () => (((await summary(page)).wiring.routes ?? []).length === 0 ? 1 : null),
  'route erased',
);
const c4 = await invoke(page, 'cabling_report');
check(
  c4.routes.some((r) => r.kind === 'dc' && !r.drawn && r.lengthM === dc1.lengthM),
  'back to the proposal',
);
await browser.close();

// ST1: corrugated roof on purlins. On the residential preset, the first face becomes a
// corrugated fibre-cement roof on purlins every 1.40 m with waves every 531 mm, its first field
// goes on the K2 hanger-bolt system, and the statics choose how far apart the bottom rails go
// (a whole number of waves), shown in the statics panel.
//
//   node e2e/st1-purlins.mjs <out dir>
// Run the app with PV_LIBRARY_PATH=<scratch file> (the catalogue is seeded into it).
import path from 'node:path';
import { check, connect, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const fill = async (label, value) => {
  const input = page.getByLabel(label, { exact: true });
  await input.fill(value);
  await input.press('Enter');
};

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(
  page,
  () => hook(() => window.__pv?.project.getState().summary?.arrays.length > 0),
  'preset',
);
const face = (await summary(page)).roofFaces[0].face;
await hook(
  ([f, b]) => window.__pv.selection.getState().selectFace(f, b),
  [face.id, face.buildingId],
);
const faceNow = async () => (await summary(page)).roofFaces.find((f) => f.face.id === face.id).face;

// Roof: corrugated sheets on purlins.
await page.getByRole('button', { name: /Toiture/ }).click();
await page.getByLabel('Couverture').selectOption('corrugatedFibreCement');
await waitFor(page, async () => (await faceNow()).covering === 'corrugatedFibreCement', 'covering');
await page.getByLabel('Supports').selectOption('horizontal');
await waitFor(
  page,
  async () => (await faceNow()).supportGrid?.direction === 'horizontal',
  'purlins',
);
await fill('Entraxe', '1,4');
await waitFor(page, async () => (await faceNow()).supportGrid?.spacingM === 1.4, 'purlin spacing');
await fill('Pas des ondes', '0,531');
await waitFor(page, async () => (await faceNow()).supportGrid?.crestSpacingM === 0.531, 'waves');
check(true, 'corrugated roof, purlins every 1,40 m, waves every 0,531 m');

// Field: a module from the library, then the hanger-bolt system.
await page.getByRole('button', { name: /Calepinage/ }).click();
const item = page.locator('.obstacle-list__item').first();
const arrayOf = async () =>
  (await summary(page)).arrays.filter((a) => a.array.roofFaceId === face.id)[0].array;
if (!(await arrayOf()).module) {
  const modules = item.getByLabel('Module', { exact: true });
  const first = await modules.locator('option').nth(1).getAttribute('value');
  await modules.selectOption(first);
  await waitFor(page, async () => (await arrayOf()).module === first, 'module');
}
const systems = item.getByLabel('Système de montage', { exact: true });
const option = systems.locator('option', { hasText: 'Stockschraube M10x180' });
check((await option.count()) === 1, 'hanger-bolt system offered on the corrugated face');
const systemId = await option.getAttribute('value');
check((await option.getAttribute('disabled')) === null, 'and compatible with it');
await systems.selectOption(systemId);
await waitFor(page, async () => (await arrayOf()).mounting === systemId, 'system');
check(
  (await item.getByText('choisi par la statique (pannes)').count()) === 1,
  'base rail spacing left to the statics',
);

// Statics: the bottom-rail spacing, a whole number of waves.
const statics = page.getByLabel('Statique', { exact: true });
const text = await waitFor(
  page,
  async () => {
    const t = await statics.innerText();
    return /Écartement des rails de base/.test(t) ? t : null;
  },
  'statics',
);
console.log(text.replace(/\n+/g, ' | '));
const m = /Écartement des rails de base\s*\n?\s*([\d,]+)\s*m/.exec(text);
const spacing = m ? Number(m[1].replace(',', '.')) : NaN;
const waves = spacing / 0.531;
check(
  waves >= 1 - 1e-6 && Math.abs(waves - Math.round(waves)) < 1e-3,
  `bottom rails every ${spacing} m (${Math.round(waves)} wave(s))`,
);
await page.screenshot({ path: `${out}/st1-purlins.png` });

await browser.close();
console.log('ST1 scenario passed');

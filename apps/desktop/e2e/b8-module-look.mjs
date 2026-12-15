// Module look from the datasheet in the running app: on the residential preset, the generic
// module has the plain look; a catalogue module (AIKO, 108 half cells) gets a 6 × 18 half-cut cell
// grid; close-up screenshots of both. The string colour mode still colours the cells.
//
//   node apps/desktop/e2e/b8-module-look.mjs <output directory>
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
const s0 = await summary(page);
check(
  s0.arrays.every((a) => a.moduleLook.cellCols === 0 && a.moduleLook.tint === 'plain'),
  'generic module: plain look',
);

const closeUp = async (name) => {
  const b = (await summary(page)).buildings[0];
  await hook((b) => {
    const st = window.__pv.three();
    const [x, y] = b.origin;
    const z = b.origin[2] + b.eaveHeightM + 2;
    st.camera.position.set(x + 3, y - 12, z + 5);
    st.controls.target.set(x, y - 4, z);
    st.controls.update();
    st.invalidate();
  }, b);
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, name) });
};
await closeUp('b8-look-plain.png');

const [module] = await invoke(page, 'library_search', {
  query: { text: 'AIKO-A450-MAH54Mw', family: 'module', includeArchived: false, limit: 1 },
});
for (const a of s0.arrays) {
  await invoke(page, 'assign_components', {
    arrayId: a.array.id,
    module: module.id,
    mounting: a.array.mounting ?? null,
  });
}
await hook(() => window.__pv.project.getState().reload());
const s1 = await summary(page);
const look = s1.arrays[0].moduleLook;
check(
  look.cellCols === 6 && look.cellRows === 18 && look.halfCut && look.tint === 'mono',
  `${module.label}: ${JSON.stringify(look)}`,
);
await closeUp('b8-look-cells.png');
await browser.close();

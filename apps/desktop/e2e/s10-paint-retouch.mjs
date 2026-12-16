// String painting in the 3D view and plan retouching, in the running app (French UI). On
// the residential preset with a catalogue module, a Huawei inverter and automatic strings:
// « Peindre un string » on MPPT 2, clicks over the modules, Backspace, Enter → one more
// locked string whose modules left the others; « String depuis la sélection »; then in
// « Plans », a note placed, a generated label moved and hidden, undo, and the retouches in
// the SVG / DXF exports. Screenshots.
//
//   node apps/desktop/e2e/s10-paint-retouch.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const reload = () => hook(() => window.__pv.project.getState().reload());

await page.evaluate(() => {
  for (const k of Object.keys(localStorage))
    if (k.startsWith('pv.plans.edits.')) localStorage.removeItem(k);
});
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
await reload();
await page.getByRole('button', { name: '4. Raccordement' }).click();
await page.getByPlaceholder(/Rechercher un onduleur/).fill('SUN2000-10KTL');
await page.getByRole('button', { name: 'Ajouter', exact: true }).first().click();
await page.getByRole('button', { name: 'Répartition automatique' }).click();
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.strings.length > 0 ? s : null;
  },
  'strings',
  60000,
);
check(true, `${s1.wiring.strings.length} automatic strings`);

// --- Painting: MPPT 2, clicks over a grid of the canvas (some land on modules).
await page.getByLabel('MPPT', { exact: true }).selectOption({ value: '1' });
await page.getByRole('button', { name: 'Peindre un string' }).click();
const status = page.getByRole('status');
await status.waitFor();
const canvas = await page.locator('canvas').first().boundingBox();
for (let j = 3; j <= 7; j++)
  for (let i = 2; i <= 8; i++)
    await page.mouse.click(canvas.x + (canvas.width * i) / 10, canvas.y + (canvas.height * j) / 10);
const painted = async () =>
  Number(((await status.innerText()).match(/(\d+) modules?/) ?? [])[1] ?? 0);
const n = await painted();
check(n >= 3, `${n} modules painted`);
await page.keyboard.press('Backspace');
check((await painted()) === n - 1, 'Backspace removes the last');
await page.screenshot({ path: path.join(out, 's10-1-painting.png') });
await page.keyboard.press('Enter');
const s2 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.strings.some((x) => x.locked && x.tracker === 1 && x.modules.length === n - 1)
      ? s
      : null;
  },
  'painted string',
);
const all = s2.wiring.strings.flatMap((s) => s.modules.map((m) => `${m.array}/${m.row}/${m.col}`));
check(new Set(all).size === all.length, 'no module in two strings');
const unlockedBefore = s1.wiring.strings.reduce((k, s) => k + s.modules.length, 0);
const unlockedAfter = s2.wiring.strings
  .filter((s) => !s.locked)
  .reduce((k, s) => k + s.modules.length, 0);
check(unlockedAfter <= unlockedBefore, 'painted modules taken out of the other strings');
await page.screenshot({ path: path.join(out, 's10-2-painted.png') });

// --- String from the box selection (snake order), on MPPT 1.
await hook(() => {
  const e = window.__pv.editor;
  e.select([e.summary.arrays[0].firstModuleId, e.summary.arrays[0].firstModuleId + 1]);
});
await page.getByLabel('MPPT', { exact: true }).selectOption({ value: '0' });
await page.getByRole('button', { name: 'String depuis la sélection' }).click();
await waitFor(
  page,
  async () =>
    (await summary(page)).wiring.strings.some(
      (x) => x.locked && x.tracker === 0 && x.modules.length === 2,
    )
      ? 1
      : null,
  'string from the selection',
);
check(true, 'string from the selection');

// --- Plan retouching.
await page.getByRole('button', { name: 'Plans', exact: true }).click();
await page.getByRole('heading', { name: 'Plans' }).waitFor();
await page.getByRole('button', { name: 'Plan de string', exact: true }).click();
const drawing = page.locator('.nibt__drawing');
await drawing.locator('svg').waitFor();
await page.getByRole('button', { name: 'Retoucher le plan' }).click();
// A note: the text tool, a click on the sheet.
await page.getByRole('group', { name: 'Outils' }).getByRole('button', { name: 'Texte' }).click();
await page.getByLabel('Texte', { exact: true }).fill('Passage chéneau');
await drawing.locator('svg').scrollIntoViewIfNeeded();
const box = await drawing.locator('svg').boundingBox();
const at = (x, y) => [box.x + (box.width * x) / 420, box.y + (box.height * y) / 297];
await page.mouse.click(...at(40, 40));
await waitFor(
  page,
  async () => ((await drawing.innerHTML()).includes('Passage chéneau') ? 1 : null),
  'note',
);
check(true, 'note on the sheet');
// Move the first string label: select it, drag 10 mm right.
await page
  .getByRole('group', { name: 'Outils' })
  .getByRole('button', { name: 'Sélection' })
  .click();
const label = await hook(() => {
  const t = [...document.querySelectorAll('.nibt__drawing text')].find(
    (x) => x.textContent === '1.1.1',
  );
  t?.scrollIntoView({ block: 'center' });
  const r = t?.getBoundingClientRect();
  return r ? [r.x + r.width / 2, r.y + r.height / 2] : null;
});
check(label !== null, 'string label found');
const xOf = () =>
  hook(() => {
    const t = [...document.querySelectorAll('.nibt__drawing text')].find(
      (x) => x.textContent === '1.1.1',
    );
    return t ? Number(t.getAttribute('x')) : null;
  });
const x0 = await xOf();
await page.mouse.move(label[0], label[1]);
await page.mouse.down();
const scale = (await drawing.locator('svg').boundingBox()).width / 420;
await page.mouse.move(label[0] + 10 * scale, label[1], { steps: 5 });
await page.mouse.up();
const x1 = await xOf();
check(Math.abs(x1 - x0 - 10) < 1.5, `label moved ${(x1 - x0).toFixed(1)} mm`);
await page.screenshot({ path: path.join(out, 's10-3-retouched.png') });
// Hide it, undo the hiding.
const labels = () =>
  hook(
    () =>
      [...document.querySelectorAll('.nibt__drawing text')].filter((x) => x.textContent === '1.1.1')
        .length,
  );
const shown = await labels();
await page.getByRole('button', { name: 'Masquer l’élément' }).click();
await waitFor(page, async () => ((await labels()) === shown - 1 ? 1 : null), 'label hidden');
check(true, 'label hidden');
await page.getByRole('button', { name: 'Annuler la retouche' }).click();
await waitFor(page, async () => ((await labels()) === shown ? 1 : null), 'undo shows it again');
check(true, 'undo shows it again');
// A hand dimension: drag 40 mm across the sheet; then drag its end point 20 mm further.
await page.getByRole('group', { name: 'Outils' }).getByRole('button', { name: 'Cote' }).click();
await drawing.locator('svg').scrollIntoViewIfNeeded();
const box2 = await drawing.locator('svg').boundingBox();
const at2 = (x, y) => [box2.x + (box2.width * x) / 420, box2.y + (box2.height * y) / 297];
await page.mouse.move(...at2(30, 270));
await page.mouse.down();
await page.mouse.move(...at2(70, 270), { steps: 5 });
await page.mouse.up();
const dimLen = async () => {
  const s = (await summary(page)).plans.sheets['strings.0'];
  const d = s?.notes.find((n) => n.kind === 'dim');
  return d ? Math.hypot(d.points[1][0] - d.points[0][0], d.points[1][1] - d.points[0][1]) : null;
};
await waitFor(page, dimLen, 'dimension kept');
const len1 = await dimLen();
check(Math.abs(len1 - 40) < 1.5, `dimension ${len1.toFixed(1)} mm`);
// The dimension is selected after drawing: its handle moves the end point alone.
await page
  .getByRole('group', { name: 'Outils' })
  .getByRole('button', { name: 'Sélection' })
  .click();
await drawing.locator('svg').scrollIntoViewIfNeeded();
const box3 = await drawing.locator('svg').boundingBox();
const at3 = (x, y) => [box3.x + (box3.width * x) / 420, box3.y + (box3.height * y) / 297];
await page.mouse.move(...at3(70, 270));
await page.mouse.down();
await page.mouse.move(...at3(90, 270), { steps: 5 });
await page.mouse.up();
await waitFor(page, async () => ((await dimLen()) > 55 ? 1 : null), 'vertex moved');
check(Math.abs((await dimLen()) - 60) < 2, 'dimension end point dragged');
await page.screenshot({ path: path.join(out, 's10-4-dimension.png') });
// Exports carry the retouches.
const dxf = path.join(out, 's10.dxf');
const svg = path.join(out, 's10.svg');
await hook((p) => window.__pvStringPlanSave('dxf', p), dxf);
await hook((p) => window.__pvStringPlanSave('svg', p), svg);
check(fs.readFileSync(svg, 'utf8').includes('Passage chéneau'), 'SVG has the note');
const dxfText = fs.readFileSync(dxf, 'utf8');
check(dxfText.includes('PV-NOTES') && dxfText.includes('Passage'), 'DXF has the note layer');
// The retouches are in the project (they travel with the file and undo like any edit).
const kept = (await summary(page)).plans.sheets['strings.0'];
check(
  kept?.notes.some((n) => n.text === 'Passage chéneau'),
  'note kept in the project',
);
check(Object.keys(kept?.moved ?? {}).length === 1, 'move kept in the project');
await page.getByRole('button', { name: 'Terminer les retouches' }).click();
await page.getByText('Fermer', { exact: true }).click();
await browser.close();

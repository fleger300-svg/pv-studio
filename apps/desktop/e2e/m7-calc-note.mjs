// Statics calculation note in the project report, in the running app (French UI): on the
// residential preset with a catalogue module, the report ends with the note: per field the
// load basis (traced values with their standard), every roof zone with its utilisations,
// and the governing zone in detail. Screenshot.
//
//   node apps/desktop/e2e/m7-calc-note.mjs <output directory>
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

await page.getByRole('button', { name: 'Rapport', exact: true }).click();
const note = page.locator('.report__calc');
await note.waitFor({ timeout: 60000 });
check((await note.locator('h2').innerText()).includes('Note de calcul'), 'note section');
const fields = await note.locator('.report__note-field').count();
check(fields >= 1, `${fields} field(s)`);
const first = note.locator('.report__note-field').first();
const basis = await first.locator('table').first().locator('tbody tr').allInnerTexts();
check(
  basis.length >= 5 && basis.some((r) => /SN EN 1991-1-3|SIA 261/.test(r)),
  `load basis: ${basis.length} traced values with their standard`,
);
const zones = await first.locator('table').nth(1).locator('tbody tr').allInnerTexts();
check(
  zones.length >= 3 && zones.every((r) => /%/.test(r)),
  `${zones.length} zones with utilisations`,
);
const governing = await first.locator('h4').allInnerTexts();
check(
  governing.some((h) => h.startsWith('Zone déterminante')),
  governing.join(' | '),
);
const detail = await first.locator('table').nth(2).locator('tbody tr').allInnerTexts();
check(
  detail.some((r) => r.includes('η')),
  `governing zone detail: ${detail.length} values`,
);
await note.scrollIntoViewIfNeeded();
await page.waitForTimeout(500);
await page.screenshot({ path: path.join(out, 'm7-calc-note.png') });
await browser.close();

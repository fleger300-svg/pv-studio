// Project report with the plans and the variants, in the running app (French UI): on the
// residential preset with a catalogue module, a Huawei inverter and automatic strings, two
// variants are made, then the report shows the comparison of the variants and the string
// plan and the NIBT single-line diagram on pages of their own, and is saved as PDF by the webview. Screenshots.
//
//   node apps/desktop/e2e/r4-report.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const reload = () => hook(() => window.__pv.project.getState().reload());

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
check(true, `${s1.wiring.strings.length} strings`);

// Two variants: the current state as « Base », a copy being edited.
await invoke(page, 'variant_add', { baseName: 'Base', name: 'Variante B' });
await reload();
const list = await invoke(page, 'variant_list');
check(list.variants.length === 2, 'two variants');

await page.getByRole('button', { name: 'Rapport', exact: true }).click();
const plan = page.locator('.report__plan svg').first();
await plan.waitFor({ timeout: 60000 });
check(true, 'string plan in the report');
const variants = page.locator('.report__variants');
await variants.waitFor();
const heads = await variants.locator('thead th').allInnerTexts();
check(
  heads.some((h) => /base/i.test(h)) && heads.some((h) => /variante b/i.test(h)),
  `variants compared (${heads.filter(Boolean).join(' | ')})`,
);
// First row of the comparison: the modules of each variant.
const modulesRow = await variants.locator('tbody tr').first().locator('td').allInnerTexts();
check(modulesRow.length === 2 && modulesRow.every((v) => /\d/.test(v)), 'figures per variant');
await page.waitForTimeout(500);
await page.screenshot({ path: path.join(out, 'r4-report.png') });
await plan.scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'r4-report-plan.png') });
const sld = page.locator('.report__plan', { hasText: 'Schéma unifilaire NIBT' });
await sld.waitFor({ timeout: 30000 });
check((await sld.locator('svg').count()) === 1, 'single-line diagram on a page of its own');
await sld.scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'r4-report-nibt.png') });

const pdf = path.join(out, 'r4-report.pdf');
fs.rmSync(pdf, { force: true });
await waitFor(page, () => hook(() => typeof window.__pvReportPdf === 'function'), 'pdf hook');
await hook((p) => window.__pvReportPdf(p), pdf);
const head = fs.existsSync(pdf) ? fs.readFileSync(pdf).subarray(0, 5).toString() : '';
check(
  head === '%PDF-',
  `report saved as PDF (${fs.existsSync(pdf) ? fs.statSync(pdf).size : 0} bytes)`,
);

await browser.close();

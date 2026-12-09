// Quote in the running app (French UI): on the residential preset, « Chiffrage » imports the
// pricing workbook (its prices stay in the app data folder), prices the design, then a line
// correction and a hidden line change the total; undo restores it. Screenshots.
//
// The workbook holds the company's prices: keep it and the screenshots out of the repository.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/q1-quote.mjs <pricing workbook .xlsm> <output directory>
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const workbook = path.resolve(process.argv[2] ?? '');
const out = path.resolve(process.argv[3] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const apply = (cmd) => invoke(page, 'apply_command', { cmd });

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

await page.getByRole('button', { name: 'Chiffrage', exact: true }).click();
await waitFor(page, () => hook(() => typeof window.__pvQuoteImport === 'function'), 'quote view');
await hook((p) => window.__pvQuoteImport(p), workbook);
const status = await invoke(page, 'quote_catalog_status');
check(status && status.products > 100, `workbook imported (${status?.products} products)`);

const first = await invoke(page, 'quote_compute');
const q = first.quote;
check(q.price > 0 && q.total > q.price, `quote priced (${q.lines.length} lines)`);
check(q.kwp > 0 && q.pricePerKwp > 0, `price per kWp (${q.kwp.toFixed(1)} kWp)`);
check(
  q.lines.some((l) => l.id.startsWith('pv.module.')) && q.lines.some((l) => l.id === 'wf.dc'),
  'modules and DC workforce are priced',
);
check(Math.abs(q.sections.reduce((s, x) => s + x.price, 0) - q.price) < 1, 'sections add up');
await page.waitForTimeout(500);
await page.screenshot({ path: path.join(out, 'q1-quote.png'), fullPage: false });

// A correction (quantity of the DC workforce doubled) and a hidden line.
const wf = q.lines.find((l) => l.id === 'wf.dc');
const settings = (await summary(page)).quote;
await apply({
  type: 'SetQuote',
  quote: {
    ...settings,
    lines: {
      'wf.dc': { quantity: wf.quantity * 2, hidden: false, comment: 'e2e' },
      'log.waste': { hidden: true, comment: '' },
    },
  },
});
const second = (await invoke(page, 'quote_compute')).quote;
const wf2 = second.lines.find((l) => l.id === 'wf.dc');
check(wf2.corrected && Math.abs(wf2.cost - 2 * wf.cost) < 0.01, 'corrected line doubles its cost');
check(second.lines.find((l) => l.id === 'log.waste')?.hidden === true, 'hidden line is out');
check(second.price !== q.price, 'total follows the corrections');
await page.waitForTimeout(500);
await page.screenshot({ path: path.join(out, 'q1-quote-corrected.png'), fullPage: false });

await invoke(page, 'undo');
const third = (await invoke(page, 'quote_compute')).quote;
check(Math.abs(third.price - q.price) < 0.01, 'undo restores the quote');

await browser.close();

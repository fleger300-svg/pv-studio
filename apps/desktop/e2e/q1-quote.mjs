// Quote in the running app (French UI): on the residential preset, « Chiffrage » imports the
// pricing workbook (its prices stay in the app data folder), prices the design, then a line
// correction and a hidden line change the total; undo restores it. Then the exports: the
// internal Excel quote (read back: same totals), the client offer as PDF, and the quote's price
// taken as the investment of the economic study (one undoable step). Screenshots.
//
// The workbook holds the company's prices: keep it and the screenshots out of the repository.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/q1-quote.mjs <pricing workbook .xlsm> <output directory>
import fs from 'node:fs';
import path from 'node:path';
import ExcelJS from 'exceljs';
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

// Excel export (internal quote), read back.
const xlsx = path.join(out, 'q1-quote.xlsx');
fs.rmSync(xlsx, { force: true });
await hook((p) => window.__pvQuoteExcel(p), xlsx);
const wb = new ExcelJS.Workbook();
await wb.xlsx.readFile(xlsx);
const rows = [];
wb.worksheets[0].eachRow((r) => rows.push(r.values.slice(1)));
const totalRow = rows.find((r) => r[0] === 'Total HT');
check(totalRow?.[11] === third.price, `Excel total HT = ${totalRow?.[11]}`);
check(
  rows.find((r) => r[0] === 'Total TTC')?.[11] === third.total,
  'Excel total TTC matches the app',
);
const counted = third.lines.filter((l) => !l.hidden && !(l.cost === 0 && l.price === 0));
const lineRows = rows.filter((r) => typeof r[3] === 'number' && typeof r[11] === 'number');
check(lineRows.length === counted.length, `Excel lists the ${counted.length} counted lines`);

// Client offer, saved as PDF by the webview.
await page.getByRole('button', { name: 'Offre PDF' }).click();
await waitFor(page, () => hook(() => typeof window.__pvQuotePdf === 'function'), 'offer');
await page.waitForTimeout(500);
await page.screenshot({ path: path.join(out, 'q1-offer.png'), fullPage: false });
const pdf = path.join(out, 'q1-offer.pdf');
fs.rmSync(pdf, { force: true });
await hook((p) => window.__pvQuotePdf(p), pdf);
const head = fs.existsSync(pdf) ? fs.readFileSync(pdf).subarray(0, 5).toString() : '';
check(
  head === '%PDF-',
  `offer saved as PDF (${fs.existsSync(pdf) ? fs.statSync(pdf).size : 0} bytes)`,
);
const offerText = await page.locator('.quote-doc').innerText();
check(!/Coût|Marge/.test(offerText), 'the offer shows no cost nor margin');
check(/Modules photovoltaïques/.test(offerText), 'French wording in the French offer');

// The same offer for a German-speaking client (Swiss usage), whatever the app's language.
await page.locator('.report-toolbar').getByLabel("Langue de l'offre").selectOption('de');
const deText = await page.locator('.quote-doc').innerText();
check(
  /Offerte/.test(deText) && /Photovoltaikmodule/.test(deText) && !/ß/.test(deText),
  'German offer (Offerte, Photovoltaikmodule, no ß)',
);
const pdfDe = path.join(out, 'q1-offer-de.pdf');
fs.rmSync(pdfDe, { force: true });
await hook((p) => window.__pvQuotePdf(p), pdfDe);
check(fs.existsSync(pdfDe), 'German offer saved as PDF');
await page.locator('.report-toolbar').getByRole('button', { name: 'Fermer' }).click();

// The quote's price as investment (excl. VAT), then undo.
const split = await invoke(page, 'quote_investment');
check(
  split.batteryChf == null && Math.abs(split.pvChf - third.price) < 0.01,
  'without battery the investment is the whole price',
);
await page.getByRole('button', { name: 'Reprendre le prix du devis' }).click();
await waitFor(
  page,
  async () => (await summary(page)).consumption.economics.investmentChf === Math.round(split.pvChf),
  'investment set',
);
check(true, `investment = ${Math.round(split.pvChf)} CHF`);
await page.screenshot({ path: path.join(out, 'q1-investment.png'), fullPage: false });
await invoke(page, 'undo');
check(
  (await summary(page)).consumption.economics.investmentChf !== Math.round(split.pvChf),
  'one undo removes it',
);

// With a library battery priced by the workbook: its part goes on the battery's price.
const [lib] = await invoke(page, 'library_search', {
  query: { text: 'LUNA2000-7', family: 'battery', includeArchived: false, limit: 1 },
});
if (lib) {
  await apply({
    type: 'SetBattery',
    battery: {
      component: lib.id,
      modules: 1,
      capacityKwh: 6.9,
      powerKw: 3.5,
      roundTripEfficiency: 0.9,
      minSoc: 0.1,
      priceChf: 0,
      lifeYears: 15,
    },
  });
  const withBattery = (await invoke(page, 'quote_compute')).quote;
  const s2 = await invoke(page, 'quote_investment');
  check(
    s2.batteryChf > 0 && Math.abs(s2.pvChf + s2.batteryChf - withBattery.price) < 0.01,
    `battery part ${Math.round(s2.batteryChf)} CHF + PV part = quote price`,
  );
  await page.getByRole('button', { name: 'Reprendre le prix du devis' }).click();
  await waitFor(
    page,
    async () => (await summary(page)).consumption.battery?.priceChf === Math.round(s2.batteryChf),
    'battery price set',
  );
  check(
    (await summary(page)).consumption.economics.investmentChf === Math.round(s2.pvChf),
    'investment without the battery',
  );
} else {
  console.log('skip - no LUNA2000-7 in the library');
}

await browser.close();

// Quick offer in the running app (French UI): a new project with PV fields typed in by hand
// (no 3-D), « Chiffrer (offre rapide) » opens the quote: modules counted from the peak power,
// the cheapest inverters around the DC/AC ratio, then the structure picked, another inverter
// set chosen, its AC power handed to the simulation, and the client offer saved as PDF.
//
// Needs the pricing workbook already imported (run q1-quote.mjs once). Keep the screenshots
// and the PDF out of the repository: they show the company's prices.
//
//   node apps/desktop/e2e/q2-quick-offer.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const apply = (cmd) => invoke(page, 'apply_command', { cmd });

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
const file = path.join(out, 'q2-quick.pvproj');
fs.rmSync(file, { force: true });
await hook((p) => window.__pv.project.getState().newProject(p), file);
await waitFor(page, async () => (await summary(page)).arrays.length === 0, 'new project');

// As the home button: fields typed in by hand.
await apply({
  type: 'SetQuick',
  quick: {
    arrays: [
      { name: 'Sud', peakKw: 24, tiltDeg: 30, azimuthDeg: 180, freeStanding: false },
      { name: 'Est', peakKw: 6, tiltDeg: 10, azimuthDeg: 90, freeStanding: true },
    ],
    tempCoeffPctPerK: -0.3,
    inverterEfficiencyPct: 97.5,
  },
});
await page.getByRole('button', { name: 'Chiffrer (offre rapide)' }).click();
await waitFor(page, () => page.getByRole('heading', { name: 'Offre rapide' }).isVisible(), 'panel');

const first = await invoke(page, 'quote_compute');
const qs = first.quick;
check(qs && qs.modules > 0, `quick offer: ${qs?.modules} modules of ${qs?.moduleWp} Wp`);
check(
  Math.abs(qs.kwp - 30) < (qs.moduleWp / 1000) * 2,
  `peak power counted ${qs.kwp.toFixed(2)} kWp (typed 30)`,
);
const ratio = qs.kwp / qs.acKw;
check(
  qs.chosen.length > 0 && ratio > 0.9 && ratio < 1.5,
  `inverters ${qs.acKw} kW AC, ratio ${ratio.toFixed(2)}`,
);
check(
  qs.options.length > 1 && !qs.picked,
  `${qs.options.length} brands to choose from, cheapest taken`,
);
check(first.quote.price > 0, `quote priced ${Math.round(first.quote.price)} CHF excl. VAT`);
check(
  first.quote.warnings.some((w) => w.code === 'quote.unmatched.structure'),
  'structure still to pick (warned)',
);

// The structure picked, another brand's set chosen.
const [structure] = await invoke(page, 'quote_products', { category: 'structures' });
const s0 = (await summary(page)).quote;
await apply({
  type: 'SetQuote',
  quote: { ...s0, picks: { ...s0.picks, 'structure:quick': structure.key } },
});
await page.locator('.quick-offer__set').nth(1).click();
await waitFor(
  page,
  async () => ((await summary(page)).quote.quickInverters ?? []).length > 0,
  'set chosen',
);
const second = await invoke(page, 'quote_compute');
check(
  !second.quote.warnings.some((w) => w.code.startsWith('quote.unmatched')),
  'every item matched once the structure is picked',
);
check(
  second.quick.picked &&
    JSON.stringify(second.quick.chosen) === JSON.stringify(qs.options[1].inverters),
  `second set taken (${second.quick.options[1]?.brand})`,
);
const inverters = second.quote.sections.find((s) => s.key === 'inverters');
check(inverters.price > 0, 'inverters priced');

// Its AC power handed to the quick simulation (clipping).
await page.getByRole('button', { name: 'Reprendre dans la simulation' }).click();
await waitFor(
  page,
  async () => (await summary(page)).quick.inverterAcKw === second.quick.acKw,
  'simulation AC',
);
check(true, `simulation takes ${second.quick.acKw} kW AC`);
await page.waitForTimeout(500);
await page.screenshot({ path: path.join(out, 'q2-quick-offer.png'), fullPage: false });

// Client offer.
await page.getByRole('button', { name: 'Offre PDF' }).click();
await waitFor(page, () => hook(() => typeof window.__pvQuotePdf === 'function'), 'offer');
const pdf = path.join(out, 'q2-quick-offer.pdf');
fs.rmSync(pdf, { force: true });
await hook((p) => window.__pvQuotePdf(p), pdf);
check(fs.existsSync(pdf), 'quick offer saved as PDF');
await page.locator('.report-toolbar').getByRole('button', { name: 'Fermer' }).click();

// Undo back to the cheapest set.
await invoke(page, 'undo');
await invoke(page, 'undo');
const back = await invoke(page, 'quote_compute');
check(!back.quick.picked, 'undo returns to the cheapest set');

await browser.close();

// Public tariffs in the running app (French UI, network needed): on the residential preset
// located in Bern, step « 5. Consommation » loads the ElCom tariffs of the municipality
// (household category suggested), takes one as the purchase price (with its source), then
// loads the Groupe E dynamic tariff as the hourly purchase curve; an hourly feed-in curve
// changes the feed-in revenue of the study. One undo per change.
//
//   node apps/desktop/e2e/a9-tariffs.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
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
// A hazy clear-sky year in Bern (as the other e2e scripts).
const lat = (46.95 * Math.PI) / 180;
const ghi = [];
for (let h = 0; h < 8760; h++) {
  const day = Math.floor(h / 24) + 1;
  const decl = ((23.45 * Math.PI) / 180) * Math.sin((2 * Math.PI * (284 + day)) / 365);
  const hourAngle = (((h % 24) + 0.5 - 12) * 15 * Math.PI) / 180;
  const cz = Math.sin(lat) * Math.sin(decl) + Math.cos(lat) * Math.cos(decl) * Math.cos(hourAngle);
  ghi.push(cz > 0 ? Math.round(0.6 * 1361 * cz) : 0);
}
const at = { latDeg: 46.95, lonDeg: 7.44, altitudeM: 550 };
await apply({
  type: 'SetSite',
  site: {
    location: { label: 'Bern', eastM: 2600000, northM: 1199700, ...at },
    weather: {
      source: 'synthetic',
      ...at,
      ghiWM2: ghi,
      dhiWM2: [],
      tempC: Array.from({ length: 8760 }, (_, h) =>
        Math.round(10 - 10 * Math.cos((2 * Math.PI * (h / 24 - 15)) / 365)),
      ),
    },
    objects: [],
  },
});
await apply({
  type: 'SetLoadProfile',
  profile: { type: 'standard', kind: 'household', annualKwh: 4500 },
});
await hook(() => window.__pv.project.getState().reload());
await page.getByRole('button', { name: '5. Consommation' }).click();

// ElCom: the municipality of Bern, H4 suggested.
await page.getByRole('button', { name: 'Tarif réglementé de la commune (ElCom)' }).click();
await waitFor(page, () => page.getByText(/n° OFS 351/).isVisible(), 'ElCom tariffs', 60000);
check(true, 'municipality Bern (BFS 351)');
const category = page.getByLabel('Catégorie');
check((await category.inputValue()) === 'H4', 'household 4500 kWh → H4');
const rows = page.locator('.public-tariffs__offer');
check((await rows.count()) >= 1, `${await rows.count()} offer(s) for H4`);
const total = (await rows.first().locator('.public-tariffs__total').innerText()).replace(
  ' ct./kWh',
  '',
);
await page.screenshot({ path: path.join(out, 'a9-elcom.png'), fullPage: false });
await rows.first().getByRole('button', { name: 'Reprendre' }).click();
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.consumption.economics.tariffSource ? s : null;
  },
  'ElCom price taken',
);
const e1 = s1.consumption.economics;
check(
  Math.abs(e1.purchaseChfKwh * 100 - Number(total.replace(/\s/g, '').replace(',', '.'))) < 0.01,
  `purchase ${e1.purchaseChfKwh} CHF/kWh = ${total} ct.`,
);
check(/ElCom 20\d\d · Bern \(BE\) · .* · H4/.test(e1.tariffSource), e1.tariffSource);
check(await page.getByText(/Provenance du prix d’achat : ElCom/).isVisible(), 'source shown');

// Groupe E dynamic tariff → hourly purchase curve.
await page.getByRole('button', { name: 'Tarif dynamique Groupe E Vario' }).click();
const s2 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.consumption.priceCurve ? s : null;
  },
  'Groupe E curve',
  120000,
);
const curve = s2.consumption.priceCurve;
check(
  s2.consumption.economics.tariff.type === 'hourly' && /^Groupe E Vario/.test(curve.source),
  `${curve.source}: ${curve.minChfKwh.toFixed(3)} / ${curve.meanChfKwh.toFixed(3)} / ${curve.maxChfKwh.toFixed(3)} CHF/kWh, ${curve.filledHours} h filled`,
);
check(curve.meanChfKwh > 0.1 && curve.meanChfKwh < 0.5, 'plausible mean price');
await invoke(page, 'undo');
const s3 = await summary(page);
check(
  !s3.consumption.priceCurve && s3.consumption.economics.tariff.type === 'flat',
  'one undo removes the curve and the hourly tariff',
);

// Hourly feed-in: 0.02 CHF/kWh from 10 to 16 h, 0.10 otherwise, against a flat 0.10.
await apply({
  type: 'SetEconomics',
  economics: { ...s3.consumption.economics, feedInChfKwh: 0.1 },
});
const flat = await invoke(page, 'consumption_report');
await apply({
  type: 'SetFeedInCurve',
  curve: {
    source: 'reprise-test.csv',
    chfKwh: Array.from({ length: 8760 }, (_, h) => (h % 24 >= 10 && h % 24 < 16 ? 0.02 : 0.1)),
    filledHours: 0,
  },
});
await page.getByLabel('Mode de reprise').selectOption('hourly');
await waitFor(
  page,
  async () => (await summary(page)).consumption.economics.feedInTariff === 'hourly',
  'hourly feed-in',
);
const hourly = await invoke(page, 'consumption_report');
check(
  Math.abs(flat.flows.feedInRevenueChf - flat.flows.year.feedInKwh * 0.1) < 1,
  `flat feed-in ${flat.flows.feedInRevenueChf.toFixed(0)} CHF`,
);
check(
  hourly.flows.feedInRevenueChf < flat.flows.feedInRevenueChf * 0.6,
  `hourly feed-in ${hourly.flows.feedInRevenueChf.toFixed(0)} CHF`,
);
check(await page.getByText('reprise-test.csv').isVisible(), 'feed-in curve shown');
await page.waitForTimeout(500);
await page.getByLabel('Mode de reprise').scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'a9-feed-in.png'), fullPage: false });
await browser.close();

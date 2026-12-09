// M8 consumption and storage in the running app (French UI): on the residential preset
// (catalogue module, a synthetic clear-sky weather year in Bern), step « 5. Consommation »
// sets a household profile, computes self-consumption, adds a battery (more self-consumption,
// cycles, losses), enters tariffs (payback, NPV, cost of the kWh); one undo per change.
// Screenshots.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m8-consumption.mjs <output directory>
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

// A hazy clear-sky year in Bern (as the Rust tests).
const lat = (46.95 * Math.PI) / 180;
const ghi = [];
for (let h = 0; h < 8760; h++) {
  const day = Math.floor(h / 24) + 1;
  const decl = ((23.45 * Math.PI) / 180) * Math.sin((2 * Math.PI * (284 + day)) / 365);
  const hourAngle = (((h % 24) + 0.5 - 12) * 15 * Math.PI) / 180;
  const cz = Math.sin(lat) * Math.sin(decl) + Math.cos(lat) * Math.cos(decl) * Math.cos(hourAngle);
  ghi.push(cz > 0 ? Math.round(0.6 * 1361 * cz) : 0);
}
await apply({
  type: 'SetSite',
  site: {
    location: {
      label: 'Bern',
      latDeg: 46.95,
      lonDeg: 7.44,
      eastM: 2600000,
      northM: 1200000,
      altitudeM: 550,
    },
    weather: {
      source: 'synthetic',
      latDeg: 46.95,
      lonDeg: 7.44,
      altitudeM: 550,
      ghiWM2: ghi,
      dhiWM2: [],
      tempC: Array.from({ length: 8760 }, (_, h) =>
        Math.round(10 - 10 * Math.cos((2 * Math.PI * (h / 24 - 15)) / 365)),
      ),
    },
    objects: [],
  },
});
await hook(() => window.__pv.project.getState().reload());
check(true, `module ${module.label}, synthetic weather`);

await page.getByRole('button', { name: '5. Consommation' }).click();
await page.getByRole('button', { name: 'Calculer' }).click();
check(
  await page
    .getByText(/Pas de profil de consommation/)
    .first()
    .waitFor({ timeout: 30000 })
    .then(() => true)
    .catch(() => false),
  'asks for a profile first',
);

// Industry, 400 MWh (the preset is a ~500 kWp roof).
await page.getByLabel('Profil type').selectOption('industry');
await waitFor(
  page,
  async () => (await summary(page)).consumption.profile?.kind === 'industry',
  'industry profile',
);
await page.getByLabel('Consommation annuelle').waitFor();
const annual = page.getByLabel('Consommation annuelle');
await annual.fill('400000');
await annual.press('Enter');
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.consumption.profile?.annualKwh === 400000 ? s : null;
  },
  'profile',
);
check(
  s1.consumption.profile.type === 'standard' && s1.consumption.profile.annualKwh === 400000,
  'industry profile 400 MWh',
);

const r0 = await invoke(page, 'consumption_report');
const y0 = r0.flows.year;
check(
  Math.abs(y0.loadKwh - 400000) < 1 && y0.pvKwh > 0,
  `PV ${y0.pvKwh.toFixed(0)} kWh, load ${y0.loadKwh.toFixed(0)} kWh`,
);
check(
  Math.abs(y0.directKwh + y0.feedInKwh - y0.pvKwh) < 1e-3 &&
    Math.abs(y0.directKwh + y0.gridKwh - y0.loadKwh) < 1e-3,
  'balances close',
);
check(
  r0.flows.selfConsumptionRate > 0 && r0.flows.selfConsumptionRate < 1,
  `self-consumption ${(r0.flows.selfConsumptionRate * 100).toFixed(1)} %, autarky ${(r0.flows.autarkyRate * 100).toFixed(1)} %`,
);

// Battery 10 kWh.
await page.getByRole('switch', { name: 'Batterie' }).click();
const s2 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.consumption.battery ? s : null;
  },
  'battery',
);
check(s2.consumption.battery.capacityKwh === 10, 'battery 10 kWh');
// A C&I size: 200 kWh, 100 kW.
await apply({
  type: 'SetBattery',
  battery: { ...s2.consumption.battery, capacityKwh: 200, powerKw: 100 },
});
const r1 = await invoke(page, 'consumption_report');
check(
  r1.flows.selfConsumptionRate > r0.flows.selfConsumptionRate &&
    r1.withoutBattery &&
    r1.flows.batteryCycles > 20 &&
    r1.flows.batteryLossKwh > 0,
  `with battery ${(r1.flows.selfConsumptionRate * 100).toFixed(1)} %, ${r1.flows.batteryCycles.toFixed(0)} cycles`,
);

// Peak shaving: the grid draw held under 80 % of the battery-less peak.
const limit = Math.round(0.8 * r1.withoutBattery.peakGridKw);
await apply({
  type: 'SetBattery',
  battery: { ...s2.consumption.battery, capacityKwh: 200, powerKw: 100, peakLimitKw: limit },
});
const rp = await invoke(page, 'consumption_report');
check(
  rp.flows.peakGridKw < r1.withoutBattery.peakGridKw - 1 && rp.flows.year.gridChargeKwh > 0,
  `peak shaving: ${r1.withoutBattery.peakGridKw.toFixed(0)} -> ${rp.flows.peakGridKw.toFixed(0)} kW (limit ${limit}), ${rp.flows.year.gridChargeKwh.toFixed(0)} kWh from the grid`,
);
await hook(() => window.__pv.project.getState().reload());
check(
  (await page.getByLabel('Stratégie').inputValue()) === 'peak' &&
    (await page.getByLabel('Plafond de soutirage').isVisible()),
  'strategy « Écrêtage de pointe » shown with its limit',
);

// Dynamic tariffs: high/low tariff, self-consumption against the price-optimised battery.
const economics = {
  investmentChf: 450000,
  subsidyChf: 120000,
  purchaseChfKwh: 0.3,
  feedInChfKwh: 0.08,
  maintenanceChfYear: 100,
  inverterReplacementChf: 2000,
  inverterReplacementYear: 15,
  lifetimeYears: 25,
  discountRate: 0.02,
  degradation: 0.005,
  priceEscalation: 0,
  powerChfKwMonth: 15,
};
await apply({
  type: 'SetEconomics',
  economics: {
    ...economics,
    tariff: { type: 'timeOfUse', lowChfKwh: 0.12, highStartH: 7, highEndH: 20 },
  },
});
const big = { ...s2.consumption.battery, capacityKwh: 200, powerKw: 100 };
await apply({ type: 'SetBattery', battery: big });
const rSelf = await invoke(page, 'consumption_report');
await apply({ type: 'SetBattery', battery: { ...big, priceOptimised: true } });
const rOpt = await invoke(page, 'consumption_report');
// The optimised battery minimises the whole bill: energy, lost feed-in and the power charge.
const bill = (f) =>
  f.purchaseCostChf -
  f.year.feedInKwh * economics.feedInChfKwh +
  f.monthlyPeakKw.reduce((a, k) => a + k, 0) * economics.powerChfKwMonth;
check(
  bill(rOpt.flows) < bill(rSelf.flows) - 1000 && rOpt.flows.year.gridChargeKwh > 0,
  `high/low tariff: bill ${bill(rSelf.flows).toFixed(0)} CHF (self-consumption) -> ${bill(rOpt.flows).toFixed(0)} CHF (price-optimised), ${rOpt.flows.year.gridChargeKwh.toFixed(0)} kWh charged from the grid`,
);

// An imported spot curve (EUR/MWh, quarter hours): cheap at noon and at night.
const csv = ['Zeit;Preis [EUR/MWh]'];
for (let d = 0; d < 365; d++) {
  const date = new Date(Date.UTC(2025, 0, 1 + d)).toISOString().slice(0, 10);
  for (let q = 0; q < 96; q++) {
    const h = q / 4;
    const v = h < 6 || (h >= 11 && h < 15) ? 40 : 160;
    csv.push(
      `${date} ${String(Math.floor(h)).padStart(2, '0')}:${String((q % 4) * 15).padStart(2, '0')};${v}`,
    );
  }
}
const csvPath = path.join(out, 'spot-prices.csv');
fs.writeFileSync(csvPath, csv.join('\n'));
const curve = await invoke(page, 'read_price_curve', { path: csvPath });
check(
  curve.chfKwh.length === 8760 &&
    Math.abs(curve.chfKwh[3] - 0.04) < 1e-6 &&
    curve.filledHours === 0,
  'price curve read (EUR/MWh -> CHF/kWh, 15 min -> hours)',
);
await apply({ type: 'SetPriceCurve', curve });
await apply({ type: 'SetEconomics', economics: { ...economics, tariff: { type: 'hourly' } } });
const rSpot = await invoke(page, 'consumption_report');
check(
  rSpot.flows.loadCostChf < rSelf.flows.loadCostChf && rSpot.flows.year.gridChargeKwh > 0,
  `spot curve: consumption ${rSpot.flows.loadCostChf.toFixed(0)} CHF without PV, ${rSpot.flows.purchaseCostChf.toFixed(0)} CHF bought`,
);
await hook(() => window.__pv.project.getState().reload());
check(
  (await page.getByLabel('Type de tarif').inputValue()) === 'hourly' &&
    (await page.getByText('spot-prices.csv').first().isVisible()) &&
    (await page.getByLabel('Stratégie').inputValue()) === 'price',
  'tariff « Courbe horaire importée » and strategy « Optimisée sur les prix » shown',
);
await page.getByText('spot-prices.csv').first().scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'm8-dynamic.png') });

// Tariffs.
await apply({
  type: 'SetEconomics',
  economics: {
    investmentChf: 450000,
    subsidyChf: 120000,
    purchaseChfKwh: 0.3,
    feedInChfKwh: 0.08,
    maintenanceChfYear: 100,
    inverterReplacementChf: 2000,
    inverterReplacementYear: 15,
    lifetimeYears: 25,
    discountRate: 0.02,
    degradation: 0.005,
    priceEscalation: 0,
    powerChfKwMonth: 15,
  },
});
await hook(() => window.__pv.project.getState().reload());
await page.getByRole('button', { name: 'Calculer' }).click();
const payback = page.getByText('Retour sur investissement');
await payback.waitFor({ timeout: 60000 });
const r2 = await invoke(page, 'consumption_report');
check(
  r2.economics.years.length === 25 &&
    r2.economics.lcoeChfKwh > 0 &&
    r2.economics.years[0].powerSavingsChf > 0,
  `payback ${r2.economics.paybackYears?.toFixed(1)} y, NPV ${r2.economics.npvChf.toFixed(0)} CHF, ${(r2.economics.lcoeChfKwh * 100).toFixed(1)} ct/kWh`,
);
await payback.scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'm8-consumption.png') });

// The report has the consumption section.
await page.getByRole('button', { name: 'Rapport' }).click();
const heading = page
  .locator('.report-overlay')
  .getByRole('heading', { name: 'Autoconsommation et rentabilité' });
await heading.waitFor({ timeout: 60000 });
await heading.scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'm8-report.png') });
check(true, 'report: consumption section');
await page.keyboard.press('Escape');

// Undo: tariffs, hourly tariff, price curve, optimised battery, battery, high/low tariff,
// peak shaving, battery size, battery.
for (let i = 0; i < 9; i++) await invoke(page, 'undo');
const s3 = await summary(page);
check(
  !s3.consumption.battery && s3.consumption.profile,
  'undo removes the battery, keeps the profile',
);
await browser.close();

// Load curve import and the bill-optimised battery in the running app (French UI): on the
// residential preset (catalogue module, synthetic weather), step « 5. Consommation » opens a
// measured 15-minute load curve workbook, checks what was read (column, unit, totals),
// uses it; a battery « Optimisée sur la facture » with a power tariff lowers the quarter-hour
// peaks; the sizes of a library battery are compared, priced from the pricing workbook when
// it has been imported (Chiffrage) and holds that battery. Screenshots.
//
// The load curve and the workbook are client and company data: keep them and the
// screenshots out of the repository.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m8-load-curve.mjs <load curve .xlsx> <output directory> [battery name]
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const curve = path.resolve(process.argv[2] ?? '');
const out = path.resolve(process.argv[3] ?? '.');
const batteryName = process.argv[4] ?? 'LUNA2000';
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
// A clear-sky year in Bern (as the M8 scenario).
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

await page.getByRole('button', { name: '5. Consommation' }).click();
await waitFor(page, () => hook(() => typeof window.__pvLoadCurveOpen === 'function'), 'panel');
await hook((p) => window.__pvLoadCurveOpen(p), curve);
await page.getByText('Courbe de charge à vérifier').waitFor({ timeout: 60000 });
check(
  await page.getByLabel('Colonne de consommation').isVisible(),
  'preview with the consumption column',
);
check(
  (await page.getByLabel('Unité des valeurs').inputValue()) === 'kwh',
  'unit: kWh per interval (assumed)',
);
await page.screenshot({ path: path.join(out, 'm8-load-curve-preview.png') });

// The other reading (kW) changes the total, then back.
await page.getByLabel('Unité des valeurs').selectOption('kw');
await page.getByText(/Lue comme énergie par intervalle/).waitFor();
await page.getByLabel('Unité des valeurs').selectOption('kwh');
await page.getByText(/Lue comme puissance/).waitFor();
check(true, 'unit switch shows the other reading');

await page.getByRole('button', { name: 'Utiliser cette courbe' }).click();
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.consumption.profile?.type === 'measured' ? s : null;
  },
  'measured profile',
);
const p = s1.consumption.profile;
check(
  p.stepMin === 15 && p.annualKwh > 1000 && p.peakKw > 0,
  `measured curve kept at ${p.stepMin} min: ${(p.annualKwh / 1000).toFixed(1)} MWh, peak ${p.peakKw.toFixed(1)} kW`,
);

const r0 = await invoke(page, 'consumption_report');
check(r0.flows.stepMin === 15, 'flows at the quarter hour');
check(
  Math.abs(r0.flows.year.loadKwh - p.annualKwh) < 1,
  `load ${r0.flows.year.loadKwh.toFixed(0)} kWh, PV ${r0.flows.year.pvKwh.toFixed(0)} kWh`,
);

// Tariffs with a power charge; battery optimised on the bill.
const economics = {
  investmentChf: 0,
  subsidyChf: 0,
  purchaseChfKwh: 0.25,
  feedInChfKwh: 0.08,
  maintenanceChfYear: 0,
  inverterReplacementChf: 0,
  inverterReplacementYear: 15,
  lifetimeYears: 20,
  discountRate: 0.03,
  degradation: 0.005,
  priceEscalation: 0,
  powerChfKwMonth: 12,
  tariff: { type: 'flat' },
};
await apply({ type: 'SetEconomics', economics });
const kwh = Math.max(10, Math.round(p.peakKw / 2));
const battery = {
  capacityKwh: kwh,
  powerKw: Math.round(kwh / 2),
  roundTripEfficiency: 0.9,
  minSoc: 0.1,
  priceChf: 0,
  lifeYears: 15,
};
await apply({ type: 'SetBattery', battery });
const rSelf = await invoke(page, 'consumption_report');
const started = Date.now();
await apply({ type: 'SetBattery', battery: { ...battery, priceOptimised: true } });
const rOpt = await invoke(page, 'consumption_report');
const seconds = (Date.now() - started) / 1000;
const powerSum = (f) => f.monthlyPeakKw.reduce((a, b) => a + b, 0);
const bill = (f) => f.purchaseCostChf - f.year.feedInKwh * 0.08 + powerSum(f) * 12;
check(
  bill(rOpt.flows) < bill(rSelf.flows) - 1,
  `bill ${bill(rSelf.flows).toFixed(0)} CHF (self-consumption) -> ${bill(rOpt.flows).toFixed(0)} CHF (optimised on the bill), monthly peaks ${powerSum(rSelf.flows).toFixed(0)} -> ${powerSum(rOpt.flows).toFixed(0)} kW, ${seconds.toFixed(1)} s`,
);
const y = rOpt.flows.year;
check(
  Math.abs(y.directKwh + y.dischargeKwh + y.gridKwh - y.loadKwh) < 1 &&
    Math.abs(y.directKwh + y.chargeKwh + y.feedInKwh - y.pvKwh) < 1,
  'balances close',
);
await hook(() => window.__pv.project.getState().reload());
await page.getByLabel('Stratégie').waitFor();
check(
  (await page.getByLabel('Stratégie').inputValue()) === 'price',
  'strategy « Optimisée sur la facture » shown',
);
await page.screenshot({ path: path.join(out, 'm8-load-curve-battery.png') });

// Sizes of a library battery, priced when the workbook holds it.
const [lib] = await invoke(page, 'library_search', {
  query: { text: batteryName, family: 'battery', includeArchived: false, limit: 1 },
});
if (lib) {
  await page.getByLabel('Batterie de la bibliothèque').selectOption(lib.id);
  await page.getByRole('button', { name: 'Comparer les tailles' }).click();
  const sizes = await invoke(page, 'battery_sizes', { component: lib.id });
  const priced = sizes.filter((s) => s.priceChf != null);
  check(sizes.length > 0, `${sizes.length} sizes of ${lib.label}, ${priced.length} priced`);
  if (priced.length > 0) {
    check(
      priced.every((s) => s.npvChf != null) &&
        priced.every((s, i) => i === 0 || s.priceChf > priced[i - 1].priceChf),
      'price grows with the size, each has its net present value',
    );
  }
  await page.getByRole('button', { name: 'Choisir' }).first().waitFor({ timeout: 120000 });
  await page.screenshot({ path: path.join(out, 'm8-load-curve-sizes.png') });
} else {
  console.log(`no library battery « ${batteryName} »: sizes skipped`);
}

await browser.close();

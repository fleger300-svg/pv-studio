// Quick offer with a battery and one structure per field, in the running app (French UI): two
// fields typed in by hand, a 10 kWh battery asked for in the « Offre rapide » panel — the
// cheapest battery that fits (DC on a hybrid inverter able to carry it, or AC), with its BMS
// and recycling fee in the quote — then AC coupling forced, and each field's structure listed
// apart in « Projet ↔ fichier de prix ».
//
// Needs the pricing workbook already imported (run q1-quote.mjs once). Keep the screenshots out
// of the repository: they show the company's prices. Prices are not printed here.
//
//   node apps/desktop/e2e/q3-quick-battery.mjs <output directory>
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
const file = path.join(out, 'q3-quick.pvproj');
fs.rmSync(file, { force: true });
await hook((p) => window.__pv.project.getState().newProject(p), file);
await waitFor(page, async () => (await summary(page)).arrays.length === 0, 'new project');

await apply({
  type: 'SetQuick',
  quick: {
    arrays: [
      { name: 'Sud', peakKw: 12, tiltDeg: 30, azimuthDeg: 180, freeStanding: false },
      { name: 'Garage', peakKw: 4, tiltDeg: 10, azimuthDeg: 90, freeStanding: true },
    ],
    tempCoeffPctPerK: -0.3,
    inverterEfficiencyPct: 97.5,
  },
});
await page.getByRole('button', { name: 'Chiffrer (offre rapide)' }).click();
await waitFor(page, () => page.getByRole('heading', { name: 'Offre rapide' }).isVisible(), 'panel');
const before = await invoke(page, 'quote_compute');
check(!before.quick.battery, 'no battery until one is asked for');

// One structure per field.
const labels = await page.locator('.quote__match-label').allInnerTexts();
check(
  labels.some((l) => l.includes('Structure du champ Sud')) &&
    labels.some((l) => l.includes('Structure du champ Garage')),
  `one structure per field: ${labels.filter((l) => l.includes('Structure')).join(' / ')}`,
);

// A 10 kWh battery.
const kwh = page.getByLabel('Capacité de batterie (kWh, 0 = sans)');
await kwh.fill('10');
await kwh.press('Enter');
await waitFor(page, async () => (await summary(page)).quote.quickBatteryKwh === 10, 'battery kWh');
const withBattery = await invoke(page, 'quote_compute');
const b = withBattery.quick.battery;
check(
  b && b.kwh >= 10,
  `battery ${b?.packs} × ${b?.key.split(' | ')[0]} = ${b?.kwh} kWh, ${b?.coupling}`,
);
if (b?.coupling === 'dc') {
  check(
    withBattery.quote.sections.find((s) => s.key === 'inverters').price > 0 &&
      withBattery.quick.chosen.length > 0,
    `DC: on ${withBattery.quick.chosen.map(([k, n]) => `${n} × ${k.split(' | ')[0]}`).join(' + ')}`,
  );
}
const bess = withBattery.quote.sections.find((s) => s.key === 'bess');
check(bess && bess.price > 0, 'battery priced in the BESS section');
check(
  withBattery.quote.lines.some((l) => l.id === 'bess.inobat'),
  'INOBAT fee line present',
);
check(
  withBattery.quick.options.every((o) => o.battery),
  `${withBattery.quick.options.length} sets, each with its battery`,
);
await page.waitForTimeout(400);
await page.locator('.quick-offer__sets').scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'q3-battery.png') });

// AC forced.
await page.getByLabel('Couplage').selectOption('ac');
await waitFor(page, async () => (await summary(page)).quote.quickCoupling === 'ac', 'coupling');
const ac = await invoke(page, 'quote_compute');
check(
  !ac.quick.battery || ac.quick.battery.coupling === 'ac',
  ac.quick.battery
    ? `AC: ${ac.quick.battery.key.split(' | ')[0]}`
    : 'AC: no AC battery in the pricing file (warned)',
);
if (!ac.quick.battery)
  check(await page.getByText('Aucune batterie du fichier de prix').isVisible(), 'warning shown');

// Undo back to no battery.
await invoke(page, 'undo');
await invoke(page, 'undo');
const back = await invoke(page, 'quote_compute');
check(!back.quick.battery, 'undo removes the battery');

await browser.close();

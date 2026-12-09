// Quick simulation without 3-D in the running app (French UI): the residential preset with
// its buildings removed (no module laid out), a synthetic clear-sky weather year in Bern;
// step « 1. Bâtiment » takes PV fields typed in by hand (a south field, then east-west),
// simulates their yield, clips at an inverter power, feeds the consumption study; laying
// modules out in 3-D takes over. One undo per change. Screenshots.
//
//   node apps/desktop/e2e/s3-quick.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const apply = (cmd) => invoke(page, 'apply_command', { cmd });
const reload = () => hook(() => window.__pv.project.getState().reload());

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
const preset = await summary(page);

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
  type: 'Batch',
  commands: [
    ...preset.buildings.map((b) => ({ type: 'RemoveBuilding', id: b.id })),
    {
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
    },
  ],
});
await reload();
const s0 = await summary(page);
check(s0.activeModuleCount === 0 && s0.quick.arrays.length === 0, 'no module, no field');

await page.getByRole('button', { name: '1. Bâtiment' }).click();
await page.getByText('Simulation rapide (sans 3D)').waitFor();
await page.getByRole('button', { name: 'Ajouter un champ' }).click();
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.quick.arrays.length === 1 ? s : null;
  },
  'first field',
);
const f = s1.quick.arrays[0];
check(
  f.peakKw === 10 && f.tiltDeg === 30 && f.azimuthDeg === 180,
  'field added: 10 kWc, 30°, south',
);

// The yield of the field, right in the building step.
const production = page.getByRole('button', { name: 'Simuler la production' });
await production.waitFor();
await production.click();
await page.getByText(/Estimation rapide sans 3D/).waitFor({ timeout: 60000 });
const r1 = await invoke(page, 'simulate_yield');
check(
  r1.quick && Math.abs(r1.peakPowerKwp - 10) < 1e-9,
  `quick simulation of 10 kWc: ${r1.acEnergyKwh.toFixed(0)} kWh, ${r1.specificYield.toFixed(0)} kWh/kWc, PR ${(r1.performanceRatio * 100).toFixed(1)} %`,
);
check(
  r1.specificYield > 900 &&
    r1.specificYield < 2500 &&
    r1.performanceRatio > 0.75 &&
    r1.performanceRatio < 0.95,
  'yield and PR plausible',
);

// Peak power 20 kWc by hand, then an east-west pair.
const peak = page.getByLabel('Puissance', { exact: true }).first();
await peak.fill('20');
await peak.press('Enter');
await waitFor(page, async () => (await summary(page)).quick.arrays[0].peakKw === 20, '20 kWc');
const r2 = await invoke(page, 'simulate_yield');
check(
  Math.abs(r2.acEnergyKwh / r1.acEnergyKwh - 2) < 1e-6,
  `twice the power, twice the energy (${r2.acEnergyKwh.toFixed(0)} kWh)`,
);
await page.getByRole('button', { name: 'Ajouter est-ouest' }).click();
const s3 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.quick.arrays.length === 3 ? s : null;
  },
  'east-west',
);
check(
  s3.quick.arrays[1].azimuthDeg === 90 && s3.quick.arrays[2].azimuthDeg === 270,
  'east and west fields added',
);
const r3 = await invoke(page, 'simulate_yield');
check(
  Math.abs(r3.peakPowerKwp - 30) < 1e-9 && r3.specificYield < r2.specificYield,
  `30 kWc with east-west: ${r3.specificYield.toFixed(0)} kWh/kWc (south alone ${r2.specificYield.toFixed(0)})`,
);

// An undersized inverter clips.
const ac = page.getByLabel('Puissance AC onduleurs');
await ac.fill('15');
await ac.press('Enter');
await page.getByText(/Rapport DC\/AC : 2/).waitFor();
const r4 = await invoke(page, 'simulate_yield');
check(
  r4.balance.clippingKwh > 0 && r4.acEnergyKwh < r3.acEnergyKwh,
  `inverter 15 kW (DC/AC 2): ${r4.balance.clippingKwh.toFixed(0)} kWh clipped`,
);
await page.getByRole('button', { name: 'Simuler à nouveau' }).click();
await page.waitForTimeout(800);
await page.getByText('Simulation rapide (sans 3D)').scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 's3-quick.png') });

// The consumption study runs on the estimate.
await page.getByRole('button', { name: '5. Consommation' }).click();
await page.getByLabel('Profil type').selectOption('household');
await waitFor(
  page,
  async () => (await summary(page)).consumption.profile?.kind === 'household',
  'household profile',
);
const rc = await invoke(page, 'consumption_report');
check(
  Math.abs(rc.flows.year.pvKwh - r4.acEnergyKwh) < 1 && rc.flows.selfConsumptionRate > 0,
  `consumption study on the estimate: PV ${rc.flows.year.pvKwh.toFixed(0)} kWh, self-consumption ${(rc.flows.selfConsumptionRate * 100).toFixed(1)} %`,
);

// Undo: one step per change.
await invoke(page, 'undo');
await invoke(page, 'undo');
await reload();
const s5 = await summary(page);
check(
  s5.consumption.profile == null && s5.quick.inverterAcKw == null && s5.quick.arrays.length === 3,
  'undo: profile, then inverter power',
);

// Modules laid out in 3-D take over: the preset again, with the same fields.
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, async () => (await summary(page)).activeModuleCount > 0, 'preset with modules');
await apply({ type: 'SetQuick', quick: s5.quick });
await page.getByRole('button', { name: '1. Bâtiment' }).click();
check(
  await page
    .getByText(/Des modules sont posés en 3D/)
    .waitFor({ timeout: 10000 })
    .then(() => true)
    .catch(() => false),
  'with modules laid out, the panel says the fields are not used',
);
check(
  !(await page.getByRole('button', { name: 'Simuler la production' }).isVisible()),
  'no production panel in the building step then',
);

await browser.close();

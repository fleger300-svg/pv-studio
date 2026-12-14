// Simulation assumptions in the running app (French UI): on the residential preset, the
// production is simulated, then a higher soiling typed in the « Hypothèses de simulation »
// fold lowers it at once; the change is saved with the project (reopened) and undone.
//
//   node apps/desktop/e2e/b7-assumptions.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
const file = (await summary(page)).path;

// A hazy clear-sky year in Bern (as s3-quick and the Rust tests): the preset has no site.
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
await invoke(page, 'apply_command', {
  cmd: {
    type: 'SetSite',
    site: {
      location: { label: 'Bern', eastM: 2600000, northM: 1200000, ...at },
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
  },
});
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
await page.getByRole('button', { name: /Raccordement/ }).click();
await page.getByRole('button', { name: 'Simuler la production' }).click();
await waitFor(page, () => page.getByText('Énergie AC annuelle').isVisible(), 'yield');
const base = await invoke(page, 'simulate_yield');
check(Math.abs(base.assumptions.soilingLoss - 0.02) < 1e-9, 'default soiling 2 %');

// The fold, then the soiling at 5 %.
await page.locator('.assumptions > summary').click();
const soiling = page.getByLabel('Salissure');
await soiling.fill('5');
await soiling.press('Enter');
await waitFor(
  page,
  async () => Math.abs((await summary(page)).assumptions.soilingLoss - 0.05) < 1e-9,
  'soiling saved',
);
check(await page.getByText('1 valeur modifiée').isVisible(), 'the fold counts one changed value');
const after = await invoke(page, 'simulate_yield');
check(
  after.acEnergyKwh < base.acEnergyKwh * 0.975,
  `yield ${Math.round(base.acEnergyKwh)} → ${Math.round(after.acEnergyKwh)} kWh`,
);
await page.waitForTimeout(800);
await page.screenshot({ path: path.join(out, 'b7-assumptions.png'), fullPage: false });

// Saved with the project.
await hook((p) => window.__pv.project.getState().openProject(p), file);
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'reopened');
check(
  Math.abs((await summary(page)).assumptions.soilingLoss - 0.05) < 1e-9,
  'kept after reopening',
);

// Back to the defaults (one undoable step), then undone.
await page.getByRole('button', { name: /Raccordement/ }).click();
await page.locator('.assumptions > summary').click();
await page.getByRole('button', { name: 'Revenir aux valeurs par défaut' }).click();
await waitFor(
  page,
  async () => Math.abs((await summary(page)).assumptions.soilingLoss - 0.02) < 1e-9,
  'reset',
);
check(true, 'reset to the defaults');
await invoke(page, 'undo');
check(
  Math.abs((await summary(page)).assumptions.soilingLoss - 0.05) < 1e-9,
  'undo brings the 5 % back',
);
fs.mkdirSync(out, { recursive: true });
await browser.close();

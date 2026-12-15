// Optimizers against shading in the running app (French UI): the residential preset with a
// catalogue module, its first south face only, wired automatically on a 100 kW inverter, a
// synthetic year in Bern and a 15 m high neighbour just south of it; the production proposes optimizers, the study
// compares the shaded modules only with all of them (gain, value of the kWh with a typed
// price), « Poser » fits them (one undo step) and « Retirer » takes them off.
//
//   node apps/desktop/e2e/b8-optimizers.mjs <output directory>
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

// A hazy clear-sky year in Bern, and a 15 m high neighbour south of the first building.
const lat = (46.95 * Math.PI) / 180;
const ghi = [];
for (let h = 0; h < 8760; h++) {
  const day = Math.floor(h / 24) + 1;
  const decl = ((23.45 * Math.PI) / 180) * Math.sin((2 * Math.PI * (284 + day)) / 365);
  const hourAngle = (((h % 24) + 0.5 - 12) * 15 * Math.PI) / 180;
  const cz = Math.sin(lat) * Math.sin(decl) + Math.cos(lat) * Math.cos(decl) * Math.cos(hourAngle);
  ghi.push(cz > 0 ? Math.round(0.6 * 1361 * cz) : 0);
}
const s0 = await summary(page);
const b0 = s0.buildings[0];
const [ox, oy] = Array.isArray(b0.origin) ? b0.origin : [b0.origin.x, b0.origin.y];
const xs = b0.footprint.map((p) => p[0] + ox);
const ys = b0.footprint.map((p) => p[1] + oy);
const [x0, x1, y0] = [Math.min(...xs), Math.max(...xs), Math.min(...ys)];
const xm = (x0 + x1) / 2;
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
    objects: [
      {
        name: 'Bloc',
        kind: 'building',
        outline: [
          [xm - 12, y0 - 12, 0],
          [xm + 12, y0 - 12, 0],
          [xm + 12, y0 - 5, 0],
          [xm - 12, y0 - 5, 0],
        ],
        heightM: 15,
      },
    ],
  },
});
// Only the south face of the first building (168 modules), behind the neighbour.
await apply({
  type: 'Batch',
  commands: s0.arrays.slice(1).map((a) => ({ type: 'RemoveArray', id: a.array.id })),
});
await hook(() => window.__pv.project.getState().reload());

// Wiring: one 100 kW inverter, automatic strings over the whole face.
await page.getByRole('button', { name: '4. Raccordement' }).click();
await page.getByPlaceholder(/Rechercher un onduleur/).fill('SUN2000-100KTL');
await page.getByRole('button', { name: 'Ajouter', exact: true }).first().click();
await page.getByRole('button', { name: 'Répartition automatique' }).click();
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.strings.length > 0 ? s : null;
  },
  'strings',
);
check(true, `${s1.wiring.strings.length} strings`);

// The production proposes optimizers.
await page.getByRole('button', { name: 'Simuler la production' }).click();
await waitFor(page, () => page.getByText('Énergie AC annuelle').isVisible(), 'yield');
const proposal = page.getByText(/comparez des optimiseurs ci-dessous/);
check(await proposal.isVisible(), `proposal: ${await proposal.innerText()}`);
check(
  await page.locator('details.optimizers').evaluate((d) => d.open),
  'the optimizer fold is open',
);

// Study with a typed value of the kWh and unit price.
const fold = page.locator('details.optimizers');
const value = fold.getByLabel('Valeur du kWh');
await value.fill('0,2');
await value.press('Enter');
const unit = fold.getByLabel('Prix posé par optimiseur');
await unit.fill('60');
await unit.press('Enter');
await fold.getByRole('button', { name: 'Étudier les optimiseurs' }).click();
await waitFor(page, () => fold.locator('.optimizers__offers').isVisible(), 'study', 180000);
const rows = fold.locator('.optimizers__offer');
const n = await rows.count();
check(n >= 1, `${n} case(s)`);
for (let i = 0; i < n; i++) {
  check(true, (await rows.nth(i).innerText()).replace(/\s+/g, ' '));
}
check(await fold.getByText(/kWh compté à 0,2 CHF \(saisi\)/).isVisible(), 'value typed in');
check(await fold.getByText(/nombre d’optimiseurs × prix saisi/).isVisible(), 'typed price');
await fold.scrollIntoViewIfNeeded();
await page.screenshot({ path: path.join(out, 'b8-study.png'), fullPage: false });

// Fit them on the first case, then undo; fit again and remove.
const before = (await summary(page)).wiring.strings;
check(
  before.every((s) => !s.optimizer),
  'no optimizer before',
);
await rows.first().getByRole('button', { name: 'Poser' }).click();
const s2 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.strings.some((x) => x.optimizer) ? s : null;
  },
  'optimizers fitted',
);
const fitted = s2.wiring.strings.reduce((k, s) => k + (s.optimized?.length ?? 0), 0);
check(fitted > 0, `${fitted} optimizer(s) fitted`);
const y = await invoke(page, 'simulate_yield');
check(y.balance.optimizerKwh > 0, `optimizer loss ${y.balance.optimizerKwh.toFixed(0)} kWh`);
await invoke(page, 'undo');
check(
  (await summary(page)).wiring.strings.every((s) => !s.optimizer),
  'one undo removes them',
);
await invoke(page, 'redo');
await waitFor(
  page,
  async () => (await summary(page)).wiring.strings.some((x) => x.optimizer),
  'redo',
);
await fold.getByRole('button', { name: 'Retirer les optimiseurs' }).click();
await waitFor(
  page,
  async () => (await summary(page)).wiring.strings.every((x) => !x.optimizer),
  'removed',
);
check(true, 'removed');
await browser.close();

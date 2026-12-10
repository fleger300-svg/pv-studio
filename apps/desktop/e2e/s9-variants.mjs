// Project variants in the running app (French UI), on the residential preset: « Variantes »
// shows the current project's figures; a variant is made (the current state is kept as the
// base), edited (modules removed), then the base is opened again: each keeps its own
// modules and figures, the undo history is cleared, the title bar names the variant. A
// variant is renamed and deleted; the file reopens on its active variant. Screenshots.
//
//   node apps/desktop/e2e/s9-variants.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const project = () => page.evaluate(() => window.__pvProject.getState());
const active = async () => (await project()).counters.activeModuleCount;
const title = () => page.locator('.topbar__project').innerText();
const table = page.locator('.variants__table');
/** Value of a comparison row in each column. */
const row = async (label) =>
  table
    .locator('tbody tr', { has: page.getByRole('rowheader', { name: label, exact: true }) })
    .locator('td')
    .allInnerTexts();
const count = (text) => Number(text.replace(/[^\d]/g, ''));

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(
  page,
  async () => (await project()).summary?.arrays.length > 0 && (await active()) > 0,
  'preset',
  120000,
);
const n = await active();
check(n > 100, `residential preset: ${n} modules`);

await page.getByRole('button', { name: 'Variantes', exact: true }).click();
await table.waitFor();
await page.getByRole('columnheader', { name: 'Projet actuel' }).waitFor();
await waitFor(page, async () => count((await row('Modules'))[0] ?? '') === n, 'current figures');
check(true, 'no variant yet: the current project is shown');

// A variant made: the current state is kept as « Toit complet ».
await page.getByLabel('Nom de la version actuelle').fill('Toit complet');
await page.getByLabel('Nom de la nouvelle variante').fill('Sans 100 modules');
await page.getByRole('button', { name: 'Créer la variante' }).click();
await page.getByRole('columnheader', { name: /Sans 100 modules/ }).waitFor();
await waitFor(page, async () => (await title()).includes('· Sans 100 modules'), 'title');
check(true, 'variant created, being edited, named in the title bar');

// Edited: 100 modules removed. The active column follows; the base keeps its count.
await invoke(page, 'apply_command', {
  cmd: { type: 'RemoveModules', ids: Array.from({ length: 100 }, (_, i) => i) },
});
await page.evaluate(() => window.__pvProject.getState().reload());
await waitFor(
  page,
  async () => {
    const m = await row('Modules');
    return m.length === 2 && count(m[0]) === n && count(m[1]) === n - 100;
  },
  'figures after edit',
);
check((await project()).counters.canUndo, 'the removal can be undone in the variant');
await page.screenshot({ path: `${out}/s9-variants-two.png` });

// The base opened again: its modules are back, the edited variant keeps its own.
await page.getByRole('button', { name: 'Ouvrir « Toit complet »' }).click();
await waitFor(page, async () => (await title()).includes('· Toit complet'), 'base opened');
await waitFor(page, async () => (await active()) === n, 'base modules');
check(!(await project()).counters.canUndo, 'undo history cleared on opening a variant');
const m = await row('Modules');
check(count(m[0]) === n && count(m[1]) === n - 100, `figures kept: ${m.join(' / ')}`);

// Opening the other one again brings its edit back.
await page.getByRole('button', { name: 'Ouvrir « Sans 100 modules »' }).click();
await waitFor(page, async () => (await active()) === n - 100, 'edited variant reopened');
check(true, 'edited variant reopened with its 100 modules removed');
await page.getByRole('button', { name: 'Ouvrir « Toit complet »' }).click();
await waitFor(page, async () => (await active()) === n, 'base again');

// Renamed, then deleted.
await page.getByRole('button', { name: 'Renommer' }).nth(1).click();
const input = page.getByLabel('Nouveau nom');
await input.fill('Variante réduite');
await input.press('Enter');
await page.getByRole('columnheader', { name: /Variante réduite/ }).waitFor();
check(true, 'variant renamed');
await page.screenshot({ path: `${out}/s9-variants.png` });
await page.getByRole('button', { name: 'Supprimer', exact: true }).click();
await page.getByRole('button', { name: 'Confirmer la suppression' }).click();
await waitFor(page, async () => (await row('Modules')).length === 1, 'deleted');
check(true, 'variant deleted');

// The file reopens on its active variant.
const file = (await summary(page)).path;
await page.evaluate((p) => window.__pvProject.getState().openProject(p), file);
await waitFor(page, async () => (await title()).includes('· Toit complet'), 'reopened');
check((await active()) === n, 'file reopened on « Toit complet »');
const variants = await invoke(page, 'variant_list');
check(variants.variants.length === 1, '1 variant left in the file');

// Yields: the base gets a synthetic weather year and a 10 kWc field typed in by hand (its
// buildings removed); a variant raises it to 15 kWc. The yield follows the power.
const apply = (cmd) => invoke(page, 'apply_command', { cmd });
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
const field = (peakKw) => ({
  ...s0.quick,
  arrays: [{ name: 'Sud', peakKw, tiltDeg: 30, azimuthDeg: 180, freeStanding: false }],
});
await apply({
  type: 'Batch',
  commands: [
    ...s0.buildings.map((b) => ({ type: 'RemoveBuilding', id: b.id })),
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
    { type: 'SetQuick', quick: field(10) },
  ],
});
await page.evaluate(() => window.__pvProject.getState().reload());
await page.getByLabel('Nom de la nouvelle variante').fill('15 kWc');
await page.getByRole('button', { name: 'Créer la variante' }).click();
await page.getByRole('columnheader', { name: /15 kWc/ }).waitFor();
await apply({ type: 'SetQuick', quick: field(15) });
await page.evaluate(() => window.__pvProject.getState().reload());
const yields = await waitFor(
  page,
  async () => {
    const k = await row('Puissance crête (kWc)');
    if (!k[1]?.startsWith('15')) return null;
    const y = (await row('Production annuelle (kWh)')).map(count);
    return y.length === 2 && y[1] !== y[0] ? y : null;
  },
  'yields',
  60000,
);
const specific = (await row('Productible spécifique (kWh/kWc)')).map(count);
check(
  yields[0] > 5000 && Math.abs(yields[1] / yields[0] - 1.5) < 0.01,
  `yields ${yields.join(' / ')} kWh (×1.5), specific ${specific.join(' / ')} kWh/kWc`,
);
await page.screenshot({ path: `${out}/s9-variants-yield.png` });

// The other variant recomputed from its stored copy: same yield.
await page.getByRole('button', { name: 'Recalculer les autres variantes' }).click();
await waitFor(
  page,
  async () => (await row('Production annuelle (kWh)')).map(count)[0] === yields[0],
  'recomputed',
);
const listed = await invoke(page, 'variant_list');
const base = listed.variants.find((v) => !v.active);
check(
  Math.round(base.figures.yieldKwh) === yields[0] && base.figures.peakKwp === 10,
  `other variant recomputed: ${Math.round(base.figures.yieldKwh)} kWh`,
);

// Shared data: a tariff changed in this variant reaches the other one, marked to recompute.
const s2 = await summary(page);
await apply({
  type: 'SetEconomics',
  economics: { ...s2.consumption.economics, purchaseChfKwh: 0.31, investmentChf: 31000 },
});
await page.evaluate(() => window.__pvProject.getState().reload());
await page.getByText('À recalculer (données communes modifiées)').waitFor();
check(true, 'other variant marked « À recalculer » after a tariff change');
await page.getByRole('button', { name: 'Recalculer les autres variantes' }).click();
await waitFor(
  page,
  async () => (await invoke(page, 'variant_list')).variants.every((v) => !v.stale),
  'stale cleared',
);
check(true, 'recomputed: no variant left to recompute');

// The load profile unshared, then the base opened: it has the new tariff, its own price.
await page.getByRole('switch', { name: 'Profil de consommation commun aux variantes' }).click();
await waitFor(page, async () => !(await invoke(page, 'variant_list')).shareLoad, 'unshared');
check(true, 'load profile no longer shared');
await page.getByRole('button', { name: 'Ouvrir « Toit complet »' }).click();
await waitFor(page, async () => (await title()).includes('· Toit complet'), 'base');
const e = (await summary(page)).consumption.economics;
check(
  e.purchaseChfKwh === 0.31 && e.investmentChf !== 31000,
  `base: tariff ${e.purchaseChfKwh} CHF/kWh shared, its own investment kept`,
);

await browser.close();

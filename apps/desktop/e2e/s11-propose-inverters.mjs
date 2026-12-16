// Inverter proposals in the running app (French UI): on the residential preset with a
// catalogue module, « Proposer » in « 4. Raccordement » lists up to three sets of different
// brands, each strung without error; « Utiliser » puts the first in place and strings every
// module. Screenshot.
//
//   node apps/desktop/e2e/s11-propose-inverters.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const reload = () => page.evaluate(() => window.__pv.project.getState().reload());

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => page.evaluate(() => window.__pv?.project.getState().summary), 'preset');
const [module] = await invoke(page, 'library_search', {
  query: { text: 'LR7-54HVH-490M', family: 'module', includeArchived: false, limit: 1 },
});
const s0 = await summary(page);
// A small field: the first array only.
for (const [i, a] of s0.arrays.entries()) {
  await invoke(page, 'assign_components', {
    arrayId: a.array.id,
    module: i === 0 ? module.id : null,
    mounting: a.array.mounting ?? null,
  });
}
await reload();
const direct = await invoke(page, 'wiring_propose_inverters', { ratio: 1.2 });
console.log(`DC ${direct.dcPowerWp} Wp, ${direct.tried} tried`);
check(direct.proposals.length > 0, `${direct.proposals.length} proposals`);
check(
  new Set(direct.proposals.map((p) => p.manufacturer.toLowerCase())).size ===
    direct.proposals.length,
  'one brand per proposal',
);
await page.getByRole('button', { name: '4. Raccordement' }).click();
await page.getByRole('button', { name: 'Proposer', exact: true }).click();
const use = page.getByRole('button', { name: 'Utiliser', exact: true });
await use.first().waitFor({ timeout: 120000 });
check((await use.count()) === direct.proposals.length, 'proposals listed');
await page.screenshot({ path: path.join(out, 's11-1-proposals.png') });
await use.first().click();
const s1 = await waitFor(
  page,
  async () => {
    const s = await summary(page);
    return s.wiring.strings.length > 0 ? s : null;
  },
  'strings of the proposal',
  120000,
);
const first = direct.proposals[0];
check(
  s1.wiring.inverters.length === first.count &&
    s1.wiring.inverters.every((i) => i.component === first.component),
  `${first.count} × ${first.model} in place`,
);
const r = await invoke(page, 'wiring_report');
check(r.unassignedModules === 0, 'every module strung');
check(r.worst !== 'error', 'no error');
await browser.close();

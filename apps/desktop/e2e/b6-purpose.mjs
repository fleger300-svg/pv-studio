// Project purpose in the running app (French UI): on the residential preset (complete
// project), the health asks for every step; « Statique seule » drops the connection and the
// consumption; « Offre rapide » on a new project asks only for the site and a field typed in.
// Undo brings the previous purpose back.
//
//   node apps/desktop/e2e/b6-purpose.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const health = () => invoke(page, 'project_health');
const relevant = (h) => h.steps.filter((s) => s.relevant).map((s) => s.step);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
const full = await health();
check(full.purpose === 'full' && relevant(full).length === 5, 'complete project: every step');
check(
  full.items.some((i) => i.step === 'connection') &&
    full.items.some((i) => i.key === 'health.noLoadProfile'),
  'connection and load asked for',
);

// « Statique seule » in the health panel.
const purpose = page.getByLabel('But du projet');
await purpose.selectOption({ label: 'Statique seule' });
await waitFor(page, async () => (await summary(page)).goal.purpose === 'statics', 'statics');
const statics = await waitFor(
  page,
  async () => {
    const h = await health();
    return h.purpose === 'statics' ? h : null;
  },
  'health',
);
check(
  JSON.stringify(relevant(statics)) === JSON.stringify(['building', 'roof', 'layout']),
  `statics: ${relevant(statics).join(', ')}`,
);
check(
  !statics.items.some((i) => i.step === 'connection' || i.step === 'consumption'),
  'no connection nor load asked for',
);
await page.waitForTimeout(600);
await page.screenshot({ path: path.join(out, 'b6-statics.png'), fullPage: false });
await invoke(page, 'undo');
check((await summary(page)).goal.purpose === 'full', 'undo: complete project again');

// A new project for a quick offer (as the home button).
const file = path.join(out, 'b6-quick.pvproj');
fs.rmSync(file, { force: true });
await hook((p) => window.__pv.project.getState().newProject(p), file);
await waitFor(page, async () => (await summary(page)).arrays.length === 0, 'new project');
await invoke(page, 'apply_command', {
  cmd: { type: 'SetGoal', goal: { purpose: 'quickOffer' } },
});
const quick = await health();
check(
  JSON.stringify(quick.items.map((i) => i.key)) ===
    JSON.stringify(['health.noLocation', 'health.noQuickField']),
  `quick offer asks: ${quick.items.map((i) => i.key).join(', ')}`,
);
check(JSON.stringify(relevant(quick)) === '["building"]', 'only the first step counts');
await hook(() => window.__pv.project.getState().reload());
await page.waitForTimeout(800);
await page.screenshot({ path: path.join(out, 'b6-quick.png'), fullPage: false });
await browser.close();

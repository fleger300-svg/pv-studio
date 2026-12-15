// Project health of a quick offer in the running app (French UI): with the purpose « Offre
// rapide », the health lists what the quote still needs — each field's structure, a battery
// that fits — and a click on such a finding opens the quote.
//
// Needs the pricing workbook already imported (run q1-quote.mjs once).
//
//   node apps/desktop/e2e/q4-quick-health.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const apply = (cmd) => invoke(page, 'apply_command', { cmd });
const health = () => invoke(page, 'project_health');
const keys = async () => (await health()).items.map((i) => i.key);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
const file = path.join(out, 'q4-quick.pvproj');
fs.rmSync(file, { force: true });
await hook((p) => window.__pv.project.getState().newProject(p), file);
await waitFor(page, async () => (await summary(page)).arrays.length === 0, 'new project');
await apply({ type: 'SetGoal', goal: { purpose: 'quickOffer' } });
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
const h0 = await health();
const structure = h0.items.find((i) => i.key === 'health.quickStructure');
check(
  structure?.params.fields === 'Sud, Garage',
  `structure to pick for ${JSON.stringify(structure?.params.fields)}`,
);
check(!h0.items.some((i) => i.key === 'health.quickNoInverters'), 'inverters fit');

// A battery that fits nothing: AC coupling, and the pricing file has no AC battery.
const q = (await summary(page)).quote;
await apply({ type: 'SetQuote', quote: { ...q, quickBatteryKwh: 10, quickCoupling: 'ac' } });
check((await keys()).includes('health.quickNoBattery'), 'battery that does not fit reported');

// Structures picked for both fields (one common pick), battery back to none.
const [s] = await invoke(page, 'quote_products', { category: 'structures' });
const q1 = (await summary(page)).quote;
await apply({
  type: 'SetQuote',
  quote: {
    ...q1,
    quickBatteryKwh: 0,
    quickCoupling: null,
    picks: { ...q1.picks, 'structure:quick': s.key },
  },
});
const left = (await keys()).filter((k) => k.startsWith('health.quick'));
check(left.length === 0, `quote complete: ${JSON.stringify(left)}`);

// A finding opens the quote.
await apply({ type: 'SetQuote', quote: q });
await page.waitForTimeout(600);
const finding = page.locator('.health__item', { hasText: 'Offre rapide : choisir la structure' });
await finding.click();
await waitFor(page, () => page.getByRole('heading', { name: 'Offre rapide' }).isVisible(), 'quote');
check(true, 'the finding opens the quote');
await page.screenshot({ path: path.join(out, 'q4-health.png') });
await browser.close();

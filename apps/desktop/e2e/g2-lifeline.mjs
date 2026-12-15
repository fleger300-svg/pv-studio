// Lifeline in the running app (French UI): on the industrial preset's flat roof, the
// « Toiture » step switches « Ligne de vie sur ce pan » on: the Swiss proposal (2.5 m from
// the edges, posts at most 7.5 m apart) is stored and drawn round the roof; a larger distance
// gives a shorter rope; a guardrail edge opens the loop; the ballast plan draws it on
// PV-LIFELINE with its words and legend; switched off, nothing is left. Screenshots.
//
//   node apps/desktop/e2e/g2-lifeline.mjs <output directory>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Industriel/ }).click();
await waitFor(
  page,
  () => hook(() => window.__pv?.project.getState().summary?.arrays.length),
  'preset',
  120000,
);
const s0 = await summary(page);
const face = s0.roofFaces[0].face;
check(face.tiltDeg < 5, 'flat roof');

await page.getByRole('button', { name: /Toiture/ }).click();
await hook(
  ([f, b]) => window.__pv.selection.getState().selectFace(f, b),
  [face.id, face.buildingId],
);
const toggle = page.getByRole('switch', { name: 'Ligne de vie sur ce pan' });
await toggle.waitFor({ timeout: 20000 });
check((await toggle.getAttribute('aria-checked')) === 'false', 'no lifeline at first');
await toggle.click();
const settings = async () =>
  (await summary(page)).roofFaces.find((f) => f.face.id === face.id)?.face.outline?.lifeline;
const l1 = await waitFor(page, settings, 'lifeline stored');
check(l1.insetM === 2.5 && l1.maxSpanM === 7.5, 'Swiss proposal: 2.5 m, posts ≤ 7.5 m');
const r1 = (await invoke(page, 'lifelines')).find((r) => r.face === face.id);
check(!r1.issue && r1.lines.length === 1, `rope round the roof, ${r1.lengthM} m`);
const line = r1.lines[0];
check(
  line.length >= 5 && line[0].every((v, i) => Math.abs(v - line.at(-1)[i]) < 1e-6),
  'closed loop',
);
const spans = r1.posts.length;
check(spans >= Math.ceil(r1.lengthM / 7.5), `${spans} posts`);
await page.getByText(/m de câble/).waitFor({ timeout: 20000 });
check(true, 'panel: length and posts');
await page.screenshot({ path: path.join(out, 'g2-lifeline-1-panel.png') });

// A larger distance from the edges: a shorter rope.
const inset = page.getByLabel('Distance des bords');
await inset.fill('4');
await inset.press('Enter');
await waitFor(page, async () => ((await settings())?.insetM === 4 ? 1 : null), 'inset 4 m');
const r2 = (await invoke(page, 'lifelines')).find((r) => r.face === face.id);
check(r2.lengthM < r1.lengthM, `4 m from the edges: ${r2.lengthM} m`);

// Edge 1 with a guardrail: the rope no longer runs along it, the loop opens.
await page.getByRole('switch', { name: /^Arête 1 /, exact: false }).click();
await waitFor(
  page,
  async () => {
    const r = (await invoke(page, 'lifelines')).find((x) => x.face === face.id);
    return r && r.lines.length > 0 && r.lengthM < r2.lengthM ? r : null;
  },
  'open rope',
);
check(true, 'guardrail edge: the rope opens');

const sheet = await invoke(page, 'ballast_plan', { title: { date: '15.12.2026' } });
const rope = sheet.items.filter((i) => i.layer === 'PV-LIFELINE');
check(
  rope.some((i) => i.type === 'poly'),
  'ballast plan: rope on PV-LIFELINE',
);
check(
  rope.some((i) => i.type === 'text' && i.text.key === 'stringPlan.lifelineLabel'),
  'ballast plan: words « ligne de vie »',
);
check(
  sheet.items.some((i) => i.type === 'text' && i.text.key === 'stringPlan.lifeline'),
  'ballast plan: legend',
);
await page.screenshot({ path: path.join(out, 'g2-lifeline-2-3d.png') });

await toggle.click();
await waitFor(page, async () => ((await settings()) ? null : 1), 'lifeline off');
const after = await invoke(page, 'ballast_plan', { title: { date: '15.12.2026' } });
check(!after.items.some((i) => i.layer === 'PV-LIFELINE'), 'switched off: nothing drawn');
await browser.close();

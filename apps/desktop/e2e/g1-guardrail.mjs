// Guardrail edges in the running app (French UI): on the industrial preset's flat roof, the
// « Toiture » step ticks edge 1 as « garde-corps »; the face keeps it, the ballast plan draws
// the rail on the PV-GUARDRAIL layer with its legend; unticked, the edge is a parapet again.
//
//   node apps/desktop/e2e/g1-guardrail.mjs <output directory>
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
await page.getByRole('heading', { name: 'Garde-corps' }).waitFor({ timeout: 20000 });
const edge = page.getByRole('switch', { name: /^Arête 1 /, exact: false });
check((await edge.getAttribute('aria-checked')) === 'false', 'edge 1: no guardrail');
await edge.click();
const kinds = async () => {
  const s = await summary(page);
  return s.roofFaces.find((f) => f.face.id === face.id)?.face.outline?.edgeKinds ?? [];
};
await waitFor(page, async () => ((await kinds())[0] === 'guardrail' ? 1 : null), 'guardrail');
check(true, 'edge 1 is a guardrail');
check(
  (await kinds()).slice(1).every((k) => k === 'parapet'),
  'the other edges unchanged',
);
await page.screenshot({ path: path.join(out, 'g1-guardrail-1-panel.png') });

const sheet = await invoke(page, 'ballast_plan', { title: { date: '15.12.2026' } });
const rail = sheet.items.filter((i) => i.layer === 'PV-GUARDRAIL');
check(rail.some((i) => i.type === 'poly') && rail.some((i) => i.type === 'circle'), 'rail drawn');
check(
  sheet.items.some((i) => i.type === 'text' && i.text.key === 'stringPlan.guardrail'),
  'legend',
);

await edge.click();
await waitFor(page, async () => ((await kinds())[0] === 'parapet' ? 1 : null), 'parapet');
check(true, 'unticked: parapet again');
const after = await invoke(page, 'ballast_plan', { title: { date: '15.12.2026' } });
check(!after.items.some((i) => i.layer === 'PV-GUARDRAIL'), 'no rail drawn');
await browser.close();
console.log('g1 guardrail: ok');

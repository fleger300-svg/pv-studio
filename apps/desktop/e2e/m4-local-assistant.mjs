// The assistant on a local model (Ollama, free): a question answered from the project, a
// datasheet value, and a multi-step build (flat building + east-west field). Prints each
// answer, the tools run and the time taken; checks the project facts it should report.
//
//   ollama pull qwen3:8b
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m4-local-assistant.mjs <output directory> [model]
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const model = process.argv[3] ?? 'qwen3:8b';
const engine = { kind: 'local', model };
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
await invoke(page, 'assistant_reset');
const models = await invoke(page, 'assistant_local_models');
const names = models.map((m) => m.name);
check(names.includes(model), `local models: ${names.join(', ')}`);

const log = [];
async function ask(question) {
  const t0 = Date.now();
  let r;
  try {
    r = await invoke(page, 'assistant_ask', { question, language: 'fr', engine });
  } catch (e) {
    const s = ((Date.now() - t0) / 1000).toFixed(0);
    console.log(`
> ${question}
[${s} s] FAILED: ${String(e)}
`);
    log.push({ question, seconds: Number(s), error: String(e) });
    return { actions: [], text: '', costUsd: 0 };
  }
  const s = ((Date.now() - t0) / 1000).toFixed(0);
  log.push({ question, seconds: Number(s), actions: r.actions, answer: r.text, cost: r.costUsd });
  console.log(`\n> ${question}\n[${s} s] tools: ${r.actions.join(', ') || '—'}\n${r.text}\n`);
  check(r.costUsd === 0, 'free');
  return r;
}

const s0 = await summary(page);
const modules = s0.arrays.reduce((n, a) => n + a.moduleCount, 0);
const r1 = await ask('Combien de modules compte le projet, et quelle est sa puissance crête ?');
check(r1.actions.includes('get_project'), 'project facts read with a tool');
const said = (r1.text.replace(/[\s'’ ]/g, '').match(/\d+/g) ?? []).map(Number);
console.log(`expected ${modules} modules; numbers in the answer: ${said.join(', ')}`);

await ask('Quelle est la tension en circuit ouvert (Voc) du module utilisé dans le projet ?');

const r3 = await ask(
  'Crée un bâtiment « Hangar » à toit plat de 30 × 15 m, hauteur 7 m, centré à x = 0 m, y = 60 m, puis pose un champ est-ouest lesté K2 D-Dome sur son toit.',
);
const s3 = await summary(page);
const hangar = s3.buildings.find((b) => /hangar/i.test(b.name));
console.log(`building created: ${hangar ? 'yes' : 'no'}; tools: ${r3.actions.join(', ')}`);
if (hangar) {
  const faces = s3.roofFaces.filter((f) => f.face.buildingId === hangar.id).map((f) => f.face.id);
  const ew = s3.arrays.filter(
    (a) => faces.includes(a.array.roofFaceId) && a.array.layout.pairedWith,
  );
  console.log(
    `east-west halves on it: ${ew.length}, modules ${ew.reduce((n, a) => n + a.moduleCount, 0)}`,
  );
}

fs.writeFileSync(
  path.join(out, `m4-local-${model.replace(/[:/]/g, '_')}.json`),
  JSON.stringify(log, null, 2),
);
await browser.close();

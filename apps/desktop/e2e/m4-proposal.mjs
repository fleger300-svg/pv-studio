// The assistant's changes as a proposal, against a stand-in Ollama Cloud server (no account,
// no cost): the stand-in creates a building and lays out one face; the panel shows the
// figures before and after, the new field as a ghost; accepted, the whole proposal is one
// undo step; refused, the project is back as before; a user command meanwhile accepts it.
//
//   $env:PV_SECRETS_SERVICE = "ch.younergy.pvstudio.e2e"
//   $env:OLLAMA_CLOUD_URL = "http://127.0.0.1:11999"
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m4-proposal.mjs <output directory>
import http from 'node:http';
import { mkdirSync } from 'node:fs';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
mkdirSync(out, { recursive: true });
const KEY = 'e2e0123456789abcdef.stand-in-ollama-key';
const MODEL = 'gpt-oss:120b';
const ENGINE = { kind: 'ollamaCloud', model: MODEL };

// Stand-in: in each question, first create_building, then lay_out_face on the first roof
// face it returned, then a sentence.
let building = 0;
const server = http.createServer((req, res) => {
  let body = '';
  req.on('data', (c) => (body += c));
  req.on('end', () => {
    res.setHeader('content-type', 'application/json');
    if (req.url === '/api/tags') {
      res.end(JSON.stringify({ models: [{ name: MODEL, size: 65e9, details: {} }] }));
      return;
    }
    const b = JSON.parse(body);
    const lastUser = b.messages.findLastIndex((m) => m.role === 'user');
    const tools = b.messages.slice(lastUser).filter((m) => m.role === 'tool');
    let message;
    if (tools.length === 0) {
      building += 1;
      message = {
        role: 'assistant',
        content: '',
        tool_calls: [
          {
            function: {
              name: 'create_building',
              arguments: {
                name: `Maison ${building}`,
                length_m: 12,
                width_m: 9,
                eave_height_m: 6,
                roof: 'gable',
                pitch_deg: 30,
                long_side_azimuth_deg: 90,
                x_m: 30 * building,
                y_m: 0,
              },
            },
          },
        ],
      };
    } else if (tools.length === 1) {
      const faces = JSON.parse(tools[0].content).roofFaces ?? [];
      message = {
        role: 'assistant',
        content: '',
        tool_calls: [
          {
            function: {
              name: 'lay_out_face',
              arguments: { face_name: faces[0], orientation: 'portrait' },
            },
          },
        ],
      };
    } else {
      message = { role: 'assistant', content: 'Bâtiment créé et pan calepiné.' };
    }
    res.end(
      JSON.stringify({
        created_at: String(Date.now()),
        message,
        done_reason: 'stop',
        prompt_eval_count: 1000,
        eval_count: 20,
      }),
    );
  });
});
await new Promise((r) => server.listen(11999, '127.0.0.1', r));

// A new file each run (the previous one may still be open in the app).
const file = path.join(out, `m4-proposal-${Date.now()}.pvproj`);
const { browser, page } = await connect();
await page.reload();
await page.evaluate((p) => window.__pvProject.getState().newProject(p), file);
await waitFor(page, () => page.evaluate(() => window.__pvProject.getState().summary), 'project');
await invoke(page, 'set_ollama_key', { key: KEY });
await invoke(page, 'assistant_reset');
await page.getByRole('button', { name: 'Assistant' }).click();
const card = page.getByRole('region', { name: 'Proposition de l’assistant' });
const ask = (question) =>
  invoke(page, 'assistant_ask', { question, language: 'fr', engine: ENGINE });

// 1. A proposal, accepted: one undo step.
let r = await ask('Crée une maison et calepine un pan.');
check(r.actions.join(',') === 'create_building,lay_out_face', `tools: ${r.actions.join(', ')}`);
check(r.proposal && r.proposal.commands >= 2, `proposal of ${r.proposal?.commands} commands`);
check(
  r.proposal.before.modules === 0 &&
    r.proposal.after.modules > 0 &&
    r.proposal.newArrays.length === 1,
  `modules ${r.proposal.before.modules} → ${r.proposal.after.modules}, kWp ${r.proposal.after.kwp}`,
);
await card.waitFor({ timeout: 15000 });
check(
  await card.getByRole('cell', { name: String(r.proposal.after.modules) }).isVisible(),
  'card shows the figures',
);
await waitFor(page, () => page.evaluate(() => window.__pv?.editor), 'viewport');
const ghost = await page.evaluate(() => window.__pv.editor.colorOf(0).getHexString());
check(ghost === 'b9d7ff', `new field drawn as a ghost (#${ghost})`);
await page.screenshot({ path: path.join(out, 'm4-proposal.png') });
await card.getByRole('button', { name: 'Accepter' }).click();
await card.waitFor({ state: 'detached', timeout: 10000 });
const plain = await page.evaluate(() => window.__pv.editor.colorOf(0).getHexString());
check(plain !== 'b9d7ff', 'accepted: no ghost any more');
let s = await summary(page);
check(s.buildings.length === 1 && s.arrays.length === 1, 'accepted: building and field kept');
await invoke(page, 'undo');
s = await summary(page);
check(s.buildings.length === 0 && s.arrays.length === 0, 'one undo reverts the whole proposal');
await invoke(page, 'redo');
s = await summary(page);
check(s.buildings.length === 1 && s.arrays.length === 1, 'one redo brings it back');

// 2. A proposal, refused: back as before, nothing to redo.
r = await ask('Encore une maison.');
check(
  r.proposal?.before.fields === 1 && r.proposal.after.fields === 2,
  'second proposal: 1 → 2 fields',
);
await card.waitFor({ timeout: 15000 });
await card.getByRole('button', { name: 'Refuser' }).click();
await card.waitFor({ state: 'detached', timeout: 10000 });
s = await summary(page);
check(
  s.buildings.length === 1 && s.arrays.length === 1 && !s.canRedo,
  'refused: reverted, nothing to redo',
);

// 3. A proposal, then the user's own undo: it is accepted first, then undone as a whole.
r = await ask('Une troisième.');
check(r.proposal?.after.fields === 2, 'third proposal');
await invoke(page, 'undo');
s = await summary(page);
check(
  s.buildings.length === 1 && s.arrays.length === 1,
  'user undo reverts the pending proposal at once',
);
check((await invoke(page, 'assistant_proposal')) === null, 'no proposal left');

await invoke(page, 'delete_ollama_key');
await browser.close();
server.close();

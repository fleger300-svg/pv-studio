// The assistant on an Ollama Cloud plan, against a stand-in server (no account, no cost):
// the Ollama key is saved in a test credential entry, the plan's models appear in the
// settings, and a question runs a tool round trip with the key as bearer token.
//
//   $env:PV_SECRETS_SERVICE = "ch.younergy.pvstudio.e2e"
//   $env:OLLAMA_CLOUD_URL = "http://127.0.0.1:11999"
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m4-ollama-cloud.mjs <output directory>
import http from 'node:http';
import path from 'node:path';
import { check, connect, invoke, summary, waitFor } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const KEY = 'e2e0123456789abcdef.stand-in-ollama-key';
const MODEL = 'gpt-oss:120b';

// Stand-in for ollama.com: checks the bearer key, lists one model, answers a chat with one
// get_project call, then with the module count it received.
const seen = [];
const server = http.createServer((req, res) => {
  let body = '';
  req.on('data', (c) => (body += c));
  req.on('end', () => {
    seen.push({ path: req.url, auth: req.headers.authorization });
    if (req.headers.authorization !== `Bearer ${KEY}`) {
      res.writeHead(401).end('{"error":"unauthorized"}');
      return;
    }
    res.setHeader('content-type', 'application/json');
    if (req.url === '/api/tags') {
      res.end(JSON.stringify({ models: [{ name: MODEL, size: 65e9, details: {} }] }));
      return;
    }
    const b = JSON.parse(body);
    const tool = b.messages.findLast((m) => m.role === 'tool');
    const message = tool
      ? {
          role: 'assistant',
          content: `Modules : ${JSON.parse(tool.content).fields?.length ?? '?'} champs lus.`,
        }
      : {
          role: 'assistant',
          content: '',
          tool_calls: [{ function: { name: 'get_project', arguments: {} } }],
        };
    seen.at(-1).tools = b.tools.length;
    seen.at(-1).model = b.model;
    res.end(
      JSON.stringify({
        created_at: String(Date.now()),
        message,
        done_reason: 'stop',
        prompt_eval_count: 4000,
        eval_count: 20,
      }),
    );
  });
});
await new Promise((r) => server.listen(11999, '127.0.0.1', r));

const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');

await invoke(page, 'delete_ollama_key');
check((await invoke(page, 'assistant_cloud_models')).length === 0, 'no key, no cloud model');
await page.getByRole('button', { name: 'Paramètres' }).click();
const field = page.getByLabel('Clé API Ollama');
await field.fill(KEY);
await field.press('Enter');
await page.getByText('La clé Ollama est enregistrée').waitFor({ timeout: 10000 });
const status = await invoke(page, 'ollama_key_status');
check(status.configured && status.source === 'credentialStore', `key stored (…${status.hint})`);
check((await invoke(page, 'test_ollama_key')) === 'valid', 'key test against the stand-in');

const engine = page.getByLabel('Modèle', { exact: true });
await waitFor(
  page,
  () => engine.evaluate((e) => [...e.options].some((o) => o.value === 'cloud:gpt-oss:120b')),
  'cloud model listed',
);
await engine.selectOption(`cloud:${MODEL}`);
await page.waitForTimeout(500);
await page.screenshot({ path: path.join(out, 'm4-ollama-cloud-settings.png') });

await invoke(page, 'assistant_reset');
const s0 = await summary(page);
const r = await invoke(page, 'assistant_ask', {
  question: 'Combien de champs ?',
  language: 'fr',
  engine: { kind: 'ollamaCloud', model: MODEL },
});
check(r.actions.includes('get_project'), `tool run: ${r.actions.join(', ')}`);
check(r.text === `Modules : ${s0.arrays.length} champs lus.`, `answer: ${r.text}`);
check(r.costUsd === 0, 'no per-token cost');
const chats = seen.filter((s) => s.path === '/api/chat');
check(
  chats.length === 2 && chats.every((c) => c.model === MODEL && c.tools > 10),
  `${chats.length} chat requests with the tools`,
);

await invoke(page, 'delete_ollama_key');
check(!(await invoke(page, 'ollama_key_status')).configured, 'test key removed');
await browser.close();
server.close();

// M9 drone reconstruction stopped midway in the running app: an import of a photo folder
// starts (COLMAP at work), the panel's stop button ends it within seconds, with the
// "stopped" message; no tool is left running.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m9-drone-cancel.mjs <photo folder> "<address>"
//
// The folder must not have been reconstructed before (else the import only registers it).
import { execSync } from 'node:child_process';
import { check, connect, invoke, waitFor } from './lib.mjs';

const folder = process.argv[2];
const address = process.argv[3];
if (!folder || !address) throw new Error('usage: m9-drone-cancel.mjs <photo folder> "<address>"');
const { browser, page } = await connect();
const hook = (fn, arg) => page.evaluate(fn, arg);
const tools = () =>
  execSync('tasklist', { encoding: 'utf8' })
    .split('\n')
    .filter((l) => /^(colmap|DensifyPointCloud|ReconstructMesh|TextureMesh|Interface)/i.test(l))
    .length;

await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => hook(() => window.__pv?.project.getState().summary), 'preset');
const places = await invoke(page, 'site_search', { text: address });
await invoke(page, 'site_locate', { place: places[0] });

// Started from the page, not awaited: its outcome is kept for later.
await hook((f) => {
  window.__droneImport = window.__TAURI_INTERNALS__.invoke('drone_import', { folder: f }).then(
    () => ({ ok: true }),
    (e) => ({ ok: false, error: e }),
  );
}, folder);
await waitFor(page, async () => tools() > 0, 'COLMAP started', 60000);
check(true, 'reconstruction running');
await page.getByRole('button', { name: '1. Bâtiment' }).click();
const stop = page.getByRole('button', { name: 'Arrêter la reconstruction' });
await stop.waitFor({ timeout: 10000 });
check(true, 'the panel shows the stop button');
const t0 = Date.now();
await stop.click();
const outcome = await hook(() => window.__droneImport);
check(
  !outcome.ok && outcome.error?.key === 'errors.drone.cancelled',
  `stopped in ${((Date.now() - t0) / 1000).toFixed(1)} s: ${JSON.stringify(outcome.error)}`,
);
await page.waitForTimeout(1000);
check(tools() === 0, 'no tool left running');
await browser.close();

// M9 photogrammetry tools installed from the app: with an empty tools folder the panel
// offers the install, the download shows its progress in MB, the archives are checked
// (SHA-256) and unpacked, then the import button is back.
//
//   $env:PV_STUDIO_TOOLS = "<empty folder>"
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/m9-drone-install.mjs
import { check, connect, invoke, waitFor } from './lib.mjs';

const { browser, page } = await connect();
await page.reload();
await page.getByRole('button', { name: /Résidentiel/ }).click();
await waitFor(page, () => page.evaluate(() => window.__pv?.project.getState().summary), 'preset');
// The drone section shows once the site is located.
const places = await invoke(page, 'site_search', { text: 'Chemin de la Fontaine 5 Paudex' });
await invoke(page, 'site_locate', { place: places[0] });
check((await invoke(page, 'drone_tools_ready', {})) === false, 'tools missing at start');
await page.getByRole('button', { name: '1. Bâtiment' }).click();
const install = page.getByRole('button', { name: /Installer les outils/ });
await install.waitFor({ timeout: 10000 });
check(true, 'the panel offers the install');
const t0 = Date.now();
await install.click();
await page
  .getByRole('button', { name: /Téléchargement : \d+ \/ 150 Mo/ })
  .waitFor({ timeout: 30000 });
check(true, 'the download shows its progress');
await page
  .getByRole('button', { name: /Importer des photos de drone|Importer un autre vol/ })
  .waitFor({ timeout: 600000 });
check(
  (await invoke(page, 'drone_tools_ready', {})) === true,
  `tools installed in ${((Date.now() - t0) / 1000).toFixed(0)} s`,
);
await browser.close();

// PVsyst import in the running app (French UI), on an empty library (`PV_LIBRARY_PATH`
// pointing to a new file): a module (.PAN) and an inverter (.OND) are created, marked
// unverified, with the points to check shown; a file that is not PVsyst gives a readable
// error. Screenshots.
//
//   $env:PV_LIBRARY_PATH = "<new file>"; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/s8-pvsyst.mjs <output directory> <file.PAN> <file.OND> <not-pvsyst file>
import fs from 'node:fs';
import path from 'node:path';
import { check, connect, invoke } from './lib.mjs';

const out = path.resolve(process.argv[2] ?? '.');
const [pan, ond, bad] = process.argv.slice(3).map((p) => path.resolve(p));
fs.mkdirSync(out, { recursive: true });
const { browser, page } = await connect();

await page.reload();
await page.getByRole('button', { name: 'Bibliothèque', exact: true }).click();
await page.getByRole('button', { name: 'Importer PAN / OND…' }).waitFor();
check(true, 'library has the « Importer PAN / OND… » button');

// Module.
await page.evaluate((p) => window.__pvImportPvsyst(p), pan);
const status = page.getByRole('status').filter({ hasText: 'fichier PVsyst' });
await status.waitFor({ timeout: 20000 });
const panText = await status.innerText();
check(panText.includes(path.basename(pan)), 'module: report names the file');
check(panText.includes('fusible série'), 'module: missing fuse flagged');
const modules = await invoke(page, 'library_search', {
  query: { text: 'TSM-650', family: 'module', includeArchived: false, limit: 50 },
});
const m = modules.find((r) => r.label.startsWith('Trina Solar'));
check(m && !m.verified && m.pmaxW === 650, `module listed: ${m?.label}, ${m?.pmaxW} W, unverified`);
const selected = page.locator('.library__row--selected');
check(
  (await selected.innerText()).includes('non vérifié'),
  'module row selected, badge « non vérifié »',
);
await page.screenshot({ path: `${out}/s8-pan.png` });

// Inverter (the base catalogue may hold other Huawei models: the new one is the added id).
const inverters = () =>
  invoke(page, 'library_search', {
    query: { text: 'SUN2000', family: 'inverter', includeArchived: false, limit: 500 },
  });
const known = new Set((await inverters()).map((r) => r.id));
await page.evaluate((p) => window.__pvImportPvsyst(p), ond);
await page.getByText(`fichier PVsyst « ${path.basename(ond)} »`).waitFor({ timeout: 20000 });
const added = (await inverters()).filter((r) => !known.has(r.id));
check(
  added.length === 1 && added[0].model === 'SUN2000-50KTL-M3',
  `inverter added: ${added[0]?.label}`,
);
const inv = added[0];
const c = await invoke(page, 'library_component', { id: inv.id });
const find = (o, k) =>
  o && typeof o === 'object'
    ? k in o
      ? o[k]
      : Object.values(o).reduce((r, v) => r ?? find(v, k), undefined)
    : undefined;
const trackers = find(c, 'trackers');
check(
  trackers?.length === 4 && trackers.every((t) => t.inputs === 2 && t.maxCurrentA === 30),
  `inverter: ${trackers?.length} MPPT × ${trackers?.[0]?.inputs} inputs, ${trackers?.[0]?.maxCurrentA} A`,
);
check(
  (await page.locator('.library__report').innerText()).includes('triphasé'),
  'inverter: phases assumed from the power (three-phase), flagged',
);
await page.screenshot({ path: `${out}/s8-ond.png` });

// Not a PVsyst file.
const err = await page.evaluate(
  (p) =>
    window.__TAURI_INTERNALS__.invoke('library_import_pvsyst', { path: p }).then(
      () => null,
      (e) => e,
    ),
  bad,
);
check(err?.key === 'errors.pvsyst.invalid', `invalid file refused: ${JSON.stringify(err)}`);

await browser.close();

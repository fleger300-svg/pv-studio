// U1 home screen, project health and navigation in the running app: the home screen
// before any project, a new project's to-do list, the step marks, Alt+digit navigation,
// a health item opening its step, the stress project's findings, and the recent list.
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/u1-home-health.mjs <output directory>
import { mkdirSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { check, connect, waitFor } from './lib.mjs';

const out = resolve(process.argv[2] ?? 'shots');
mkdirSync(out, { recursive: true });
const file = join(out, 'u1-health.pvproj');
for (const s of ['', '-wal', '-shm']) rmSync(file + s, { force: true });

const { browser, page } = await connect();
const store = (fn, arg) => page.evaluate(fn, arg);
await page.evaluate(() => {
  localStorage.removeItem('pv.recentProjects');
});
await page.reload();

await page.getByRole('heading', { name: 'Bienvenue dans PV Studio' }).waitFor({ timeout: 15000 });
check(
  await page.getByText('Aucun projet ouvert récemment.').isVisible(),
  'home screen, no recent project',
);
await page.screenshot({ path: join(out, 'u1-home-empty.png') });

// New empty project: the to-do list starts at the site.
await store((p) => window.__pvProject.getState().newProject(p), file);
const health = page.getByRole('region', { name: 'Santé du projet' });
await health.getByText('Localiser le projet (adresse)').waitFor({ timeout: 15000 });
check(
  await health.getByText('Tracer ou relever un bâtiment').isVisible(),
  'new project: locate, draw a building',
);
const step = (n) => page.locator('.workflow__step').nth(n);
check(
  (await step(0).getByRole('img').getAttribute('aria-label')) === 'À faire',
  'building step marked « à faire »',
);
check(
  (await step(2).getByRole('img').getAttribute('aria-label')) === 'Terminé',
  'layout step has nothing to do yet',
);

// Alt+3 opens the layout, a health item opens its step.
await page.locator('body').click({ position: { x: 5, y: 300 } });
await page.keyboard.press('Alt+3');
await waitFor(page, async () => (await step(2).getAttribute('aria-current')) === 'step', 'Alt+3');
check(true, 'Alt+3 opens step 3');
await health.getByText('Localiser le projet (adresse)').click();
await waitFor(
  page,
  async () => (await step(0).getAttribute('aria-current')) === 'step',
  'item click',
);
check(true, 'a health item opens its step');
await page.screenshot({ path: join(out, 'u1-health-new.png') });

// The stress project: coverings, wiring, load profile.
await page.getByRole('button', { name: /Résidentiel/ }).click();
await health
  .getByText(/Choisir la couverture du pan/)
  .first()
  .waitFor({ timeout: 60000 });
check(
  await health.getByText('Ajouter le profil de consommation').isVisible(),
  'stress project: coverings and load profile to add',
);
const items = await health.locator('.health__item').allInnerTexts();
console.log(`  ${items.length} findings, e.g. ${items.join(' | ').replace(/\n/g, ' ')}`);
await page.screenshot({ path: join(out, 'u1-health-stress.png') });

// Back home (reload): the new project is in the recent list and reopens.
await page.reload();
const recent = page.getByRole('list', { name: 'Projets récents' });
await recent.getByText('u1-health', { exact: true }).waitFor({ timeout: 15000 });
check(true, 'the new project is listed (stress projects are not)');
check((await recent.locator('li').count()) === 1, 'one recent project');
await page.screenshot({ path: join(out, 'u1-home-recent.png') });
await recent.getByText('u1-health', { exact: true }).click();
await health.getByText('Localiser le projet (adresse)').waitFor({ timeout: 15000 });
check(true, 'reopened from the recent list');
await browser.close();

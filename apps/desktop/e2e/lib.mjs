// Shared helpers of the end-to-end drivers. They drive the real PV Studio (Tauri dev or a
// release build) through the WebView2 debugging port; they are run by hand, not in CI:
//
//   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"; pnpm tauri dev
//   node apps/desktop/e2e/<scenario>.mjs <output directory>
//
// Native dialogs cannot be driven: scenarios call the commands with an explicit path.
import { chromium } from 'playwright-core';

export async function connect() {
  const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
  // Several PV Studio windows may share the debugging port (a release build left open next
  // to the dev one): prefer the dev window (Vite server), else the first one.
  const pages = browser.contexts().flatMap((c) => c.pages());
  const page = pages.find(
    (p) => p.url().startsWith('http://localhost:1420') && !p.url().includes('splash'),
  ) ?? pages[0];
  await page.setViewportSize({ width: 1440, height: 900 }).catch(() => {});
  return { browser, page };
}

/**
 * Polls `check` (async, returns a value or a falsy one) until it returns something. A
 * check that throws (a command called while the project is being replaced) is tried
 * again; its last error is reported on timeout.
 */
export async function waitFor(page, check, what, timeoutMs = 60000) {
  const started = Date.now();
  let last;
  for (;;) {
    try {
      const v = await check();
      if (v) return v;
      last = null;
    } catch (e) {
      last = e;
    }
    if (Date.now() - started > timeoutMs) {
      const why = last ? ` (last error: ${JSON.stringify(last.message ?? last)})` : '';
      throw new Error(`timed out waiting for ${what}${why}`);
    }
    await page.waitForTimeout(100);
  }
}

/** Calls a Tauri command from the page (as the front-end does). */
export function invoke(page, cmd, args = {}) {
  return page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
}

export function summary(page) {
  return invoke(page, 'get_project_summary');
}

/** Fails the scenario with a message. */
export function check(ok, message) {
  if (!ok) throw new Error(`check failed: ${message}`);
  console.log(`ok - ${message}`);
}

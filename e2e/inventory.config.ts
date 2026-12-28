import { defineConfig } from "@playwright/test";

// The design inventory's screenshots (33.1, `docs/review/design/inventory.md`): pictures, not
// checks, so they are kept out of `bun run e2e` (whose config matches `*.e2e.ts` only). Run from
// the repository's root, headless, with
// `E2E_PORT=<port> bunx playwright test -c e2e/inventory.config.ts [inventory/<area>.inv.ts]`.
// `INVENTORY_OUT=<folder>` writes them elsewhere (to compare a change with the ones kept).
// WebKit with the host's user agent: on a Mac the macOS layout, as the app's WKWebView shows it.
const port = Number(process.env.E2E_PORT ?? 1420);
const url = `http://localhost:${port}`;
/** `INVENTORY_VIEW=800x500`: the window's size, for the states that set none of their own (36.1). */
const [width, height] = (process.env.INVENTORY_VIEW ?? "1440x900").split("x").map(Number);

export default defineConfig({
  testDir: "inventory",
  testMatch: "*.inv.ts",
  outputDir: "../target/inventory",
  // An area takes 1 to 9 min, but an hour on a Mac loaded by other agents.
  globalTimeout: 90 * 60_000,
  globalSetup: "./watchdog.ts",
  fullyParallel: true,
  use: {
    baseURL: url,
    browserName: "webkit",
    headless: true,
    viewport: { width, height },
    deviceScaleFactor: 1,
  },
  webServer: { command: `bun run dev --port ${port}`, url, reuseExistingServer: true },
});

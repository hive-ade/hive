import { defineConfig } from "@playwright/test";

// SCRATCH CONFIG OF 33.23 (copied to e2e/ while in use, never committed there): the motion
// page's measurements and recordings, headless, on the mock transport. From the repository's root:
// `E2E_PORT=<port> MOTION_OUT=<folder> bunx playwright test -c e2e/motion.config.ts [spec]`.
// MOTION_BROWSER=chromium for the paint counts (Chromium's trace); WebKit, the app's engine, else.
const port = Number(process.env.E2E_PORT ?? 1420);
const url = `http://localhost:${port}`;

export default defineConfig({
  testDir: "inventory",
  testMatch: "motion*.inv.ts",
  outputDir: "../target/motion-tests",
  globalTimeout: 90 * 60_000,
  globalSetup: "./watchdog.ts",
  workers: 1,
  use: {
    baseURL: url,
    browserName: (process.env.MOTION_BROWSER as "webkit" | "chromium") ?? "webkit",
    headless: true,
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 1,
  },
  webServer: { command: `bun run dev --port ${port}`, url, reuseExistingServer: true },
});

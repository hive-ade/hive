import { spawn } from "node:child_process";
import { resolve } from "node:path";
import type { FullConfig } from "@playwright/test";

/** What the runner gets past its `globalTimeout` to close by itself, in seconds. */
const GRACE = 60;

/**
 * Every config's `globalSetup`: a process apart that stops the runner, its workers, browsers and
 * dev server past the config's `globalTimeout`, and whatever of them the runner leaves when it
 * ends, fails or is killed. The runner cannot do it all: it does not stop a worker blocked in a
 * synchronous call, and leaves it behind (scripts/e2e_clean.py).
 */
export default function watchdog(config: FullConfig) {
  if (!config.globalTimeout) throw new Error("this Playwright config sets no globalTimeout");
  const limit = config.globalTimeout / 1000 + GRACE;
  const script = resolve(import.meta.dirname, "../scripts/e2e_clean.py");
  const child = spawn("python3", [script, "watch", String(process.pid), String(limit)], {
    detached: true, // out of the runner's group: a signal to the run must not end it first
    stdio: "ignore",
  });
  // No python3 (Playwright's Linux container, whose end takes every process with it).
  child.on("error", (error) => console.warn(`no watchdog for this run: ${error.message}`));
  child.unref();
}

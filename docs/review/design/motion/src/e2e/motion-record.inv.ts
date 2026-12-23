import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { type Browser, expect, type Page, test } from "@playwright/test";
import fixture from "../../src/transport/mockThemes.json" with { type: "json" };

// SCRATCH SPEC OF 33.23 (never committed under e2e/): short recordings of the app on the mock
// transport, headless, today and with the proposed motion (the 33.2 R sheet for the look, this
// task's prototype sheet `proto/motion.css` + `proto/motion.js` for the motion).
// Stepped, not filmed: the page's clock (Playwright's `page.clock`, for the app's timers) and every
// running animation (paused and seeked with the Web Animations API) advance by one frame at a time,
// and each frame is a picture. A loaded machine cannot drop or stretch a frame, so the clip shows the
// motion exactly as timed: 25 frames a second, one frame = 40 ms of the page (real time), or 8 ms
// (the "-slow" take: five times slower, as the page's slow-motion switch; a shorter excerpt). Playwright's own ffmpeg (the one it records video with)
// joins the frames into VP9 WebM: MOTION_OUT/<scene>-<take>.webm.
//   MOTION_SRC  this folder (motion/src)        R_DIR  the R look: theme.json, style.css, patch.js
const SRC = resolve(process.env.MOTION_SRC ?? ".");
const R = resolve(process.env.R_DIR ?? "dir/r");
const OUT = resolve(process.env.MOTION_OUT ?? "target/motion");
const VIEW = { width: 1200, height: 720 };
// Pictures in Chromium (MOTION_BROWSER=chromium), as the other engines' headless pictures of a
// stepped animation are the same CSS and Web Animations; the measurements (motion-measure) are WebKit's.
const FFMPEG = (() => {
  const root = join(homedir(), "Library/Caches/ms-playwright");
  const dir = readdirSync(root).filter((d) => d.startsWith("ffmpeg-")).sort().pop();
  if (!dir) throw new Error("no Playwright ffmpeg");
  return join(root, dir, process.platform === "darwin" ? "ffmpeg-mac" : "ffmpeg-linux");
})();

/** `ms`: how much of the page's time one frame of the clip shows (40 = real time at 25 fps). */
type Take = { name: "today" | "proposed" | "proposed-slow"; ms: number; slow: boolean };
const TAKES: Take[] = [
  { name: "today", ms: 40, slow: false },
  { name: "proposed", ms: 40, slow: false },
  { name: "proposed-slow", ms: 8, slow: true },
];

const read = (path: string) => readFileSync(path, "utf8");

async function send(page: Page, ...messages: object[]) {
  await page.evaluate(async (messages) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    for (const message of messages) onMessage(message);
  }, messages);
}

/** The R look (dark) and the proposed motion over the app. */
async function dress(page: Page) {
  const over = JSON.parse(read(`${R}/theme.json`)).dark;
  const base = (fixture as never as Record<string, Record<string, Record<string, unknown>>>).dark[
    "one-dark"
  ] as { vars: Record<string, string>; terminal: { colors: Record<string, string> } };
  const theme = {
    ...base,
    id: "hive-r-dark",
    name: "Hive R",
    vars: { ...base.vars, ...over.vars },
    terminal: { ...base.terminal, colors: { ...base.terminal.colors, ...(over.terminal ?? {}) } },
  };
  await send(page, { type: "theme", shown: "dark", dark: theme });
  await expect
    .poll(() => page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg")))
    .toBe(theme.vars["--bg"]);
  await page.addStyleTag({ content: read(`${R}/style.css`) });
  await page.addStyleTag({ content: read(`${SRC}/proto/motion.css`) });
  await page.evaluate(
    ([code, opts]) => new Function("opts", code)(opts),
    [read(`${SRC}/proto/motion.js`), { m: 1, patch: read(`${R}/patch.js`), scene: "main", appearance: "dark" }] as const,
  );
  await page.evaluate(() => document.fonts.ready);
}

/** An agent's state, as the service would send it. */
async function state(page: Page, id: string, value: string) {
  await page.evaluate(
    async ([id, value]) => {
      const url = "/src/reduce.ts";
      const { apply } = await import(/* @vite-ignore */ url);
      const asks = value.startsWith("waiting_") || value === "error";
      apply({
        type: "agent_state",
        id,
        state: value,
        urgency: asks ? 6 : 1,
        pending: asks,
        interrupted: false,
        alert: null,
        notify: false,
        subagents: [],
        activity: value === "working" ? "Running bun test" : null,
        since_ms: Date.now() - 42_000,
      });
    },
    [id, value] as const,
  );
}

async function notice(page: Page, kind: "error" | "info", text: string) {
  await page.evaluate(
    async ([kind, text]) => {
      const url = "/src/store.ts";
      const { useHive, withNotice } = await import(/* @vite-ignore */ url);
      useHive.setState((s: never) => withNotice(s, kind, text));
    },
    [kind, text] as const,
  );
}

type Box = { x: number; y: number; width: number; height: number };
type Scene = {
  name: string;
  url: string;
  /** Before the recording's clock starts: the scene's first frame. */
  set: (page: Page) => Promise<void>;
  /** The scene; `at(seconds)` waits until that moment of it. */
  play: (page: Page, at: (s: number) => Promise<void>, take: Take) => Promise<void>;
  crop: (page: Page) => Promise<Box>;
};

const even = (n: number) => Math.round(n / 2) * 2;
const boxOf = async (page: Page, selector: string, pad: number, extra: Partial<Box> = {}) => {
  const b = await page.locator(selector).first().boundingBox();
  if (!b) throw new Error(`no ${selector}`);
  const x = Math.max(0, b.x - pad);
  const y = Math.max(0, b.y - pad);
  return {
    x: even(x),
    y: even(y),
    width: even(Math.min(VIEW.width - x, extra.width ?? b.width + 2 * pad)),
    height: even(Math.min(VIEW.height - y, extra.height ?? b.height + 2 * pad)),
  };
};

const SCENES: Scene[] = [
  {
    // working → a call → an error → answered (back to working) → ended, in the tree and the bell.
    name: "states",
    url: "/?mock=states",
    set: async (page) => {
      for (const [id, value] of [
        ["mock-state-2", "working"],
        ["mock-state-3", "working"],
        ["mock-state-4", "idle"],
        ["mock-state-5", "working"],
      ])
        await state(page, id, value);
    },
    play: async (page, at, take) => {
      if (take.slow) {
        await at(0.2);
        await state(page, "mock-state-2", "waiting_permission");
        await at(0.6);
        await state(page, "mock-state-4", "error");
        await at(0.9);
        return;
      }
      await at(0.6);
      await state(page, "mock-state-2", "waiting_permission");
      await at(1.5);
      await state(page, "mock-state-4", "error");
      await at(2.5);
      await state(page, "mock-state-2", "working");
      await at(3.2);
      await state(page, "mock-state-5", "ended");
      await at(4.2);
    },
    crop: async (page) => ({ x: 0, y: 0, width: even(Math.min(VIEW.width, (await boxOf(page, "nav[aria-label=Projects]", 0)).width + 2)), height: 540 }),
  },
  {
    // An error, a confirmation, another error; the newest is closed with its ×; the confirmation's life ends.
    name: "toasts",
    url: "/",
    set: async () => {},
    play: async (page, at, take) => {
      // A click from the page itself: the page's clock is paused, so Playwright's own wait for a
      // still element would never end.
      const close = async () =>
        page
          .locator(".toasts .toast")
          .last()
          .getByRole("button", { name: "Dismiss" })
          .evaluate((b) => (b as HTMLButtonElement).click());
      if (take.slow) {
        await at(0.1);
        await notice(page, "error", "Could not remove shop: close its terminals first.");
        await at(0.4);
        await notice(page, "error", "git push failed: the remote has commits you do not have.");
        await at(0.7);
        await close();
        await at(0.95);
        return;
      }
      await at(0.3);
      await notice(page, "error", "Could not remove shop: close its terminals first.");
      await at(0.9);
      await notice(page, "info", "Copied the path.");
      await at(1.5);
      await notice(page, "error", "git push failed: the remote has commits you do not have.");
      await at(2.5);
      await close();
      await at(5.3);
    },
    crop: async () => ({ x: VIEW.width - 460, y: VIEW.height - 300, width: 460, height: 300 }),
  },
];

/** One frame of the page's time: the app's timers, then every animation, by `ms`. */
async function step(page: Page, ms: number, first: boolean) {
  await page.clock.runFor(ms);
  await page.evaluate(
    ([ms, first]) => {
      type Kept = { base: number; age: number };
      const w = window as unknown as { __kept?: WeakMap<Animation, Kept> };
      w.__kept ??= new WeakMap();
      for (const a of document.getAnimations()) {
        let kept = w.__kept.get(a);
        // An animation already running when the scene starts keeps its phase; a new one starts at 0.
        if (!kept) {
          kept = { base: first ? Number(a.currentTime ?? 0) : 0, age: 0 };
          w.__kept.set(a, kept);
        } else kept.age += ms;
        a.pause();
        a.currentTime = kept.base + kept.age;
      }
    },
    [ms, first] as const,
  );
}

async function record(browser: Browser, scene: Scene, take: Take) {
  const context = await browser.newContext({ viewport: VIEW });
  const page = await context.newPage();
  await page.clock.install();
  await page.goto(scene.url);
  await expect(page.locator(".statusbar")).toContainText("connected");
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  if (take.name !== "today") await dress(page);
  await scene.set(page);
  await page.mouse.move(VIEW.width / 2, VIEW.height - 200);
  const crop = await scene.crop(page);
  await page.waitForTimeout(600);
  await page.clock.pauseAt(new Date(Date.now() + 2000));
  const frames: Buffer[] = [];
  let now = 0;
  let first = true;
  const frame = async () => {
    await step(page, take.ms, first);
    first = false;
    now += take.ms;
    frames.push(await page.screenshot({ clip: crop, type: "jpeg", quality: 92 }));
  };
  // `at(s)`: the page's time reaches s seconds, a frame at a time.
  const at = async (s: number) => {
    while (now < s * 1000) await frame();
  };
  await frame();
  await scene.play(page, at, take);
  await context.close();
  const out = join(OUT, `${scene.name}-${take.name}.webm`);
  // The frames, one JPEG after another, read as a piped image sequence (this ffmpeg has no stdin pipe).
  mkdirSync(OUT, { recursive: true });
  const joined = join(OUT, `${scene.name}-${take.name}.mjpeg`);
  writeFileSync(joined, Buffer.concat(frames));
  // prettier-ignore
  const args = [
    "-y", "-loglevel", "error", "-f", "image2pipe", "-framerate", "25", "-c:v", "mjpeg", "-i", joined,
    "-c:v", "libvpx-vp9", "-crf", "34", "-b:v", "0", "-deadline", "good", "-cpu-used", "4",
    "-pix_fmt", "yuv420p", "-an", out,
  ];
  const run = spawnSync(FFMPEG, args);
  rmSync(joined, { force: true });
  if (run.status !== 0 || !existsSync(out)) throw new Error(`ffmpeg: ${run.stderr}`);
}

for (const scene of SCENES) {
  for (const take of TAKES) {
    if (process.env.MOTION_SCENE && process.env.MOTION_SCENE !== scene.name) continue;
    test(`motion: record ${scene.name} ${take.name}`, async ({ browser, browserName }) => {
      test.skip(browserName !== "chromium", "pictures in Chromium (see above)");
      test.setTimeout(300_000);
      mkdirSync(OUT, { recursive: true });
      await record(browser, scene, take);
    });
  }
}

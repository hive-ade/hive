import { mkdirSync, writeFileSync } from "node:fs";
import { type CDPSession, expect, type Page, test } from "@playwright/test";

// How Hive feels (38.16), against the mock transport, next to `baseline.perf.ts`: for each action
// the time from the input to the frame that shows its result, the main thread's work it cost
// (Chromium only) and, while scrolling, the frames that came late. Printed and written to
// `target/perf/feel-<name>-<browser>.json`: measurements, not checks. Run with
// `E2E_PORT=<port> bunx playwright test -c e2e/perf.config.ts feel`.

const CWD = "/home/user/projects/shop/.claude/worktrees/fix-login";
/** A frame later than this was dropped (60 Hz, with a third of a frame of slack). */
const LATE_MS = 22;

const round = (n: number) => Math.round(n * 10) / 10;
const at = (values: number[], p: number) => {
  const sorted = [...values].sort((a, b) => a - b);
  return round(sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))] ?? Number.NaN);
};
const stats = (values: number[]) => ({ p50: at(values, 0.5), p95: at(values, 0.95) });

function record(name: string, browser: string, results: object) {
  mkdirSync("target/perf", { recursive: true });
  const all = { name, browser, ...results };
  console.log(JSON.stringify(all));
  writeFileSync(`target/perf/feel-${name}-${browser}.json`, `${JSON.stringify(all, null, 2)}\n`);
}

/** The main thread's work so far (ms), by the Chrome DevTools Protocol; null in WebKit. */
async function worker(page: Page, browser: string) {
  if (browser !== "chromium") return async () => Number.NaN;
  const cdp: CDPSession = await page.context().newCDPSession(page);
  await cdp.send("Performance.enable");
  return async () => {
    const { metrics } = await cdp.send("Performance.getMetrics");
    return (metrics.find((m) => m.name === "TaskDuration")?.value ?? 0) * 1000;
  };
}

/** Notes when the next trusted key or press comes, and the frame in which `shown` first holds. */
async function timed(page: Page, shown: string, act: () => Promise<unknown>): Promise<number> {
  await page.evaluate((shown) => {
    const holds = new Function(`return ${shown}`);
    const w = window as unknown as { took: Promise<number> };
    w.took = new Promise((resolve) => {
      const start = (e: Event) => {
        for (const type of ["keydown", "pointerdown"]) removeEventListener(type, start, true);
        const frame = () => {
          if (holds()) resolve(performance.now() - e.timeStamp);
          else requestAnimationFrame(frame);
        };
        requestAnimationFrame(frame);
      };
      for (const type of ["keydown", "pointerdown"]) addEventListener(type, start, true);
    });
  }, shown);
  await act();
  return page.evaluate(() => (window as unknown as { took: Promise<number> }).took);
}

/** Times `runs` actions and the main thread's work of each, at rest between them. */
async function measure(
  page: Page,
  browser: string,
  runs: number,
  step: (i: number) => { shown: string; act: () => Promise<unknown> },
) {
  const work = await worker(page, browser);
  const shown: number[] = [];
  const busy: number[] = [];
  for (let i = 0; i < runs; i++) {
    const next = step(i);
    const before = await work();
    shown.push(await timed(page, next.shown, next.act));
    await page.waitForTimeout(150);
    busy.push((await work()) - before);
  }
  return { runs, shownMs: stats(shown), ...(browser === "chromium" && { workMs: stats(busy) }) };
}

/** Wheels over `selector` for `steps` frames: the frames' lengths, and how many came late. */
async function scrolled(page: Page, browser: string, selector: string, steps = 60) {
  const work = await worker(page, browser);
  const box = await page.locator(selector).first().boundingBox();
  if (!box) throw new Error(`${selector} is not shown`);
  await page.mouse.move(box.x + box.width / 2, box.y + Math.min(box.height / 2, 300));
  await page.evaluate(() => {
    const w = window as unknown as { gaps: number[]; stop: boolean };
    w.gaps = [];
    w.stop = false;
    let last = performance.now();
    const frame = (now: number) => {
      w.gaps.push(now - last);
      last = now;
      if (!w.stop) requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  const before = await work();
  for (let i = 0; i < steps; i++) await page.mouse.wheel(0, i < steps * 0.8 ? 240 : -400);
  const busy = (await work()) - before;
  const gaps = await page.evaluate(() => {
    const w = window as unknown as { gaps: number[]; stop: boolean };
    w.stop = true;
    return w.gaps.slice(1);
  });
  return {
    frames: gaps.length,
    late: gaps.filter((gap) => gap > LATE_MS).length,
    frameMs: stats(gaps),
    ...(browser === "chromium" && { workPerStepMs: round(busy / steps) }),
  };
}

async function start(page: Page, url = "/?mock") {
  test.setTimeout(180_000);
  await page.goto(url);
  await expect(page.locator('nav[aria-label="Projects"] .tree-row').first()).toBeVisible();
  await page.waitForTimeout(500);
}

const SELECTED = `document.querySelector('[role=tab][aria-selected=true]')`;

test("switching tabs, then agents", async ({ page, browserName }) => {
  await start(page);
  await page.evaluate(async (cwd) => {
    const load = (url: string) => import(/* @vite-ignore */ url);
    const { openTerminal, terminal } = await load("/src/terminals.ts");
    const { transport } = await load("/src/transport/index.ts");
    const rows = Array.from({ length: 2000 }, (_, i) => `\x1b[3${i % 8}mline ${i}\x1b[0m output`);
    for (let i = 0; i < 10; i++) {
      const id = await openTerminal(cwd);
      await new Promise<void>((done) => terminal(id).write(`${rows.join("\r\n")}\r\n`, done));
      await transport.writeTerminal(id, "claude\r");
    }
  }, CWD);
  const tabs = page.getByRole("tablist", { name: "Open terminals and files" }).getByRole("tab");
  await expect(tabs).toHaveCount(10);
  const agents = page.locator('nav[aria-label="Projects"] .tree-row.agent .row-main');
  await expect(agents).toHaveCount(10);
  const list = `document.querySelector('[role=tablist][aria-label="Open terminals and files"]').querySelectorAll('[role=tab]')`;
  // Far apart, so each is another one's turn; within reach without scrolling the strip.
  const order = (i: number) => [1, 4, 2, 5, 3][i % 5] as number;
  const strip = await measure(page, browserName, 30, (i) => ({
    shown: `${list}[${order(i)}].getAttribute("aria-selected") === "true"`,
    act: () => tabs.nth(order(i)).click({ position: { x: 20, y: 10 } }),
  }));
  record("switch-tabs", browserName, strip);
  const rows = `document.querySelectorAll('nav[aria-label="Projects"] .tree-row.agent .row-main')`;
  const tree = await measure(page, browserName, 30, (i) => ({
    shown: `${rows}[${order(i)}].getAttribute("aria-current") === "true" && ${SELECTED}`,
    act: () => agents.nth(order(i)).click({ position: { x: 60, y: 10 } }),
  }));
  record("switch-agents", browserName, tree);
  record("scroll-terminal", browserName, await scrolled(page, browserName, ".xterm:visible"));
});

/** Shows a file of `lines` lines, every tenth changed since its base, and the time that took. */
const openBig = (page: Page, lines: number, editing: boolean) =>
  page.evaluate(
    async ({ cwd, lines, editing }) => {
      const load = (url: string) => import(/* @vite-ignore */ url);
      const [{ onMessage }, { setOpenFile }] = [
        await load("/src/connect.ts"),
        await load("/src/store.ts"),
      ];
      const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
      const file = { worktree: cwd, path: "src/auth/session.ts" };
      const text = (mark: string, run: number) =>
        Array.from(
          { length: lines },
          (_, n) => `export const value${n}r${run} = "${n % 10 ? "same" : mark}"; // of many`,
        ).join("\n");
      const out: number[] = [];
      for (let i = 0; i < 7; i++) {
        const [base, content] = [text("old", i), text("new", i)];
        setOpenFile(null);
        await wait(300);
        setOpenFile(file, editing);
        await wait(500);
        const start = performance.now();
        const rest = { binary: false, too_large: false, error: null, version: `v${i}` };
        onMessage({ type: "file", ...file, ...rest, base, content });
        const shown = () =>
          document.querySelector(".cm-content")?.textContent?.includes(`value3r${i} = `) ?? false;
        await new Promise<void>((done) => {
          const frame = () => (shown() ? done() : requestAnimationFrame(frame));
          requestAnimationFrame(frame);
        });
        out.push(performance.now() - start);
        await wait(300);
      }
      return out.slice(1);
    },
    { cwd: CWD, lines, editing },
  );

for (const [name, editing] of [
  ["file", true],
  ["diff", false],
] as const) {
  test(`a ${name} of 10 000 lines: opening and scrolling it`, async ({ page, browserName }) => {
    await start(page);
    const opened = await openBig(page, 10_000, editing);
    record(`open-big-${name}`, browserName, { runs: opened.length, shownMs: stats(opened) });
    record(`scroll-big-${name}`, browserName, await scrolled(page, browserName, ".cm-scroller"));
  });
}

test("typing in the palette", async ({ page, browserName }) => {
  await start(page, "/?mock=states");
  await page.evaluate(async () => {
    const { openModal } = await import(/* @vite-ignore */ "/src/store.ts" as string);
    openModal("palette");
  });
  const field = page.getByRole("dialog").locator("input").first();
  await expect(field).toBeFocused();
  const words = "newtermopenshowclosesplitgo";
  let text = "";
  const typed = await measure(page, browserName, 40, (i) => {
    const erase = text.length === 4;
    text = erase ? "" : text + words[i % words.length];
    return {
      shown: `document.activeElement.value === ${JSON.stringify(text)}`,
      act: async () => {
        if (!erase) return page.keyboard.press(text.at(-1) as string);
        await field.selectText();
        await page.keyboard.press("Backspace");
      },
    };
  });
  record("palette-type", browserName, typed);
});

test("a sidebar of 200 agents: states, keys and scrolling", async ({ page, browserName }) => {
  await start(page, "/?mock=states");
  const COUNT = 200;
  await page.evaluate(
    async ({ count, cwd }) => {
      const load = (url: string) => import(/* @vite-ignore */ url);
      const { apply } = await load("/src/reduce.ts");
      const { agentStatus } = await load("/src/transport/mock.ts");
      const place = { project: "/home/user/projects/shop", worktree: cwd, cwd };
      for (let i = 0; i < count; i++) {
        const id = `many-${i}`;
        apply({ type: "agent_detected", channel: 5000 + i, id, ...place });
        const status = agentStatus("working", "Run the tests", Date.now());
        apply({ type: "agent_state", id, ...status, subagents: [] });
      }
    },
    { count: COUNT, cwd: CWD },
  );
  const rows = page.locator('nav[aria-label="Projects"] .tree-row.agent');
  await expect.poll(() => rows.count()).toBeGreaterThanOrEqual(COUNT);
  await page.waitForTimeout(1000);
  const work = await worker(page, browserName);
  const before = await work();
  const states: number[] = await page.evaluate(async (count) => {
    const load = (url: string) => import(/* @vite-ignore */ url);
    const { apply } = await load("/src/reduce.ts");
    const { agentStatus } = await load("/src/transport/mock.ts");
    const out: number[] = [];
    for (let i = 0; i < 60; i++) {
      const state = i % 2 ? "working" : "idle";
      const start = performance.now();
      const id = `many-${(i * 7) % count}`;
      const status = agentStatus(state, state === "working" ? "Run the tests" : null, Date.now());
      apply({ type: "agent_state", id, ...status, subagents: [] });
      // React's render, and the layout and paint of its frame, are over by the task after it.
      await new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
      out.push(performance.now() - start);
    }
    return out;
  }, COUNT);
  const cost = (await work()) - before;
  record("sidebar-states", browserName, {
    agents: COUNT,
    shownMs: stats(states),
    ...(browserName === "chromium" && { workMs: round(cost / states.length) }),
  });
  await page.locator('nav[aria-label="Projects"] .row-main').first().focus();
  const keys = await measure(page, browserName, 40, (i) => ({
    shown: `[...document.querySelectorAll('nav[aria-label="Projects"] .row-main')].indexOf(document.activeElement) === ${i + 1}`,
    act: () => page.keyboard.press("ArrowDown"),
  }));
  record("sidebar-keys", browserName, keys);
  record(
    "sidebar-scroll",
    browserName,
    await scrolled(page, browserName, 'nav[aria-label="Projects"]', 40),
  );
});

// 17.25's prompt marks and 38.12's outputs, at their worst: 1,000 prompts in a full scrollback,
// where each line of output moves every mark, and each frame goes through every bar drawn.
test("a terminal with 1,000 prompts: output, and the frames after it", async ({
  page,
  browserName,
}) => {
  await start(page);
  const ms = await page.evaluate(async (cwd) => {
    const { openTerminal, terminal } = await import(
      /* @vite-ignore */ "/src/terminals.ts" as string
    );
    const wrote = (term: { write: (s: string, done: () => void) => void }, text: string) =>
      new Promise<void>((done) => term.write(text, done));
    const frame = () => new Promise((done) => requestAnimationFrame(done));
    const lines = (n: number) =>
      Array.from({ length: n }, (_, i) => `output line ${i} of a build\r\n`).join("");
    const out: Record<string, number[]> = { plain: [], marked: [], plainKey: [], markedKey: [] };
    for (const [kind, prompt] of [
      ["plain", (i: number) => `$ make ${i}\r\nok\r\n`],
      [
        "marked",
        (i: number) => `\x1b]133;A\x07$ make ${i}\r\n\x1b]133;C\x07ok\r\n\x1b]133;D;0\x07`,
      ],
    ] as const) {
      const term = terminal(await openTerminal(cwd));
      await new Promise((done) => setTimeout(done, 500));
      await wrote(term, lines(6000));
      // Ten at a time, so each is on screen in a frame, as when they are run.
      for (let i = 0; i < 1000; i += 10) {
        await wrote(term, Array.from({ length: 10 }, (_, n) => prompt(i + n)).join(""));
        await frame();
        await frame();
      }
      for (let i = 0; i < 5; i++) {
        const start = performance.now();
        await wrote(term, lines(500));
        (out[kind] as number[]).push(performance.now() - start);
      }
      // One line more at a time: the frame that draws it, up to the task after it.
      for (let i = 0; i < 60; i++) {
        await wrote(term, "x\r\n");
        const work = await new Promise<number>((done) =>
          requestAnimationFrame((began) => {
            const channel = new MessageChannel();
            channel.port1.onmessage = () => done(performance.now() - began);
            channel.port2.postMessage(null);
          }),
        );
        (out[`${kind}Key`] as number[]).push(work);
      }
    }
    return out;
  }, CWD);
  const [plain, marked] = [at(ms.plain as number[], 0.5), at(ms.marked as number[], 0.5)];
  record("output-1000-prompts", browserName, {
    lines: 500,
    plain,
    marked,
    ratio: round(marked / plain),
    framePlainMs: stats(ms.plainKey as number[]),
    frameMarkedMs: stats(ms.markedKey as number[]),
  });
});

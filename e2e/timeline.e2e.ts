import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// An agent's timeline (37.8): its turns as lanes on a time axis, on the mock service.

const dialog = (page: Page) => page.getByRole("dialog", { name: "Timeline" });
const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const chart = (page: Page) => dialog(page).getByRole("slider");
const turn = (page: Page) => dialog(page).getByRole("combobox", { name: "Turn" });
const line = (page: Page) => dialog(page).locator(".timeline-line");

/** An agent in a terminal of fix-login. */
async function agent(page: Page) {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "fix-login", exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const tabs = page.getByRole("tablist", { name: "Open terminals and files" }).getByRole("tab");
  await expect(tabs).toHaveCount(1);
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
}

async function fromPalette(page: Page) {
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("agent's timeline");
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toBeVisible();
}

/** Shows the turn before the running one. */
async function second(page: Page) {
  await turn(page).focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toContainText("Took 14 min 3 s, interrupted");
}

/** The left edges of the bars, in px from the plot's. */
const lefts = (page: Page) =>
  dialog(page).evaluate((el) => {
    const plot = el.querySelector(".timeline-reach") as HTMLElement;
    const from = plot.getBoundingClientRect().left;
    const bars = [...el.querySelectorAll(".timeline-plot .timeline-track > i")];
    return bars.map((bar) => bar.getBoundingClientRect().left - from);
  });

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the newest turn opens, grows and is read by the keyboard; another is chosen (${theme})`, async ({
    page,
  }) => {
    await agent(page);
    await pickTheme(page, theme);
    await fromPalette(page);
    // The turn that goes on: a call more comes by itself, and it grows.
    await expect(dialog(page)).toContainText("Took 4 min");
    await expect(dialog(page).locator(".timeline-plot li").first()).toContainText("7 calls");
    // A command asked for a permission, and another call came: nothing tells if it runs by now.
    await expect(dialog(page)).toContainText("Waited for you a time not known");
    await expect(dialog(page)).toContainText("Nothing tells Hive when you allow a command");
    const waiting = dialog(page).locator(".timeline-plot li").last();
    await expect(waiting).toContainText(/Waiting: permission.*—/);
    await chart(page).focus();
    for (let i = 0; i < 2; i++) await page.keyboard.press("ArrowDown");
    await expect(line(page)).toContainText("Write · asked at");
    await page.keyboard.press("ArrowDown");
    await expect(line(page)).toContainText("— · not known when it was answered");
    await expectNoAxeViolations(page, [".dialog.timeline"]);
    await page.screenshot({ path: `target/e2e/timeline-running-${theme}.png` });
    const before = await lefts(page);
    await page.waitForTimeout(2200);
    const after = await lefts(page);
    expect(after.length).toBe(before.length);
    // Every bar went a little to the left, none jumped.
    const steps = before.map((left, i) => left - (after[i] ?? 0));
    expect(Math.min(...steps)).toBeGreaterThanOrEqual(0);
    expect(Math.max(...steps)).toBeLessThan(10);

    await second(page);
    await chart(page).focus();
    await expect(line(page)).toContainText("Read");
    await page.keyboard.press("ArrowDown");
    await expect(line(page)).toContainText("Bash");
    await expect(line(page)).toContainText("1 min 45 s · failed");
    await expect(chart(page)).toHaveAttribute("aria-valuetext", /Bash.*failed/);
    await page.keyboard.press("End");
    await expect(line(page)).toContainText("interrupted");
    await page.keyboard.press("ArrowDown");
    await expect(line(page)).toContainText("Waiting: permission (Explore)");
    await expect(line(page)).toContainText("up to 30 s · answered, not known when");
    await expect(dialog(page)).toContainText("Waited for you up to 3 min 20 s");
    await expectNoAxeViolations(page, [".dialog.timeline"]);
    await page.screenshot({ path: `target/e2e/timeline-${theme}.png` });

    await dialog(page).getByRole("button", { name: "Table" }).click();
    const table = dialog(page).getByRole("table");
    await expect(table.getByRole("row")).toHaveCount(18);
    await expect(table).toContainText("at most 50 s");
    await expectNoAxeViolations(page, [".dialog.timeline"]);
    await page.screenshot({ path: `target/e2e/timeline-table-${theme}.png` });
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
  });
}

test("the pointer takes a call of a few milliseconds", async ({ page }) => {
  await agent(page);
  await tree(page).locator(".tree-row.agent .row-main").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Timeline…" }).click();
  await second(page);
  const bar = dialog(page).locator(".timeline-plot li").first().locator("i").nth(3);
  const box = await bar.boundingBox();
  if (!box) throw new Error("no bar");
  expect(box.width).toBeGreaterThanOrEqual(3);
  await page.mouse.move(box.x + 1, box.y + 5);
  await expect(line(page)).toContainText("Read");
  await expect(line(page)).toContainText("67 ms · done");
  await page.mouse.move(box.x + 1, box.y - 60);
  await expect(line(page)).toContainText("Point at a bar");
});

/** Shows a turn of `calls` calls and the longest names, as the service would send it. */
const large = (page: Page, calls: number) =>
  page.evaluate(async (calls) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const long = "mcp__a-very-long-name-without-a-single-space__".repeat(3).slice(0, 64);
    let n = 0;
    const lane = (kind: string, name: string | null, count: number) => ({
      kind,
      name,
      total: { ms: 3_600_000, running: true, unsure: true },
      calls: count,
      bars: Array.from({ length: count }, (_, i) => ({
        n: ++n,
        start: i * 5000,
        end: i + 1 === count ? null : i * 5000 + 40 + (i % 7) * 600,
        how: i + 1 === count ? "running" : i % 9 ? "ok" : "failed",
      })),
    });
    const lanes = [
      lane("tool", "Bash", Math.ceil(calls / 2)),
      lane("tool", long, Math.floor(calls / 2)),
      ...Array.from({ length: 30 }, () => lane("subagent", long, 1)),
    ];
    const at_ms = Date.now();
    const ms = 3 * 3_600_000;
    const own = { n: 9, start_ms: at_ms - ms, ms, how: "running", prompted: false, calls };
    const shown = {
      n: 9,
      ms,
      partial: true,
      waited: { ms: 9e6, running: true, unsure: true },
      lanes,
    };
    const turns = Array.from({ length: 200 }, (_, i) => ({ ...own, n: 9 + i * 10 }));
    const sent = { at_ms, turns, earlier: true, shown };
    useHive.setState((s: { timeline: object }) => ({
      timeline: { ...s.timeline, name: long.repeat(4), sent, at: at_ms },
    }));
  }, calls);

test("a short call over a long one is within the pointer's reach", async ({ page }) => {
  await agent(page);
  await fromPalette(page);
  await expect(dialog(page)).toContainText("Took 4 min");
  await page.waitForTimeout(1600);
  await large(page, 200);
  // The first lane's bars, less the last, under one an hour and more long.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const { timeline } = useHive.getState();
    const sent = structuredClone(timeline.sent);
    sent.shown.lanes[0].bars.unshift({ n: 9999, start: 0, end: 9e6, how: "ok" });
    useHive.setState({ timeline: { ...timeline, sent } });
  });
  const short = dialog(page).locator(".timeline-plot li").first().locator("i").nth(60);
  // The dialog is a few frames moving up as it grows: the bar's place is where it comes to rest.
  await expect(async () => {
    const before = await short.boundingBox();
    await page.waitForTimeout(100);
    expect(await short.boundingBox()).toEqual(before);
  }).toPass();
  const box = await short.boundingBox();
  if (!box) throw new Error("no bar");
  expect(box.width).toBeLessThan(4);
  // Its last drawn pixel, long past its real end: never the long one under it.
  await page.mouse.move(box.x + box.width - 0.5, box.y + 5);
  await expect(line(page)).toContainText("Bash");
  await expect(line(page)).not.toContainText("2 h 30 min");
});

test("the longest names and many lanes fit a small window", async ({ page }) => {
  await agent(page);
  await fromPalette(page);
  await expect(dialog(page)).toContainText("Took 4 min");
  await page.waitForTimeout(1600);
  await page.setViewportSize({ width: 640, height: 500 });
  await large(page, 200);
  await expect(dialog(page).locator(".timeline-plot li")).toHaveCount(32);
  await page.screenshot({ path: "target/e2e/timeline-small.png" });
  for (const look of ["Chart", "Table"]) {
    await dialog(page).getByRole("button", { name: look }).click();
    const wide = await dialog(page).evaluate((el) =>
      [".dialog-body", ".timeline-scroll"].map((of) => {
        const box = el.querySelector(of) as HTMLElement;
        return box.scrollWidth - box.clientWidth;
      }),
    );
    expect(wide).toEqual([0, 0]);
    const box = await dialog(page).boundingBox();
    expect(box && box.x >= 0 && box.x + box.width <= 640 && box.y + box.height <= 500).toBe(true);
    await expect(dialog(page).getByRole("button", { name: "Close" })).toBeInViewport();
  }
  // The keyboard brings a lane out of view into it.
  await dialog(page).getByRole("button", { name: "Chart" }).click();
  await chart(page).focus();
  for (let i = 0; i < 31; i++) await page.keyboard.press("ArrowDown");
  await expect(dialog(page).locator(".timeline-plot li").last()).toBeInViewport();
});

test("a turn of 2,000 calls opens and grows without holding the page", async ({ page }) => {
  await agent(page);
  await fromPalette(page);
  await expect(dialog(page)).toContainText("Took 4 min");
  await page.waitForTimeout(1600);
  const frames = (after: string) =>
    page.evaluate(async (after) => {
      const next = () => new Promise<number>((done) => requestAnimationFrame(done));
      let last = await next();
      let worst = 0;
      const end = last + 2500;
      if (after) {
        const button = [...document.querySelectorAll<HTMLElement>(".timeline-pick button")];
        button.find((b) => b.textContent === after)?.click();
      }
      while (last < end) {
        const now = await next();
        worst = Math.max(worst, now - last);
        last = now;
      }
      return worst;
    }, after);
  const began = Date.now();
  await large(page, 2000);
  await expect(dialog(page).locator(".timeline-plot .timeline-track > i")).toHaveCount(2030);
  const opened = Date.now() - began;
  // Two seconds and more of growing: it is two numbers of the style sheet each second.
  const growing = await frames("");
  const table = await frames("Table");
  console.log(`2,000 calls: shown in ${opened} ms, worst frame ${growing} ms, table ${table} ms`);
  expect(opened).toBeLessThan(3000);
  expect(growing).toBeLessThan(1000);
  expect(table).toBeLessThan(3000);
});

import { expect, type Locator, type Page, test } from "@playwright/test";
import { mod } from "./host";

// 38.24: a dialog whose rows unfold keeps its top where it opened. Unfolded, it grows down to the
// window's bottom margin, then its body scrolls between its title and Close; folded again, it is
// as it opened. (A list filtered as one types keeps 23.9's rule, dialog-place.e2e.ts.)

/** Where a dialog, the palette and the pickers open, and the least room under one. */
const TOP = 88;
const MARGIN = 24;

const box = async (dialog: Locator) => {
  const at = await dialog.boundingBox();
  if (!at) throw new Error("no dialog on screen");
  return { top: at.y, bottom: at.y + at.height, height: at.height };
};

/** The fonts its text asked for are here: without them its rows are not as tall. */
const fonts = (page: Page) => page.evaluate(async () => void (await document.fonts.ready));

/** `dialog` is as it was `before`; its height to a pixel, since WebKit lays rows out in fractions. */
async function asOpened(dialog: Locator, before: { top: number; height: number }) {
  const now = await box(dialog);
  expect(now.top).toBe(before.top);
  expect(Math.abs(now.height - before.height)).toBeLessThan(1);
}

/** The top of `dialog` on every frame while `act` runs, and 300 ms more: any glide has ended. */
async function tops(dialog: Locator, act: () => Promise<unknown>) {
  await dialog.evaluate((el) => {
    const w = window as unknown as { tops: Set<number>; watching: number };
    w.tops = new Set();
    const look = () => {
      w.tops.add(el.getBoundingClientRect().top);
      w.watching = requestAnimationFrame(look);
    };
    look();
  });
  await act();
  await dialog.page().waitForTimeout(300);
  return dialog.evaluate(() => {
    const w = window as unknown as { tops: Set<number>; watching: number };
    cancelAnimationFrame(w.watching);
    return [...w.tops];
  });
}

/** `dialog`'s title and Close are in view, and it ends at the window's margin or above. */
async function whole(page: Page, dialog: Locator) {
  await expect(dialog.getByRole("heading").first()).toBeInViewport({ ratio: 1 });
  await expect(dialog.getByRole("button", { name: "Close" })).toBeInViewport({ ratio: 1 });
  const { height } = page.viewportSize() as { height: number };
  expect((await box(dialog)).bottom).toBeLessThanOrEqual(height - MARGIN);
}

/** Shows `count` agents, each with `processes`, in place of the mock's samples (`resources`). */
const shown = (page: Page, count: number, processes = 4) =>
  page.evaluate(
    async ([count, processes]) => {
      const store = "/src/store.ts";
      const { useHive } = await import(/* @vite-ignore */ store);
      const terminals = Array.from({ length: count }, (_, i) => ({
        id: 100 + i,
        cwd: "/home/user/projects/shop",
        worktree: null,
        opener: null,
        agent: { id: `agent-${i}`, title: `Agent ${i}` },
        cpu: 120,
        memory: 1e9,
        processes: Array.from({ length: processes }, (_, p) => ({
          pid: 1000 * i + p,
          started: 1,
          name: `process ${i}-${p}`,
          cpu: 10,
          memory: 1e8,
        })),
        more: 0,
      }));
      const sent = { available: true, memory: "footprint", terminals, left: [], left_more: 0 };
      useHive.setState((s: { resources: object }) => ({ resources: { ...s.resources, sent } }));
    },
    [count, processes] as const,
  );

/**
 * Stops the mock's samples the moment one arrives: the next is not taken until 500 ms later at
 * least, so none is on its way to put the mock's own terminals back (none here) under a click.
 */
const lastSample = (page: Page) =>
  page.evaluate(async () => {
    const [store, from] = ["/src/store.ts", "/src/transport/index.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { transport } = await import(/* @vite-ignore */ from);
    await new Promise<void>((resolve) => {
      const sent = () => useHive.getState().resources.sent;
      const before = sent();
      const unsubscribe = useHive.subscribe(() => {
        if (sent() === before) return;
        unsubscribe();
        resolve(transport.unwatchResources(null));
      });
    });
  });

/** The CPU and memory dialog, its list as the mock last sent it. */
async function resources(page: Page) {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.getByRole("button", { name: "fix-login", exact: true })).toBeVisible();
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("cpu and memory");
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "CPU and memory" });
  await expect(dialog.getByRole("table").first()).toBeVisible();
  await lastSample(page);
  return dialog;
}

for (const { width, height } of [
  { width: 1440, height: 1000 },
  { width: 640, height: 500 },
]) {
  test.describe(`${width} × ${height}`, () => {
    test.use({ viewport: { width, height } });

    test("CPU and memory keeps its top as rows unfold, fold, come and go", async ({ page }) => {
      const dialog = await resources(page);
      await shown(page, 3);
      await fonts(page);
      const before = await box(dialog);
      expect(before.top).toBe(TOP);
      const rows = dialog.locator(".terminal-use button");
      const body = dialog.locator(".dialog-body");

      const unfolding = await tops(dialog, async () => {
        for (let i = 0; i < 3; i++) {
          await rows.nth(i).click();
          // What it unfolded to is in view.
          await expect(dialog.getByText(`process ${i}-3`)).toBeInViewport({ ratio: 1 });
          await expect(rows.nth(i)).toBeInViewport({ ratio: 1 });
          await whole(page, dialog);
        }
      });
      expect(unfolding).toEqual([TOP]);
      const unfolded = await box(dialog);
      if (height === 1000) expect(unfolded.height).toBeGreaterThan(before.height);
      else expect(unfolded.height).toBeGreaterThanOrEqual(before.height);

      // The window made lower, then as it was, with every row unfolded.
      const resizing = await tops(dialog, async () => {
        await page.setViewportSize({ width, height: height - 100 });
        await expect.poll(async () => (await box(dialog)).bottom).toBeLessThan(height - 100);
        await whole(page, dialog);
        await page.setViewportSize({ width, height });
      });
      expect(resizing).toEqual([TOP]);
      expect(await box(dialog)).toEqual(unfolded);

      // Terminals that come, more than the window holds, and go.
      expect(await tops(dialog, () => shown(page, 20))).toEqual([TOP]);
      expect((await box(dialog)).bottom).toBe(height - MARGIN);
      expect(await body.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
      await whole(page, dialog);
      // The last one of a list that scrolls, unfolded: in view too.
      await rows.last().click();
      await expect(dialog.getByText("process 19-3")).toBeInViewport({ ratio: 1 });
      await rows.last().click();
      expect(await tops(dialog, () => shown(page, 3))).toEqual([TOP]);

      // Folded again, it is as it opened.
      const folding = await tops(dialog, async () => {
        for (let i = 0; i < 3; i++) await rows.nth(i).click();
      });
      expect(folding).toEqual([TOP]);
      await asOpened(dialog, before);
    });

    test("one with more processes than the window holds shows its name first", async ({ page }) => {
      const dialog = await resources(page);
      await shown(page, 6, 60);
      const last = dialog.locator(".terminal-use button").last();
      await last.click();
      await expect(last).toBeInViewport({ ratio: 1 });
      await expect(dialog.getByText("process 5-0")).toBeInViewport({ ratio: 1 });
      expect((await box(dialog)).top).toBe(TOP);
      // A sample leaves the list where it was scrolled to.
      const body = dialog.locator(".dialog-body");
      const at = await body.evaluate((el) => {
        el.scrollTop = 0;
        return el.scrollTop;
      });
      await shown(page, 6, 60);
      expect(await body.evaluate((el) => el.scrollTop)).toBe(at);
    });

    test("Usage history keeps its top as its projects unfold and fold", async ({ page }) => {
      await page.goto("/");
      await page.locator(".session-usage").click();
      const dialog = page.getByRole("dialog", { name: "Usage history" });
      await expect(dialog.getByRole("table")).toBeVisible();
      await expect(dialog.getByRole("progressbar")).toHaveCount(0);
      await fonts(page);
      const before = await box(dialog);
      expect(before.top).toBe(TOP);
      const projects = dialog.locator(".usage-project button");
      const count = await projects.count();
      expect(count).toBeGreaterThan(0);
      const unfolding = await tops(dialog, async () => {
        for (let i = 0; i < count; i++) {
          await projects.nth(i).click();
          await expect(projects.nth(i)).toBeInViewport({ ratio: 1 });
          const rows = dialog.locator(".usage-table tbody").nth(i).locator("tr");
          await expect(rows.nth(1)).toBeInViewport({ ratio: 1 });
          await whole(page, dialog);
        }
      });
      expect(unfolding).toEqual([TOP]);
      const folding = await tops(dialog, async () => {
        for (let i = 0; i < count; i++) await projects.nth(i).click();
      });
      expect(folding).toEqual([TOP]);
      await asOpened(dialog, before);
    });
  });
}

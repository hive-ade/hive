import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

const SMALL = { from: "src/orders/small.ts", to: "src/orders/smallSteps.ts" };
const LONG = { from: "src/orders/long.ts", to: "src/orders/longSteps.ts" };

// 37.16: the blocks of lines that moved, in the diff.

const CART = "src/checkout/cart.ts";
const TOTALS = "src/checkout/totals.ts";
const FAR = "src/checkout/pricing/regional/adjustments/calculateRegionalShippingAdjustments.ts";

/** Opens the diff of feat-checkout's cart.ts, blocks of it moved elsewhere (`?mock=moved`). */
async function openCart(page: Page) {
  await page.goto("/?mock=moved");
  const projects = page.getByRole("navigation", { name: "Projects" });
  await projects.getByRole("button", { name: "feat-checkout" }).click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  for (const row of [/^src/, /^checkout/, /cart\.ts/]) {
    await panel.getByRole("treeitem", { name: row }).click();
  }
  const file = page.getByRole("region", { name: CART });
  await expect(file.locator(".cm-movedLabel").first()).toBeVisible();
  return { panel, file, files: panel.getByRole("tree", { name: "Files" }) };
}

const label = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/** The background of the first line `selector` finds, as computed. */
const tint = (page: Page, selector: string) =>
  page
    .locator(selector)
    .first()
    .evaluate((row) => {
      const style = getComputedStyle(row);
      return style.backgroundImage === "none" ? style.backgroundColor : style.backgroundImage;
    });

for (const theme of ["hive-dark", "hive-light"]) {
  test(`diff: a moved block says where its other end is and goes there (${theme})`, async ({
    page,
  }) => {
    const { panel, file, files } = await openCart(page);
    await pickTheme(page, theme);
    const labels = file.locator(".cm-movedLabel");
    // Each counts the lines marked under it: the diff pairs the `}` of `total`'s loop with the one
    // of `count`, now as far in, so it is a line of neither block.
    await expect(labels).toHaveText([
      "Moved to line 8 · 3 lines, spacing changed",
      `Moved to ${TOTALS}:3 · 6 lines`,
      "Moved from line 5 · 2 lines, spacing changed",
      `Moved to ${FAR}:3 · 5 lines`,
    ]);
    // The lines that moved have a tint of their own; the rest of the diff keeps its colours.
    await expect(file.locator(".cm-deletedLine.cm-movedLine")).toHaveCount(14);
    await expect(file.locator(".cm-changedLine.cm-movedLine")).toHaveCount(2);
    const moved = await tint(page, ".cm-changedLine.cm-movedLine");
    expect(moved).not.toBe(await tint(page, ".cm-changedLine:not(.cm-movedLine)"));
    // The removed ones too, over their chunk's red: the pane's own colour under the grey.
    const pane = await page
      .locator(".cm-editor")
      .first()
      .evaluate((e) => {
        const probe = document.createElement("i");
        probe.style.color = "var(--pane)";
        e.append(probe);
        const color = getComputedStyle(probe).color;
        probe.remove();
        return color;
      });
    const under = file.locator(".cm-deletedLine.cm-movedLine").first();
    await expect(under).toHaveCSS("background-color", pane);
    await expect(under).toHaveCSS("background-image", /linear-gradient.*linear-gradient/);
    // The edge of a removed block is beside its code, which stays in line with the rest's.
    const chunk = file.locator(".cm-deletedChunk").first();
    const starts = (selector: string) =>
      chunk
        .locator(selector)
        .first()
        .evaluate((row) => {
          const range = document.createRange();
          range.selectNodeContents(row);
          return [row.getBoundingClientRect().x, range.getBoundingClientRect().x].map(Math.round);
        });
    const [edge = 0, code = 0] = await starts(".cm-movedLine");
    expect(code - edge).toBeGreaterThan(2);
    expect(code).toBe((await starts(".cm-deletedLine:not(.cm-movedLine)"))[1]);
    // Nothing is hidden: it counts as added and removed as before.
    await expect(file.locator(".file-view-bar")).toContainText("+6−18");
    await expect(file.locator(".cm-deletedLine")).toHaveCount(18);
    await expectNoAxeViolations(page, [".cm-movedLabel", ".cm-movedLine"]);
    await page.screenshot({ path: `target/e2e/moved-${theme}.png` });

    // By the mouse: the other file's diff, at the block, its row the active one.
    await label(page, `Moved to ${TOTALS}:3 · 6 lines`).click();
    const totals = page.getByRole("region", { name: TOTALS });
    const selected = () => page.evaluate(() => getSelection()?.toString());
    await expect.poll(selected).toBe("export function total(items: Item[]): number {");
    const active = files.locator(`[id="${await files.getAttribute("aria-activedescendant")}"]`);
    await expect(active).toHaveText(/^totals\.ts/);
    await page.screenshot({ path: `target/e2e/moved-to-${theme}.png` });

    // And back by the keyboard alone: the label is the next stop from the text.
    const back = label(page, `Moved from ${CART}:9 · 7 lines`);
    await expect(back).toBeVisible();
    await expect(totals.locator(".cm-content")).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(back).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(file.locator(".cm-content")).toBeFocused();
    await expect(file.locator(".cm-deletedLine", { hasText: "function total" })).toBeInViewport();
    await expect(panel.getByRole("treeitem", { name: /cart\.ts/ })).toBeVisible();
  });
}

test("diff: moved lines keep their grey in the colour-blind palette", async ({ page }) => {
  const { file } = await openCart(page);
  const before = await tint(page, ".cm-changedLine.cm-movedLine");
  const added = await tint(page, ".cm-changedLine:not(.cm-movedLine)");
  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Appearance" }).click();
  await settings.getByRole("button", { name: "Color-blind" }).click();
  await page.keyboard.press("Escape");
  await expect(file).toBeVisible();
  await expect.poll(() => tint(page, ".cm-changedLine:not(.cm-movedLine)")).not.toBe(added);
  expect(await tint(page, ".cm-changedLine.cm-movedLine")).toBe(before);
  await page.screenshot({ path: "target/e2e/moved-colorblind.png" });
});

test("diff: a long path gives way in a narrow pane, its file's name last", async ({ page }) => {
  await openCart(page);
  // The side panels at their narrowest, as the widths kept between runs give them.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState({ panelWidth: 280, sidebarWidth: 180 });
  });
  await page.setViewportSize({ width: 640, height: 500 });
  const far = page.locator(".cm-movedLink", { hasText: "calculateRegional" });
  await far.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "target/e2e/moved-narrow.png" });
  const [button, pane] = await Promise.all([
    far.boundingBox(),
    page.locator(".code-view .cm-scroller").boundingBox(),
  ]);
  if (!button || !pane) throw new Error("not laid out");
  expect(button.x + button.width).toBeLessThanOrEqual(pane.x + pane.width);
  await expect(far.locator(".cm-movedAt")).toBeInViewport();
});

/** Opens the diff of `path` of fix-login, whose big files were split (`?mock=moved`). */
async function openSplit(page: Page, path: string) {
  await page.goto("/?mock=moved");
  await page.getByRole("navigation", { name: "Projects" }).getByText("fix-login").click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  for (const row of [/^src/, /^orders/, path === SMALL.to ? /smallSteps\.ts/ : /longSteps\.ts/]) {
    await panel.getByRole("treeitem", { name: row }).click();
  }
  await expect(page.locator(".cm-movedLabel").first()).toBeVisible();
}

/** How many rows the removed line with `text` is from the middle of what shows of the diff. */
const offMiddle = (page: Page, text: string) =>
  page.evaluate((text) => {
    const scroller = document.querySelector(".code-view .cm-scroller");
    const rows = [...document.querySelectorAll(".cm-deletedLine")];
    const row = rows.find((r) => r.textContent?.startsWith(text))?.getBoundingClientRect();
    const box = scroller?.getBoundingClientRect();
    if (!row || !box) return Number.POSITIVE_INFINITY;
    return Math.abs(row.top + row.bottom - box.top - box.bottom) / 2 / row.height;
  }, text);

/** Clicks the label over the text's line `n` of the diff, scrolled to. */
async function follow(page: Page, n: number, name: string) {
  await page.evaluate(async (n) => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const { worktree, path } = useHive.getState().openFile;
    useHive.setState({ gotoLine: { worktree, path, line: n } });
  }, n);
  await label(page, name).click();
}

test("diff: each of thirty blocks of one removed chunk is gone to in the middle", async ({
  page,
}) => {
  await openSplit(page, SMALL.to);
  // In reverse there: nine lines each, a blank one between them.
  for (const step of [30, 15]) {
    const line = (30 - step) * 9 + 1;
    await follow(page, line, `Moved from ${SMALL.from}:${(step - 1) * 9 + 1} · 8 lines`);
    await expect(page.locator(".cm-deletedChunk .cm-movedLabel")).toHaveCount(30);
    // The last has not a half view under it.
    const text = `export function small${step}(`;
    await expect(page.locator(".cm-deletedLine", { hasText: text })).toBeInViewport();
    if (step === 15) await expect.poll(() => offMiddle(page, text)).toBeLessThan(6);
    await page.screenshot({ path: `target/e2e/moved-split-${step}.png` });
    // And back, from its own label, to where it was.
    await label(page, `Moved to ${SMALL.to}:${line} · 8 lines`).click();
    await expect(page.locator(".cm-line", { hasText: text })).toBeInViewport();
  }
});

test("diff: a removed line that a long chunk leaves out is opened and gone to", async ({
  page,
}) => {
  await openSplit(page, LONG.to);
  const opener = page.locator(".cm-deletedChunk .cm-collapsedLines");
  for (const [i, step, open] of [
    [0, 350, false],
    [2, 40, false],
    [1, 200, true],
  ] as const) {
    await follow(page, i * 9 + 1, `Moved from ${LONG.from}:${(step - 1) * 9 + 1} · 8 lines`);
    const text = `export function long${step}(`;
    await expect.poll(() => offMiddle(page, text)).toBeLessThan(6);
    await expect(opener).toHaveCount(open ? 0 : 1);
    const back = `Moved to ${LONG.to}:${i * 9 + 1} · 8 lines`;
    await expect(label(page, back)).toBeInViewport();
    await page.screenshot({ path: `target/e2e/moved-long-${step}.png` });
    await label(page, back).click();
    await expect(page.locator(".cm-line", { hasText: text })).toBeInViewport();
  }
});

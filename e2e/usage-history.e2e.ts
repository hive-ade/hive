import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 37.10: the usage history, from the usage ring, against the mock's service.

const dialog = (page: Page) => page.getByRole("dialog", { name: "Usage history" });

/** No text of the dialog lies outside it, nor over another cell of its table. */
const overflows = (page: Page) =>
  dialog(page).evaluate((el) => {
    const box = el.getBoundingClientRect();
    const body = el.querySelector(".usage-body") as Element;
    const cells = [...el.querySelectorAll(".usage-table :is(th, td), .usage-choices button")];
    const spills = cells.filter(
      (cell) =>
        cell.scrollWidth > cell.clientWidth + 1 || cell.scrollHeight > cell.clientHeight + 1,
    );
    return {
      wide: body.scrollWidth > body.clientWidth,
      out: box.right > innerWidth || box.bottom > innerHeight || box.top < 0,
      spills: spills.map((cell) => cell.textContent),
    };
  });
const FITS = { wide: false, out: false, spills: [] };

for (const theme of ["hive-dark", "hive-light"]) {
  test(`usage history: days, figures and projects in ${theme} (37.10)`, async ({ page }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    await page.locator(".session-usage").click();
    const usage = dialog(page);
    await expect(usage.getByRole("button", { name: "30 days" })).toBeFocused();
    const bars = usage.getByRole("slider", { name: "Total by day" });
    await expect(bars.locator("> span")).toHaveCount(30);
    // Unfolded from the keyboard: its models, its worktrees, the removed one said.
    const project = usage.getByRole("button", { name: "shop" });
    await project.focus();
    await project.press("Enter");
    await expect(usage.getByRole("rowheader", { name: /old-spike\s*removed/ })).toBeVisible();
    await expect.poll(() => overflows(page)).toEqual(FITS);
    await expectNoAxeViolations(page, [".dialog.usage"]);
    await page.screenshot({ path: `target/e2e/usage-history-${theme}.png` });

    // The day under the pointer, and by the keys.
    const day = bars.locator("> span").nth(3);
    await day.hover();
    await expect(bars).toHaveAttribute("aria-valuenow", "3");
    const box = await bars.boundingBox();
    if (!box) throw new Error("no layout");
    await bars.focus();
    await page.keyboard.press("End");
    await expect(bars).toHaveAttribute("aria-valuenow", "29");
    // Its columns are right-aligned, one under the other.
    const rights = await usage
      .locator("tbody td:nth-child(2) > span")
      .evaluateAll((all) => [...new Set(all.map((e) => e.getBoundingClientRect().right))]);
    expect(rights).toHaveLength(1);

    await usage.getByRole("button", { name: "90 days" }).click();
    await expect(usage.locator(".usage-bars > span")).toHaveCount(90);
    // The days before the logs there were are not known, and drawn so.
    const unknown = usage.locator(".usage-bars > span[data-unknown]");
    expect(await unknown.count()).toBeGreaterThan(50);
    await expect(unknown.first()).toHaveCSS("background-image", /repeating-linear-gradient/);
    await expect(usage.getByText(/so the hatched days are not known/)).toBeVisible();
    await expect.poll(() => overflows(page)).toEqual(FITS);
    await expectNoAxeViolations(page, [".dialog.usage"]);
    await page.screenshot({ path: `target/e2e/usage-history-90-${theme}.png` });
    await usage.getByRole("button", { name: /^Output/ }).click();
    await expect(usage.getByRole("slider", { name: "Output by day" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(usage).toHaveCount(0);
  });
}

test("usage history: the smallest window, with long names and many projects (37.10)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 640, height: 500 });
  await page.goto("/");
  await page.locator(".session-usage").click();
  const usage = dialog(page);
  await expect(usage.getByRole("table")).toBeVisible();
  await page.evaluate(async () => {
    const [store, reduce] = ["/src/store.ts", "/src/reduce.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { apply } = await import(/* @vite-ignore */ reduce);
    // The mock answers one opening several times (half counted, then whole), each from a timer set
    // on opening. This one is set after them, so it ends after them: none replaces what follows.
    await new Promise((done) => setTimeout(done, 0));
    const shown = useHive.getState().usageHistory;
    const long = "a-very-long-name-with-no-place-to-break".repeat(4);
    const [first] = shown.projects;
    const worktree = { ...first.worktrees[0], name: long, removed: true };
    const models = [{ model: long, tokens: first.tokens }];
    const many = Array.from({ length: 60 }, (_, i) => ({
      ...first,
      id: `/p${i}`,
      name: i ? `project-${i}` : long,
      models,
      worktrees: [worktree],
    }));
    apply({
      type: "usage_history",
      ...shown,
      account: "Wide name ".repeat(7).slice(0, 64),
      accounts: 2,
      projects: many,
      counting: { done: 30, total: 100 },
      error: `Cannot read /${long}: Permission denied (os error 13)`,
    });
  });
  await expect(usage.getByRole("progressbar")).toBeVisible();
  await usage
    .getByRole("button", { name: /^a-very-long/ })
    .last()
    .click();
  await expect.poll(() => overflows(page)).toEqual(FITS);
  await page.screenshot({ path: "target/e2e/usage-history-small.png" });
  // The foot stays in view, and the last project is reached by scrolling.
  await expect(usage.getByRole("button", { name: "Close" })).toBeInViewport({ ratio: 1 });
  await usage.getByRole("button", { name: "project-59" }).scrollIntoViewIfNeeded();
  await expect(usage.getByRole("button", { name: "project-59" })).toBeInViewport();
  await expect(usage.getByRole("columnheader", { name: "Input" })).toBeInViewport();
  await page.screenshot({ path: "target/e2e/usage-history-many.png" });
});

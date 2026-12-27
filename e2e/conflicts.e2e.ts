import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 37.11: the conflict radar's quiet mark on a worktree's row, and the list it opens, on the mock.

const MARK =
  "Conflicts with main: 1 file (before the last change), feat-checkout: 2 files. Changed by both, too large to compare, with feat-checkout: 1 file";
const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const list = (page: Page) => page.getByRole("dialog", { name: "Conflicts of fix-login" });

test("the mark opens the list by keyboard, and a file opens in the worktree", async ({ page }) => {
  await page.goto("/?mock=conflicts");
  const mark = tree(page).getByRole("button", { name: MARK });
  await expect(mark).toBeVisible();
  // Quiet: no toast, no alert.
  await expect(page.getByRole("alert")).toHaveCount(0);
  await mark.focus();
  await page.keyboard.press("Enter");
  await expect(list(page).getByRole("group", { name: /^With main: 1 file/ })).toBeVisible();
  await expect(list(page).getByRole("group", { name: /^Changed by both/ })).toBeVisible();
  const field = list(page).getByRole("combobox", { name: "Filter files" });
  await expect(field).toBeFocused();
  await page.keyboard.press("Escape");
  // Out of the page, not only hidden: its `close` event comes some milliseconds after the focus is
  // back, and would close the next one.
  await expect(page.locator("dialog.picker")).toHaveCount(0);
  await expect(mark).toBeFocused();
  await page.keyboard.press("Enter");
  await field.fill("session");
  await expect(list(page).getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(list(page)).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "session.ts" })).toBeVisible();
});

test("a worktree only not compared has no mark, and its row says why", async ({ page }) => {
  await page.goto("/?mock=conflicts");
  await tree(page).getByRole("button", { name: MARK }).waitFor();
  await page.evaluate(async () => {
    const url = "/src/reduce.ts";
    const { apply } = await import(/* @vite-ignore */ url);
    const shop = "/home/user/projects/shop";
    const path = `${shop}/.claude/worktrees/fix-login`;
    const unchecked = [{ why: "git", others: 2 }];
    apply({ type: "conflicts", project: shop, worktrees: [{ path, with: [], unchecked }] });
  });
  await expect(tree(page).getByRole("button", { name: /^Conflicts with/ })).toHaveCount(0);
  const row = tree(page).locator(".worktree", { hasText: "fix-login" }).first();
  await expect(row).toHaveAttribute(
    "title",
    /Not compared with 2 other worktrees: git is older than 2\.38$/,
  );
});

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the mark and the list read well in ${theme}`, async ({ page }) => {
    await page.goto("/?mock=conflicts");
    await pickTheme(page, theme);
    await expectNoAxeViolations(page, [".conflict-mark"]);
    await tree(page).getByRole("button", { name: MARK }).click();
    await expect(list(page).getByRole("option")).toHaveCount(4);
    await expectNoAxeViolations(page, ["dialog.picker"]);
  });
}

test("long names give way at 640 × 500, and nothing scrolls sideways", async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 500 });
  await page.goto("/?mock=conflicts");
  await tree(page).getByRole("button", { name: MARK }).waitFor();
  await page.evaluate(async () => {
    const url = "/src/reduce.ts";
    const { apply } = await import(/* @vite-ignore */ url);
    const long = "a-name-with-no-space-to-break-at".repeat(8);
    const files = Array.from({ length: 60 }, (_, i) => `${long}/${i}/${long}.ts`);
    apply({
      type: "conflicts",
      project: "/home/user/projects/shop",
      worktrees: [
        {
          path: "/home/user/projects/shop/.claude/worktrees/fix-login",
          with: [{ worktree: null, name: long, files, absent: files.slice(0, 30) }],
          large: [{ worktree: null, name: long, files: files.slice(0, 2) }],
          unchecked: [{ why: "failed", others: 3 }],
        },
      ],
    });
  });
  const mark = tree(page).getByRole("button", { name: /^Conflicts with a-name/ });
  await mark.click();
  const dialog = list(page);
  await expect(dialog.getByRole("status")).toHaveText(
    "Not compared with 3 other worktrees: git failed or took too long",
  );
  const box = await dialog.boundingBox();
  expect(box && box.x >= 0 && box.x + box.width <= 640 && box.y + box.height <= 500).toBe(true);
  // Each heading and row stays one line, inside the list.
  const wide = await dialog
    .locator(".picker-list")
    .evaluate((el) => el.scrollWidth - el.clientWidth);
  expect(wide).toBe(0);
  const heights = await dialog
    .getByRole("option")
    .evaluateAll((rows) => [...new Set(rows.map((r) => r.getBoundingClientRect().height))]);
  expect(heights).toHaveLength(1);
});

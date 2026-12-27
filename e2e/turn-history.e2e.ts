import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 37.13: a worktree's turns, on the mock transport (its turns are fixed data, its restores change
// the fake changes): compared with, restored after a list of what changes, and undone.

const panelOf = (page: Page) => page.getByRole("complementary", { name: "Side panel" });

async function openDiff(page: Page, worktree: string) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: worktree }).click();
  await panelOf(page)
    .getByRole("tablist", { name: "Panel" })
    .getByRole("tab", { name: "Diff" })
    .click();
}

/** Opens the changed files' folders. */
async function unfold(files: Locator) {
  await files.getByRole("treeitem", { name: /^src/ }).first().click();
  const auth = files.getByRole("treeitem", { name: /^auth/ });
  if ((await auth.count()) > 0) await auth.click();
}

/** "Turn history…" of the base menu. */
async function openHistory(page: Page) {
  await panelOf(page).getByRole("combobox", { name: "Compare with" }).click();
  await page.getByRole("option", { name: "Turn history…" }).click();
  const picker = page.getByRole("dialog", { name: "Turn history" });
  await expect(picker).toBeVisible();
  return picker;
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`a turn is compared with, restored by the keyboard and undone (${theme})`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    await openDiff(page, "fix-login");
    const panel = panelOf(page);
    const picker = await openHistory(page);
    await expect(picker.locator(".turn-row .picker-name")).toHaveText([
      "Keep the original URL when the login redirects",
      "No prompt told",
      /^Rename the session store/,
      "Look at the flaky test",
    ]);
    // A long prompt is cut to its row, which stays inside the dialog.
    const cut = await picker
      .locator(".turn-row")
      .evaluateAll((rows) => rows.every((r) => r.scrollWidth <= r.clientWidth));
    expect(cut).toBe(true);
    await expectNoAxeViolations(page, [".turn-history"]);
    await page.screenshot({ path: `target/e2e/turn-history-${theme}.png` });
    await picker.getByRole("combobox", { name: "Filter turns" }).fill("original url");
    await page.keyboard.press("Enter");
    await expect(picker).toBeHidden();
    const base = panel.getByRole("combobox", { name: "Compare with" });
    await expect(base).toHaveText(/^Since \w+ \d\d:\d\d, fix login redirect$/);
    const files = panel.getByRole("tree", { name: "Files" });
    await unfold(files);
    await expect(files.getByRole("treeitem", { name: /session\.ts/ })).toBeVisible();

    await panel.getByRole("button", { name: "Restore…" }).click();
    const dialog = page.getByRole("dialog", { name: /^Restore the worktree\?/ });
    await expect(dialog.getByRole("region", { name: "Written over" })).toContainText(
      "src/auth/session.ts",
    );
    await expect(dialog.getByRole("region", { name: "Left as they are" })).toContainText(
      "assets/hero.psd",
    );
    await expect(dialog.getByRole("status")).toHaveText(
      "This changes 1 file, and 2 that differ or may differ stay:",
    );
    await expect(dialog.getByRole("button", { name: /^Cancel/ })).toBeFocused();
    await expectNoAxeViolations(page, [".restore"]);
    await page.screenshot({ path: `target/e2e/restore-${theme}.png` });
    // Destructive: Enter on Cancel cancels.
    await page.keyboard.press("Enter");
    await expect(dialog).toBeHidden();
    await panel.getByRole("button", { name: "Restore…" }).click();
    // WebKit's Tab passes over buttons, as macOS has it by default.
    const go = dialog.getByRole("button", { name: /^Restore 1 file/ });
    await expect(go).toBeEnabled();
    await go.focus();
    await page.keyboard.press("Enter");
    await expect(dialog).toBeHidden();
    const messages = page.getByRole("status", { name: "Messages" });
    await expect(messages).toContainText("Restored 1 file");
    await expect(files.getByRole("treeitem", { name: /session\.ts/ })).toHaveCount(0);
    await page.screenshot({ path: `target/e2e/restored-${theme}.png` });
    await messages.getByRole("button", { name: "Undo" }).click();
    await expect(messages).toContainText("Undid the restore of 1 file");
    await expect(files.getByRole("treeitem", { name: /session\.ts/ })).toBeVisible();
    // What the restore replaced is in the history too.
    const again = await openHistory(page);
    await expect(again.locator(".picker-heading")).toHaveText(["Turns", "Before a restore"]);
  });
}

test("one file goes back from its menu, also in the smallest window", async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 500 });
  await page.addInitScript(() =>
    localStorage.setItem("hive.widths", JSON.stringify({ panelWidth: 1 })),
  );
  await page.goto("/");
  const collapsed = page.getByRole("navigation", { name: "Projects" });
  await expect(collapsed).toBeVisible();
  await openDiff(page, "fix-login");
  const picker = await openHistory(page);
  await page.screenshot({ path: "target/e2e/turn-history-small.png" });
  await picker.getByRole("option").first().click();
  const files = panelOf(page).getByRole("tree", { name: "Files" });
  await unfold(files);
  // The row of the two buttons stays inside the narrow panel.
  const row = panelOf(page).locator(".files-seen");
  await expect(row.getByRole("button", { name: "Restore…" })).toBeVisible();
  expect(await row.evaluate((r) => r.scrollWidth <= r.clientWidth)).toBe(true);
  await page.screenshot({ path: "target/e2e/restore-panel-small.png" });
  await files.getByRole("treeitem", { name: /session\.ts/ }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Restore this file…" }).click();
  const dialog = page.getByRole("dialog", { name: /^Restore this file\?/ });
  const submit = dialog.getByRole("button", { name: /^Restore 1 file/ });
  await expect(submit).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: "target/e2e/restore-small.png" });
  await submit.click();
  await expect(page.getByRole("status", { name: "Messages" })).toContainText("Restored 1 file");
});

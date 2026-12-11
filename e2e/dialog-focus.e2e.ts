import { expect, type Page, test } from "@playwright/test";

// R32.4.1: a dialog that deletes opens with Cancel focused, and focuses it again when a refusal
// turns its button into "… anyway" (`--force`). Enter, then Enter again, deletes nothing.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const row = (page: Page, name: string) =>
  tree(page).locator(".tree-row.worktree", { hasText: name });

/** Presses Enter twice: the first closes the dialog, the second lands outside it. */
async function enterTwice(page: Page, dialog: ReturnType<Page["getByRole"]>) {
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await page.keyboard.press("Enter");
}

test("Delete worktree opens on Cancel, and goes back to it on Delete anyway", async ({ page }) => {
  await page.goto("/");
  // The fake service's fix-login has uncommitted changes, so a plain delete is refused.
  const open = async () => {
    await tree(page)
      .getByRole("button", { name: /^fix-login/ })
      .click({ button: "right" });
    await page.getByRole("menuitem", { name: "Delete…" }).click();
    return page.getByRole("dialog", { name: "Delete worktree" });
  };
  let dialog = await open();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await enterTwice(page, dialog);
  await expect(row(page, "fix-login")).toBeVisible();

  dialog = await open();
  await dialog.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(dialog.getByRole("alert")).toContainText("use --force to delete it");
  await expect(dialog.getByRole("button", { name: "Delete anyway" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await enterTwice(page, dialog);
  await expect(row(page, "fix-login")).toBeVisible();
});

test("Remove merged worktrees opens on Close", async ({ page }) => {
  await page.goto("/");
  // A new worktree with no terminal counts as merged and clean: one to remove.
  const api = tree(page).getByRole("button", { name: "api", exact: true });
  await api.click({ button: "right" });
  await page.getByRole("menuitem", { name: /^New worktree…/ }).click();
  const create = page.getByRole("dialog", { name: "New worktree" });
  await create.getByLabel("Worktree name").fill("done");
  await create.getByLabel("Open a terminal in the new worktree").uncheck();
  await create.getByRole("button", { name: "Create worktree" }).click();
  await expect(row(page, "done").locator(".health > span")).toHaveText(["merged"]);

  await api.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Remove merged worktrees…" }).click();
  const dialog = page.getByRole("dialog", { name: "Remove merged worktrees" });
  await expect(dialog.getByRole("button", { name: "Remove (1)" })).toBeEnabled();
  await expect(dialog.getByRole("button", { name: "Close", exact: true })).toBeFocused();
  await enterTwice(page, dialog);
  await expect(row(page, "done")).toBeVisible();
});

test("Discard review opens on Cancel, and goes back to it on Discard anyway", async ({ page }) => {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "main", exact: true }).first().click({
    button: "right",
  });
  await page.getByRole("menuitem", { name: "Review in a new worktree…" }).click();
  await page.getByRole("button", { name: "Create review" }).click();
  const review = tree(page).getByRole("button", { name: /^review-main/ });
  await expect(review).toBeVisible();
  // A terminal in the review: the fake service refuses a plain discard.
  await review.click({ button: "right" });
  await page.getByRole("menuitem", { name: "New terminal here" }).click();

  const open = async () => {
    await review.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Discard review…" }).click();
    return page.getByRole("dialog", { name: "Discard review" });
  };
  let dialog = await open();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await enterTwice(page, dialog);
  await expect(review).toBeVisible();

  dialog = await open();
  await dialog.getByRole("button", { name: "Discard", exact: true }).click();
  await expect(dialog.getByRole("alert")).toContainText("close its terminals first");
  await expect(dialog.getByRole("button", { name: "Discard anyway" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await enterTwice(page, dialog);
  await expect(review).toBeVisible();
});

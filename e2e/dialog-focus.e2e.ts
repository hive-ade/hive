import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// R32.4.1: a dialog that deletes opens with Cancel focused, and focuses it again when a refusal
// turns its button into "… anyway" (`--force`). Enter, then Enter again, deletes nothing. 32.18:
// Close Hive, Update Hive? and the plugin install dialog open on Cancel too; Enter closes
// them, nothing quit, restarted or installed. 32.8m: Uninstall opens on Cancel too.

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

  // The row has the focus again (38.16), where WebKit's right click leaves nothing with it.
  await expect(row(page, "fix-login").locator(".row-main")).toBeFocused();
  await row(page, "fix-login").locator(".row-main").click({ button: "right" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(row(page, "fix-login").locator(".row-main")).toBeFocused();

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

/** A working agent: the fake `claude` in a new terminal of main, then a prompt. */
async function workingAgent(page: Page) {
  await tree(page).getByRole("button", { name: "main", exact: true }).first().click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree(page).getByRole("img", { name: "idle" })).toHaveCount(1);
  await page.locator(".xterm").click();
  await page.keyboard.type("fix the login bug");
  await page.keyboard.press("Enter");
  await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(1);
}

// Outside Tauri a close that went through marks the page (`closeWindow` in window.ts).
const closed = (page: Page) =>
  page.evaluate(() => document.documentElement.dataset.closed !== undefined);

for (const theme of ["one-dark", "one-light"]) {
  test(`Close Hive opens on Cancel: Enter closes the dialog, not Hive, in ${theme} (32.18)`, async ({
    page,
  }) => {
    await page.goto("/");
    await workingAgent(page);
    await pickTheme(page, theme);
    // The close request the title bar's Close (or macOS's traffic light) sends.
    await page.evaluate(async () => {
      const url = "/src/window.ts";
      const { windowAction } = await import(/* @vite-ignore */ url);
      windowAction("close");
    });
    const dialog = page.getByRole("dialog", { name: "Close Hive?" });
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    await expectNoAxeViolations(page, ["dialog[open]"]);
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    expect(await closed(page)).toBe(false);
    await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(1);
  });

  test(`Update Hive? opens on Cancel: Enter restarts nothing, in ${theme} (32.18)`, async ({
    page,
  }) => {
    await page.goto("/?mock=update");
    await workingAgent(page);
    await pickTheme(page, theme);
    const update = page.getByRole("button", { name: "Restart to update to v9.9.9" });
    await update.click();
    const dialog = page.getByRole("dialog", { name: "Update Hive?" });
    await expect(dialog.getByRole("button", { name: "Update when they finish" })).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    await expectNoAxeViolations(page, ["dialog[open]"]);
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    // Not restarting: the button still offers the update.
    await expect(update).toBeEnabled();
    await expect(page.getByRole("button", { name: "Restarting…" })).toHaveCount(0);
  });

  test(`the plugin install dialog opens on Cancel: Enter installs nothing, in ${theme} (32.18)`, async ({
    page,
  }) => {
    await page.goto("/");
    await expect(tree(page)).toBeVisible();
    await page.keyboard.press(`${mod}+Comma`);
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Plugins" }).click();
    await pickTheme(page, theme);
    await settings.getByRole("button", { name: "Install from folder…" }).click();
    await settings.getByLabel("Plugin folder").fill("/home/mock/plugins/prisma");
    await settings.getByRole("button", { name: "Check…" }).click();
    const dialog = page.getByRole("dialog", { name: "Install prisma?" });
    await expect(dialog.getByRole("button", { name: "Install" })).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    await expectNoAxeViolations(page, [".plugin-install"]);
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(settings.getByRole("listitem", { name: "prisma" })).toHaveCount(0);
  });

  test(`Uninstall opens on Cancel: Enter uninstalls nothing, in ${theme} (32.8m)`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    // The app menu's "Uninstall Hive…", typed in a mock terminal. Its header's close button
    // came first in the dialog: Cancel is focused explicitly.
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await page.keyboard.type("menu uninstall");
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("dialog", { name: "Uninstall Hive?" });
    await expect(dialog.getByRole("button", { name: "Uninstall", exact: true })).toBeEnabled();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    await expectNoAxeViolations(page, [".uninstall"]);
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    expect(await closed(page)).toBe(false);
  });
}

// Windows' contrast themes drop every shadow, which the focus rings are (38.16). WebKit has none.
test("under forced colours the focus shows as an outline", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "forced colours are Chromium's (Windows' WebView2)");
  await page.emulateMedia({ forcedColors: "active" });
  await page.goto("/");
  const main = row(page, "fix-login").locator(".row-main");
  await main.focus();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Tab");
  await expect(main).toBeFocused();
  await expect(main).toHaveCSS("box-shadow", "none");
  await expect(main).toHaveCSS("outline-style", "solid");
  await expect(main).toHaveCSS("outline-width", "2px");

  // A dialog's button too, and a field.
  await page.keyboard.press(`${mod}+Shift+P`);
  await expect(page.getByRole("combobox", { name: /Search commands/ })).toHaveCSS(
    "outline-style",
    "solid",
  );
});

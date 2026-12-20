import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 33.18: quitting and an update's restart lose the editor's unsaved edits, so both questions
// name the files first; nothing is saved on the user's behalf. "Update when saved" waits for
// them: the countdown starts only once they are saved.

/** Opens README.md of `worktree` for editing and types into it: one file with unsaved edits. */
async function editReadme(page: Page, worktree = "fix-login") {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: worktree, exact: true }).first().click();
  const panel = page.getByRole("region", { name: "Files" });
  await panel.getByRole("treeitem", { name: "README.md" }).click();
  const view = page.getByRole("region", { name: "README.md" });
  await expect(view.locator(".cm-content")).toContainText("export const value = 1;");
  await view.locator(".cm-line").first().click();
  await page.keyboard.press(`${mod}+Home`);
  await page.keyboard.type("// mine\n");
  await expect(
    page.getByRole("button", { name: "Close file README.md (unsaved changes)" }),
  ).toBeVisible();
  return view;
}

/** Saves the file shown, and waits for its tab to say so. */
async function save(page: Page, view: ReturnType<Page["getByRole"]>) {
  await view.locator(".cm-line").first().click();
  await page.keyboard.press(`${mod}+s`);
  await expect(
    page.getByRole("button", { name: "Close file README.md (unsaved changes)" }),
  ).toBeHidden();
}

// Outside Tauri a close that went through marks the page (`closeWindow` in window.ts).
const closed = (page: Page) =>
  page.evaluate(() => document.documentElement.dataset.closed !== undefined);

/** The close request the title bar's Close (or macOS's traffic light) sends. */
async function requestClose(page: Page) {
  await page.evaluate(async () => {
    const url = "/src/window.ts";
    const { windowAction } = await import(/* @vite-ignore */ url);
    windowAction("close");
  });
}

test("closing with unsaved edits names the file; saved, Hive closes at once", async ({ page }) => {
  await page.goto("/");
  const view = await editReadme(page);
  await requestClose(page);
  const dialog = page.getByRole("dialog", { name: "Close Hive?" });
  await expect(dialog).toContainText(
    "Closing Hive loses the unsaved changes in 1 file; save it first to keep it:",
  );
  await expect(
    dialog.getByRole("list", { name: "Files with unsaved changes" }).getByRole("listitem"),
  ).toHaveText(["README.md"]);
  // No agent runs: the question is about the file only.
  await expect(dialog).not.toContainText("running");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await expectNoAxeViolations(page, ["dialog[open]"]);
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  expect(await closed(page)).toBe(false);

  await save(page, view);
  await requestClose(page);
  await expect(dialog).toHaveCount(0);
  expect(await closed(page)).toBe(true);
});

test("with the confirmation off the question is the files' alone; one path in two worktrees names each (33.19)", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.getByRole("button", { name: "fix-login" })).toBeVisible();
  // Settings → Agents: no question about running agents.
  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Agents", exact: true }).click();
  const confirm = settings.getByRole("checkbox", {
    name: "Confirm closing Hive with agents running",
  });
  await confirm.click();
  await expect(confirm).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);

  // An agent at work, and README.md edited in fix-login and in shop's main worktree.
  await tree.getByRole("button", { name: "fix-login" }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".xterm-helper-textarea").last()).toBeFocused();
  for (const line of ["claude", "fix the login bug"]) {
    await page.keyboard.type(line);
    await page.keyboard.press("Enter");
  }
  await expect(tree.locator(".state-icon[data-state=working]")).toHaveCount(1);
  await editReadme(page);
  await editReadme(page, "main");

  await requestClose(page);
  const dialog = page.getByRole("dialog", { name: "Close Hive?" });
  await expect(
    dialog.getByRole("list", { name: "Files with unsaved changes" }).getByRole("listitem"),
  ).toHaveText(["README.md · main", "README.md · fix-login"]);
  // The agent still runs, and the question does not speak of it.
  await expect(tree.locator(".state-icon[data-state=working]")).toHaveCount(1);
  await expect(dialog).not.toContainText("running");
  for (const theme of ["one-dark", "one-light"]) {
    await pickTheme(page, theme);
    await expectNoAxeViolations(page, ["dialog[open]"]);
  }
  await dialog.getByRole("button", { name: "Close Hive" }).click();
  expect(await closed(page)).toBe(true);
});

test("an update with unsaved edits waits for them to be saved, then counts down", async ({
  page,
}) => {
  // A countdown and a reload.
  test.slow();
  await page.goto("/?mock=update");
  const update = page.getByRole("button", { name: "Restart to update to v9.9.9" });
  await expect(update).toBeVisible();
  const view = await editReadme(page);
  await update.click();
  const dialog = page.getByRole("dialog", { name: "Update Hive?" });
  await expect(dialog).toContainText(
    "Updating restarts Hive, which loses the unsaved changes in 1 file; save it first to keep it:",
  );
  await expect(dialog.getByRole("listitem")).toHaveText(["README.md"]);
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await expectNoAxeViolations(page, ["dialog[open]"]);
  await dialog.getByRole("button", { name: "Update when saved" }).click();
  const waiting = page.getByRole("button", { name: "Updating when 1 file is saved" });
  await expect(waiting).toBeVisible();
  // Longer than the mock's whole countdown: no restart while the edits are unsaved.
  const notice = page.locator(".toast", { hasText: "Restarting to update to v9.9.9 in" });
  await page.waitForTimeout(2_500);
  await expect(notice).toHaveCount(0);
  await expect(waiting).toBeVisible();

  // The slot's dialog names the file too.
  await waiting.click();
  const waitingDialog = page.getByRole("dialog", { name: "Update Hive?" });
  await expect(waitingDialog).toContainText("once 1 file is saved.");
  await expect(waitingDialog.getByRole("listitem")).toHaveText(["README.md"]);
  await waitingDialog.getByRole("button", { name: "Close (Esc)" }).click();
  await expect(waitingDialog).toHaveCount(0);

  // Saved: the countdown starts, and the restart comes.
  await save(page, view);
  await expect(notice).toBeVisible();
  await expect(page.getByText("Hive updated to v9.9.9")).toBeVisible({ timeout: 10_000 });
});

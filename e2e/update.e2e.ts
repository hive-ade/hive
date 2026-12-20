import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 33.17 (T4, `docs/spike/smooth-update.md` §6): an update on the mock (`?mock=update`, version
// 9.9.9) from the check to the restart. The check downloads it with its progress in the title
// bar, the menu's Check for Updates… offers it again, a click with an agent working asks, and
// "Update when they finish" waits for the agent's turn, counts down with "Not now", and
// restarts: the mock reloads the page as 9.9.9, which says "Hive updated to v9.9.9".

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });

/** A terminal in shop's main worktree; `typed` lines go to it. */
async function terminal(page: Page) {
  await tree(page).getByRole("button", { name: "main", exact: true }).first().click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".xterm")).toBeVisible();
}

async function typed(page: Page, line: string) {
  await page.locator(".xterm").click();
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}

test("an update waits for an agent's turn, counts down, and restarts on the new version", async ({
  page,
}) => {
  // A whole update, with two countdowns and a reload: longer than one flow.
  test.slow();
  await page.goto("/?mock=update");
  // The check at start downloads it, its progress in the slot, then offers it.
  await expect(page.locator(".update-status")).toHaveText(/^Downloading v9\.9\.9…/);
  const update = page.getByRole("button", { name: "Restart to update to v9.9.9" });
  await expect(update).toBeVisible();

  // The menu's Check for Updates… offers the same one again, with no new download.
  await terminal(page);
  await typed(page, "menu check-updates");
  await expect(update).toBeVisible();
  await expect(page.locator(".update-status")).toHaveCount(0);

  // An agent at work: the click asks, its first answer waits for the agent.
  await typed(page, "claude");
  await expect(tree(page).getByRole("img", { name: "idle" })).toHaveCount(1);
  await typed(page, "fix the login bug");
  await expect(tree(page).getByRole("img", { name: "working" })).toHaveCount(1);
  await update.click();
  const dialog = page.getByRole("dialog", { name: "Update Hive?" });
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await expectNoAxeViolations(page, ["dialog[open]"]);
  await dialog.getByRole("button", { name: "Update when they finish" }).click();
  const waiting = page.getByRole("button", { name: "Updating when 1 agent finishes" });
  await expect(waiting).toBeVisible();

  // The turn ends: the countdown, in the slot and a notice; "Not now" offers the button again.
  await typed(page, "state waiting_you");
  const notice = page.locator(".toast", { hasText: "Restarting to update to v9.9.9 in" });
  await expect(notice).toBeVisible();
  await expect(page.getByRole("button", { name: /^Restarting to update in \d+ s$/ })).toBeVisible();
  await notice.getByRole("button", { name: "Not now" }).click();
  await expect(update).toBeVisible();
  await expect(notice).toHaveCount(0);

  // Again, and let it run out: Hive restarts on 9.9.9 and says so once.
  await update.click();
  await dialog.getByRole("button", { name: "Update when they finish" }).click();
  await expect(notice).toBeVisible();
  await expect(page.getByText("Hive updated to v9.9.9")).toBeVisible({ timeout: 10_000 });
  await expect(update).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Updating when|^Restarting/ })).toHaveCount(0);
});

test("with no agent at risk the button restarts at once", async ({ page }) => {
  await page.goto("/?mock=update");
  const update = page.getByRole("button", { name: "Restart to update to v9.9.9" });
  await update.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByText("Hive updated to v9.9.9")).toBeVisible({ timeout: 10_000 });
});

/** Shows the app side's `message` as if it came, through the page's own reducer. */
async function shown(page: Page, message: object) {
  await page.evaluate(async (message) => {
    const url = "/src/reduce.ts";
    const { apply } = await import(/* @vite-ignore */ url);
    apply(message);
  }, message);
}

for (const theme of ["one-dark", "one-light"]) {
  test(`the update's button, download, wait and countdown read clearly in ${theme} (WCAG AA)`, async ({
    page,
  }) => {
    await page.goto("/?mock=update");
    await expect(page.getByRole("button", { name: "Restart to update to v9.9.9" })).toBeVisible();
    await pickTheme(page, theme);
    // Filled with the primary's colours (33.19): AA at rest and under the pointer.
    const button = page.getByRole("button", { name: "Restart to update to v9.9.9" });
    await expectNoAxeViolations(page, [".update-button"]);
    await button.hover();
    await expectNoAxeViolations(page, [".update-button"]);
    await page.mouse.move(600, 500);
    const version = "9.9.9";
    await shown(page, { type: "update_downloading", version, percent: 42 });
    await expect(page.locator(".update-status")).toHaveText("Downloading v9.9.9… 42%");
    await expectNoAxeViolations(page, [".update-status"]);
    await shown(page, { type: "update_waiting", version, agents: 2, unsaved: 0, seconds: null });
    const slot = page.getByRole("button", { name: "Updating when 2 agents finish" });
    await expect(slot).toBeVisible();
    await expectNoAxeViolations(page, [".update-button"]);
    await shown(page, { type: "update_waiting", version, agents: 0, unsaved: 0, seconds: 5 });
    const notice = page.locator('.toast[data-kind="update"]');
    await expect(notice.getByRole("button", { name: "Not now" })).toBeVisible();
    await expectNoAxeViolations(page, [".update-button", '.toast[data-kind="update"]']);
  });
}

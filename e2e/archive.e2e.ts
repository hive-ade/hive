import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// Archived worktrees (38.13) against the fake service: what is not kept is named before the user
// confirms, the archive is listed with its size, comes back with `claude --resume` typed and never
// sent, and is deleted only once asked. "Remove merged worktrees…" says what each takes on disk.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const row = (page: Page, name: string) =>
  tree(page).locator(".tree-row.worktree", { hasText: name });

async function menuItem(page: Page, on: string, item: string) {
  await tree(page).getByRole("button", { name: on, exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: item }).click();
}

/** The dialog's own box never needs a sideways scroll, and stays in the window. */
async function fits(page: Page, name: string) {
  const dialog = page.getByRole("dialog", { name });
  const box = await dialog.boundingBox();
  const size = page.viewportSize();
  if (!box || !size) throw new Error("the dialog is not laid out");
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(size.width);
  expect(box.y + box.height).toBeLessThanOrEqual(size.height);
  const over = await dialog.evaluate((el) =>
    [el, ...el.querySelectorAll(".dialog-body, .archive-list, .archive-row, .merged-item")]
      .filter((e) => e.scrollWidth > e.clientWidth + 1)
      .map((e) => e.className),
  );
  expect(over).toEqual([]);
}

test("a worktree is archived and comes back with its session typed, by the keyboard", async ({
  page,
}) => {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "fix-login" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Archive…" }).click();
  const archive = page.getByRole("dialog", { name: "Archive worktree" });
  await expect(archive.getByRole("button", { name: "Cancel" })).toBeFocused();
  await expect(archive.getByRole("region", { name: "Not kept" })).toContainText("node_modules/");
  await expect(archive.getByRole("status")).toContainText("the branch worktree-fix-login");
  await archive.getByRole("button", { name: "Archive", exact: true }).focus();
  await page.keyboard.press("Enter");
  await expect(archive).toHaveCount(0);
  await expect(row(page, "fix-login")).toHaveCount(0);

  await menuItem(page, "shop", "Archived worktrees…");
  const list = page.getByRole("dialog", { name: "Archived worktrees" });
  await expect(list.getByRole("listitem")).toHaveCount(3);
  await expect(list.getByRole("listitem").first()).toContainText("fix-login");
  await list.getByRole("button", { name: "Restore fix-login…" }).focus();
  await page.keyboard.press("Enter");
  const restore = page.getByRole("dialog", { name: "Restore worktree" });
  await expect(restore.getByRole("button", { name: "Restore" })).toBeEnabled();
  await restore.getByRole("button", { name: "Restore" }).click();
  await expect(restore).toHaveCount(0);
  await expect(row(page, "fix-login")).toBeVisible();
  // Typed in a new terminal, for the user's Enter: nothing was run.
  const typed = () =>
    page.evaluate(async () => {
      const [url, store] = ["/src/terminals.ts", "/src/store.ts"];
      const { terminal } = await import(/* @vite-ignore */ url);
      const { useHive } = await import(/* @vite-ignore */ store);
      const tab = useHive.getState().tabs.at(-1);
      if (!tab) return "no terminal yet";
      const buffer = terminal(tab.id).buffer.active;
      return buffer.getLine(buffer.cursorY).translateToString(true);
    });
  await expect.poll(typed).toMatch(/claude --resume \S+$/);
  // It stays archived until the user deletes it.
  await menuItem(page, "shop", "Archived worktrees…");
  await expect(list.getByRole("listitem").first()).toContainText("restored");
  await list.getByRole("button", { name: "Delete the archive of fix-login…" }).click();
  const asked = page.getByRole("dialog", { name: "Delete this archive?" });
  await expect(asked.getByRole("button", { name: "Cancel" })).toBeFocused();
  await asked.getByRole("button", { name: "Delete" }).click();
  await expect(list.getByRole("listitem")).toHaveCount(2);
});

for (const theme of ["one-dark", "one-light"]) {
  test(`the archive dialogs are readable, and fit a small window, in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/");
    await expect(row(page, "fix-login")).toBeVisible();
    await pickTheme(page, theme);
    const look = async (name: string, shot: string) => {
      await expectNoAxeViolations(page, ["dialog"]);
      await fits(page, name);
      await page.screenshot({ path: `target/e2e/${shot}-${theme}.png` });
      await page.setViewportSize({ width: 640, height: 500 });
      await fits(page, name);
      await page.screenshot({ path: `target/e2e/${shot}-${theme}-small.png` });
      await page.setViewportSize({ width: 1440, height: 900 });
    };
    await tree(page).getByRole("button", { name: "fix-login" }).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Archive…" }).click();
    const archive = page.getByRole("dialog", { name: "Archive worktree" });
    await expect(archive.getByRole("region", { name: "Not kept" })).toBeVisible();
    await look("Archive worktree", "archive");
    await page.keyboard.press("Escape");
    await expect(archive).toHaveCount(0);

    await menuItem(page, "shop", "Archived worktrees…");
    const list = page.getByRole("dialog", { name: "Archived worktrees" });
    await expect(list.getByRole("listitem")).toHaveCount(2);
    await look("Archived worktrees", "archives");
    // Of a project no longer in Hive: it says why it cannot come back.
    await list.getByRole("button", { name: "Restore spike…" }).click();
    const restore = page.getByRole("dialog", { name: "Restore worktree" });
    await expect(restore.getByRole("alert")).toContainText("is not a followed project");
    await expect(restore.getByRole("button", { name: "Restore" })).toBeDisabled();
    await look("Restore worktree", "restore");
    await page.keyboard.press("Escape");
    await expect(list).toBeVisible();
    await page.keyboard.press("Escape");

    await menuItem(page, "shop", "Remove merged worktrees…");
    const merged = page.getByRole("dialog", { name: "Remove merged worktrees" });
    const idle = merged.getByRole("region", { name: "Not used for a week, not merged" });
    await expect(idle.getByRole("checkbox").first()).not.toBeChecked();
    await expect(merged.getByText("Looking for those")).toHaveCount(0);
    await look("Remove merged worktrees", "merged");
  });
}

test("a remote host archives its own worktrees", async ({ page }) => {
  await page.goto("/?mock=remote");
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  // This Mac's own archives, before and after.
  const list = page.getByRole("dialog", { name: "Archived worktrees" });
  const archived = async () => {
    await menuItem(page, "shop", "Archived worktrees…");
    await expect(list.getByRole("listitem").first()).toBeVisible();
    const names = await list.getByRole("listitem").allInnerTexts();
    await page.keyboard.press("Escape");
    await expect(list).toHaveCount(0);
    return names;
  };
  const local = await archived();
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  const linked = tree(page).locator(".tree-row.worktree:not(:has-text('main'))").first();
  const name = await linked.locator(".row-main").innerText();
  await linked.locator(".row-main").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Archive…" }).click();
  const archive = page.getByRole("dialog", { name: "Archive worktree" });
  await expect(archive.getByRole("region", { name: "Not kept" })).toBeVisible();
  await archive.getByRole("button", { name: "Archive", exact: true }).click();
  await expect(archive).toHaveCount(0);
  await expect(tree(page).getByRole("button", { name: name.trim(), exact: true })).toHaveCount(0);
  // The host's list has it, and this Mac's is as it was.
  const project = tree(page).locator(".tree-row.project").first();
  await project.locator(".row-main").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Archived worktrees…" }).click();
  await expect(list.getByRole("listitem").first()).toContainText(name.trim());
  await page.keyboard.press("Escape");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default", exact: true }).click();
  expect(await archived()).toEqual(local);
  expect(local.join()).not.toContain(name.trim());
});

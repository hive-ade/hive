import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";

// 36.14: F8 goes to the most urgent agent, and one key returns to where the user was before.

/** Opens a terminal in `worktree` whose fake agent is then in `state`. */
async function agentIn(page: Page, worktree: string, state: string) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: worktree, exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const tab = page.getByRole("tab", { name: worktree });
  await expect(tab).toHaveAttribute("aria-selected", "true");
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree.locator(".tree-row.agent[data-selected=true]")).toHaveCount(1);
  await page.keyboard.type(`state ${state}`);
  await page.keyboard.press("Enter");
}

const tab = (page: Page, name: string) =>
  page.getByRole("tablist", { name: "Open terminals and files" }).getByRole("tab", { name });
const BACK = `${mod}+Shift+R`;

test("F8 from the editor and from a terminal, the most urgent first; the way back keeps the caret", async ({
  page,
}) => {
  await page.goto("/");
  await agentIn(page, "fix-login", "waiting_you");
  await agentIn(page, "feat-checkout", "waiting_permission");
  // The user edits a file of the main worktree.
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "main", exact: true })
    .first()
    .click();
  await page
    .getByRole("region", { name: "Files" })
    .getByRole("treeitem", { name: "README.md", exact: true })
    .dblclick();
  const editor = page.getByRole("region", { name: "README.md" }).locator(".cm-content");
  await expect(editor).not.toBeEmpty();
  await editor.click();
  await page.keyboard.press(`${mod}+Home`);
  await page.keyboard.type("one ");
  await expect(editor).toContainText("one ");

  await page.keyboard.press("F8");
  await expect(tab(page, "feat-checkout")).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
  // From the terminal, whose shell gets neither key.
  await page.keyboard.press("F8");
  await expect(tab(page, "fix-login")).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press(BACK);
  await expect(tab(page, "README.md")).toHaveAttribute("aria-selected", "true");
  await expect(editor).toBeFocused();
  await page.keyboard.type("two ");
  await expect(editor).toContainText("one two ");

  // Once back, the key goes nowhere.
  await page.keyboard.press(BACK);
  await expect(tab(page, "README.md")).toHaveAttribute("aria-selected", "true");
});

test("the palette goes back too, to another space", async ({ page }) => {
  await page.goto("/");
  await agentIn(page, "fix-login", "waiting_permission");
  const space = page.getByRole("combobox", { name: "Space" });
  await space.click();
  await page.getByRole("option", { name: "New space…" }).click();
  const dialog = page.getByRole("dialog", { name: "New space" });
  await dialog.getByLabel("Name", { exact: true }).fill("Work");
  await dialog.getByLabel("Name", { exact: true }).press("Enter");
  await expect(space).toHaveText("Work");
  await page.keyboard.press("F8");
  await expect(space).toHaveText("Default");
  await expect(tab(page, "fix-login")).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.locator(".palette input").fill("go back to where");
  await page.keyboard.press("Enter");
  await expect(space).toHaveText("Work");
  await expect(page.getByRole("navigation", { name: "Projects" })).toContainText("No projects");
});

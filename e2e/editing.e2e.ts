import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";

/** Opens the right panel's Files on fix-login with README.md (no changes): editable text. */
async function openReadme(page: Page) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const panel = page.getByRole("region", { name: "Files" });
  await panel.getByRole("treeitem", { name: "README.md" }).click();
  const view = page.getByRole("region", { name: "README.md" });
  await expect(view.locator(".cm-content")).toContainText("export const value = 1;");
  return { panel, view };
}

test("editing: closing unsaved edits asks in a Hive dialog, never the browser's (8.20)", async ({
  page,
}) => {
  const native: string[] = [];
  page.on("dialog", (d) => {
    native.push(d.message());
    void d.dismiss();
  });
  await page.goto("/");
  const { view } = await openReadme(page);
  await view.locator(".cm-line").first().click();
  await page.keyboard.type("// mine\n");
  const unsaved = page.getByRole("button", { name: "Close file README.md (unsaved changes)" });
  await unsaved.click();
  const asked = page.getByRole("dialog", { name: "Discard changes?" });
  await expect(asked).toContainText("Your unsaved changes to README.md will be lost.");
  await expect(asked.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Enter"); // Cancel has the focus.
  await expect(asked).toBeHidden();
  await expect(view).toBeVisible();
  await unsaved.click();
  await asked.getByRole("button", { name: "Discard" }).click();
  await expect(view).toBeHidden();
  expect(native).toEqual([]);
});

test("editing: a file without changes is edited and saved with Ctrl+S", async ({ page }) => {
  await page.goto("/");
  const { panel, view } = await openReadme(page);
  // The file's tab marks unsaved edits: a dot in place of the ×, the × again on hover.
  const unsaved = page.getByRole("button", { name: "Close file README.md (unsaved changes)" });
  await expect(unsaved).toBeHidden();

  await view.locator(".cm-line").first().click();
  await page.keyboard.press(`${mod}+Home`);
  await page.keyboard.type("// edited\n");
  await expect(unsaved).toBeVisible();
  await expect(unsaved.locator(".dirty")).toBeVisible();
  await expect(unsaved.locator("svg")).toBeHidden();
  await unsaved.hover();
  await expect(unsaved.locator(".dirty")).toBeHidden();
  await expect(unsaved.locator("svg")).toBeVisible();
  await view.locator(".cm-line").first().hover();
  await page.screenshot({ path: "target/e2e/editing.png" });
  await page.keyboard.press(`${mod}+s`);
  await expect(unsaved).toBeHidden();
  await expect(view.getByRole("button", { name: "Save" })).toBeDisabled();

  // Saved in the (fake) service: opened again, the file has the edit.
  await page.getByRole("button", { name: "Close file README.md" }).click();
  await panel.getByRole("treeitem", { name: "README.md" }).click();
  await expect(view.locator(".cm-line").first()).toHaveText("// edited");

  // Outside the app nothing opens, and the view says so.
  await view.getByRole("button", { name: "Open in external editor" }).click();
  await expect(view).toContainText(
    "Only the Hive app opens an external editor: \\\\wsl.localhost\\Ubuntu",
  );
});

test("editing: an agent writing the file under unsaved edits shows the conflict", async ({
  page,
}) => {
  await page.goto("/");
  const { view } = await openReadme(page);
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.getByRole("tab", { name: "fix-login" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  // The fake service's stand-in for an agent writing the file, typed in the terminal's tab;
  // then the file's tab is shown again.
  const agentWrites = async (text: string) => {
    await page.getByRole("tab", { name: "fix-login" }).click();
    await page.locator(".xterm").click();
    await page.keyboard.type(`write README.md ${text}`);
    await page.keyboard.press("Enter");
    await page.getByRole("tab", { name: /^README\.md/ }).click();
  };

  // A clean buffer follows the disk.
  await agentWrites("first agent edit");
  await expect(view.locator(".cm-content")).toHaveText("first agent edit");

  await view.locator(".cm-line").first().click();
  await page.keyboard.press("End");
  await page.keyboard.type(" and mine");
  await agentWrites("second agent edit");
  const banner = view.getByRole("alert");
  await expect(banner).toContainText("Changed on disk.");
  await expect(view.locator(".cm-content")).toContainText("first agent edit and mine");

  // At 200 % zoom and in the smallest window, beside the panel's view, every choice is in sight
  // before anything is scrolled (38.16).
  const usual = page.viewportSize() ?? { width: 1280, height: 720 };
  for (const size of [
    { width: 720, height: 450 },
    { width: 640, height: 500 },
  ]) {
    await page.setViewportSize(size);
    await expect(page.getByRole("region", { name: "Files" })).toBeVisible();
    for (const name of ["Reload", "Keep mine", "View diff"])
      await expect(banner.getByRole("button", { name })).toBeInViewport({ ratio: 1 });
  }
  await page.setViewportSize(usual);

  // The edits against the disk, read-only.
  await banner.getByRole("button", { name: "View diff" }).click();
  await expect(view.locator(".cm-deletedChunk")).toContainText("second agent edit");
  await page.screenshot({ path: "target/e2e/conflict.png" });

  // Keep mine: the next save overwrites the agent's text.
  await banner.getByRole("button", { name: "Keep mine" }).click();
  await expect(banner).toBeHidden();
  await view.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("button", { name: /\(unsaved changes\)$/ })).toBeHidden();

  // Reload: the agent's text replaces the edits.
  await view.locator(".cm-line").first().click();
  await page.keyboard.type("!");
  await agentWrites("third agent edit");
  await view.getByRole("alert").getByRole("button", { name: "Reload" }).click();
  await expect(view.locator(".cm-content")).toHaveText("third agent edit");
  await expect(view.getByRole("alert")).toBeHidden();
});

test("editing: the tree's menu renames the open file and creates a new one", async ({ page }) => {
  await page.goto("/");
  const { panel } = await openReadme(page);
  const dialog = page.getByRole("dialog");
  await panel.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Rename…" }).click();
  await expect(dialog.getByLabel("Name")).toHaveValue("README.md");
  // Taken names are refused by the (fake) service, and the reason shows.
  await dialog.getByLabel("Name").fill("package.json");
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("alert")).toHaveText("package.json already exists");
  await dialog.getByLabel("Name").fill("NOTES.md");
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
  // The open file follows the rename.
  const notes = page.getByRole("region", { name: "NOTES.md" });
  await expect(notes.locator(".cm-content")).toContainText("export const value = 1;");
  await expect(panel.getByRole("treeitem", { name: "NOTES.md" })).toBeVisible();
  await expect(panel.getByRole("treeitem", { name: "README.md" })).toHaveCount(0);

  await panel.getByRole("treeitem", { name: "NOTES.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "New file…" }).click();
  await dialog.getByLabel("Name").fill("todo.md");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("region", { name: "todo.md" })).toBeVisible();
  await expect(panel.getByRole("treeitem", { name: "todo.md" })).toBeVisible();
});

test("files: the tree's menu reveals a file or a folder and opens a file with its default app (19.1)", async ({
  page,
}) => {
  await page.goto("/");
  const { panel } = await openReadme(page);
  const toasts = page.getByRole("status", { name: "Messages" });
  const reveal = page.getByRole("menuitem", { name: /^(Reveal in Finder|Show in Explorer)$/ });
  // Outside the Hive app nothing opens: the toast names the path the service checked.
  await panel.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await reveal.click();
  await expect(toasts).toContainText(/Only the Hive app opens the (Finder|Explorer): .*README\.md/);
  await panel.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Open with default app" }).click();
  await expect(toasts).toContainText(
    /Only the Hive app opens the file's default app: .*README\.md/,
  );
  // A folder is revealed, never opened.
  await panel.getByRole("treeitem", { name: "src" }).click({ button: "right" });
  await expect(reveal).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Open with default app" })).toHaveCount(0);
});

test("files: New Folder shows an empty folder; a dragged file moves into it, its tab follows", async ({
  page,
}) => {
  await page.goto("/");
  const { panel } = await openReadme(page);
  await panel.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "New folder…" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading")).toHaveText("New folder");
  await dialog.getByLabel("Name").fill("notes");
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
  const folder = panel.getByRole("treeitem", { name: "notes" });
  await expect(folder).toHaveAttribute("aria-expanded", "false");

  // Held over the closed folder, it opens; dropped there, the file moves in.
  const from = await panel.getByRole("treeitem", { name: "README.md" }).boundingBox();
  const to = await folder.boundingBox();
  if (!from || !to) throw new Error("the rows are not shown");
  await page.mouse.move(from.x + 40, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + 40, to.y + to.height / 2);
  await page.mouse.move(to.x + 41, to.y + to.height / 2);
  await expect(folder).toHaveAttribute("data-file-drop", "true");
  await expect(folder).toHaveAttribute("aria-expanded", "true");
  await page.mouse.up();
  await expect(page.getByRole("region", { name: "notes/README.md" })).toBeVisible();
  await expect(panel.getByRole("treeitem", { name: "README.md" })).toHaveAttribute(
    "title",
    "notes/README.md",
  );
});

test("files: a folder opened under a drag closes when it leaves; a dragged folder moves with its tabs", async ({
  page,
}) => {
  await page.goto("/");
  const { panel } = await openReadme(page);
  const row = (name: string) =>
    panel.getByRole("treeitem").filter({ has: page.getByText(name, { exact: true }) });
  await row("docs").click();
  await row("api.md").click();
  const view = page.getByRole("region", { name: "docs/api.md" });
  await view.locator(".cm-line").first().click();
  await page.keyboard.type("// mine\n");
  const at = async (name: string) => {
    const box = await row(name).boundingBox();
    if (!box) throw new Error(`${name} is not shown`);
    return { x: box.x + 40, y: box.y + box.height / 2 };
  };
  const hover = async (name: string) => {
    const { x, y } = await at(name);
    await page.mouse.move(x, y);
    await page.mouse.move(x + 1, y);
  };

  const from = await at("docs");
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  // Held over a closed folder, it opens; out of it, it closes again.
  await hover("src");
  await expect(row("src")).toHaveAttribute("aria-expanded", "true");
  await expect(row("auth")).toBeVisible();
  await hover("config");
  await expect(row("src")).toHaveAttribute("aria-expanded", "false");
  // Never into itself: no drop line there.
  await hover("docs");
  await expect(row("docs")).toHaveAttribute("data-file-drop", "false");
  // Dropped on a folder, the folder moves in with its open file, unsaved edits kept.
  await hover("src");
  await expect(row("src")).toHaveAttribute("data-file-drop", "true");
  await expect(row("src")).toHaveAttribute("aria-expanded", "true");
  await page.mouse.up();
  const moved = page.getByRole("region", { name: "src/docs/api.md" });
  await expect(moved.locator(".cm-content")).toContainText("// mine");
  await expect(row("src")).toHaveAttribute("aria-expanded", "true");
  await expect(row("docs")).toHaveAttribute("aria-expanded", "true");
  await expect(row("api.md")).toHaveAttribute("title", "src/docs/api.md");
});

test("in a narrow split's half the file's header and its strip stay in the pane, readable (35.1)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 600 });
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const files = page.getByRole("region", { name: "Files" });
  await files.getByRole("treeitem", { name: "src" }).click();
  await files.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: "src/server.ts" });
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const tabs = page.getByRole("tablist", { name: "Open terminals and files" });
  await expect(tabs.getByRole("tab")).toHaveCount(2);
  await tabs.getByRole("tab", { name: /^server\.ts/ }).click();
  await page.keyboard.press(`${mod}+Shift+D`);
  await expect(view).toHaveAttribute("data-pane", /left|right/);
  await expect(view.locator(".code-status").getByRole("button")).toHaveCount(2);

  const pane = await view.boundingBox();
  if (!pane) throw new Error("no pane");
  for (const button of await view
    .locator(".file-view-bar, .code-status")
    .getByRole("button")
    .all()) {
    const at = await button.boundingBox();
    if (!at) throw new Error("no button");
    expect(at.x).toBeGreaterThanOrEqual(pane.x);
    expect(at.x + at.width).toBeLessThanOrEqual(pane.x + pane.width);
  }
  // The strip's question over its choices, in the pane's width, not one letter a line.
  const text = await view.locator(".code-status-text").boundingBox();
  expect(text?.width).toBeGreaterThan(pane.width * 0.7);
});

test("dismissing the notice gives the focus back without moving the text (35.1)", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const files = page.getByRole("region", { name: "Files" });
  await files.getByRole("treeitem", { name: "src" }).click();
  await files.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: "src/server.ts" });
  // The caret on the first line, then out of view.
  await view.locator(".cm-line").first().click();
  const scroller = view.locator(".cm-scroller");
  await view.getByRole("button", { name: "Open in external editor" }).click();
  await expect(view.getByRole("alert")).toBeVisible();
  await scroller.evaluate((e) => {
    e.scrollTop = 400;
  });
  await expect(view.locator(".cm-activeLine")).not.toBeInViewport();
  await view.getByRole("button", { name: "Dismiss" }).click();
  await expect(view.getByRole("alert")).toHaveCount(0);
  await expect(view.locator(".cm-content")).toBeFocused();
  // Later too: WebKit scrolls to the caret after the focus.
  await page.waitForTimeout(200);
  expect(await scroller.evaluate((e) => e.scrollTop)).toBe(400);
});

import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { HOME, mod } from "./host";

// Find all references and go to definition (30.3) on the fake service: Shift+F12 fills the side
// panel's References view (text matches without a server, the server's once allowed), a line
// opens its file there; F12 and ⌘-click open the definition, the fake library's read-only.

const LIBRARY = "/usr/local/lib/node_modules/typescript/lib/lib.es5.d.ts";

/** Opens fix-login's src/auth/login.ts (no changes: editable text) from the Files panel. */
async function openLogin(page: Page) {
  await page.getByRole("tab", { name: "Files" }).click();
  const panel = page.getByRole("region", { name: "Files" });
  for (const folder of [/^src\b/, /^auth\b/]) {
    const item = panel.getByRole("treeitem", { name: folder });
    if ((await item.getAttribute("aria-expanded")) !== "true") await item.click();
  }
  await panel.getByRole("treeitem", { name: "login.ts" }).click();
  const view = page.getByRole("region", { name: "src/auth/login.ts" });
  await expect(view.locator(".cm-line").nth(1)).toHaveText("export const value = 1;");
  return view;
}

/** Puts the cursor inside `value` of the file's second line. */
async function onValue(page: Page, view: Locator) {
  await view.locator(".cm-line").nth(1).click();
  await page.keyboard.press(HOME);
  for (let i = 0; i < 14; i++) await page.keyboard.press("ArrowRight");
}

test("references: text matches without a server, the server's once allowed, a line opens its file", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const view = await openLogin(page);
  const panel = page.getByRole("region", { name: "References" });

  await onValue(page, view);
  await page.keyboard.press("Shift+F12");
  await expect(panel.getByRole("status")).toContainText("Text matches for “value”");
  const list = panel.getByRole("list", { name: "Text matches for “value”" });
  await expect(list.locator(".result-file").first()).toBeVisible();
  await expect(list.locator("mark").first()).toHaveText("value");
  await expectNoAxeViolations(page, [".right-panel"]);

  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  // Ready: no state to say (the line keeps the file's diagnostics, 30.4b).
  await expect(view.locator(".code-status").getByRole("status")).toHaveText("");
  await onValue(page, view);
  await page.keyboard.press("Shift+F12");
  await expect(panel.getByRole("status")).toContainText("References to “value”");
  const line = panel.getByTitle("src/components/Button.tsx:2");
  await line.click();
  const opened = page.getByRole("region", { name: "src/components/Button.tsx" });
  await expect(opened.locator(".cm-activeLine")).toHaveText("export const value = 1;");
});

test("go to definition: F12 and ⌘-click open the fake library read-only, the others listed", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  let view = await openLogin(page);
  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  // Ready: no state to say (the line keeps the file's diagnostics, 30.4b).
  await expect(view.locator(".code-status").getByRole("status")).toHaveText("");

  // F12 on the name: the library first, its text read-only; the worktree's two listed.
  await onValue(page, view);
  await page.keyboard.press("F12");
  const library = page.getByRole("region", { name: LIBRARY });
  await expect(library.getByText("Read-only: outside the worktree.")).toBeVisible();
  await expect(library.locator(".cm-content")).toContainText("readonly value: number;");
  await expect(library.locator(".cm-content")).toHaveAttribute("aria-readonly", "true");
  await expect(library.getByRole("button", { name: "Edit" })).toHaveCount(0);
  const panel = page.getByRole("region", { name: "References" });
  await expect(panel.getByRole("status")).toContainText("Definitions of “value”");
  // All of them, the library first (opened), to go back to it.
  await expect(panel.locator(".result-file")).toHaveCount(3);
  await expect(panel.locator(".result-file").first()).toHaveAttribute("title", LIBRARY);

  // ⌘-click (Ctrl+click off macOS) on the name does the same.
  view = await openLogin(page);
  const word = view.locator(".cm-line").nth(1);
  const box = await word.evaluate((el) => {
    const text = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let node = text.nextNode() as Text | null;
    while (node && !node.data.includes("value")) node = text.nextNode() as Text | null;
    const range = document.createRange();
    const at = (node as Text).data.indexOf("value");
    range.setStart(node as Text, at + 1);
    range.setEnd(node as Text, at + 2);
    const r = range.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  });
  await page.keyboard.down(mod);
  await page.mouse.click(box.x, box.y);
  await page.keyboard.up(mod);
  await expect(library.getByText("Read-only: outside the worktree.")).toBeVisible();
});

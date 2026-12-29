import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// Code intelligence's language servers (30.2a) on the fake service: the trust question in the
// file's header, Settings → Code intelligence, the occurrences under the cursor (30.2b) and the
// file's diagnostics (30.4b).

/** Opens fix-login's src/server.ts (no changes: editable text) from the Files panel. */
async function openServer(page: Page) {
  const panel = page.getByRole("region", { name: "Files" });
  const src = panel.getByRole("treeitem", { name: /^src\b/ });
  if ((await src.getAttribute("aria-expanded")) !== "true") await src.click();
  await panel.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: "src/server.ts" });
  await expect(view.locator(".cm-content")).toBeVisible();
  return view;
}

/** Closes the open server.ts tab. */
const closeServer = (page: Page) =>
  page.getByRole("button", { name: "Close file server.ts", exact: true }).click();

test("code intelligence: the project is asked once, refused, then allowed in Settings", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const view = await openServer(page);
  const status = view.locator(".code-status");
  await expect(status.getByRole("status")).toHaveText(
    "TypeScript's server can run this project's code and any program, as you. Allow it in shop?",
  );
  await expectNoAxeViolations(page, [".code-status"]);
  // Refused: nothing here, only in Settings (38.21d).
  await status.getByRole("button", { name: "Don't allow" }).click();
  await expect(status).toBeHidden();
  await closeServer(page);
  await openServer(page);
  await expect(view.locator(".cm-content")).toBeVisible();
  await expect(status).toBeHidden();

  // Settings → Code intelligence: the servers found.
  await page.keyboard.press(`${mod}+,`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Code intelligence" }).click();
  await expect(settings).toContainText("pyright 1.1.400");
  await expect(settings).toContainText("in each project's node_modules only");
  await expectNoAxeViolations(page, [".code-servers"]);
  // Settings → Plugins: the projects' answers, by keyboard.
  await settings.getByRole("button", { name: "Plugins", exact: true }).click();
  const shop = settings.locator(".code-project").first();
  await expect(shop.locator("summary")).toHaveText(/shop\s*Not allowed: TypeScript/);
  await shop.locator("summary").focus();
  await page.keyboard.press("Enter");
  const allow = shop.getByRole("button", { name: "Allow TypeScript in shop", exact: true });
  await allow.focus();
  await page.keyboard.press("Enter");
  await expect(shop.locator("summary")).toHaveText(/shop\s*Allowed: TypeScript/);
  await expect(allow).toBeFocused();
  // One never asked about.
  await shop.getByRole("button", { name: "Don't allow Go in shop" }).click();
  await expect(shop.locator("summary")).toHaveText(/shop\s*Allowed: TypeScript · Not allowed: Go/);
  await expectNoAxeViolations(page, [".code-projects"]);
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  // Ready: nothing to say but the file's diagnostics (30.4b).
  await expect(status.getByRole("status")).toHaveText("");
  await expect(status.locator(".code-status-count")).toBeVisible();

  // A language turned off says so.
  await page.keyboard.press(`${mod}+,`);
  await settings.getByRole("button", { name: "Code intelligence" }).click();
  const typescript = settings.getByRole("checkbox", { name: "TypeScript", exact: true });
  await expect(typescript).toBeChecked();
  await typescript.click();
  await expect(typescript).not.toBeChecked();
  await page.keyboard.press("Escape");
  await closeServer(page);
  await openServer(page);
  await expect(view.locator(".code-status").getByRole("status")).toHaveText(
    "TypeScript: off in Settings",
  );
});

test("diagnostics: marked in the gutter, underlined, explained over the text or by keyboard, off per language", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const view = await openServer(page);
  const status = view.locator(".code-status");
  await status.getByRole("button", { name: "Allow", exact: true }).click();
  // The fake server's: an error on the first characters, a warning over the second line.
  await expect(status.locator(".code-status-count")).toHaveText("1 error, 1 warning");
  await expect(view.locator(".cm-diagnosticGutter .cm-diagnostic-dot")).toHaveCount(2);
  const error = view.locator(".cm-content .cm-diagnostic-error");
  await expect(error).toHaveCount(1);
  await error.hover();
  // Each names its severity in words, not by colour alone.
  const tooltip = page.locator(".cm-diagnostic-tooltip");
  await expect(tooltip).toHaveText("Error: Cannot find name 'shop'. (2304)");
  await expectNoAxeViolations(page, [".code-status", ".cm-diagnostic-tooltip"]);
  await expect(view.locator(".cm-content .cm-diagnostic-warning")).toHaveCount(1);
  await page.mouse.move(0, 0);
  await expect(tooltip).toHaveCount(0);

  // By keyboard: from the text's start, the next is the warning, the previous the error, each
  // shown at the cursor.
  await view.locator(".cm-content").click();
  await page.keyboard.press(`${mod}+Home`);
  await page.keyboard.press("Alt+F8");
  const pinned = page.locator(".cm-tooltip.cm-diagnostic-tooltip");
  await expect(pinned).toHaveText("Warning: 'x' is declared but its value is never read. (6133)");
  await page.keyboard.press("Alt+Shift+F8");
  await expect(pinned).toHaveText("Error: Cannot find name 'shop'. (2304)");
  await expectNoAxeViolations(page, [".cm-diagnostic-tooltip"]);
  // Moving on takes it away.
  await page.keyboard.press("ArrowRight");
  await expect(pinned).toHaveCount(0);

  // Turned off for TypeScript: gone at once, the file still open.
  await page.keyboard.press(`${mod}+,`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Code intelligence" }).click();
  const diagnostics = settings.getByRole("checkbox", { name: "TypeScript diagnostics" });
  await expect(diagnostics).toBeChecked();
  await diagnostics.click();
  await expect(diagnostics).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(view.locator(".cm-diagnostic-dot")).toHaveCount(0);
  await expect(view.locator(".cm-content .cm-diagnostic")).toHaveCount(0);
  await expect(view.locator(".code-status")).toBeHidden();
  // And none when it opens again.
  await closeServer(page);
  await openServer(page);
  await expect(view.locator(".cm-content")).toBeVisible();
  await expect(view.locator(".cm-diagnostic-dot")).toHaveCount(0);
});

test("occurrences: text matches without a server, the server's once allowed, F7 and Shift+F7 go round", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const view = await openServer(page);
  const count = view.locator(".cm-occurrence-count");
  const active = view.locator(".cm-activeLine");
  // The cursor in `server` of "// server line 1": 400 whole-word matches, the server not asked.
  const onServer = async () => {
    await view.locator(".cm-line").first().click();
    await page.keyboard.press("Home");
    for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowRight");
  };
  await onServer();
  await expect(count).toHaveText("400 text matches");
  // A small pane at the bottom right of the text, clear of the first lines and the scrollbars
  // (35.1).
  const editorBox = await view.locator(".cm-editor").boundingBox();
  const countBox = await count.boundingBox();
  expect(editorBox && countBox).toBeTruthy();
  if (editorBox && countBox) {
    expect(editorBox.y + editorBox.height - (countBox.y + countBox.height)).toBeCloseTo(16, 0);
    expect(editorBox.x + editorBox.width - (countBox.x + countBox.width)).toBeCloseTo(16, 0);
  }
  await expect(view.locator(".cm-occurrence").first()).toBeVisible();
  await expectNoAxeViolations(page, [".cm-occurrence-count"]);
  // Off any word (after "//", before its space): nothing painted or counted, also once the
  // cursor has rested there longer than the editor waits before asking (250 ms).
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await page.waitForTimeout(500);
  await expect(count).toBeHidden();
  await expect(view.locator(".cm-occurrence")).toHaveCount(0);

  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  // Ready: no state to say (the line keeps the file's diagnostics, 30.4b).
  await expect(view.locator(".code-status").getByRole("status")).toHaveText("");
  await onServer();
  await expect(count).toHaveText("400 occurrences");
  await page.keyboard.press("F7");
  await expect(active).toHaveText("// server line 2");
  await page.keyboard.press("Shift+F7");
  await page.keyboard.press("Shift+F7");
  await expect(active).toHaveText("// server line 400");
  await expect(count).toHaveText("400 occurrences");
  // Clear of the find bar while it is open: the bar at the top, the count at the bottom.
  await page.keyboard.press(`${mod}+f`);
  const bar = view.locator(".cm-search");
  await expect(bar).toBeVisible();
  const barBox = await bar.boundingBox();
  const below = await count.boundingBox();
  expect(below && barBox && below.y >= barBox.y + barBox.height - 1).toBe(true);
});

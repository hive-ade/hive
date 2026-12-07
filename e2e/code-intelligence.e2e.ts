import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// Code intelligence's language servers (30.2a) on the fake service: the trust question in the
// file's header, Settings → Code intelligence, and the file's diagnostics (30.4b).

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

test("code intelligence: the project is asked once, allowed, then managed in Settings", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const view = await openServer(page);
  const status = view.locator(".code-status");
  await expect(status.getByRole("status")).toHaveText(
    "Code intelligence runs this project's build tools",
  );
  await expectNoAxeViolations(page, [".code-status"]);
  await status.getByRole("button", { name: "Not now" }).click();
  await expect(status.getByRole("status")).toHaveText("Not allowed for this project");
  await expect(status.getByRole("button", { name: "Not now" })).toBeHidden();
  await status.getByRole("button", { name: "Allow" }).click();
  // Indexing, then ready: nothing to say but the file's diagnostics (30.4b).
  await expect(status.getByRole("status")).toHaveText("");
  await expect(status.locator(".code-status-count")).toBeVisible();

  // Settings → Code intelligence: the servers found, the project allowed.
  await page.keyboard.press(`${mod}+,`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Code intelligence" }).click();
  await expect(settings).toContainText("pyright 1.1.400");
  await expect(settings).toContainText("in each project's node_modules only");
  await expect(settings.locator(".code-project")).toContainText("Allowed");
  await expectNoAxeViolations(page, [".code-servers", ".code-project"]);
  await settings.getByRole("button", { name: /^Revoke / }).click();
  await expect(settings.locator(".code-project")).toContainText("Not allowed");
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  await closeServer(page);
  await openServer(page);
  await expect(view.locator(".code-status").getByRole("status")).toHaveText(
    "Not allowed for this project",
  );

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

test("diagnostics: marked in the gutter, underlined, explained over the text, off per language", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const view = await openServer(page);
  const status = view.locator(".code-status");
  await status.getByRole("button", { name: "Allow" }).click();
  // The fake server's: an error on the first characters, a warning over the second line.
  await expect(status.locator(".code-status-count")).toHaveText("1 error, 1 warning");
  await expect(view.locator(".cm-diagnosticGutter .cm-diagnostic-dot")).toHaveCount(2);
  const error = view.locator(".cm-content .cm-diagnostic-error");
  await expect(error).toHaveCount(1);
  await error.hover();
  const tooltip = page.locator(".cm-diagnostic-tooltip");
  await expect(tooltip).toHaveText("Cannot find name 'shop'. (2304)");
  await expectNoAxeViolations(page, [".code-status", ".cm-diagnostic-tooltip"]);
  await expect(view.locator(".cm-content .cm-diagnostic-warning")).toHaveCount(1);

  // Turned off for TypeScript: none once the file opens again.
  await page.keyboard.press(`${mod}+,`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Code intelligence" }).click();
  const diagnostics = settings.getByRole("checkbox", { name: "TypeScript diagnostics" });
  await expect(diagnostics).toBeChecked();
  await diagnostics.click();
  await expect(diagnostics).not.toBeChecked();
  await page.keyboard.press("Escape");
  await closeServer(page);
  await openServer(page);
  await expect(view.locator(".cm-content")).toBeVisible();
  await expect(view.locator(".cm-diagnostic-dot")).toHaveCount(0);
  await expect(view.locator(".code-status")).toBeHidden();
});

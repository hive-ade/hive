import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// Code intelligence's language servers (30.2a) on the fake service: the trust question in the
// file's header, and Settings → Code intelligence.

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
  // Indexing, then ready: nothing to say.
  await expect(status).toBeHidden();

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
  const typescript = settings.getByRole("checkbox", { name: "TypeScript" });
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

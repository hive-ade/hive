import { expect, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// The file outline (30.4c) on the fake service: "@" in the palette lists the open file's
// symbols once its project's server runs, filtered as typed; Enter goes to the symbol's line.

test("outline: @ in the palette lists the open file's symbols and goes to one", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const panel = page.getByRole("region", { name: "Files" });
  await panel.getByRole("treeitem", { name: /^src\b/ }).click();
  await panel.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: "src/server.ts" });
  await expect(view.locator(".cm-content")).toBeVisible();
  const palette = page.getByRole("dialog", { name: "Command palette" });
  const field = palette.getByRole("textbox", { name: /Search commands/ });
  const note = palette.locator(".branch-empty[role=status]");

  // The project not allowed yet: no server, and the palette says so.
  await page.keyboard.press(`${mod}+Shift+P`);
  await field.fill("@");
  await expect(note).toHaveText("No language server for this file");
  await page.keyboard.press("Escape");
  await view.locator(".code-status").getByRole("button", { name: "Allow" }).click();
  // Ready: no state to say (the line keeps the file's diagnostics, 30.4b).
  await expect(view.locator(".code-status").getByRole("status")).toHaveText("");

  await page.keyboard.press(`${mod}+Shift+P`);
  await field.fill("@");
  const symbols = palette.getByRole("region", { name: "Symbols in server.ts" });
  await expect(symbols.locator(".picker-name")).toHaveText([
    "Cart",
    "items",
    "add",
    "total",
    "formatPrice",
  ]);
  await expect(symbols.getByRole("button", { name: /^add/ })).toContainText("method");
  // The names only: the grey kind and the hints (`--text-3`) are 3.6:1, the human's to decide.
  await expectNoAxeViolations(page, [".palette .picker-name"]);
  await field.fill("@total");
  await expect(symbols.locator(".picker-name")).toHaveText(["total"]);
  await page.keyboard.press("Enter");
  await expect(palette).toBeHidden();
  await expect(view.locator(".cm-activeLineGutter", { hasText: /^10$/ })).toBeVisible();
});

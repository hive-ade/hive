import { expect, test } from "@playwright/test";
import example from "../src/transport/mockExample.json" with { type: "json" };
import { mod } from "./host";
import { cssVar, THEMES } from "./theme";

// 31.2k: Hive's example plugin (`plugins/example-prisma-dusk`, data only) installed from a folder
// on the mock service, which then sends what the service would (`mockExample.json`): its Prisma
// grammar colours a `.prisma` file, its theme "Dusk" is listed under the plugin and can be
// chosen, and its layout change puts Scripts second in the panel's rail.

/** `#rrggbb` as the browser computes it. */
const rgb = (hex = "") => {
  const [r, g, b] = [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
  return `rgb(${r}, ${g}, ${b})`;
};

const DUSK = example.theme.resolved.vars as Record<string, string>;

const SCHEMA = [
  "// The database.",
  "model User {",
  "  id    Int    @id @default(autoincrement())",
  '  name  String @default("ana")',
  "}",
  "enum Role {",
  "  ADMIN",
  "}",
].join("\n");

test("the example plugin installed from a folder: its language, theme and layout (31.2k)", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const rail = page.getByRole("tablist", { name: "Panel" });
  // Before: the rail in Hive's order.
  await expect(rail.getByRole("tab").nth(1)).not.toHaveAccessibleName("Scripts");

  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Plugins" }).click();
  await settings.getByRole("button", { name: "Install from folder…" }).click();
  await settings.getByLabel("Plugin folder").fill("/home/mock/plugins/example-prisma-dusk");
  await settings.getByRole("button", { name: "Check…" }).click();
  const install = page.getByRole("dialog", { name: "Install Prisma Dusk?" });
  await expect(install.getByText("Adds 1 grammar, 1 theme, 1 layout change.")).toBeVisible();
  await expect(install.getByText("It asks for no permission.")).toBeVisible();
  await install.getByRole("button", { name: "Install" }).click();
  await expect(settings.getByRole("listitem", { name: "Prisma Dusk" })).toBeVisible();

  // Its theme, listed under the plugin's name, chosen.
  await settings.getByRole("button", { name: "Appearance" }).click();
  await settings.getByRole("combobox", { name: "Theme" }).click();
  const group = page.getByRole("group", { name: "Prisma Dusk (prisma-dusk)" });
  await expect(group).toContainText("Dusk (dark)");
  await group.getByRole("option", { name: "Dusk (dark)" }).click();
  await expect.poll(() => cssVar(page, "--bg")).toBe(DUSK["--bg"]);
  expect(await cssVar(page, "--accent")).toBe(DUSK["--accent"]);
  // The layout change, listed with who made it; the settings' own `layout` has no problem.
  const layoutPart = settings.getByRole("region", { name: "Layout" });
  await expect(layoutPart.getByRole("listitem")).toHaveText([
    "Scripts view (panel.scripts)Moved to the side panel: 2 of 8Prisma Dusk (prisma-dusk)",
  ]);
  await expect(layoutPart.locator(".field-warning")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);

  // The layout change: Scripts second in the rail.
  await expect(rail.getByRole("tab").nth(0)).toHaveAccessibleName("Files");
  await expect(rail.getByRole("tab").nth(1)).toHaveAccessibleName("Scripts");

  // A `.prisma` file, coloured by the plugin's grammar in the plugin's theme.
  const panel = page.getByRole("region", { name: "Files" });
  await panel.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "New File…" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill("schema.prisma");
  await page.keyboard.press("Enter");
  const view = page.getByRole("region", { name: "schema.prisma" });
  await view.locator(".cm-line").first().click();
  await page.keyboard.insertText(SCHEMA);
  const content = view.locator(".cm-content");
  const token = (text: string) =>
    content
      .locator("span")
      .filter({ hasText: new RegExp(`^\\s*${text}$`) })
      .first();
  const color = (group: string) => rgb(DUSK[`--syn-${group}`]);
  await expect(token("// The database\\.")).toHaveCSS("color", color("comment"));
  await expect(token("model")).toHaveCSS("color", color("keyword"));
  await expect(token("User")).toHaveCSS("color", color("type"));
  await expect(token("id")).toHaveCSS("color", color("name"));
  // An attribute, as 30.1 painted it.
  await expect(token("@default").first()).toHaveCSS("color", color("type"));
  await expect(token("autoincrement\\(")).toHaveCSS("color", color("function"));
  await expect(token('"ana"')).toHaveCSS("color", color("string"));
  // An enum's value.
  await expect(token("ADMIN")).toHaveCSS("color", color("constant"));
  await expect(view.locator(".grammar-stopped")).toHaveCount(0);
  // Not One Dark's colours: the theme is the plugin's.
  expect(color("keyword")).not.toBe(rgb(THEMES["one-dark"]?.vars["--syn-keyword"]));
  await view.screenshot({ path: "target/e2e/plugin-example.png" });
});

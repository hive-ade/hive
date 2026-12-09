import { expect, test } from "@playwright/test";
import { ONE_LIGHT, pickTheme, THEMES } from "./theme";

// 31.2b: a plugin's grammar (the mock service's `dusk-lang`, `*.dusk`) colours a file with the
// theme's syntax tokens, read by Hive's worker, in both built-in themes.

/** `#rrggbb` as the browser computes it. */
const rgb = (hex = "") => {
  const [r, g, b] = [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
  return `rgb(${r}, ${g}, ${b})`;
};

const TEXT = [
  "# settings",
  "/* a block",
  "   comment */ let Total = 42",
  "fn greet(name) {",
  '  return "hi" + name',
  "}",
].join("\n");

test("a plugin grammar colours its files in each theme (31.2b)", async ({ page }) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const panel = page.getByRole("region", { name: "Files" });
  await panel.getByRole("treeitem", { name: "README.md" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "New File…" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill("schema.dusk");
  await page.keyboard.press("Enter");
  const view = page.getByRole("region", { name: "schema.dusk" });
  await view.locator(".cm-line").first().click();
  await page.keyboard.insertText(TEXT);
  const content = view.locator(".cm-content");
  const token = (text: string) =>
    content
      .locator("span")
      .filter({ hasText: new RegExp(`^${text}$`) })
      .first();

  for (const [id, theme] of [
    ["one-dark", THEMES["one-dark"]],
    ["one-light", ONE_LIGHT],
  ] as const) {
    await pickTheme(page, id);
    const color = (group: string) => rgb(theme?.vars[`--syn-${group}`]);
    await expect(token("# settings")).toHaveCSS("color", color("comment"));
    // A block comment over two lines: the worker carries its state to the next.
    await expect(token(" {3}comment \\*/")).toHaveCSS("color", color("comment"));
    await expect(token("let")).toHaveCSS("color", color("keyword"));
    await expect(token("Total")).toHaveCSS("color", color("type"));
    await expect(token("42")).toHaveCSS("color", color("constant"));
    await expect(token("greet")).toHaveCSS("color", color("function"));
    await expect(token('"hi"')).toHaveCSS("color", color("string"));
    await expect(token("\\+")).toHaveCSS("color", color("operator"));
    await expect(token("name")).toHaveCSS("color", color("name"));
    await view.screenshot({ path: `target/e2e/plugin-grammar-${id}.png` });
  }
  // Nothing stopped it.
  await expect(view.locator(".grammar-stopped")).toHaveCount(0);
});

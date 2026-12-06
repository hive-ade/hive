import { expect, test } from "@playwright/test";
import { mod } from "./host";

/** The token colours each theme gives (`--syn-*`, 28.25). */
const THEMES = {
  "one-dark": {
    keyword: "rgb(198, 120, 221)",
    string: "rgb(152, 195, 121)",
    name: "rgb(224, 108, 117)",
    function: "rgb(97, 175, 239)",
    type: "rgb(229, 192, 123)",
    comment: "rgb(125, 135, 153)",
  },
  "one-light": {
    keyword: "rgb(166, 38, 164)",
    string: "rgb(80, 161, 79)",
    name: "rgb(228, 86, 73)",
    function: "rgb(64, 120, 242)",
    type: "rgb(193, 132, 1)",
    comment: "rgb(160, 161, 167)",
  },
};

/** A Markdown file with a fence of each language 30.1 added or fixed. */
const TEXT = [
  "# Languages",
  "",
  "```yaml",
  "runs-on: ubuntu-latest",
  "```",
  "",
  "```jsonc",
  "{",
  "  // the compiler",
  '  "strict": true,',
  "}",
  "```",
  "",
  "```prisma",
  "model User {",
  "  id Int @id",
  "}",
  "```",
  "",
  "```graphql",
  "query Viewer($id: ID!) {",
  "  user(id: $id) { name }",
  "}",
  "```",
  "",
  "```makefile",
  "build: deps",
  "\tcargo build",
  "```",
  "",
].join("\n");

test("fenced code of the new languages takes each theme's colours in the editor (30.1)", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page
    .getByRole("region", { name: "Files" })
    .getByRole("treeitem", { name: "README.md" })
    .dblclick();
  const view = page.getByRole("region", { name: "README.md" });
  await view.locator(".cm-line").first().click();
  await page.keyboard.press(`${mod}+a`);
  await page.keyboard.insertText(TEXT);
  const content = view.locator(".cm-content");
  const token = (text: string) =>
    content
      .locator("span")
      .filter({ hasText: new RegExp(`^${text.replace(/[$()]/g, "\\$&")}$`) })
      .first();

  for (const [theme, colors] of Object.entries(THEMES)) {
    await page.evaluate((t) => {
      document.documentElement.dataset.theme = t;
    }, theme);
    // YAML's plain value, as a string.
    await expect(token("ubuntu-latest")).toHaveCSS("color", colors.string);
    // JSON with comments: the comment, and the key as JSON colours it.
    await expect(token("// the compiler")).toHaveCSS("color", colors.comment);
    await expect(token('"strict"')).toHaveCSS("color", colors.name);
    // Prisma and GraphQL, Hive's own modes.
    await expect(token("model")).toHaveCSS("color", colors.keyword);
    await expect(token("@id")).toHaveCSS("color", colors.type);
    await expect(token("query")).toHaveCSS("color", colors.keyword);
    await expect(token("ID")).toHaveCSS("color", colors.type);
    // A Makefile's target.
    await expect(token("build")).toHaveCSS("color", colors.function);
    await view.screenshot({ path: `target/e2e/highlighting-${theme}.png` });
  }
});

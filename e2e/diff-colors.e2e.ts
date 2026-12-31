import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

/** The colour `token` resolves to, as the browser computes a background with it. */
const color = (page: Page, token: string) =>
  page.evaluate((token) => {
    const probe = document.createElement("div");
    probe.style.backgroundColor = `var(${token})`;
    document.body.append(probe);
    const value = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return value;
  }, token);

const cssVar = (page: Page, name: string) =>
  page.evaluate((name) => getComputedStyle(document.documentElement).getPropertyValue(name), name);

async function pick(page: Page, label: string, option: string) {
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Appearance" }).click();
  const segments = dialog.getByRole("group", { name: label });
  if (label === "Theme") {
    await dialog.getByRole("combobox", { name: label }).click();
    await page.getByRole("option", { name: option }).click();
  } else await segments.getByRole("button", { name: option }).click();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
}

/** The diff view, the Diff panel's rows and counts and the gutter take the diff's colours. */
async function check(page: Page, panel: Locator, view: Locator) {
  const row = panel.getByRole("treeitem", { name: /session\.ts/ });
  await expect(row.locator(".status-letter")).toHaveCSS(
    "color",
    await color(page, "--diff-modified"),
  );
  await expect(panel.locator(".count-added").first()).toHaveCSS(
    "color",
    await color(page, "--diff-added"),
  );
  await expect(panel.locator(".count-removed").first()).toHaveCSS(
    "color",
    await color(page, "--diff-removed"),
  );
  await expect(view.locator(".cm-changedLine").first()).toHaveCSS(
    "background-color",
    await color(page, "--diff-added-line"),
  );
  await expect(view.locator(".cm-deletedChunk").first()).toHaveCSS(
    "background-color",
    await color(page, "--diff-removed-line"),
  );
  await expect(view.locator(".cm-changedLineGutter").first()).toHaveCSS(
    "background-color",
    await color(page, "--diff-added"),
  );
}

test("the diff colours follow the setting, Standard or Color-blind, in One Dark and One Light (28.6)", async ({
  page,
}) => {
  await page.goto("/");
  // A new install shows Hive Dark (33.20): this checks One Dark's.
  await pickTheme(page, "one-dark");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  for (const name of ["src", "auth"]) {
    await panel
      .getByRole("treeitem")
      .filter({ has: page.getByText(name, { exact: true }) })
      .click();
  }
  await panel.getByRole("treeitem", { name: /session\.ts/ }).click();
  const view = page.getByRole("region", { name: "src/auth/session.ts" });
  await expect(view.locator(".cm-changedLine").first()).toBeVisible();

  // Standard: the git status colours' hues, at AA contrast (28.24).
  expect(await cssVar(page, "--diff-added")).toBe("#a4c384");
  expect(await cssVar(page, "--diff-removed")).toBe("#f5a3a7");
  await check(page, panel, view);
  await page.screenshot({ path: "target/e2e/diff-colors-standard-dark.png" });

  await pick(page, "Diff colors", "Color-blind");
  await expect.poll(() => cssVar(page, "--diff-added")).toBe("#85beff");
  expect(await cssVar(page, "--diff-removed")).toBe("#f7ad6e");
  await check(page, panel, view);
  await page.screenshot({ path: "target/e2e/diff-colors-color-blind-dark.png" });

  await pick(page, "Theme", "One Light");
  await expect.poll(() => cssVar(page, "--bg")).toBe("#f0f0ee");
  expect(await cssVar(page, "--diff-added")).toBe("#0b56b5");
  expect(await cssVar(page, "--diff-removed")).toBe("#943f00");
  await check(page, panel, view);
  await page.screenshot({ path: "target/e2e/diff-colors-color-blind-light.png" });

  await pick(page, "Diff colors", "Standard");
  await expect.poll(() => cssVar(page, "--diff-added")).toBe("#406338");
  expect(await cssVar(page, "--diff-removed")).toBe("#a03728");
  await check(page, panel, view);
  await page.screenshot({ path: "target/e2e/diff-colors-standard-light.png" });
});

/** The contrast of `row`'s text on its background over the pane, as shown. */
const contrastOf = (row: Locator) =>
  row.evaluate((e) => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1;
    const ctx = canvas.getContext("2d") as CanvasRenderingContext2D;
    const luminance = (...colors: string[]) => {
      for (const color of colors) {
        ctx.fillStyle = color;
        ctx.fillRect(0, 0, 1, 1);
      }
      const [r, g, b] = [...ctx.getImageData(0, 0, 1, 1).data].map((v) => {
        const c = v / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const pane = getComputedStyle(e.closest(".cm-editor") as Element).backgroundColor;
    const { color, backgroundColor } = getComputedStyle(e);
    const [low, high] = [luminance(pane, backgroundColor), luminance(color)].sort((a, b) => a - b);
    return { ratio: (high + 0.05) / (low + 0.05), backgroundColor };
  });

test("the diff's collapsed lines pass AA and react to the pointer, in every built-in theme (35.1)", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  for (const name of ["src", "auth"]) {
    await panel
      .getByRole("treeitem")
      .filter({ has: page.getByText(name, { exact: true }) })
      .click();
  }
  await panel.getByRole("treeitem", { name: /session\.ts/ }).click();
  const row = page.locator(".file-view .cm-collapsedLines").first();
  await expect(row).toBeVisible();
  for (const theme of ["hive-dark", "hive-light", "one-dark", "one-light"]) {
    await pickTheme(page, theme);
    await page.mouse.move(700, 10);
    const rest = await contrastOf(row);
    await row.hover();
    const hovered = await contrastOf(row);
    expect(rest.ratio, `${theme}, at rest`).toBeGreaterThanOrEqual(4.5);
    expect(hovered.ratio, `${theme}, hovered`).toBeGreaterThanOrEqual(4.5);
    expect(hovered.backgroundColor).not.toBe(rest.backgroundColor);
  }
});

for (const theme of ["hive-dark", "hive-light"]) {
  test(`a comment on an added line, and on its changed words, passes AA in ${theme} (39.14)`, async ({
    page,
  }) => {
    await page.goto("/");
    await page
      .getByRole("navigation", { name: "Projects" })
      .getByRole("button", { name: "fix-login" })
      .click();
    await pickTheme(page, theme);
    const panel = page.getByRole("complementary", { name: "Side panel" });
    await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
    for (const name of ["src", "auth"]) {
      await panel
        .getByRole("treeitem")
        .filter({ has: page.getByText(name, { exact: true }) })
        .click();
    }
    await panel.getByRole("treeitem", { name: /session\.ts/ }).click();
    const view = page.getByRole("region", { name: "src/auth/session.ts" });
    const comment = view.locator(".cm-changedLine .tok-comment").first();
    await expect(comment).toHaveText("// 30 days");
    await expect(comment).toHaveCSS("color", await color(page, "--diff-comment"));
    // One on a line that did not change keeps its own.
    const plain = view.locator(".cm-line:not(.cm-changedLine) .tok-comment").first();
    await expect(plain).toHaveCSS("color", await color(page, "--syn-comment"));
    expect(await color(page, "--diff-comment")).not.toBe(await color(page, "--syn-comment"));
    await expectNoAxeViolations(page, [".cm-changedLine .tok-comment"]);
  });
}

import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";
import { cssVar, ONE_LIGHT, pickTheme, THEMES } from "./theme";

// 30.5d: the app applies the theme the service resolved (docs/spike/themes.md §8), here the mock
// service's: the built-ins (every variable as the service writes it), a theme of yours, one
// that can't be used, a live edit of a theme's file, and "Theme: Select…" in the palette.

/** A new install's theme, Hive Dark (33.20): what the mock service shows first. */
const NEW_INSTALL_BG = THEMES["hive-dark"]?.vars["--bg"];

/** Terminal 1's colours, line height and font, read from the page's own terminal manager. */
function terminal(page: Page) {
  return page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const { theme, lineHeight, fontFamily } = terminal(1).options;
    return { background: theme?.background, lineHeight, fontFamily };
  });
}

/** fix-login with a terminal open, and Settings → Appearance. */
async function appearance(page: Page) {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect.poll(async () => (await terminal(page)).background).toBe(NEW_INSTALL_BG);
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Appearance" }).click();
  const pick = async (option: string) => {
    await dialog.getByRole("combobox", { name: "Theme" }).click();
    await page.getByRole("option", { name: option }).click();
  };
  return { dialog, pick };
}

for (const id of ["one-dark", "one-light", "hive-dark", "hive-light"]) {
  test(`${id}: every variable is the service's, the terminal and the window follow (30.5)`, async ({
    page,
  }) => {
    await page.goto("/");
    await expect(page.getByRole("navigation", { name: "Projects" })).toBeVisible();
    await pickTheme(page, id);
    const theme = id === "one-light" ? ONE_LIGHT : THEMES[id];
    const vars = theme?.vars ?? {};
    const shown = await page.evaluate(
      (names) => names.map((n) => getComputedStyle(document.documentElement).getPropertyValue(n)),
      Object.keys(vars),
    );
    expect(Object.fromEntries(Object.keys(vars).map((n, i) => [n, shown[i]]))).toEqual(vars);
    expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe(
      theme?.appearance,
    );
    // One <style>, replaced on each theme.
    await pickTheme(page, id === "one-dark" ? "one-light" : "one-dark");
    await pickTheme(page, id);
    expect(await page.locator("style#theme").count()).toBe(1);
  });
}

test("a theme of yours applies whole: the page, the terminal, its hints and warnings", async ({
  page,
}) => {
  const { dialog, pick } = await appearance(page);
  await pick("Dusk (dark)");
  await expect.poll(() => cssVar(page, "--bg")).toBe("#1e2127");
  expect(await cssVar(page, "--accent")).toBe("#e5c07b");
  await expect.poll(async () => (await terminal(page)).background).toBe("#1e2127");
  expect((await terminal(page)).lineHeight).toBe(1.2);
  // Its file's own text, as text.
  await expect(dialog.getByText("dusk.json: colors.bgg is not a theme key")).toBeVisible();
  // On One Dark, not Hive's pair: the identity's hint, a line, never a refusal (33.20).
  await expect(
    dialog.getByText(/^Hive's own colors .* come with Hive Dark and Hive Light/),
  ).toBeVisible();
  const warnings = dialog.getByText("3 contrast warnings");
  await warnings.click();
  await expect(dialog.getByText("colors.text-3 on colors.panel: 1.59:1, needs 3:1")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Edit theme" })).toBeVisible();
  await dialog.screenshot({ path: "target/30.5d/settings-dusk.png" });
});

test("a theme that can't be used shows One Dark, its problem, and a toast once", async ({
  page,
}) => {
  const { dialog, pick } = await appearance(page);
  await pick("Broken (dark, 1 problem)");
  const problem =
    "Broken cannot be used: broken.json: extends nowhere, which is not a theme. Showing One Dark.";
  await expect(dialog.locator(".setting").getByText(problem)).toHaveClass("field-error");
  const toasts = page.getByRole("status", { name: "Messages" }).getByText(problem);
  await expect(toasts).toHaveCount(1);
  expect(await cssVar(page, "--bg")).toBe("#282c33");
  await dialog.screenshot({ path: "target/30.5d/settings-broken.png" });
  // Shown again later: no second toast for the same problem.
  await pick("Dusk (dark)");
  await expect.poll(() => cssVar(page, "--bg")).toBe("#1e2127");
  await pick("Broken (dark, 1 problem)");
  await expect.poll(() => cssVar(page, "--bg")).toBe("#282c33");
  await expect(toasts).toHaveCount(1);
});

test("an edit of the theme's file shows at once (the service's live reload)", async ({ page }) => {
  const { dialog, pick } = await appearance(page);
  await pick("Dusk (dark)");
  await expect.poll(() => cssVar(page, "--accent")).toBe("#e5c07b");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  // The mock's stand-in for saving dusk.json in an editor.
  await page.locator(".xterm").last().click();
  await page.keyboard.type("theme-edit\r");
  await expect.poll(() => cssVar(page, "--accent")).toBe("#c678dd");
  expect(await cssVar(page, "--bg")).toBe("#1e2127");
});

test("Theme: Select… previews each theme the arrows reach, and Esc goes back", async ({ page }) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("Theme: Select");
  await page.keyboard.press("Enter");
  const picker = page.getByRole("dialog", { name: "Select a theme" });
  await expect(picker).toBeVisible();
  // From System, the first row: two rows down is One Light.
  for (let i = 0; i < 2; i++) await page.keyboard.press("ArrowDown");
  await expect.poll(() => cssVar(page, "--bg")).toBe("#f0f0ee");
  await picker.screenshot({ path: "target/30.5d/palette-one-light.png" });
  await page.keyboard.press("Escape");
  await expect(picker).toBeHidden();
  await expect.poll(() => cssVar(page, "--bg")).toBe(NEW_INSTALL_BG);
  // Enter keeps the one reached.
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("Theme: Select");
  await page.keyboard.press("Enter");
  await page.keyboard.type("dusk");
  await page.keyboard.press("Enter");
  await expect.poll(() => cssVar(page, "--bg")).toBe("#1e2127");
});

test("a plugin's theme is listed under the plugin's name and applies whole (31.2c)", async ({
  page,
}) => {
  const { dialog, pick } = await appearance(page);
  await dialog.getByRole("combobox", { name: "Theme" }).click();
  const group = page.getByRole("group", { name: "Dusk Pack (dusk-pack)" });
  await expect(group).toContainText("Dawn (light)");
  await page.keyboard.press("Escape");
  await pick("Dawn (light)");
  await expect.poll(() => cssVar(page, "--accent")).toBe("#a626a4");
  // A light theme: One Light under its accent, the page and the terminal too.
  expect(await cssVar(page, "--bg")).toBe("#f0f0ee");
  expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe(
    "light",
  );
  await expect.poll(async () => (await terminal(page)).background).toBe("#f0f0ee");
  // Not a file of yours: no Edit theme, only New theme… to extend it.
  await expect(dialog.getByRole("button", { name: "Edit theme" })).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "New theme…" })).toBeVisible();
});

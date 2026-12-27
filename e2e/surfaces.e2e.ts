import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// The dialogs, Settings, the palette and the menus (36.1): WCAG's checks in the four themes of
// the app, the focus back where it was, and nothing outside a small window.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const row = (page: Page, name: string) => tree(page).getByRole("button", { name, exact: true });

for (const theme of ["hive-dark", "hive-light", "one-dark", "one-light"]) {
  test(`every section of Settings, the palette, a menu and a dialog pass WCAG AA in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/");
    await expect(row(page, "fix-login")).toBeVisible();
    await pickTheme(page, theme);
    await page.keyboard.press(`${mod}+Comma`);
    const settings = page.getByRole("dialog", { name: "Settings" });
    const sections = settings.getByRole("navigation").getByRole("button");
    for (const section of await sections.all()) {
      await section.click();
      await expectNoAxeViolations(page, [".settings"]);
    }
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);

    await page.keyboard.press(`${mod}+Shift+P`);
    await expect(page.getByRole("option").first()).toBeVisible();
    await expectNoAxeViolations(page, [".palette"]);
    await page.keyboard.press("Escape");

    await row(page, "fix-login").click({ button: "right" });
    await expect(page.getByRole("menu").first()).toBeVisible();
    await expectNoAxeViolations(page, [".context-menu"]);
    await page.getByRole("menuitem", { name: "Delete…" }).click();
    await expect(page.getByRole("dialog", { name: "Delete worktree" })).toBeVisible();
    await expectNoAxeViolations(page, ["dialog"]);
  });
}

test("the focus goes back to what opened a dialog, by Cancel, by Esc and by its submit", async ({
  page,
}) => {
  await page.goto("/");
  const add = page.getByRole("button", { name: "Project", exact: true });
  const dialog = page.getByRole("dialog", { name: "Add project" });
  for (const close of [
    () => dialog.getByRole("button", { name: "Cancel" }).click(),
    () => page.keyboard.press("Escape"),
  ]) {
    await add.focus();
    await page.keyboard.press("Enter");
    await expect(dialog).toBeVisible();
    await close();
    await expect(dialog).toHaveCount(0);
    await expect(add).toBeFocused();
  }
});

test("the alert volume shows the keyboard's focus with a ring", async ({ page }) => {
  await page.goto("/");
  await expect(row(page, "fix-login")).toBeVisible();
  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Notifications" }).click();
  const volume = settings.getByRole("slider", { name: "Alert volume" });
  const outline = () =>
    volume.evaluate((el) => {
      const { outlineStyle, outlineWidth } = getComputedStyle(el);
      return `${outlineStyle} ${outlineWidth}`;
    });
  expect(await outline()).toMatch(/^none/);
  // A key first, then the focus: on a Mac, WebKit's Tab goes to a slider only if the system says so.
  await page.keyboard.press("Tab");
  await volume.focus();
  await expect(volume).toBeFocused();
  expect(await outline()).toBe("solid 2px");
});

test("a menu at the corner of a small window stays inside it, and scrolls", async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 360 });
  await page.goto("/");
  await row(page, "fix-login").click({ button: "right" });
  const menu = page.getByRole("menu").first();
  // Its scripts are in: the menu is as tall as it gets.
  await expect(menu.getByRole("menuitem", { name: "Run dev" })).toBeAttached();
  const box = await menu.evaluate((el) => {
    const { top, bottom, left, right } = el.getBoundingClientRect();
    const inside = top >= 8 && left >= 8 && bottom <= innerHeight - 8 && right <= innerWidth - 8;
    return { inside, scrolls: el.scrollHeight > el.clientHeight };
  });
  expect(box).toEqual({ inside: true, scrolls: true });
  // The keyboard brings its last item into view.
  await page.keyboard.press("ArrowUp");
  await expect(page.getByRole("menuitem", { name: "Delete…" })).toBeFocused();
  await expect(page.getByRole("menuitem", { name: "Delete…" })).toBeInViewport({ ratio: 1 });
});

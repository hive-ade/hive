import { expect, type Locator, type Page, test } from "@playwright/test";
import { pickTheme, THEMES } from "./theme";

// The frame (34.1): its rows and buttons take the frame's own steps of ink; what opens from it
// (the bell's list, the space switcher's list) floats on the theme's surface and keeps the
// theme's `--selected` (36.1; `--hover` before).

const rgb = (hex: string) => {
  const [r, g, b] = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16));
  return `rgb(${r}, ${g}, ${b})`;
};
const background = (el: Locator) => el.evaluate((e) => getComputedStyle(e).backgroundColor);

/** A fake agent in fix-login, waiting for the user: one item in the bell's list. */
async function waitingAgent(page: Page) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login", exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree.locator(".tree-row.agent")).toHaveCount(1);
  await page.keyboard.type("state waiting_you");
  await page.keyboard.press("Enter");
  await expect(page.locator(".pending-bell .pending-count")).toHaveText("1");
}

test("the frame's steps stay its own: a list that opens from it keeps the theme's selection", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.getByRole("button", { name: "fix-login" })).toBeVisible();
  await pickTheme(page, "hive-dark");
  const themeHover = rgb(THEMES["hive-dark"]?.vars["--hover"] as string);
  await waitingAgent(page);

  // A tree row under the pointer: the frame's 4 % step, not the theme's hover.
  const row = tree.locator(".tree-row", { hasText: "feat-checkout" }).first();
  await row.hover();
  const frameHover = await background(row);
  expect(frameHover).not.toBe(themeHover);
  expect(frameHover).not.toBe("rgba(0, 0, 0, 0)");

  // The bell's list (inside the title bar): its focused item is on the theme's selection.
  const bell = page.locator(".pending-bell");
  await bell.focus();
  await page.keyboard.press("Enter");
  const menu = page.getByRole("menu", { name: "Notifications" });
  const item = menu.getByRole("menuitem").first();
  await expect(item).toBeFocused();
  const themeSelected = rgb(THEMES["hive-dark"]?.vars["--selected"] as string);
  await expect(item).toHaveCSS("background-color", themeSelected);
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);

  // The space switcher's list (inside the sidebar): its active option too.
  const space = tree.getByRole("combobox", { name: "Space" });
  await space.focus();
  await page.keyboard.press("ArrowDown");
  const active = page.locator(".space-list [role=option][data-active=true]");
  await expect(active).toHaveCount(1);
  await expect(active).toHaveCSS("background-color", themeSelected);
  await page.keyboard.press("Escape");
});

test("Tab from a worktree's last badge reaches its new chat button, not the page (34.1)", async ({
  page,
  browserName,
}) => {
  // WebKit's Tab skips buttons unless the system's keyboard navigation is on.
  test.skip(browserName === "webkit", "Chromium's Tab order");
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  const row = tree.locator(".tree-row.worktree", { hasText: "fix-login" });
  await expect(row).toBeVisible();
  await row.locator(".run-badge").focus();
  await page.keyboard.press("Tab");
  await expect(tree.getByRole("button", { name: "New chat in fix-login" })).toBeFocused();
  // Gone on, it hides again.
  await page.keyboard.press("Tab");
  await expect(row.locator(".new-chat")).toBeHidden();
});

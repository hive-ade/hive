import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 36.9: an agent that waits for the user is kept pending, or put off with a reminder, from its
// row's menu, the bell's list and its tab's menu, with the keyboard once open.

const bell = (page: Page) => page.locator(".pending-bell");
const row = (page: Page, i: number) => page.locator(".tree-row.agent").nth(i);
const menu = (page: Page) => page.getByRole("menu", { name: "Agent Claude" });
const item = (page: Page, name: string) => page.getByRole("menuitem", { name });

for (const theme of ["one-dark", "one-light"]) {
  test(`an agent put off leaves the count until its reminder is cancelled (${theme})`, async ({
    page,
  }) => {
    await page.goto("/?mock=states");
    await pickTheme(page, theme);
    // shop's fix-login waits for a permission, feat-checkout for you, api failed.
    await expect(bell(page).locator(".pending-count")).toHaveText("3");
    await row(page, 1).getByRole("button").click({ button: "right" });
    await expect(item(page, "Keep pending")).toBeFocused();
    await expectNoAxeViolations(page, [".context-menu"]);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await expect(item(page, "Remind me in 1 h")).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(menu(page)).toHaveCount(0);
    await expect(bell(page).locator(".pending-count")).toHaveText("2");
    const cell = row(page, 1).locator(".state-icon");
    await expect(cell).toHaveAttribute(
      "aria-label",
      "waiting for permission, reminder tomorrow at 09:00",
    );
    await expect(cell).toHaveAttribute("data-muted", "true");
    await expect(row(page, 1)).toHaveAttribute("title", /Reminder tomorrow at 09:00/);
    await page.screenshot({ path: `target/e2e/remind-${theme}.png` });
    // F8 goes past it: the most urgent one pending is api's, which failed.
    await page.keyboard.press("F8");
    await expect(row(page, 3)).toHaveAttribute("data-selected", "true");
    // Cancelled, by the menu's last item but "Timeline…" (37.8) and "CPU and memory…" (37.7).
    await row(page, 1).getByRole("button").click({ button: "right" });
    await expect(item(page, "Keep pending")).toBeFocused();
    await expect(menu(page)).toContainText("Cancel remindertomorrow at 09:00");
    await expectNoAxeViolations(page, [".context-menu"]);
    await page.screenshot({ path: `target/e2e/remind-menu-${theme}.png` });
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("Enter");
    await expect(cell).toHaveAttribute("aria-label", "waiting for permission");
    await expect(bell(page).locator(".pending-count")).toHaveText("3");
  });
}

test("the bell's list opens an agent's menu with the right arrow, the focus back on the bell", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  await expect(bell(page).locator(".pending-count")).toHaveText("3");
  await bell(page).focus();
  await page.keyboard.press("Enter");
  const list = page.getByRole("menu", { name: "Notifications" });
  await expect(list.locator(".inbox-pending")).toHaveCount(3);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowRight");
  await expect(list).toHaveCount(0);
  // Kept from here, it alone stays in the count the open bell cleared.
  await expect(item(page, "Keep pending")).toBeFocused();
  await expect(bell(page).locator(".pending-count")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(bell(page)).toBeFocused();
  await expect(bell(page).locator(".pending-count")).toHaveText("1");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowDown");
  await expect(bell(page).locator(".pending-count")).toHaveText("1");
  await page.keyboard.press("ArrowRight");
  await expect(item(page, "Stop keeping pending")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(bell(page).locator(".pending-count")).toHaveCount(0);
  // The second of the list, api's, which failed, is the one put off.
  await expect(row(page, 3).locator(".state-icon")).toHaveAttribute("aria-label", /reminder/);
  await page.keyboard.press("Enter");
  await expect(list.locator(".inbox-pending")).toHaveCount(2);
});

test("a tab's menu puts its agent off and the reminder brings it back; kept, it counts", async ({
  page,
}) => {
  await page.clock.install();
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login", exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const tab = page.getByRole("tablist").getByRole("tab", { name: "fix-login" });
  await expect(tab).toHaveAttribute("aria-selected", "true");
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  const cell = page.locator(".tree-row.agent .state-icon");
  await expect(cell).toHaveAttribute("aria-label", "idle");
  const tabMenu = page.getByRole("menu", { name: "Terminal" });
  await tab.click({ button: "right" });
  await expect(tabMenu).toBeVisible();
  await expect(item(page, "Keep pending")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(bell(page).locator(".pending-count")).toHaveText("1");
  await tab.click({ button: "right" });
  await expect(item(page, "Stop keeping pending")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(bell(page).locator(".pending-count")).toHaveCount(0);
  await expect(cell).toHaveAttribute("aria-label", /^idle, reminder/);
  await page.clock.fastForward("30:01");
  await expect(bell(page).locator(".pending-count")).toHaveText("1");
  await expect(cell).toHaveAttribute("aria-label", "idle");
  await bell(page).click();
  const inbox = page.getByRole("menu", { name: "Notifications" });
  await expect(inbox).toContainText("is waiting for you");
});

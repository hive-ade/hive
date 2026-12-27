import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 36.15: the current space is silenced from the switcher's list, with the keyboard; the switcher
// says so and until when, whatever the space's name, and the silence ends by itself.

const LONG = "Migration of the old payments platform to the new region, second wave";
const picker = (page: Page) => page.getByRole("combobox", { name: "Space" });
const option = (page: Page, name: string | RegExp) => page.getByRole("option", { name });
const dialog = (page: Page) => page.getByRole("dialog", { name: /^Silence / });

for (const theme of ["one-dark", "one-light"]) {
  test(`a space is silenced for an hour with the keyboard and says until when (${theme})`, async ({
    page,
    browserName,
  }) => {
    // On macOS WebKit reaches buttons with Option held.
    const tab = browserName === "webkit" ? "Alt+Tab" : "Tab";
    await page.clock.install({ time: new Date(2026, 11, 26, 14, 40) });
    await page.goto("/?mock=states");
    await pickTheme(page, theme);
    const count = page.locator(".pending-bell .pending-count");
    await expect(count).toHaveText("3");
    await picker(page).focus();
    await page.keyboard.press("Enter");
    await page.keyboard.press("End");
    await expect(option(page, "Silence this space…")).toHaveAttribute("data-active", "true");
    await page.keyboard.press("Enter");
    await expect(dialog(page)).toContainText("Silence Default");
    await expect(dialog(page)).toContainText("For 1 hour (until 15:40)");
    const except = page.getByRole("checkbox", { name: "Still alert for permissions and errors" });
    await expect(except).toBeChecked();
    await expectNoAxeViolations(page, [".dialog"]);
    await page.screenshot({ path: `target/e2e/silence-dialog-${theme}.png` });
    // Every control by the keyboard.
    await expect(page.getByRole("combobox", { name: "Silence it" })).toBeFocused();
    await page.keyboard.press(tab);
    await expect(except).toBeFocused();
    await page.keyboard.press(tab);
    await page.keyboard.press(tab);
    await expect(page.getByRole("button", { name: "Silence", exact: true })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(dialog(page)).toHaveCount(0);
    await expect(picker(page)).toHaveAccessibleDescription("Silenced until 15:40");
    await expect(picker(page).locator(".space-silenced")).toContainText("15:40");
    // What waits for the user counts as before.
    await expect(count).toHaveText("3");
    // Not checked: the focus back on the switcher once the service's answer closes the dialog,
    // which the shared `Dialog` does not do yet (36.1).
    await picker(page).click();
    await expect(option(page, "Default silenced until 15:40")).toBeVisible();
    await expect(option(page, "Change silence…")).toBeVisible();
    await expect(option(page, "Turn alerts on again")).toBeVisible();
    await expectNoAxeViolations(page, [".space-select", ".space-list"]);
    await page.screenshot({ path: `target/e2e/silence-list-${theme}.png` });
    await page.keyboard.press("Escape");
    // Over by itself.
    await page.clock.fastForward("01:00:01");
    await expect(picker(page).locator(".space-silenced")).toHaveCount(0);
  });

  test(`a long space name gives way to until when (${theme})`, async ({ page }) => {
    await page.clock.install({ time: new Date(2026, 11, 26, 14, 40) });
    await page.goto("/");
    await pickTheme(page, theme);
    await picker(page).click();
    await option(page, "Edit space…").click();
    const edit = page.getByRole("dialog", { name: "Edit space" });
    await edit.getByLabel("Name", { exact: true }).fill(LONG);
    await page.keyboard.press("Enter");
    await expect(edit).toHaveCount(0);
    await picker(page).click();
    await option(page, "Silence this space…").click();
    await dialog(page).getByRole("combobox", { name: "Silence it" }).click();
    await option(page, "Until tomorrow at 09:00").click();
    await expect(dialog(page)).toContainText("Until tomorrow at 09:00");
    await page.screenshot({ path: `target/e2e/silence-long-dialog-${theme}.png` });
    await page.getByRole("button", { name: "Silence", exact: true }).click();
    const said = picker(page).locator(".space-silenced");
    await expect(picker(page)).toHaveAccessibleDescription("Silenced until Sun 09:00");
    /** The mark whole inside the switcher, the name cut before it. */
    const whole = async () => {
      const box = await picker(page).boundingBox();
      const mark = await said.boundingBox();
      const name = await picker(page).locator(".select-value").boundingBox();
      if (!box || !mark || !name) throw new Error("not drawn");
      expect(mark.x + mark.width).toBeLessThanOrEqual(box.x + box.width);
      expect(name.x + name.width).toBeLessThanOrEqual(mark.x);
      return name.width;
    };
    expect(await whole()).toBeGreaterThan(24);
    await picker(page).click();
    const row = option(page, `${LONG} silenced until Sun 09:00`);
    await expect(row.locator(".space-silenced")).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: `target/e2e/silence-long-${theme}.png` });
    await option(page, "Turn alerts on again").click();
    await expect(said).toHaveCount(0);
  });
}

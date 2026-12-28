import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 37.9 against the mock transport: the user's own alert rules, written in Settings with the
// keyboard alone, and what an agent that meets one shows (the mock's typed `rule <name>`).

/** Presses Tab until `name` has the focus; WebKit on macOS skips the buttons with a plain one. */
async function tabTo(page: Page, role: "button" | "checkbox" | "textbox", name: string | RegExp) {
  const target = page.getByRole("dialog").getByRole(role, { name });
  const webkit = page.context().browser()?.browserType().name() === "webkit";
  const tab = webkit && process.platform === "darwin" ? "Alt+Tab" : "Tab";
  for (let i = 0; i < 60; i++) {
    if (await target.evaluate((el) => el === document.activeElement)) return;
    await page.keyboard.press(tab);
  }
  throw new Error(`no Tab reaches ${name}`);
}

async function openRules(page: Page) {
  await page.keyboard.press("ControlOrMeta+,");
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("searchbox", { name: "Search settings" }).fill("alert rules");
  const rules = dialog.getByRole("group", { name: "Alert rules" });
  await expect(rules).toBeVisible();
  return { dialog, rules };
}

/** Nothing in the dialog's pane is wider than it. */
async function expectFits(page: Page) {
  const wide = await page
    .locator(".settings-body")
    .evaluate((el) => el.scrollWidth - el.clientWidth);
  expect(wide).toBe(0);
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`a rule is added, edited and removed with the keyboard (${theme})`, async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 500 });
    await page.goto("/");
    await pickTheme(page, theme);
    const { dialog, rules } = await openRules(page);
    await expect(rules.locator(".alert-rules-none")).toBeVisible();
    await page.screenshot({ path: `target/e2e/alert-rules-empty-${theme}.png` });
    await expectNoAxeViolations(page, [".dialog"]);

    await tabTo(page, "button", "Add a rule");
    await page.keyboard.press("Enter");
    const kind = rules.getByRole("combobox", { name: "When an agent" });
    await expect(kind).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await page.screenshot({ path: `target/e2e/alert-rules-kinds-${theme}.png` });
    await page.keyboard.press("Enter");
    await expect(kind).toHaveText("wants to run a command");
    await tabTo(page, "textbox", "Text in the command");
    await page.keyboard.type("terraform apply");
    await tabTo(page, "checkbox", "Play the alert tone");
    await page.keyboard.press("Space");
    await rules.getByRole("button", { name: "Add", exact: true }).scrollIntoViewIfNeeded();
    await page.screenshot({ path: `target/e2e/alert-rules-form-${theme}.png` });
    await expectNoAxeViolations(page, [".dialog"]);
    await expectFits(page);
    // Enter in the form adds it, as the button does.
    await tabTo(page, "textbox", /^Name/);
    await expect(rules.getByRole("textbox", { name: /^Name/ })).toHaveValue("Command");
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("Infrastructure");
    await page.keyboard.press("Enter");
    const row = rules.locator(".alert-rule");
    const line = "Wants to run a command with “terraform apply” · tone, notification";
    await expect(row.locator(".alert-rule-line")).toHaveText(line);
    await expect(rules.getByRole("button", { name: "Add a rule" })).toBeFocused();

    // A name as long as may be is cut, with its actions in the pane.
    await tabTo(page, "button", "Edit Infrastructure");
    await page.keyboard.press("Enter");
    await tabTo(page, "textbox", /^Name/);
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("W".repeat(60));
    await page.keyboard.press("Enter");
    const name = "W".repeat(60);
    await expect(rules.getByRole("button", { name: `Edit ${name}` })).toBeFocused();
    await expectFits(page);
    await expectNoAxeViolations(page, [".dialog"]);
    await page.screenshot({ path: `target/e2e/alert-rules-row-${theme}.png` });

    await tabTo(page, "checkbox", name);
    await page.keyboard.press("Space");
    await expect(row).toHaveAttribute("data-off", "true");
    await tabTo(page, "button", `Remove ${name}`);
    await page.keyboard.press("Enter");
    await expect(row).toHaveCount(0);
    await expect(rules.getByRole("button", { name: "Add a rule" })).toBeFocused();
    await expect(dialog.getByRole("alert")).toHaveCount(0);
  });

  test(`an agent that meets a rule is a row of the bell (${theme})`, async ({ page }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    const { rules } = await openRules(page);
    await rules.getByRole("button", { name: "Add a rule" }).click();
    await rules.getByRole("textbox", { name: "File", exact: true }).fill(".env");
    await rules.getByRole("textbox", { name: /^Name/ }).fill("Secrets");
    await rules.getByRole("button", { name: "Add", exact: true }).click();
    await expect(rules.locator(".alert-rule")).toHaveCount(1);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);

    const tree = page.getByRole("navigation", { name: "Projects" });
    await tree.getByRole("button", { name: "fix-login" }).click();
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    const tab = page.getByRole("tablist").getByRole("tab", { name: "fix-login" });
    await expect(tab).toHaveAttribute("aria-selected", "true");
    await page.keyboard.type("claude");
    await page.keyboard.press("Enter");
    await expect(tree.locator(".tree-row.agent")).toHaveCount(1);
    await page.keyboard.type("rule Secrets");
    await page.keyboard.press("Enter");

    // It waits for nothing: no count.
    await page.locator(".pending-bell").click();
    const row = page.getByRole("menuitem", { name: /matched “Secrets”/ });
    await expect(row).toBeEnabled();
    await expect(page.locator(".pending-count")).toHaveCount(0);
    await expectNoAxeViolations(page, [".inbox"]);
    await page.screenshot({ path: `target/e2e/alert-rules-bell-${theme}.png` });
    await row.click();
    await expect(page.getByRole("menu")).toHaveCount(0);
  });
}

import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";

// 29.16: on alice's Hive (`?mock=guest`, shared), the bell's menu switches "Alert me for every
// shared agent"; it is this app's own setting, kept between runs, and alice's Hive is told.

/** Where the axe checks look: what 29.16 added (the item focused, then not). */
const AXE_SETTING = ".inbox [role=menuitemcheckbox]";

/** Opens the app with alice's Hive joined, in `theme`, and the bell's menu. */
async function inbox(page: Page, theme: string) {
  await page.goto("/?mock=guest");
  await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  await page.evaluate((t) => {
    document.documentElement.dataset.theme = t;
  }, theme);
  await page.getByRole("button", { name: /notifications/i }).click();
  return page.getByRole("menuitemcheckbox", { name: "Alert me for every shared agent" });
}

/** What the mock's services were last told (`mockAlertFor`). */
const told = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/transport/mock.ts";
    const { mockAlertFor } = await import(/* @vite-ignore */ url);
    return mockAlertFor.every as boolean;
  });

for (const theme of ["one-dark", "one-light"]) {
  test(`the bell's menu alerts for every shared agent, kept between runs (${theme})`, async ({
    page,
  }) => {
    const setting = await inbox(page, theme);
    await expect(setting).toHaveAttribute("aria-checked", "false");
    await page.screenshot({ path: `target/e2e/alert-for-${theme}.png` });
    await expectNoAxeViolations(page, [AXE_SETTING]);
    // By the keys: the last item, switched with Enter; the menu stays open.
    await page.keyboard.press("ArrowUp");
    await expect(setting).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(setting).toHaveAttribute("aria-checked", "true");
    await expect.poll(() => told(page)).toBe(true);
    await expectNoAxeViolations(page, [AXE_SETTING]);
    // A new run keeps it, and tells alice's Hive again.
    await page.reload();
    const again = await inbox(page, theme);
    await expect(again).toHaveAttribute("aria-checked", "true");
    await expect.poll(() => told(page)).toBe(true);
    await again.click();
    await expect(again).toHaveAttribute("aria-checked", "false");
    await expect.poll(() => told(page)).toBe(false);
  });
}

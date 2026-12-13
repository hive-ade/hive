import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// 31.2e: a plugin's layout on the mock (`&layout=tidy`, the plugin "Tidy bar", as the service
// resolves it): the notifications bell hidden, the version moved first in the status bar's left;
// Settings → Appearance lists both changes and who made them.

/** The left edges of the status bar's version and connection. */
async function edges(page: Page) {
  const bar = page.locator("footer.statusbar");
  const version = await bar.locator(".app-version").boundingBox();
  const connection = await bar.locator(".connection").boundingBox();
  return { version: version?.x ?? Number.NaN, connection: connection?.x ?? Number.NaN };
}

test("a plugin hides the notifications bell and moves the version (31.2e)", async ({ page }) => {
  // Without it: the bell and the update offered in the title bar, the version at the status bar's
  // right end.
  await page.goto("/?mock=update");
  const update = page.getByRole("button", { name: "Restart to update to v9.9.9" });
  await expect(update).toBeVisible();
  await expect(page.locator(".pending-bell")).toBeVisible();
  const before = await edges(page);
  expect(before.version).toBeGreaterThan(before.connection);

  await page.goto("/?mock=update&layout=tidy");
  // The update is there (a plugin never hides it), the bell is not.
  await expect(update).toBeVisible();
  await expect(page.locator('[data-layout-id="statusbar.version"]')).toHaveCount(1);
  await expect(page.locator(".pending-bell")).toHaveCount(0);
  const after = await edges(page);
  expect(after.version).toBeLessThan(after.connection);
  const left = page.locator('[data-slot="statusbar.left"] [data-layout-id]');
  await expect(left.first()).toHaveAttribute("data-layout-id", "statusbar.version");

  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Appearance" }).click();
  const part = dialog.getByRole("region", { name: "Layout" });
  const rows = part.getByRole("listitem");
  await expect(rows).toHaveText([
    "Notifications bell (titlebar.pending)HiddenTidy bar (tidy-bar)",
    "Version (statusbar.version)Moved to the status bar, left: 1 of 2Tidy bar (tidy-bar)",
  ]);
  // The list and the group's button (its heading and help share every settings group's
  // colours).
  await expect(part.getByRole("button", { name: "Open settings file" })).toBeVisible();
  await expectNoAxeViolations(page, [
    ".layout-changes",
    'section[aria-labelledby="layout-title"] > button',
  ]);
});

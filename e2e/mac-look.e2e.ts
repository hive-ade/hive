import { expect, type Locator, type Page, test } from "@playwright/test";
import { mod } from "./host";
import { fontsIn } from "./ready";
import { ONE_LIGHT, pickTheme } from "./theme";

// D18.10 (a, b, d): a window that tiles, a System theme and the launch colour, and macOS' own
// cursor. D20.5: the prototype's scrollbars on every platform, native controls in the theme.

const MAC_UA =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
const LINUX_UA =
  "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

const box = async (l: Locator) => {
  const b = await l.boundingBox();
  if (!b) throw new Error("not visible");
  return b;
};

/** Waits for the mock service's settings and projects, then opens `n` terminals. */
async function terminals(page: Page, n: number) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.getByRole("button", { name: "fix-login" })).toBeVisible();
  for (let i = 0; i < n; i++) {
    await tree.getByRole("button", { name: "main", exact: true }).first().click();
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
  }
}

test.describe("half a 13-inch screen (18.32)", () => {
  test.skip(({ browserName }) => browserName !== "webkit", "a WebKit check");
  test.use({ userAgent: MAC_UA, viewport: { width: 700, height: 800 } });

  test("at 700 px the sidebar, the terminals and the panel sit side by side", async ({ page }) => {
    await page.goto("/");
    await terminals(page, 6);
    const sidebar = await box(page.getByRole("navigation", { name: "Projects" }));
    const area = await box(page.getByRole("region", { name: "Terminals" }));
    const panel = await box(page.getByRole("complementary", { name: "Side panel" }));
    expect(sidebar.x).toBe(0);
    expect(sidebar.x + sidebar.width).toBeLessThanOrEqual(area.x);
    expect(area.width).toBeGreaterThan(0);
    expect(area.x + area.width).toBeLessThanOrEqual(panel.x);
    expect(panel.x + panel.width).toBeLessThanOrEqual(700);
    // The page itself never scrolls sideways.
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(700);
    // Six tabs do not fit: the tab bar scrolls, within the terminals' width.
    const tabs = page.locator(".tabs");
    const bar = await box(tabs);
    expect(bar.x + bar.width).toBeLessThanOrEqual(area.x + area.width);
    const sizes = await tabs.evaluate((e) => [e.scrollWidth, e.clientWidth]);
    expect(sizes[0]).toBeGreaterThan(sizes[1] as number);
    await tabs.evaluate((e) => {
      e.scrollLeft = e.scrollWidth;
    });
    expect(await tabs.evaluate((e) => e.scrollLeft)).toBeGreaterThan(0);
  });
});

test("the page launches in the last run's theme, before the service's settings", async ({
  page,
}) => {
  // The look the last run kept (30.5: `hive.theme.vars`), One Light's.
  const look = JSON.stringify({ appearance: "light", vars: ONE_LIGHT.vars });
  await page.addInitScript((look) => {
    localStorage.setItem("hive.theme.vars", look);
    // The appearance when the app's first render reaches the page.
    document.addEventListener("DOMContentLoaded", () => {
      const root = document.getElementById("root") as HTMLElement;
      const first = new MutationObserver(() => {
        (window as { launch?: string }).launch = document.documentElement.dataset.appearance;
        first.disconnect();
      });
      first.observe(root, { childList: true });
    });
  }, look);
  // A service that never answers: no theme arrives, the last run's stays.
  await page.goto("/?mock=disconnected");
  await expect(page.getByRole("alertdialog")).toBeVisible();
  expect(await page.evaluate(() => (window as { launch?: string }).launch)).toBe("light");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(240, 240, 238)");
  // A kept look someone else wrote, with a value that could leave its declaration: ignored.
  const bad = JSON.stringify({ appearance: "light", vars: { "--bg": "red;}body{color:red" } });
  await page.addInitScript((bad) => localStorage.setItem("hive.theme.vars", bad), bad);
  await page.goto("/?mock=disconnected");
  await expect(page.getByRole("alertdialog")).toBeVisible();
  // The style sheet's own look: Hive Dark's, a new install's (33.20).
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(40, 40, 41)");
  expect(await page.locator("style#theme").count()).toBe(0);
});

test("System follows the system's appearance, live (18.33)", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/");
  await expect(page.getByRole("navigation", { name: "Projects" })).toBeVisible();
  const root = page.locator("html");
  await expect(root).toHaveAttribute("data-appearance", "dark");
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Appearance" }).click();
  await dialog.getByRole("combobox", { name: "Theme" }).click();
  await page.getByRole("option", { name: "System" }).click();
  await expect(root).toHaveAttribute("data-appearance", "light");
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(root).toHaveAttribute("data-appearance", "dark");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(root).toHaveAttribute("data-appearance", "light");
  // Both looks are kept for the next launch, which picks one by the appearance then.
  const kept = await page.evaluate(() => localStorage.getItem("hive.theme.vars"));
  const both = JSON.parse(kept ?? "{}");
  expect([both.dark?.appearance, both.light?.appearance]).toEqual(["dark", "light"]);
});

for (const [platform, userAgent] of [
  ["macOS", MAC_UA],
  ["Linux", LINUX_UA],
] as const) {
  test.describe(`scrollbars and cursor on ${platform} (18.36)`, () => {
    test.use({ userAgent });
    const mac = platform === "macOS";

    test(`the prototype's scrollbars, ${mac ? "the arrow" : "a pointer"} over controls`, async ({
      page,
      browserName,
    }) => {
      await page.goto("/");
      const tree = page.getByRole("navigation", { name: "Projects" });
      await expect(tree.getByRole("button", { name: "fix-login" })).toBeVisible();
      expect(await page.locator("html").getAttribute("data-mac")).toBe(mac ? "" : null);
      const pointer = mac ? "default" : "pointer";
      await expect(tree.getByRole("button", { name: "fix-login" })).toHaveCSS("cursor", pointer);
      await page.keyboard.press(mac ? "Meta+Comma" : "Control+Comma");
      const dialog = page.getByRole("dialog", { name: "Settings" });
      await expect(dialog.getByRole("checkbox").first()).toHaveCSS("cursor", pointer);
      // An overflowing box's scrollbar: the prototype's 10 px, macOS too (D20.5). (Headless
      // Chromium hides every scrollbar.)
      if (browserName !== "webkit") return;
      const width = await page.evaluate(() => {
        const outer = document.createElement("div");
        outer.style.cssText = "position:fixed;width:100px;height:100px;overflow:scroll";
        outer.innerHTML = '<div style="height:300px"></div>';
        document.body.append(outer);
        const w = outer.offsetWidth - outer.clientWidth;
        outer.remove();
        return w;
      });
      expect(width).toBe(10);
    });
  });
}

test("native controls follow the theme's colour scheme (D20.5)", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("navigation", { name: "Projects" })).toBeVisible();
  for (const [theme, scheme] of [
    ["one-dark", "dark"],
    ["one-light", "light"],
  ] as const) {
    await pickTheme(page, theme);
    expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe(
      scheme,
    );
  }
});

test.describe("the PRs view scrolled, on macOS (D20.5)", () => {
  test.skip(({ browserName }) => browserName !== "webkit", "headless Chromium hides scrollbars");
  test.use({ userAgent: MAC_UA, viewport: { width: 1000, height: 420 } });

  test("the right panel's scrollbar is the prototype's thin thumb", async ({ page }) => {
    await page.goto("/");
    await fontsIn(page);
    const tree = page.getByRole("navigation", { name: "Projects" });
    await tree
      .locator(".tree-row.worktree", { hasText: "fix-login" })
      .locator(".pull-badge")
      .click();
    const panel = page.getByRole("region", { name: "PRs" });
    await panel.getByRole("button", { name: "Pull requests" }).click();
    await expect(panel.getByRole("region", { name: "Yours" }).locator(".pull")).toHaveCount(3);
    const scroller = page.locator(".pulls");
    expect(await scroller.evaluate((e) => e.scrollHeight > e.clientHeight)).toBe(true);
    await scroller.evaluate((e) => {
      e.scrollTop = e.scrollHeight;
    });
    await expect(page.getByRole("complementary", { name: "Side panel" })).toHaveScreenshot(
      "pulls-scrolled.png",
    );
  });
});

import { expect, type Page, state, test } from "./shots";

// The design inventory of the title bar and the status bar off macOS (33.1, for 33.3's pass):
// what `chrome.inv.ts` shows differently there. A non-Mac user agent turns the layout on
// (window.ts `isMac`): Hive's own window buttons, no room for the traffic lights, WSL's words.

const AREA = "chrome";

test.use({
  userAgent:
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
});

const NOW = new Date("2026-12-19T15:00:00-03:00").getTime();
test.beforeEach(async ({ page }) => {
  await page.clock.setFixedTime(new Date(NOW));
});

const titlebar = (page: Page) => page.locator("header.titlebar");
const statusbar = (page: Page) => page.locator("footer.statusbar");
const park = (page: Page) => page.mouse.move(660, 520);

state(AREA, "the window off macOS", "/?mock=update", async (page, shot) => {
  await expect(titlebar(page)).not.toHaveAttribute("data-mac");
  await expect(page.getByRole("button", { name: "Restart to update to v9.9.9" })).toBeVisible();
  await park(page);
  await shot("linux-window");
  await shot("linux-titlebar", titlebar(page), 0);
  await shot("linux-statusbar", statusbar(page), 0);
  const controls = page.locator(".window-controls");
  for (const name of ["Minimize", "Maximize", "Close"]) {
    await controls.getByTitle(name).hover();
    await shot(`linux-window-${name.toLowerCase()}-hover`, controls, 12);
  }
  await park(page);
  await page.keyboard.press("Shift");
  await controls.getByTitle("Close").focus();
  await shot("linux-window-close-focus", controls, 12);
  await page.setViewportSize({ width: 800, height: 500 });
  await park(page);
  await shot("linux-window-smallest");
});

state(
  AREA,
  "the first run on Windows with WSL asks where the service runs",
  "/?mock=choose",
  async (page, shot) => {
    const choice = page.getByRole("alertdialog");
    await expect(choice).toContainText("Where should Hive run?");
    await park(page);
    await shot("linux-window-choose");
    await shot("connection-block-choose", choice, 24);
    await shot("linux-statusbar-before-welcome", statusbar(page), 0);
    await choice.getByRole("button", { name: "Windows" }).hover();
    await shot("connection-block-choose-hover", choice, 24);
    await choice.getByRole("button", { name: "Windows" }).click();
    await expect(choice).toBeHidden();
    await expect(page.getByTitle("Service connection")).toHaveText("Windowsconnected");
    await park(page);
    await shot("linux-statusbar-windows", statusbar(page), 0);
  },
  { connected: false },
);

state(
  AREA,
  "a version mismatch off macOS",
  "/?mock=mismatch",
  async (page, shot) => {
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await park(page);
    await shot("linux-connection-block-mismatch", page.getByRole("alertdialog"), 24);
    await shot("linux-statusbar-mismatch", statusbar(page), 0);
  },
  { connected: false },
);

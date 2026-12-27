import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mac, mod } from "./host";
import { pickTheme } from "./theme";

// 36.20: a closed tab leaves the bar, and a notice offers Undo while the service holds its
// terminal (8 s); Undo brings back the tab, its place and its output.

/** The text of terminal `id`, read from the page's own terminal manager; null once it is gone. */
const screen = (page: Page, id: number): Promise<string | null> =>
  page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const buffer = terminal(id)?.buffer.active;
    return buffer?.getLine(0).translateToString(true).trimEnd() ?? null;
  }, id);

/** Runs the palette's command `name`, by keyboard. */
async function palette(page: Page, name: string) {
  await page.keyboard.press(`${mod}+Shift+P`);
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await dialog.getByRole("combobox", { name: /Search commands/ }).fill(name);
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
}

/** Closes the tab shown: ⌘W, which only macOS has by default. */
const closeTab = (page: Page) =>
  mac ? page.keyboard.press("Meta+W") : palette(page, "Close the tab");

/** Opens the app with `count` terminals in fix-login, each with its number typed in it. */
async function terminals(page: Page, count: number) {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  for (let id = 1; id <= count; id++) {
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect.poll(() => screen(page, id)).toBe("mock$");
  }
  const bar = page.getByRole("tablist", { name: "Open terminals and files" });
  const tabs = bar.getByRole("tab");
  // Typed once all are open: a terminal that scrolls closes the open menu.
  for (let id = 1; id <= count; id++) {
    await tabs.nth(id - 1).click();
    await page.locator(".terminal-pane:visible").click();
    await page.keyboard.type(`this is ${id}`);
    await expect.poll(() => screen(page, id)).toBe(`mock$ this is ${id}`);
  }
  return { tabs, toasts: page.getByRole("status", { name: "Messages" }) };
}

test("a closed terminal comes back in its place with its output, by keyboard alone (36.20)", async ({
  page,
  browserName,
}) => {
  const { tabs, toasts } = await terminals(page, 3);
  await tabs.nth(1).click();
  await page.locator(".terminal-pane:visible").click();
  await closeTab(page);
  await expect(tabs).toHaveCount(2);
  await expect(toasts).toHaveText("Closed fix-loginUndo");
  // Its Undo is in the tab order, before its ×.
  await toasts.getByRole("button", { name: "Dismiss" }).focus();
  // WebKit on a Mac stops at buttons only with Option.
  await page.keyboard.press(mac && browserName === "webkit" ? "Alt+Shift+Tab" : "Shift+Tab");
  await expect(toasts.getByRole("button", { name: "Undo" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(tabs).toHaveCount(3);
  await expect(tabs.nth(1)).toHaveAttribute("aria-selected", "true");
  await expect(toasts.locator(".toast")).toHaveCount(0);
  await expect(page.locator(".terminal-pane:visible")).toHaveCount(1);
  expect(await screen(page, 2)).toBe("mock$ this is 2");
  // The same terminal, still running.
  await page.locator(".terminal-pane:visible").click();
  await page.keyboard.type("!");
  await expect.poll(() => screen(page, 2)).toBe("mock$ this is 2!");

  // From the terminal itself, the palette's command: the last one closed first.
  await closeTab(page);
  await closeTab(page);
  await expect(tabs).toHaveCount(1);
  await expect(toasts).toContainText("and 1 more");
  for (const count of [2, 3]) {
    await palette(page, "Reopen the closed tab");
    await expect(tabs).toHaveCount(count);
  }
  for (const id of [1, 2, 3]) expect(await screen(page, id)).toContain(`this is ${id}`);
});

test("a split pair comes back whole; past its 8 seconds a terminal is gone (36.20)", async ({
  page,
}) => {
  await page.clock.install();
  const { tabs, toasts } = await terminals(page, 1);
  await page.keyboard.press(`${mod}+Shift+D`);
  const panes = page.locator(".terminal-pane:visible");
  await expect(panes).toHaveCount(2);
  await closeTab(page);
  await expect(panes).toHaveCount(1);
  await toasts.getByRole("button", { name: "Undo" }).click();
  await expect(panes).toHaveCount(2);
  await expect(page.locator(".tab[data-pair]")).toHaveCount(2);

  await closeTab(page);
  await expect(toasts).toContainText("Closed");
  await page.clock.fastForward(8_100);
  await expect(toasts.locator(".toast")).toHaveCount(0);
  await expect(tabs).toHaveCount(1);
  await expect.poll(() => screen(page, 2)).toBeNull();
});

test("a closed file's tab comes back with the edits its close discarded (36.20)", async ({
  page,
}) => {
  const { tabs, toasts } = await terminals(page, 1);
  await page
    .getByRole("region", { name: "Files" })
    .getByRole("treeitem", { name: "README.md", exact: true })
    .dblclick();
  await page.keyboard.press(`${mod}+E`);
  const content = page.getByRole("region", { name: "README.md" }).locator(".cm-content");
  await content.click();
  await page.keyboard.type("EDITED");
  await expect(content).toContainText("EDITED");
  await closeTab(page);
  // The question about unsaved edits stays.
  const asked = page.getByRole("dialog", { name: "Discard changes?" });
  await asked.getByRole("button", { name: "Discard" }).click();
  await expect(tabs).toHaveCount(1);
  await toasts.getByRole("button", { name: "Undo" }).click();
  await expect(tabs).toHaveCount(2);
  await expect(content).toContainText("EDITED");
});

for (const theme of ["one-dark", "one-light"]) {
  test(`the notice has no accessibility violation in ${theme} (36.20)`, async ({ page }) => {
    const { toasts } = await terminals(page, 1);
    await pickTheme(page, theme);
    await page.locator(".terminal-pane:visible").click();
    await closeTab(page);
    await expect(toasts.getByRole("button", { name: "Undo" })).toBeVisible();
    await expectNoAxeViolations(page, [".toasts"]);
  });
}

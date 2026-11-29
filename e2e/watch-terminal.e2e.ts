import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";

// 29.14a: a shared service's terminals under their worktree in the sidebar (`?mock=shared`,
// `mockShared.ts`), each tagged with who opened it; a click watches it read-only in a tab of its
// own, at its driver's size, its screen scaled to its pane, with "120×40 · Alice".

/** What terminal `id` was sent, every write joined, as the mock recorded it. */
function sent(page: Page, id: number): Promise<string> {
  return page.evaluate(async (id) => {
    const url = "/src/transport/mock.ts";
    const { MOCK_INPUT } = await import(/* @vite-ignore */ url);
    return (MOCK_INPUT.get(id) ?? []).join("");
  }, id);
}

for (const theme of ["one-dark", "one-light"]) {
  test(`a shared terminal is watched read-only from the sidebar (${theme})`, async ({ page }) => {
    await page.goto("/?mock=shared");
    await page.evaluate((t) => {
      document.documentElement.dataset.theme = t;
    }, theme);
    const tree = page.getByRole("navigation", { name: "Projects" });
    const row = tree.getByRole("button", { name: /^Terminal \d+ alice$/ }).first();
    await expect(row).toContainText("alice");
    await row.click();
    const pane = page.locator(".terminal-pane:not([hidden])");
    await expect(page.getByRole("region", { name: "Alice's terminal, read-only" })).toBeVisible();
    await expect(pane.locator(".watched-label")).toHaveText("120×40 · Alice");
    // Its screen is scaled, never above 100 %; its label is not.
    const scaled = (selector: string) =>
      pane.locator(selector).evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a);
    const scale = await scaled(".xterm");
    expect(scale).toBeGreaterThan(0);
    expect(scale).toBeLessThanOrEqual(1);
    expect(await scaled(".watched-label")).toBe(1);
    // What is typed goes nowhere: it is its driver's.
    const id = Number(await pane.getAttribute("data-terminal"));
    await pane.click();
    await page.keyboard.type("echo typed");
    expect(await sent(page, id)).toBe("");
    await page.screenshot({ path: `target/e2e/watch-terminal-${theme}.png` });
    await expectNoAxeViolations(page, [".shared-terminal", ".watched-label"]);
  });
}

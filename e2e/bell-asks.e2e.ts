import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 36.10: a pending agent's row in the bell's list says what it asks, on one line however long it
// is, beside how long it has waited. It is only read there: choosing it goes to the agent.

/** The longest question the service sends: 200 characters, with no space to break it at. */
const LONG = `curl https://example.com/${"x".repeat(174)}…`;

/** Starts an agent in fix-login's terminal, waiting for the permission `asks`. */
async function asking(page: Page, asks: string) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login", exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const tab = page.getByRole("tablist").getByRole("tab", { name: "fix-login" });
  await expect(tab).toHaveAttribute("aria-selected", "true");
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree.locator(".tree-row.agent")).toHaveCount(1);
  await page.keyboard.insertText(`state waiting_permission ${asks}`);
  await page.keyboard.press("Enter");
}

/** How many lines `el`'s text is drawn on. */
const lines = (el: Locator) =>
  el.evaluate((node) => {
    const range = document.createRange();
    range.selectNodeContents(node);
    return new Set(Array.from(range.getClientRects(), (box) => box.top)).size;
  });

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the bell's row says a very long question on one line, cut at its end (${theme})`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    await asking(page, LONG);
    const bell = page.locator(".pending-bell");
    await expect(bell.locator(".pending-count")).toHaveText("1");
    // Opened with the pointer: the row says it on one line, cut at its end.
    await bell.click();
    const list = page.getByRole("menu", { name: "Notifications" });
    const row = list.locator(".inbox-pending");
    await expect(row).toHaveText(/^Claude\s*waiting for permission\d+scurl https:/);
    // The whole of it is its line's tooltip, never the row's: a screen reader reads it once.
    const asks = row.locator(".inbox-asks");
    await expect(asks).toHaveText(LONG);
    await expect(asks).toHaveAttribute("title", LONG);
    await expect(row).not.toHaveAttribute("title");
    expect(await lines(asks)).toBe(1);
    expect(await asks.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
    await expect(asks).toHaveCSS("text-overflow", "ellipsis");
    // Nothing leaves the list, and its wait stays whole at the right.
    const [box, wait, inside, name, asked] = [
      await list.boundingBox(),
      await row.locator(".inbox-since").boundingBox(),
      await row.boundingBox(),
      await row.locator(".label").boundingBox(),
      await asks.boundingBox(),
    ];
    if (!box || !wait || !inside || !name || !asked) throw new Error("not shown");
    expect(await list.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    expect(wait.x + wait.width).toBeLessThanOrEqual(box.x + box.width);
    // Two whole lines inside the row, the name's then the question's.
    expect(name.y).toBeGreaterThanOrEqual(inside.y);
    expect(asked.y).toBeGreaterThanOrEqual(name.y + name.height - 1);
    expect(asked.y + asked.height).toBeLessThanOrEqual(inside.y + inside.height);
    expect(inside.height).toBeLessThan(56);
    // The alert below it never repeats what is asked.
    await expect(list.getByText(LONG)).toHaveCount(1);
    await expectNoAxeViolations(page, [".inbox"]);
    await page.screenshot({ path: `target/e2e/bell-asks-${theme}.png` });
    // The row the keyboard is on shows all of it, on a few lines inside the list.
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowUp");
    await expect(row).toBeFocused();
    expect(await lines(asks)).toBeGreaterThan(2);
    const shown = await asks.evaluate((el) => [
      el.scrollHeight <= el.clientHeight,
      el.scrollWidth <= el.clientWidth,
    ]);
    expect(shown).toEqual([true, true]);
    await expectNoAxeViolations(page, [".inbox"]);
    await page.screenshot({ path: `target/e2e/bell-asks-focus-${theme}.png` });
    // Only read here: Enter goes to the agent, still waiting.
    await page.keyboard.press("Enter");
    await expect(list).toHaveCount(0);
    const cell = page.locator(".tree-row.agent .state-icon");
    await expect(cell).toHaveAttribute("aria-label", "waiting for permission");
  });
}

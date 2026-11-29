import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";

// 29.14b: a watched terminal of a shared service (`?mock=shared`): a key says who drives it
// ("Alice is driving · Ask to drive"); asked, the mock's alice hands it over and the tab takes
// input; this app's own terminal handed over offers "Take back".

/** What terminal `id` was sent, every write joined, as the mock recorded it. */
function sent(page: Page, id: number): Promise<string> {
  return page.evaluate(async (id) => {
    const url = "/src/transport/mock.ts";
    const { MOCK_INPUT } = await import(/* @vite-ignore */ url);
    return (MOCK_INPUT.get(id) ?? []).join("");
  }, id);
}

for (const theme of ["one-dark", "one-light"]) {
  test(`a watcher asks to drive, is handed the terminal and types in it (${theme})`, async ({
    page,
  }) => {
    await page.goto("/?mock=shared");
    await page.evaluate((t) => {
      document.documentElement.dataset.theme = t;
    }, theme);
    const tree = page.getByRole("navigation", { name: "Projects" });
    await tree
      .getByRole("button", { name: /^Terminal \d+ alice$/ })
      .first()
      .click();
    const pane = page.locator(".terminal-pane:not([hidden])");
    const id = Number(await pane.getAttribute("data-terminal"));
    await expect(page.getByRole("tab", { name: /Alice is typing/ })).toBeVisible();
    // A key says who drives; what it typed went nowhere.
    await pane.click();
    await page.keyboard.type("x");
    const note = pane.getByRole("status", { name: "Who drives" });
    await expect(note).toContainText("Alice is driving");
    expect(await sent(page, id)).toBe("");
    await expectNoAxeViolations(page, [".drive-note", ".watched-label", ".shared-terminal"]);
    await page.screenshot({ path: `target/e2e/drive-terminal-${theme}.png` });
    // Asked, alice hands it over: the tab takes input and says nobody else types.
    await note.getByRole("button", { name: "Ask to drive" }).click();
    await expect(note).toHaveCount(0);
    await expect(page.getByRole("tab", { name: /Alice is typing/ })).toHaveCount(0);
    await pane.click();
    await page.keyboard.type("echo mine");
    await expect.poll(() => sent(page, id)).toBe("echo mine");
  });
}

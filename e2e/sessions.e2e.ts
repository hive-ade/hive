import { expect, type Page, test } from "@playwright/test";

test("sessions panel: the shown worktree's sessions, one under the other", async ({ page }) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "main", exact: true }).first().click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel
    .getByRole("tablist", { name: "Panel" })
    .getByRole("tab", { name: "Sessions" })
    .click();
  const list = panel.getByRole("list", { name: "Sessions" });
  const rows = list.locator(".session");
  await expect(rows.locator(".session-title .label")).toHaveText([
    "Checkout totals",
    "Untitled session",
  ]);
  // The virtualizer measures each row and places the next right below it.
  const box = async (n: number) => (await rows.nth(n).boundingBox()) ?? { y: 0, height: 0 };
  const [first, second] = [await box(0), await box(1)];
  expect(first.height).toBeGreaterThan(20);
  expect(second.y).toBeCloseTo(first.y + first.height, 1);
  const height = await list.evaluate((ul) => ul.getBoundingClientRect().height);
  expect(height).toBeCloseTo(first.height + second.height, 1);
});

/**
 * The text of terminal `id`'s buffer, read from the page's own terminal manager: a line the
 * terminal's width wrapped is one line again.
 */
function screenOf(page: Page, id: number): Promise<string> {
  return page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const buffer = terminal(id).buffer.active;
    const lines: string[] = [];
    for (let y = 0; y < buffer.length; y++) {
      const line = buffer.getLine(y);
      // Untrimmed: a row cut right after a space keeps it.
      const text = line.translateToString(false);
      if (line.isWrapped && lines.length > 0) lines[lines.length - 1] += text;
      else lines.push(text);
    }
    return lines.map((text) => text.trimEnd()).join("\n");
  }, id);
}

test("a session resumes, or forks, in a terminal the service opens with its command (32.8q)", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "main", exact: true }).first().click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel
    .getByRole("tablist", { name: "Panel" })
    .getByRole("tab", { name: "Sessions" })
    .click();
  const id = "0b1d2c3e-1111-4a4a-9b9b-000000000002";
  // Only `claude` and its id: the terminal opens in its folder (32.8q).
  const line = `claude --resume ${id}`;
  // A click resumes it: its terminal's tab, with the line the service typed.
  await panel.getByTitle("Resume in its worktree").first().click();
  await expect.poll(() => screenOf(page, 1)).toContain(line);
  // Its menu forks it: a new terminal, a new session.
  await panel.getByRole("button", { name: "Actions for Checkout totals" }).click();
  await page.getByRole("menuitem", { name: "Continue in New Session" }).click();
  await expect.poll(() => screenOf(page, 2)).toContain(`${line} --fork-session`);
});

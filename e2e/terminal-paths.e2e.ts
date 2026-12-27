import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";

// 36.19: a file's path a terminal printed opens in Hive's editor, at its line, on ⌘-click
// (Ctrl+click off macOS). It is looked up on hover; any other click keeps its meaning.

/** Opens a terminal in the worktree shown, whose fake shell prints the `line` typed. */
async function printed(page: Page, line: string) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:not([hidden]) .xterm-screen")).toBeVisible();
  await expect.poll(async () => (await screen(page))[0]).toBe("mock$");
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await screen(page))[1]).toBe(line);
}

/** The shown terminal's rows. */
const screen = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const pane = document.querySelector<HTMLElement>(".terminal-pane:not([hidden])");
    const buffer = terminal(Number(pane?.dataset.terminal)).buffer.active;
    const rows: string[] = [];
    for (let y = 0; y < buffer.length; y++)
      rows.push(buffer.getLine(y).translateToString(true).trimEnd());
    return rows;
  });

/** The page position of the middle of the shown terminal's cell (`col`, `row`). */
const cell = (page: Page, col: number, row: number) =>
  page.evaluate(
    async ([col, row]) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      const pane = document.querySelector<HTMLElement>(".terminal-pane:not([hidden])");
      const term = terminal(Number(pane?.dataset.terminal));
      const box = term.element.querySelector(".xterm-screen").getBoundingClientRect();
      return {
        x: box.left + (box.width / term.cols) * (col + 0.5),
        y: box.top + (box.height / term.rows) * (row + 0.5),
      };
    },
    [col, row] as const,
  );

const pointer = (page: Page) =>
  page.locator(".terminal-pane:not([hidden]) .xterm-cursor-pointer").count();

test("a path in a terminal opens its file at its line on a click with the command key only", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await printed(page, "at run (src/auth/login.ts:2:7), src/nope.ts:2");
  const at = await cell(page, 12, 1);
  const view = page.getByRole("region", { name: "src/auth/login.ts" });
  // A plain click is the terminal's.
  await page.mouse.move(at.x, at.y);
  await page.mouse.click(at.x, at.y);
  await expect(view).toHaveCount(0);
  expect(await pointer(page)).toBe(0);
  await page.keyboard.down(mod);
  await expect.poll(() => pointer(page)).toBe(1);
  await page.screenshot({ path: "target/e2e/terminal-paths.png" });
  await page.keyboard.up(mod);
  await expect.poll(() => pointer(page)).toBe(0);
  // Not a file: no link, whatever is held.
  const nope = await cell(page, 38, 1);
  await page.keyboard.down(mod);
  await page.mouse.move(nope.x, nope.y);
  await page.mouse.click(nope.x, nope.y);
  expect(await pointer(page)).toBe(0);
  await page.mouse.move(at.x, at.y);
  await expect.poll(() => pointer(page)).toBe(1);
  await page.mouse.click(at.x, at.y);
  await page.keyboard.up(mod);
  await expect(view).toBeVisible();
  await expect(view.locator(".cm-activeLine")).toHaveText("export const value = 1;");
});

test("a remote host's terminal opens that host's file", async ({ page }) => {
  await page.goto("/?mock=remote");
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  await printed(page, "src/auth/login.ts:2");
  const at = await cell(page, 5, 1);
  await page.mouse.move(at.x, at.y);
  await page.keyboard.down(mod);
  await expect.poll(() => pointer(page)).toBe(1);
  await page.mouse.click(at.x, at.y);
  await page.keyboard.up(mod);
  const view = page.getByRole("region", { name: "src/auth/login.ts" });
  await expect(view.locator(".cm-activeLine")).toHaveText("export const value = 1;");
});

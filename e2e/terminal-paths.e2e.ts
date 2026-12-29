import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";
import { fontsIn } from "./ready";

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

/** Whether the shown terminal has a link under the mouse that a click would open. */
const pointer = (page: Page) =>
  page.locator(".terminal-pane:not([hidden]) .xterm-cursor-pointer").count();

/** Counts the questions asked of the fake service from now on. */
const count = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    const find = transport.findPaths;
    const w = window as unknown as { asked: number };
    w.asked = 0;
    transport.findPaths = (...args: unknown[]) => {
      w.asked++;
      return find(...args);
    };
  });
const asked = (page: Page) => page.evaluate(() => (window as unknown as { asked: number }).asked);

/** The path of the file shown, as the last click left it: a file opens right after it or not. */
const shownFile = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    await new Promise((done) => setTimeout(done));
    return useHive.getState().openFile?.path ?? null;
  });

/** Writes `output` to the shown terminal, as a program would, and waits until it is drawn. */
const write = (page: Page, output: string) =>
  page.evaluate(async (output) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const pane = document.querySelector<HTMLElement>(".terminal-pane:not([hidden])");
    const term = terminal(Number(pane?.dataset.terminal));
    await new Promise<void>((done) => term.write(output, done));
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  }, output);

/** Clicks at `at` with the command key held. */
async function commandClick(page: Page, at: { x: number; y: number }) {
  await page.keyboard.down(mod);
  await page.mouse.click(at.x, at.y);
  await page.keyboard.up(mod);
}

/** Opens fix-login and prints `line` in a terminal of it. */
async function inFixLogin(page: Page, line: string) {
  await page.goto("/");
  await fontsIn(page);
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await printed(page, line);
}

test("a path in a terminal opens its file at its line on a click with the command key only", async ({
  page,
}) => {
  await inFixLogin(page, "at run (src/auth/login.ts:2:7), src/nope.ts:2");
  const at = await cell(page, 12, 1);
  await page.mouse.move(at.x, at.y);
  await page.keyboard.down(mod);
  // The service answered for the row, both its paths.
  await expect.poll(() => pointer(page)).toBe(1);
  await page.screenshot({ path: "target/e2e/terminal-paths.png" });
  await page.keyboard.up(mod);
  await expect.poll(() => pointer(page)).toBe(0);
  // A plain click is the terminal's.
  await page.mouse.click(at.x, at.y);
  expect(await shownFile(page)).toBeNull();
  // Not a file: no link, whatever is held.
  const nope = await cell(page, 38, 1);
  await page.keyboard.down(mod);
  await page.mouse.move(at.x + 1, at.y);
  await expect.poll(() => pointer(page)).toBe(1);
  await page.mouse.move(nope.x, nope.y);
  await expect.poll(() => pointer(page)).toBe(0);
  await page.mouse.click(nope.x, nope.y);
  expect(await shownFile(page)).toBeNull();
  await page.mouse.move(at.x, at.y);
  await expect.poll(() => pointer(page)).toBe(1);
  await page.mouse.click(at.x, at.y);
  await page.keyboard.up(mod);
  const view = page.getByRole("region", { name: "src/auth/login.ts" });
  await expect(view.locator(".cm-activeLine")).toHaveText("export const value = 1;");
});

test("a row drawn again under the mouse keeps its link; printed over, it opens nothing", async ({
  page,
}) => {
  await inFixLogin(page, "src/auth/login.ts:2");
  await count(page);
  // Output with the mouse elsewhere asks nothing.
  await write(page, "\x1b7\x1b[2;1Hsrc/auth/login.ts:2\x1b8");
  expect(await asked(page)).toBe(0);
  const at = await cell(page, 5, 1);
  await page.mouse.move(at.x, at.y);
  await page.keyboard.down(mod);
  await expect.poll(() => pointer(page)).toBe(1);
  expect(await asked(page)).toBe(1);
  await page.evaluate(() => {
    // The kept answer never grows old here, however slow the machine.
    const now = performance.now();
    performance.now = () => now;
  });
  for (let i = 0; i < 10; i++) {
    await write(page, "\x1b7\x1b[2;1Hsrc/auth/login.ts:2\x1b8");
    expect(await pointer(page)).toBe(1);
  }
  expect(await asked(page)).toBe(1);
  await write(page, "\x1b7\x1b[2;1Hsrc/auth/other.tx:2\x1b8");
  await page.mouse.click(at.x, at.y);
  await page.keyboard.up(mod);
  expect(await shownFile(page)).toBeNull();
});

test("an OSC 8 link wins over a path, and a program that takes the mouse still gets the click", async ({
  page,
}) => {
  await inFixLogin(page, "src/auth/login.ts:2");
  const link = "\x1b]8;;https://example.com/x\x07src/auth/login.ts:2\x1b]8;;\x07";
  await write(page, `\x1b7\x1b[5;1H${link}\x1b[6;1Hsrc/auth/login.ts:2\x1b8`);
  const osc = await cell(page, 5, 4);
  await page.mouse.move(osc.x, osc.y);
  // An OSC 8 link shows whatever is held.
  await expect.poll(() => pointer(page)).toBe(1);
  await commandClick(page, osc);
  await expect(
    page.getByText("Only the Hive app opens links: https://example.com/x"),
  ).toBeVisible();
  expect(await shownFile(page)).toBeNull();
  // Mouse reporting on (SGR): the press and the release reach the program; the file opens too.
  await write(page, "\x1b[?1000h\x1b[?1006h");
  const id = await page.evaluate(() => {
    const pane = document.querySelector<HTMLElement>(".terminal-pane:not([hidden])");
    return Number(pane?.dataset.terminal);
  });
  const path = await cell(page, 5, 5);
  await page.keyboard.down(mod);
  await page.mouse.move(path.x, path.y);
  await expect.poll(() => pointer(page)).toBe(1);
  await page.mouse.click(path.x, path.y);
  await page.keyboard.up(mod);
  expect(await shownFile(page)).toBe("src/auth/login.ts");
  const sent = await page.evaluate(async (id) => {
    const url = "/src/transport/mock.ts";
    const { MOCK_INPUT } = await import(/* @vite-ignore */ url);
    return (MOCK_INPUT.get(id) ?? []).join("");
  }, id);
  expect(sent.replaceAll("\x1b", "^")).toMatch(/\^\[<\d+;6;6M\^\[<\d+;6;6m$/);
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

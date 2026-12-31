import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { fitted, fontsIn } from "./ready";
import { pickTheme } from "./theme";

// 38.12: a command's output as one piece, from the bar of its prompt and from the palette: copied,
// opened in Hive's editor, pasted into an agent of the worktree without Enter.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });

/** `count` terminals of fix-login, each running an agent that takes bracketed pastes; the last shown. */
async function startAgents(page: Page, count: number) {
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  for (let n = 1; n <= count; n++) {
    await terminal(page);
    await page.keyboard.type("claude");
    await page.keyboard.press("Enter");
    await expect(tree(page).locator(".tree-row.agent")).toHaveCount(n);
    await print(page, n, "\x1b[?2004h");
  }
}

async function terminal(page: Page) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();
  // Its shell's first prompt, which would end a command printed before it.
  const pane = page.locator(".terminal-pane:visible");
  await expect
    .poll(async () => prompts(page, Number(await pane.getAttribute("data-terminal"))))
    .toBeGreaterThan(0);
}

/** How many prompts terminal `id` has. */
const prompts = (page: Page, id: number) =>
  page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { marksOf } = await import(/* @vite-ignore */ url);
    return marksOf(id).list().length as number;
  }, id);

/** How many columns terminal `id` has. */
const cols = (page: Page, id: number) =>
  page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    return terminal(id).cols as number;
  }, id);

/** Has terminal `id` print `data`, as its program would. */
const print = (page: Page, id: number, data: string) =>
  page.evaluate(
    async ([id, data]) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      await new Promise<void>((done) => terminal(id).write(data, done));
    },
    [id, data] as const,
  );

/** A command fish ran: its prompt, its line and what it printed. */
const ran = (command: string, output: string, exit = 0) =>
  `\r\n\x1b]133;A\x07$ ${command}\r\n\x1b]133;C;cmdline_url=${encodeURIComponent(command)}\x07${output}\x1b]133;D;${exit}\x07\x1b]133;A\x07$ `;

/** Records what the page writes to terminals and copies; returns a reader. */
async function record(page: Page) {
  await page.evaluate(async () => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    const write = transport.writeTerminal.bind(transport);
    const w = window as unknown as { writes: [number, string][]; copied: string[] };
    w.writes = [];
    w.copied = [];
    transport.writeTerminal = (id: number, data: string) => {
      w.writes.push([id, data]);
      return write(id, data);
    };
    navigator.clipboard.writeText = async (text) => void w.copied.push(text);
  });
  const read = <T>(name: string) =>
    page.evaluate((name) => (window as unknown as Record<string, unknown>)[name], name) as T;
  return {
    writes: () => read<Promise<[number, string][]>>("writes"),
    copied: () => read<Promise<string[]>>("copied"),
  };
}

/** Runs the palette's command `name`, by keyboard. */
async function palette(page: Page, name: string) {
  await page.keyboard.press(`${mod}+Shift+P`);
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.type(name);
  await expect(page.getByRole("option", { name })).toBeVisible();
  await page.keyboard.press("Enter");
}

const bars = (page: Page) => page.locator(".terminal-pane:visible .shell-mark");
const dialog = (page: Page) => page.getByRole("dialog", { name: "Command output" });

test("a click on a prompt's bar copies, opens and pastes its command's output", async ({
  page,
}) => {
  await page.goto("/");
  await fontsIn(page);
  await startAgents(page, 1);
  await terminal(page);
  const seen = await record(page);
  const long = "wrapped ".repeat(60).trimEnd();
  await print(page, 2, ran("bun test", `\x1b[31m${long}\x1b[0m\r\n漢字 1 fail\r\n`, 1));
  await print(page, 2, ran("later", "other\r\n"));
  const bar = bars(page).first();
  await expect(bar).toHaveAccessibleName("Command output: failed");

  await bar.click();
  const menu = page.getByRole("menu", { name: "Command output" });
  await expect(menu).toContainText("bun test");
  await expect(menu.getByRole("menuitem", { name: "Copy output" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Copied the output")).toBeVisible();
  expect(await seen.copied()).toEqual([`${long}\n漢字 1 fail`]);
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();

  await bar.click();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toContainText("exit status 1");
  const text = dialog(page).getByRole("textbox", { name: "Output" });
  await expect(text).toBeFocused();
  await expect(text).toContainText("漢字 1 fail");
  // Read-only.
  await page.keyboard.type("typed");
  await expect(text).not.toContainText("typed");
  // Its own find bar, which Esc closes before the dialog.
  await page.keyboard.press(`${mod}+F`);
  const find = dialog(page).getByPlaceholder("Find");
  await expect(find).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(find).toHaveCount(0);
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);
  await expect(page.locator(".terminal-pane:visible textarea")).toBeFocused();

  await bar.click();
  await page.getByRole("menuitem", { name: "Paste into agent" }).click();
  await expect.poll(seen.writes).toHaveLength(1);
  const [[to, pasted]] = (await seen.writes()) as [[number, string]];
  expect(to).toBe(1);
  expect(pasted.startsWith("\x1b[200~A command run in a terminal")).toBe(true);
  expect(pasted).toContain("\r> Command: bun test\r> Exit status: 1\r");
  // No Enter after it.
  expect(pasted.endsWith("1 fail\r\x1b[201~")).toBe(true);
});

test("by keyboard: the palette acts on the command the user is at", async ({ page }) => {
  await page.goto("/");
  await fontsIn(page);
  await startAgents(page, 2);
  await terminal(page);
  const seen = await record(page);
  await print(page, 3, ran("first", "a\r\n".repeat(60)));
  await print(page, 3, ran("second", "b\r\n"));
  await palette(page, "Copy the command's output");
  await expect.poll(seen.copied).toEqual(["b"]);
  // Scrolled up into the first one's output.
  await page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    terminal(3).scrollToLine(10);
  });
  await palette(page, "Open the command's output");
  await expect(dialog(page)).toContainText("first");
  // The dialog scrolls its text to the end as it opens, and a menu closes on a scroll outside it:
  // a frame drawn since then has told the page of that scroll.
  const text = dialog(page).locator(".cm-scroller");
  await expect
    .poll(() =>
      text.evaluate(async (el) => {
        const scrolled = el.scrollTop > 0;
        await new Promise(requestAnimationFrame);
        return scrolled && el.scrollTop + el.clientHeight >= el.scrollHeight - 1;
      }),
    )
    .toBe(true);
  // Several agents: the button lists them.
  const paste = dialog(page).getByRole("button", { name: "Paste into agent" });
  await paste.focus();
  await page.keyboard.press("Enter");
  const menu = page.getByRole("menu", { name: "Paste into agent" });
  await expect(menu.getByRole("menuitem")).toHaveCount(2);
  await expect(menu).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toHaveCount(0);
  await expect.poll(async () => (await seen.writes()).map(([id]) => id)).toEqual([2]);
});

test("each case without a whole output says so", async ({ page }) => {
  await page.goto("/");
  await fontsIn(page);
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  await terminal(page);
  const seen = await record(page);
  const said = (text: string) =>
    expect(page.locator(".toasts").getByText(text).last()).toBeVisible();
  await palette(page, "Copy the command's output");
  await said("Cannot copy the output: No command was run at this prompt");
  await print(page, 1, "\r\n\x1b]133;C\x07working…");
  await palette(page, "Copy the command's output");
  await said("Cannot copy the output: The command is still running");
  await print(page, 1, "\x1b]133;D;0\x07");
  await print(page, 1, ran("vim", "\x1b[?1049h\x1b[2Jvim\x1b[?1049l"));
  await palette(page, "Open the command's output");
  await said("Cannot open the output: The command left no text");
  await print(page, 1, ran("yes", "y\r\n".repeat(9000)));
  await palette(page, "Open the command's output");
  await expect(dialog(page).getByRole("note")).toContainText("The beginning is gone");
  await page.keyboard.press("Escape");
  await print(page, 1, ran("clear; date", "x\x1b[H\x1b[2J\x1b[3Jtoday\r\n"));
  await palette(page, "Copy the command's output");
  await said("Copied the output, from when it cleared the screen");
  expect(await seen.copied()).toEqual(["today"]);
});

test("resized, the output is still whole", async ({ page }) => {
  await page.goto("/");
  await fontsIn(page);
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  await terminal(page);
  const seen = await record(page);
  const long = "0123456789".repeat(40);
  await print(page, 1, ran("cat", `${long}\r\nend\r\n`));
  const before = await cols(page, 1);
  await page.setViewportSize({ width: 900, height: 600 });
  await expect.poll(() => cols(page, 1)).toBeLessThan(before);
  await palette(page, "Copy the command's output");
  await expect.poll(seen.copied).toEqual([`${long}\nend`]);
});

test("a guest copies and opens, and pastes into no agent", async ({ page }) => {
  await page.goto("/?mock=guest&role=collaborator");
  await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
  await tree(page).getByRole("button", { name: "redesign", exact: true }).click();
  await terminal(page);
  const id = Number(await page.locator(".terminal-pane:visible").getAttribute("data-terminal"));
  await print(page, id, ran("ls", "a\r\n"));
  await bars(page).last().click();
  await expect(page.getByRole("menuitem")).toHaveText(["Copy output", "Open output"]);
  await page.getByRole("menuitem", { name: "Open output" }).click();
  await expect(dialog(page).getByRole("button")).toHaveText(["Close", "Copy"]);
  await page.keyboard.press("Escape");
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("command's output");
  await expect(page.getByRole("option")).toHaveCount(2);
});

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the menu and the dialog fit a small window, with long names (${theme})`, async ({
    page,
  }) => {
    await page.goto("/");
    await fontsIn(page);
    await startAgents(page, 1);
    await terminal(page);
    await pickTheme(page, theme);
    const command = `cargo test ${"--a-very-long-flag-name ".repeat(30)}`;
    await print(page, 2, ran(command, "ok\r\n"));
    await print(page, 2, ran(command, `${"line of text\r\n".repeat(9000)}`, 101));
    // The side panel hidden first: beside it, a window this small leaves a terminal no room at all.
    await palette(page, "Show or hide the side panel's view");
    await page.setViewportSize({ width: 640, height: 500 });
    await expect.poll(() => cols(page, 2)).toBeLessThan(60);
    await palette(page, "Open the command's output");
    await expect(dialog(page)).toBeInViewport({ ratio: 1 });
    const box = await dialog(page).boundingBox();
    expect(box?.width).toBeLessThanOrEqual(608);
    for (const name of ["Close", "Copy", "Paste into agent"])
      await expect(dialog(page).getByRole("button", { name })).toBeInViewport({ ratio: 1 });
    const text = await dialog(page).locator(".output-text").boundingBox();
    expect(text?.height).toBeGreaterThan(150);
    // All but the line numbers, whose colour is the editor's everywhere.
    const parts = ["header", '[role="note"]', ".cm-scroller > .cm-content", "footer"];
    await expectNoAxeViolations(
      page,
      parts.map((part) => `.command-output ${part}`),
    );
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toBeHidden();
    expect(await cols(page, 2)).toBeGreaterThan(20);
    await print(page, 2, ran(command.slice(0, 240), "short\r\n", 1));
    await bars(page).last().click();
    const menu = page.getByRole("menu", { name: "Command output" });
    await expect(menu).toContainText("--a-very-long-flag-name");
    // The focus the menu gave back scrolled nothing: the pane stays, and so the menu.
    expect(await page.locator(".terminal-body").evaluate((el) => el.scrollTop)).toBe(0);
    await expect(menu).toBeInViewport({ ratio: 1 });
    await expectNoAxeViolations(page, [".context-menu"]);
  });
}

/** How many rows terminal 2 is scrolled up from its end, where its cursor is. */
const scrolledUp = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const { baseY, viewportY } = terminal(2).buffer.active;
    return baseY - viewportY;
  });

test("a terminal squeezed to nothing keeps its size and follows its output", async ({ page }) => {
  await page.goto("/");
  await fontsIn(page);
  await startAgents(page, 1);
  await terminal(page);
  const width = () =>
    page
      .locator(".terminal-pane:not([hidden])")
      .evaluate((pane) => pane.getBoundingClientRect().width);
  // A full scrollback, and one that is not.
  for (const lines of [50, 9000]) {
    await print(page, 2, ran("seq", "line of text\r\n".repeat(lines)));
    const before = await cols(page, 2);
    // Under the smallest window the app has, where the panes keep some room (38.16): the side
    // panels leave this one none for a third column.
    await page.setViewportSize({ width: 510, height: 500 });
    await expect.poll(width).toBeLessThan(40);
    await palette(page, "Open the command's output");
    await expect(dialog(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toBeHidden();
    await print(page, 2, "\r\nmore\r\n$ ");
    expect(await cols(page, 2)).toBe(before);
    expect(await scrolledUp(page)).toBe(0);
    await palette(page, "Show or hide the side panel's view");
    await expect.poll(() => cols(page, 2)).toBeLessThan(before);
    // The pane is a real one again (in pixels: a cell's width is the machine's font's), and the
    // terminal has the columns and rows it holds.
    expect(await width()).toBeGreaterThan(160);
    await fitted(page, 2);
    await print(page, 2, ran("later", "x\r\ny\r\n"));
    expect(await scrolledUp(page)).toBe(0);
    await expect(bars(page).last()).toBeVisible();
    await palette(page, "Show or hide the side panel's view");
    await page.setViewportSize({ width: 1440, height: 900 });
    await expect.poll(() => cols(page, 2)).toBe(before);
    await print(page, 2, "\r\nmore\r\n$ ");
    expect(await scrolledUp(page)).toBe(0);
  }
});

test("a terminal scrolled up between a resize and its drawing stays there", async ({ page }) => {
  await page.goto("/");
  await fontsIn(page);
  await startAgents(page, 1);
  await terminal(page);
  await print(page, 2, "line of text\r\n".repeat(400));
  /**
   * Resizes terminal 2 and scrolls it up at once: the line that put it at, and the one it shows
   * some frames later.
   */
  const resizeAndScroll = (rows: number, line: number) =>
    page.evaluate(
      async ([rows, line]) => {
        const url = "/src/terminals.ts";
        const { terminal } = await import(/* @vite-ignore */ url);
        const term = terminal(2);
        term.scrollToBottom();
        term.resize(term.cols, rows);
        term.scrollToLine(line);
        const { active } = term.buffer;
        const put = active.viewportY;
        for (let i = 0; i < 5; i++) await new Promise(requestAnimationFrame);
        return { put, shown: active.viewportY };
      },
      [rows, line],
    );
  const shown = await resizeAndScroll(20, 50);
  expect(shown.put).toBeLessThan(100);
  expect(shown.shown).toBe(shown.put);
  // Hidden, and shown again, when it is drawn.
  const tabs = page.getByRole("tab");
  await tabs.first().click();
  await expect(page.locator('.terminal-pane[data-terminal="2"]')).toBeHidden();
  const hidden = await resizeAndScroll(18, 60);
  expect(hidden.put).toBeLessThan(100);
  expect(hidden.shown).toBe(hidden.put);
  await tabs.nth(1).click();
  await expect(page.locator('.terminal-pane[data-terminal="2"]')).toBeVisible();
  await print(page, 2, "more\r\n");
  expect(await scrolledUp(page)).toBeGreaterThan(200);
});

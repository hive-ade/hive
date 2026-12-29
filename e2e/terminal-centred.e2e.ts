import { expect, type Locator, type Page, test } from "@playwright/test";
import { mac, mod } from "./host";

// 38.23: a terminal's text has the same room on its left and on its right, to within a pixel, at
// any width, font size and pixel density; its columns are those that fit beside the scrollbar's
// room, which stays by the edge, clear of the text; what floats over the terminal keeps to the text.

/** The room xterm's fit keeps beside the columns for its scrollbar. */
const SCROLLBAR = 14;

/** Opens a terminal in fix-login, alone. */
async function open(page: Page, webgl = true) {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login", exact: true })
    .click();
  // Hive fits every terminal again once its own fonts are here: before this one is opened.
  await page.evaluate(async () => void (await document.fonts.ready));
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(
    page.locator(`.terminal-pane:visible ${webgl ? "canvas" : ".xterm-rows"}`).first(),
  ).toBeAttached();
}

/** Every terminal's font size, as Settings sets it. */
const fontSize = (page: Page, size: number) =>
  page.evaluate(async (size) => {
    const [store, reduce] = ["/src/store.ts", "/src/reduce.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { apply } = await import(/* @vite-ignore */ reduce);
    const settings = structuredClone(useHive.getState().settings);
    settings.terminal.font_size = size;
    apply({ type: "settings", settings });
  }, size);

/**
 * The room beside the text of `pane`, from what bounds it (the terminals' box, or the divider),
 * its columns, and how many would fit beside the scrollbar's room. All read at once: Hive fits a
 * terminal a moment after its pane changes, so what is read apart can be of two sizes.
 */
const room = (pane: Locator) =>
  pane.evaluate(async (el, scrollbar) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const cols = terminal(Number((el as HTMLElement).dataset.terminal)).cols as number;
    const host = (el.closest(".terminal-host") as HTMLElement).getBoundingClientRect();
    const share = Number(getComputedStyle(el).getPropertyValue("--split"));
    const middle = host.left + host.width * share;
    const side = (el as HTMLElement).dataset.pane;
    const screen = (el.querySelector(".xterm-screen") as HTMLElement).getBoundingClientRect();
    const canvas = el.querySelector(".xterm-screen canvas")?.getBoundingClientRect();
    const width = Number.parseInt(getComputedStyle(el).width, 10);
    const fits = Math.floor((width - scrollbar) / (screen.width / cols) + 1e-6);
    return {
      page: innerWidth,
      left: screen.left - (side === "right" ? middle : host.left),
      right: (side === "left" ? middle : host.right) - screen.right,
      drawn: canvas && canvas.left - screen.left,
      cols,
      fits: Math.max(2, fits),
      whole: Math.abs(screen.left * devicePixelRatio - Math.round(screen.left * devicePixelRatio)),
    };
  }, SCROLLBAR);

/**
 * Waits until `pane` is fitted to the page's size: its two sides are equal, no column that fits is
 * left out, and its text is drawn where it is, on a whole device pixel (so, sharp). Returns it.
 */
async function centred(pane: Locator, what: string) {
  const page = pane.page().viewportSize()?.width;
  let r!: Awaited<ReturnType<typeof room>>;
  const state = async () => {
    r = await room(pane);
    const apart = Math.abs(r.left - r.right);
    return {
      page: r.page,
      sides: apart <= 1 || apart,
      columns: r.cols === r.fits || `${r.cols}, not ${r.fits}`,
      drawn: r.drawn,
      sharp: r.whole < 0.02 || r.whole,
    };
  };
  await expect
    .poll(state, what)
    .toEqual({ page, sides: true, columns: true, drawn: 0, sharp: true });
  return r;
}

for (const deviceScaleFactor of [1, 1.5, 2]) {
  test(`the text is centred at any width and font size (${deviceScaleFactor}x)`, async ({
    browser,
  }) => {
    const page = await browser.newPage({
      deviceScaleFactor,
      viewport: { width: 1440, height: 900 },
    });
    await open(page);
    const pane = page.locator(".terminal-pane:visible");
    for (const size of [9, 13, 14, 20, 32]) {
      await fontSize(page, size);
      for (const width of [901, 1187, 1440, 1733]) {
        await page.setViewportSize({ width, height: 900 });
        await centred(pane, `${size}px in ${width}`);
      }
    }
    await page.close();
  });
}

test("both panes of a split are centred, wherever the divider is", async ({ page }) => {
  await open(page);
  await page.keyboard.press(`${mod}+Shift+D`);
  const panes = ["left", "right"].map((side) =>
    page.locator(`.terminal-pane[data-pane="${side}"]:visible`),
  ) as [Locator, Locator];
  await expect(panes[1]).toBeVisible();
  const divider = page.getByRole("separator", { name: "Resize the split terminals" });
  for (const by of [0, -97, 151]) {
    const box = await divider.boundingBox();
    if (!box) throw new Error("no divider");
    const [x, y] = [box.x + box.width / 2, box.y + 100];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + by, y, { steps: 4 });
    await page.mouse.up();
    for (const pane of panes) await centred(pane, `divider moved by ${by}`);
  }
});

test("a terminal beside a file is centred in its side", async ({ page }) => {
  await open(page);
  await page.evaluate(async () => {
    const [store, tabs] = ["/src/store.ts", "/src/tabs.ts"];
    const { setOpenFile, useHive } = await import(/* @vite-ignore */ store);
    const { fileKey } = await import(/* @vite-ignore */ tabs);
    const worktree = useHive.getState().tabs[0].cwd;
    setOpenFile({ worktree, path: "README.md" });
    const file = useHive.getState().openFiles[0];
    useHive.setState({ splits: [{ left: 1, right: fileKey(file) }] });
  });
  await expect(page.locator('.terminal-host[data-half="left"]')).toBeVisible();
  const pane = page.locator(".terminal-pane:visible");
  for (const width of [1440, 1283]) {
    await page.setViewportSize({ width, height: 900 });
    await centred(pane, `beside a file in ${width}`);
  }
});

test("cells that change size with nothing else changing are centred again", async ({ page }) => {
  await open(page);
  const pane = page.locator(".terminal-pane:visible");
  const before = await centred(pane, "at first");
  // As on a display of another density (no page of Playwright's tells xterm of one): its cells
  // are of other whole pixels, in the same pane and font.
  await page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    terminal(1).options.letterSpacing = 1;
  });
  await expect.poll(async () => (await room(pane)).cols).toBeLessThan(before.cols);
  await centred(pane, "wider cells");
});

test("a watched terminal is centred, scaled down or not", async ({ page }) => {
  await page.goto("/?mock=shared");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree
    .getByRole("button", { name: /^Terminal \d+ alice$/ })
    .first()
    .click();
  const pane = page.locator(".terminal-pane:visible");
  await expect(pane.locator(".watched-label")).toBeVisible();
  const scale = () =>
    pane.locator(".xterm").evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a);
  for (const [width, whole] of [
    [1100, false],
    [1900, true],
  ] as const) {
    await page.setViewportSize({ width, height: 1100 });
    await expect.poll(async () => (await scale()) === 1).toBe(whole);
    const apart = async () => {
      const { left, right } = await room(pane);
      return Math.abs(left - right);
    };
    await expect.poll(apart).toBeLessThanOrEqual(1);
    // Whole in its pane, and its label ends where it does.
    const box = await edges(pane, ".watched-label");
    expect((await room(pane)).left).toBeGreaterThanOrEqual(16);
    expect(box.right).toBeCloseTo(box.text.right, 0);
    expect(box.scrollbar).toBeCloseTo(box.pane.right, 0);
    // Over the screen, not under it. It takes no mouse, so it is hit only once it does.
    const above = await pane.locator(".watched-label").evaluate((el: HTMLElement) => {
      el.style.pointerEvents = "auto";
      const { x, y, width, height } = el.getBoundingClientRect();
      const hit = document.elementFromPoint(x + width / 2, y + height / 2);
      el.style.pointerEvents = "";
      return hit === el;
    });
    expect(above).toBe(true);
  }
});

/** The left and right of `over`, of the text of its pane, of the pane, and of the terminal's end. */
const edges = (pane: Locator, over: string) =>
  pane.evaluate((el, over) => {
    const of = (selector: string) => {
      const found = selector ? el.querySelector(selector) : el;
      const { left, right } = (found as Element).getBoundingClientRect();
      return { left, right };
    };
    return {
      ...of(over),
      text: of(".xterm-screen"),
      pane: of(""),
      scrollbar: of(".xterm-scrollable-element").right,
    };
  }, over);

/** Fills the shown terminal with `lines` lines as wide as it is, and scrolls it a little up. */
const fill = (page: Page, lines: number) =>
  page.evaluate(async (lines) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const term = terminal(1);
    const line = "abcdefghij".repeat(40).slice(0, term.cols);
    await new Promise<void>((done) => term.write(`\r\n${line}`.repeat(lines), done));
    term.scrollLines(-3);
    return { line, cols: term.cols as number };
  }, lines);

const selection = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    return terminal(1).getSelection() as string;
  });

test("the scrollbar is by the edge, clear of the text, and the mouse hits the cell it is over", async ({
  page,
}) => {
  await open(page);
  const pane = page.locator(".terminal-pane:visible");
  await centred(pane, "at first");
  const { line, cols } = await fill(page, 200);
  const slider = pane.locator(".scrollbar.vertical > .slider");
  const screen = await pane.locator(".xterm-screen").boundingBox();
  const host = await page.locator(".terminal-host").boundingBox();
  if (!screen || !host) throw new Error("no terminal on screen");
  const row = screen.y + 200;
  await page.mouse.move(screen.x + 50, row);
  await expect(pane.locator(".scrollbar.vertical")).toHaveClass(/visible/);
  const thumb = await slider.evaluate((el) => {
    const [box, style] = [el.getBoundingClientRect(), getComputedStyle(el)];
    return {
      left: box.left + Number.parseFloat(style.borderLeftWidth),
      right: box.right - Number.parseFloat(style.borderRightWidth),
    };
  });
  expect(thumb.left - (screen.x + screen.width)).toBeGreaterThanOrEqual(6);
  expect(host.x + host.width - thumb.right).toBeCloseTo(12, 0);

  // A drag selects the cells under it, from the first column and to the last, by the scrollbar.
  const cell = screen.width / cols;
  const drag = async (from: number, to: number) => {
    await page.mouse.move(screen.x + from, row);
    await page.mouse.down();
    await page.mouse.move(screen.x + to, row, { steps: 4 });
    await page.mouse.up();
    return selection(page);
  };
  expect(await drag(1, cell * 6 - 1)).toBe(line.slice(0, 6));
  expect(await drag(cell * (cols - 4) + 1, screen.width - 1)).toBe(line.slice(-4));
  // The text's very last pixel is the terminal's, not the scrollbar's.
  const last = { x: screen.x + screen.width - 1, y: row };
  const hit = await page.evaluate(
    ({ x, y }) => document.elementFromPoint(x, y)?.closest(".xterm-screen, .scrollbar")?.className,
    last,
  );
  expect(hit).toContain("xterm-screen");
});

test("what floats over the terminal, and the shell's marks, line up with the text", async ({
  page,
}) => {
  await open(page);
  const pane = page.locator(".terminal-pane:visible");
  await page.keyboard.type("true");
  await page.keyboard.press("Enter");
  await centred(pane, "at first");

  // A command's mark is beside the text, inside the room.
  await expect(pane.locator(".shell-mark")).toHaveCount(1);
  const mark = await edges(pane, ".shell-mark");
  expect(mark.text.left - mark.left).toBeCloseTo(6, 0);
  expect(mark.left).toBeGreaterThanOrEqual(mark.pane.left);

  // The search bar ends where the text does.
  await page.keyboard.press(mac ? "Meta+F" : "Control+Shift+F");
  await expect(pane.locator(".terminal-search")).toBeVisible();
  const search = await edges(pane, ".terminal-search");
  expect(search.right).toBeCloseTo(search.text.right, 0);
  await page.keyboard.press("Escape");
  await expect(pane.locator(".terminal-search")).toHaveCount(0);

  // The resume card is as wide as the text.
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(page.locator(".tree-row.agent")).toHaveCount(1);
  await page.evaluate(async () => {
    const [url, from] = ["/src/store.ts", "/src/transport/mockResume.ts"];
    const { useHive } = await import(/* @vite-ignore */ url);
    const { MOCK_TURN } = await import(/* @vite-ignore */ from);
    const card = { expanded: false, asked: false, turn: MOCK_TURN };
    useHive.setState({ resumeCards: { "mock-session-1": card } });
  });
  await expect(pane.locator(".resume-strip")).toBeVisible();
  const card = await edges(pane, ".resume-strip");
  expect(card.left).toBeCloseTo(card.text.left, 0);
  expect(card.right).toBeCloseTo(card.text.right, 0);

  // Who drives it, once a teammate does: the terminal is at the teammate's size.
  await page.evaluate(async () => {
    const [url, reduce] = ["/src/terminals.ts", "/src/reduce.ts"];
    const { applyDriving, driveNote } = await import(/* @vite-ignore */ url);
    const { apply } = await import(/* @vite-ignore */ reduce);
    const who = { driver: "bob", driver_name: "Bob", you: false, terminal: 101 };
    apply({ type: "driving", channel: 1, ...who, cols: 60, rows: 20 });
    applyDriving(1);
    driveNote(1);
  });
  await expect(pane.locator(".drive-note")).toBeVisible();
  const note = await edges(pane, ".drive-note");
  expect(note.right).toBeCloseTo(note.text.right, 0);
  const { left, right } = await room(pane);
  expect(Math.abs(left - right)).toBeLessThanOrEqual(1);
});

test("without WebGL, a terminal is fitted once at any size, never again and again", async ({
  browser,
}) => {
  const page = await browser.newPage({
    deviceScaleFactor: 2,
    viewport: { width: 1440, height: 700 },
  });
  // xterm's DOM renderer, its fallback, gives a cell the size that rounds the whole screen: a row
  // less can make the cells so much smaller that one more fits, and the other way round.
  await page.addInitScript(() => {
    const get = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement, kind: string) {
      return kind.startsWith("webgl") ? null : get.call(this, kind as "2d");
    } as typeof get;
  });
  await open(page, false);
  const pane = page.locator(".terminal-pane:visible");
  /** The heights of the pane where the fit of N rows gives N - 1, and of N - 1 gives N. */
  const unsettled = () =>
    pane.evaluate(async (el) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      const cell = terminal(1)._core._renderService.dimensions.device.cell.height as number;
      const fit = (height: number, rows: number) =>
        Math.floor(height / (Math.round((rows * cell) / devicePixelRatio) / rows));
      const now = (el as HTMLElement).clientHeight;
      const by: number[] = [];
      for (let height = now - 200; height < now + 200; height++) {
        const rows = fit(height, fit(height, 20));
        if (fit(height, rows) !== rows && fit(height, fit(height, rows)) === rows)
          by.push(height - now);
      }
      return by;
    });
  let by: number[] = [];
  for (let size = 10; size <= 24; size++) {
    await fontSize(page, size);
    by = await unsettled();
    if (by.length > 0) break;
  }
  expect(by.length).toBeGreaterThan(0);
  await page.evaluate(async () => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    const w = window as unknown as { resizes: number[][] };
    w.resizes = [];
    transport.resizeTerminal = async (_id: number, cols: number, rows: number) => {
      w.resizes.push([cols, rows]);
    };
  });
  const resizes = () =>
    page.evaluate(() => {
      const w = window as unknown as { resizes: number[][] };
      return w.resizes.splice(0);
    });
  // The page still opening fits it too (its fonts, its layout): over before anything is counted.
  await page.evaluate(async () => void (await document.fonts.ready));
  await expect
    .poll(async () => {
      await page.waitForTimeout(500);
      return (await resizes()).length;
    })
    .toBe(0);
  for (const more of by.slice(0, 3)) {
    await page.setViewportSize({ width: 1440, height: 700 + more });
    await page.waitForTimeout(1000);
    const sent = await resizes();
    expect(sent.length, `${more}px more: ${JSON.stringify(sent)}`).toBeLessThanOrEqual(1);
    const { left, right } = await room(pane);
    expect(Math.abs(left - right)).toBeLessThanOrEqual(1);
  }

  // To a display of another density and back, in a pane of such a height: its cells are of other
  // pixels, so it is fitted, once each time. Playwright tells no page of one: xterm is told here.
  const density = (dpr: number) =>
    page.evaluate(async (dpr) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: dpr });
      terminal(1)._core._renderService.handleDevicePixelRatioChange();
    }, dpr);
  for (const dpr of [1, 2]) {
    await density(dpr);
    await page.waitForTimeout(1000);
    const sent = await resizes();
    expect(sent, `at ${dpr}x`).toHaveLength(1);
    const { left, right } = await room(pane);
    expect(Math.abs(left - right)).toBeLessThanOrEqual(1);
  }
  await page.close();
});

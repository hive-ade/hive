import { expect, type Locator, type Page, test } from "@playwright/test";
import { HOME } from "./host";
import { fontsIn } from "./ready";

// The text never moves sideways while the file scrolls (37.19): CodeMirror draws a gutter's
// element only for a line with a mark (or the cursor's), so a gutter as wide as its elements
// closes when none is drawn. Measured on the text itself, in every view of a file.

const SERVER = "src/server.ts";
/** A diagnostic's dot, a change's bar, and the cursor's line, as the gutters draw them. */
const DOT = ".cm-diagnosticGutter .cm-diagnostic-dot";
const BAR = ".cm-changeGutter [class*='cm-change-']";
const ACTIVE = ".cm-gutters .cm-activeLineGutter";

const lines = (count: number, text: (n: number) => string) =>
  Array.from({ length: count }, (_, i) => text(i + 1)).join("\n");

/** Opens fix-login's src/server.ts (400 lines, no changes) as text. */
async function openServer(page: Page) {
  await page.goto("/");
  await fontsIn(page);
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const files = page.getByRole("region", { name: "Files" });
  await files.getByRole("treeitem", { name: /^src\b/ }).click();
  await files.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: SERVER });
  await expect(view.locator(".cm-line").first()).toHaveText("// server line 1");
  return view;
}

/** Opens fix-login's src/auth/session.ts from the panel's Diff: its diff, read-only. */
async function openSession(page: Page) {
  await page.goto("/");
  await fontsIn(page);
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  for (const name of ["src", "auth"]) {
    await panel
      .getByRole("treeitem")
      .filter({ has: page.getByText(name, { exact: true }) })
      .click();
  }
  await panel.getByRole("treeitem", { name: /session\.ts/ }).click();
  const view = page.getByRole("region", { name: "src/auth/session.ts" });
  await expect(view.locator(".cm-changedLine").first()).toBeVisible();
  return view;
}

/** The service's answer about the file shown, through the app's own intake (`connect.ts`). */
async function answer(page: Page, file: { content: string; base?: string; external?: boolean }) {
  await page.evaluate(async (file) => {
    const [connect, store] = ["/src/connect.ts", "/src/store.ts"];
    const { onMessage } = await import(/* @vite-ignore */ connect);
    const { useHive } = await import(/* @vite-ignore */ store);
    const { worktree, path } = useHive.getState().openFile;
    const rest = { binary: false, too_large: false, error: null, base: null };
    onMessage({ type: "file", worktree, path, version: "told", ...rest, ...file });
  }, file);
}

/**
 * Scrolls `view` to `part` of its height (0 the top, 1 the end) and answers where its text then
 * starts: the left edge of the first character of each line on screen, which must be one.
 */
async function textLeft(view: Locator, part: number): Promise<number> {
  return view.locator(".cm-scroller").evaluate(async (scroller, part) => {
    const frame = () => new Promise((done) => requestAnimationFrame(done));
    const visible = () => {
      const box = scroller.getBoundingClientRect();
      return [...scroller.querySelectorAll(".cm-line")].filter((line) => {
        const { top, bottom } = line.getBoundingClientRect();
        return line.textContent && top >= box.top && bottom <= box.bottom;
      });
    };
    // CodeMirror draws the new stretch, and corrects the height it guessed, in the next frames.
    for (let i = 0; i < 6; i++) {
      scroller.scrollTop = part * (scroller.scrollHeight - scroller.clientHeight);
      await frame();
    }
    const lefts = visible().map((line) => {
      const text = document.createTreeWalker(line, NodeFilter.SHOW_TEXT).nextNode() as Text;
      const range = document.createRange();
      range.setStart(text, 0);
      range.setEnd(text, 1);
      return range.getBoundingClientRect().left;
    });
    if (new Set(lefts).size !== 1) throw new Error(`the lines start at ${lefts.join(", ")}`);
    return lefts[0] as number;
  }, part);
}

/** The text starts at the same place in the whole of `view`, from its top to its end. */
async function expectStill(view: Locator) {
  const top = await textLeft(view, 0);
  for (const part of [0.3, 0.6, 1, 0]) expect(await textLeft(view, part)).toBe(top);
  return top;
}

test("the editor's text stays put as the cursor's line, a change and a problem scroll away (37.19)", async ({
  page,
}) => {
  const view = await openServer(page);
  const [dots, bars, active] = [view.locator(DOT), view.locator(BAR), view.locator(ACTIVE)];

  // The cursor's line alone, at the top: in view, then scrolled away.
  await view.locator(".cm-line").first().click();
  await expect(active).not.toHaveCount(0);
  const left = await textLeft(view, 0);
  expect(await textLeft(view, 0.5)).toBe(left);
  await expect(active).toHaveCount(0);

  // The cursor half way down: nothing in the gutters at the top.
  await view.locator(".cm-line").nth(20).click();
  expect(await textLeft(view, 0)).toBe(left);
  await expect(active).toHaveCount(0);
  await expect(bars).toHaveCount(0);

  // Problems on the first two lines, the cursor away: in view, then out of it.
  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  await expect(dots).toHaveCount(2);
  expect(await textLeft(view, 0)).toBe(left);
  expect(await textLeft(view, 1)).toBe(left);
  await expect(dots).toHaveCount(0);

  // A changed line at the end, the cursor away from it: the same.
  await view.locator(".cm-line").last().click();
  await page.keyboard.type("!");
  await expect(bars).toHaveCount(1);
  await textLeft(view, 0.5);
  await view.locator(".cm-line").nth(20).click();
  expect(await textLeft(view, 1)).toBe(left);
  await expect(active).toHaveCount(0);
  await expect(bars).toHaveCount(1);
  expect(await textLeft(view, 0)).toBe(left);
  await expect(bars).toHaveCount(0);
});

test("the cursor's line is one band across the gutters, its bar whole and its marks clicked (37.19)", async ({
  page,
}) => {
  // The diff first: its own gutter's rules stay on the page after it (the same class).
  const view = await openSession(page);
  await view.getByRole("button", { name: "Edit", exact: true }).click();
  await expect(view.locator(BAR)).toHaveCount(4);
  const [second, plain] = [view.locator(".cm-line").nth(1), view.locator(".cm-line").nth(2)];
  await second.click();
  await expect(second).toHaveClass(/cm-activeLine/);

  // One row of pixels across the gutters and into the text, over the number's own.
  const gutters = await view.locator(".cm-gutters").boundingBox();
  if (!gutters) throw new Error("no gutters shown");
  const row = async (line: Locator) => {
    const box = await line.boundingBox();
    if (!box) throw new Error("line not shown");
    const clip = { x: gutters.x, y: box.y + 1, width: gutters.width + 4, height: 1 };
    const png = await page.screenshot({ clip });
    return page.evaluate(
      async (src) => {
        const img = new Image();
        img.src = src;
        await img.decode();
        const canvas = document.createElement("canvas");
        [canvas.width, canvas.height] = [img.width, 1];
        const ctx = canvas.getContext("2d") as CanvasRenderingContext2D;
        ctx.drawImage(img, 0, 0);
        const { data } = ctx.getImageData(0, 0, img.width, 1);
        return Array.from({ length: img.width }, (_, x) => data.slice(x * 4, x * 4 + 3).join());
      },
      `data:image/png;base64,${png.toString("base64")}`,
    );
  };
  const active = await row(second);
  const band = active.at(-1) as string;
  const bar = active[5] as string;
  expect(band).not.toBe((await row(plain)).at(-1));
  expect(bar).not.toBe(band);
  // The band from the pane's edge to the text, broken only by the change's bar, 3 px wide.
  expect(active).toEqual(active.map((_, x) => (x >= 4 && x < 7 ? bar : band)));
  // Off the cursor's line the bar is the same.
  await view.locator(".cm-line").nth(8).click();
  const off = await row(second);
  expect(off.map((color) => color === bar)).toEqual(active.map((_, x) => x >= 4 && x < 7));

  // A right click on the bar is that line's.
  await view.locator(BAR).nth(1).click({ button: "right" });
  await expect(page.getByRole("menu", { name: "Line 39" })).toBeVisible();
  await page.keyboard.press("Escape");
});

test("a problem's dot keeps its place, its message and its line's menu (37.19)", async ({
  page,
}) => {
  const view = await openServer(page);
  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  const dot = view.locator(DOT).nth(1);
  await expect(dot).toHaveAttribute("title", /^Warning: /);
  // Whole, within its gutter, which hides what passes its edges.
  const [mark, gutter] = [dot, view.locator(".cm-diagnosticGutter")].map((l) => l.boundingBox());
  const [m, g] = [await mark, await gutter];
  if (!m || !g) throw new Error("no dot shown");
  expect([m.x - g.x, m.width, g.width]).toEqual([2, 6, 8]);
  await dot.click({ button: "right" });
  await expect(page.getByRole("menu", { name: "Line 2" })).toBeVisible();
});

test("the text stays put with numbers of five digits and at the theme's smallest and largest sizes (37.19)", async ({
  page,
}) => {
  const view = await openServer(page);
  // The buffer has no edits, so it takes the text on disk.
  await answer(page, { content: lines(10_000, (n) => `line ${n}`) });
  await expect(view.locator(".cm-line").first()).toHaveText("line 1");
  const normal = await expectStill(view);
  for (const [size, height] of [
    [8, 12],
    [32, 48],
  ]) {
    await page.evaluate(
      ([size, height]) => {
        document.documentElement.style.setProperty("--fs-code", `${size}px`);
        document.documentElement.style.setProperty("--lh-code", `${height}px`);
        window.dispatchEvent(new Event("resize"));
      },
      [size, height],
    );
    const left = await expectStill(view);
    // The numbers' own column follows their size.
    if (size === 32) expect(left).toBeGreaterThan(normal);
    else expect(left).toBeLessThan(normal);
  }
});

test("the text stays put in the diff, with comments, and in the buffer against the disk (37.19)", async ({
  page,
}) => {
  const view = await openSession(page);
  // A review comment on lines 39 to 41, the added ones.
  const added = view.locator(".cm-changedLine");
  await added.nth(1).click();
  await page.keyboard.press(HOME);
  await added.nth(3).click({ modifiers: ["Shift"] });
  await view.getByRole("button", { name: "Comment", exact: true }).click();
  await page.keyboard.type("why?");
  await page.keyboard.press("Enter");
  await expect(view.locator(".cm-commented")).toHaveCount(3);

  // The diff: changes far apart, the stretches between them folded.
  const base = lines(600, (n) => `const line${n} = ${n};`);
  const content = base.replace(/^(const line\d*[02468]0 = .*);$/gm, "$1,");
  await answer(page, { content, base });
  await expect(view.locator(".cm-line").first()).toHaveText("const line17 = 17;");
  await expect(view.locator(".cm-commented")).toHaveCount(3);
  await expect(view.locator(".cm-deletedChunk").first()).toBeVisible();
  await expectStill(view);

  // The same file as text, under edits of its own: then what they are against the disk's.
  await view.getByRole("button", { name: "Edit", exact: true }).click();
  await view.locator(".cm-line").first().click();
  await page.keyboard.type("mine");
  await expectStill(view);
  await answer(page, { content: base.replace(/^(const line\d*[13579]0 = .*);$/gm, "$1,"), base });
  await view.getByRole("alert").getByRole("button", { name: "View diff" }).click();
  await expect(view.locator(".cm-deletedChunk").first()).toBeVisible();
  await expectStill(view);
});

test("the text of a file outside the worktree stays put too (37.19)", async ({ page }) => {
  const view = await openServer(page);
  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  await expect(view.locator(DOT)).toHaveCount(2);
  await view.locator(".cm-line").nth(1).click();
  await page.keyboard.press("F12");
  const library = page.getByRole("region", { name: /lib\.es5\.d\.ts$/ });
  await expect(library.getByText("Read-only: outside the worktree.")).toBeVisible();
  await answer(page, { content: lines(10_000, (n) => `line ${n}`), external: true });
  await expect(library.locator(".cm-line").first()).toHaveText("line 1");
  await expectStill(library);
});

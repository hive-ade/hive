import { expect, type Locator, type Page, test } from "@playwright/test";
import { mod } from "./host";
import { cssVar, pickTheme } from "./theme";

// The line of a draggable edge (36.7): in the frame between the panes, never over one, and clear
// of their rounded corners; the split's, on its divider, clear of the pane's top and bottom by as
// much. The edge's hit area is the one of before (34.1), and a little more beside the right panel.

const BUILT_INS = ["hive-dark", "hive-light", "one-dark", "one-light"];
const NAMES = {
  sidebar: "Resize the sidebar",
  panel: "Resize the side panel",
  split: "Resize the split terminals",
};
type Side = keyof typeof NAMES;
const SIDES = Object.keys(NAMES) as Side[];

type Box = { left: number; right: number; top: number; bottom: number };

const handle = (page: Page, side: Side) => page.getByRole("separator", { name: NAMES[side] });

/** The box around everything `selector` finds. */
const boxOf = (page: Page, selector: string): Promise<Box> =>
  page.locator(selector).evaluateAll((els) => {
    const boxes = els.map((el) => el.getBoundingClientRect());
    return {
      left: Math.min(...boxes.map((b) => b.left)),
      right: Math.max(...boxes.map((b) => b.right)),
      top: Math.min(...boxes.map((b) => b.top)),
      bottom: Math.max(...boxes.map((b) => b.bottom)),
    };
  });

/** The line `edge` draws (its `::before`): where it is, whether it shows and its colours. */
const lineOf = (edge: Locator) =>
  edge.evaluate((el) => {
    const box = el.getBoundingClientRect();
    const style = getComputedStyle(el, "::before");
    const left = box.left + Number.parseFloat(style.left);
    const top = box.top + Number.parseFloat(style.top);
    return {
      shown: style.content !== "none" && style.visibility === "visible",
      box: {
        left,
        right: left + Number.parseFloat(style.width),
        top,
        bottom: top + Number.parseFloat(style.height),
      },
      ends: Number.parseFloat(style.borderTopLeftRadius),
      fill: style.backgroundColor,
      ring: style.boxShadow,
    };
  });

/** The app with two split terminals and the right panel open, so its three edges show. */
async function open(page: Page) {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login", exact: true })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:visible canvas").first()).toBeAttached();
  await page.keyboard.press(`${mod}+Shift+D`);
  for (const side of SIDES) await expect(handle(page, side)).toBeVisible();
}

const park = (page: Page) => page.mouse.move(400, 5);

for (const theme of BUILT_INS) {
  test(`an edge's line stays between the panes, clear of their corners, in ${theme}`, async ({
    page,
  }) => {
    await open(page);
    await pickTheme(page, theme);
    await park(page);
    const radius = Number.parseFloat(await cssVar(page, "--radius-lg"));
    expect(radius).toBeGreaterThan(0);

    /** `side`'s line, checked against the panes as they are now. */
    const check = async (side: Side) => {
      const line = await lineOf(handle(page, side));
      expect(line.shown).toBe(true);
      const terminals = await boxOf(page, ".terminal-body");
      const panel = await boxOf(page, ".right-panel > :is(.bar, .panel-view)");
      for (const pane of side === "panel" ? [terminals, panel] : [terminals]) {
        expect(line.box.top).toBeGreaterThanOrEqual(pane.top + radius);
        expect(line.box.bottom).toBeLessThanOrEqual(pane.bottom - radius);
      }
      // Still a long line, not a mark: only its ends are short of the pane.
      expect(line.box.bottom - line.box.top).toBeGreaterThan(terminals.bottom - terminals.top - 40);
      const middle = (line.box.left + line.box.right) / 2;
      if (side === "sidebar") {
        // In the 4px between the tree's rows and the pane.
        const rows = await boxOf(page, ".sidebar-tree .tree-row");
        expect(middle).toBeCloseTo((rows.right + terminals.left) / 2, 1);
        expect(line.box.right).toBeLessThan(terminals.left);
      } else if (side === "panel") {
        expect(middle).toBeCloseTo((terminals.right + panel.left) / 2, 1);
        expect(line.box.left).toBeGreaterThan(terminals.right);
        expect(line.box.right).toBeLessThan(panel.left);
      } else {
        const divider = await boxOf(page, '.resize-handle[data-side="split"]');
        expect(middle).toBeCloseTo((divider.left + divider.right) / 2, 1);
      }
      return line;
    };

    for (const side of SIDES) {
      const edge = handle(page, side);
      expect((await lineOf(edge)).shown).toBe(false);

      await edge.hover();
      const hover = await check(side);
      expect(hover.box.right - hover.box.left).toBe(2);
      expect(hover.ends).toBeGreaterThanOrEqual(1);

      // Dragged: the same line, following the edge, and no other edge's.
      await page.mouse.down();
      const at = (await edge.boundingBox()) as { x: number; y: number };
      await page.mouse.move(at.x - 20, at.y + 200, { steps: 4 });
      const drag = await check(side);
      expect(drag.fill).toBe(hover.fill);
      expect(drag.box.left).toBeLessThan(hover.box.left - 10);
      for (const other of SIDES.filter((s) => s !== side)) {
        expect((await lineOf(handle(page, other))).shown).toBe(false);
      }
      await page.mouse.up();
      await park(page);

      // The keyboard's focus, told from the hover; ←/→ move the edge and the line with it.
      await edge.evaluate((el) =>
        (el as HTMLElement).focus({ focusVisible: true } as FocusOptions),
      );
      const focus = await check(side);
      expect([focus.fill, focus.ring]).not.toEqual([hover.fill, hover.ring]);
      await page.keyboard.press("ArrowLeft");
      await expect.poll(async () => (await lineOf(edge)).box.left).toBeLessThan(focus.box.left - 1);
      await check(side);
      await edge.evaluate((el) => (el as HTMLElement).blur());
      expect((await lineOf(edge)).shown).toBe(false);
    }
  });
}

test("an edge is grabbed where it was, and a tab's first pixels stay its own", async ({ page }) => {
  await open(page);
  /** The handle under each point of the row `y`, by its distance from `x`. */
  const grabbed = (x: number, y: number, from: number, to: number) =>
    page.evaluate(
      ({ x, y, from, to }) => {
        const found: number[] = [];
        for (let dx = from; dx <= to; dx++) {
          const el = document.elementFromPoint(x + dx, y);
          if (el?.classList.contains("resize-handle")) found.push(dx);
        }
        return found;
      },
      { x, y, from, to },
    );
  const main = await boxOf(page, ".main");
  const terminals = await boxOf(page, ".terminal-body");
  const panel = await boxOf(page, ".right-panel");
  const middle = (terminals.left + terminals.right) / 2;
  // The full height: the first and last rows of the window's middle too.
  for (const y of [main.top + 1, (main.top + main.bottom) / 2, main.bottom - 1]) {
    // 4px of the frame and 2px of the pane, or of the first tab.
    expect(await grabbed(terminals.left, y, -10, 10)).toEqual([-4, -3, -2, -1, 0, 1]);
    // 3px on each side of the panel's edge before 36.7: the whole line since.
    expect(await grabbed(panel.left, y, -10, 10)).toEqual([-4, -3, -2, -1, 0, 1, 2]);
  }
  for (const y of [terminals.top + 2, terminals.bottom - 2]) {
    expect((await grabbed(middle, y, -10, 10)).length).toBeGreaterThanOrEqual(6);
  }
  const tab = await page
    .getByRole("tab", { name: /fix-login/ })
    .first()
    .boundingBox();
  expect(await grabbed(tab?.x ?? 0, (tab?.y ?? 0) + 10, 2, 10)).toEqual([]);
});

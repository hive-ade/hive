import { expect, type Page } from "@playwright/test";

// What a page still does by itself once it is open, on a loaded machine well after the first
// click: its fonts arrive (every width changes) and Hive then fits its terminals again (other
// rows: xterm drops the selection, the view moves). A spec that measures, selects or scrolls
// waits for both first.

/**
 * Every font of the page's stylesheets is here (the files for our texts: Latin, an emoji), and
 * what Hive does with them done. Each is asked for: `document.fonts.ready` is not enough, WebKit
 * keeps it before some of them came.
 */
export async function fontsIn(page: Page): Promise<void> {
  const loaded = await page.evaluate(async () => {
    const wanted = new Set(
      [...document.fonts].map((face) => {
        const family = face.family.replaceAll('"', "");
        return `${face.weight.split(" ")[0]} 16px "${family}"`;
      }),
    );
    const faces = await Promise.all([...wanted].map((font) => document.fonts.load(font, "a🦀")));
    // Past what waited for the same faces (Hive's own, `loadBundledFonts`).
    await new Promise((resolve) => setTimeout(resolve, 0));
    return faces.flat().length;
  });
  expect(loaded).toBeGreaterThan(0);
}

/** Terminal `id` is shown and has the size of its pane: as many cells as xterm's fit counts. */
export async function fitted(page: Page, id = 1): Promise<void> {
  const size = () =>
    page.evaluate(async (id) => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      const term = terminal(id);
      const pane = term?.element?.parentElement;
      const screen = term?.element?.querySelector(".xterm-screen")?.getBoundingClientRect();
      if (!pane || !screen?.width) return "not shown";
      const { width, height } = getComputedStyle(pane);
      // The scrollbar's room beside the columns; a hair for the division.
      const cols = (Number.parseInt(width, 10) - 14) / (screen.width / term.cols) + 1e-6;
      const rows = Number.parseInt(height, 10) / (screen.height / term.rows) + 1e-6;
      const fits = `${Math.floor(cols)}x${Math.floor(rows)}`;
      const is = `${term.cols}x${term.rows}`;
      return is === fits || `${is}, not ${fits}`;
    }, id);
  await expect.poll(size).toBe(true);
}

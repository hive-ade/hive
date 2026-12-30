import { expect, type Page, test } from "@playwright/test";
import { fitted, fontsIn } from "./ready";

/** Terminal `id`'s columns and rows, and its cells' size in pixels. */
const size = (page: Page, id: number) =>
  page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const { cols, rows, element } = terminal(id);
    const { width, height } = element.querySelector(".xterm-screen").getBoundingClientRect();
    return { cols, rows, cell: `${(width / cols).toFixed(2)}x${(height / rows).toFixed(2)}` };
  }, id);

async function open(page: Page) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
}

test("a terminal opened before its fonts came is fitted again once they are here", async ({
  page,
}) => {
  let come = () => {};
  const here = new Promise<void>((resolve) => {
    come = resolve;
  });
  await page.route(/\.woff2/, async (route) => {
    await here;
    await route.continue();
  });
  // Not until `load`: a font asked for before it holds it back, and these wait for the test.
  await page.goto("/", { waitUntil: "domcontentloaded" });
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login", exact: true })
    .click();
  await open(page);
  await fitted(page);

  come();
  await fontsIn(page);
  await fitted(page);
  const after = await size(page, 1);
  // As one opened with the fonts here: other cells, wherever the font it began with has others.
  await open(page);
  await fitted(page, 2);
  expect(await size(page, 2)).toEqual(after);
});

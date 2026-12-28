import { readFileSync } from "node:fs";
import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { keyLabel, mod } from "./host";
import { pickTheme } from "./theme";

// 38.22: an SVG's tab shows its text or, with Markdown's preview button, its image.

const conf = JSON.parse(
  readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"),
);
/** The app's own CSP for images: the page is served with it, so the preview is drawn under it. */
const imgSrc = (conf.app.security.csp as string)
  .split(";")
  .map((directive) => directive.trim())
  .find((directive) => directive.startsWith("img-src "));

const svg = (attributes: string, inside: string) =>
  `<svg xmlns="http://www.w3.org/2000/svg" ${attributes}>${inside}</svg>`;
const RED = '<rect id="r" width="100%" height="100%" fill="#f00"/>';

/** Writes icon.svg in a terminal of the worktree shown, as an agent would, and opens it. */
async function open(page: Page) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await page.keyboard.type("touch icon.svg");
  await page.keyboard.press("Enter");
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Files" }).click();
  await page
    .getByRole("region", { name: "Files" })
    .getByRole("treeitem", { name: "icon.svg" })
    .click();
  const view = page.getByRole("region", { name: "icon.svg" });
  await expect(view.locator(".cm-content")).toContainText("<svg");
  return {
    view,
    eye: view.getByRole("button", { name: "Show as an image" }),
    image: view.getByRole("img", { name: "icon.svg" }),
  };
}

/** The app under its own `img-src`, with icon.svg of fix-login open. */
async function start(page: Page) {
  expect(imgSrc).toContain("data:");
  await page.route("/", async (route) => {
    const response = await route.fetch();
    const headers = { ...response.headers(), "Content-Security-Policy": imgSrc as string };
    await route.fulfill({ response, headers });
  });
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  return open(page);
}

/** Replaces the whole text with `text`, unsaved, and shows it as an image. */
async function draw(page: Page, { view, eye }: Awaited<ReturnType<typeof open>>, text: string) {
  if ((await eye.getAttribute("aria-pressed")) === "true") await eye.click();
  await view.locator(".cm-content").click();
  await page.keyboard.press(`${mod}+a`);
  await page.keyboard.insertText(text);
  await eye.click();
}

/** The image's size of its own, once it is drawn. */
const natural = (image: Locator) =>
  image.evaluate((e: HTMLImageElement) => [e.naturalWidth, e.naturalHeight]);

/** The image is drawn whole inside its view, `ratio` wide for its height (null: it has none). */
async function expectFits(view: Locator, image: Locator, ratio: number | null) {
  await expect.poll(async () => (await image.boundingBox())?.width ?? 0).toBeGreaterThan(20);
  const box = await image.boundingBox();
  const around = await view.locator(".media-view").boundingBox();
  if (!box || !around) throw new Error("not laid out");
  if (ratio) expect(Math.abs(box.width / box.height - ratio)).toBeLessThan(0.05 * ratio);
  expect(box.x).toBeGreaterThanOrEqual(around.x);
  expect(box.y).toBeGreaterThanOrEqual(around.y);
  expect(box.x + box.width).toBeLessThanOrEqual(around.x + around.width + 1);
  expect(box.y + box.height).toBeLessThanOrEqual(around.y + around.height + 1);
}

test("svg preview: the eye and its key show the text being edited as an image, and back", async ({
  page,
}) => {
  const { view, eye, image } = await start(page);
  await expect(eye).toHaveAttribute("aria-pressed", "false");
  await expect(eye).toHaveAttribute("title", keyLabel("Show as an image (Ctrl+Shift+V)"));
  await eye.click();
  await expect(eye).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => natural(image)).toEqual([96, 64]);
  await expect(view.locator(".cm-editor")).toHaveCount(0);

  // The key goes back to the text, where typing goes on, at the cursor that was left.
  await page.keyboard.press(`${mod}+Shift+V`);
  const text = view.locator(".cm-content");
  await text.click();
  await page.keyboard.press(`${mod}+a`);
  await page.keyboard.insertText(`${svg('width="30" height="20"', RED)}\n<!--two-->\n<!--three-->`);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press(`${mod}+Shift+V`);
  await expect.poll(() => natural(image)).toEqual([30, 20]);
  await page.keyboard.press(`${mod}+Shift+V`);
  await expect(view.locator(".cm-activeLine")).toHaveText("<!--two-->");
  await view.locator(".cm-line", { hasText: "two" }).click();
  await page.keyboard.insertText("<!--here-->");
  await expect(text).toContainText("<!--here-->");

  // Unsaved until now: Ctrl+S from the image saves it and shows the text.
  const unsaved = page.getByRole("button", { name: "Close file icon.svg (unsaved changes)" });
  await expect(unsaved).toBeVisible();
  await eye.click();
  await expect(image).toBeVisible();
  await page.keyboard.press(`${mod}+s`);
  await expect(unsaved).toBeHidden();
  await expect(eye).toHaveAttribute("aria-pressed", "false");
  await expect(text).toContainText("<!--here-->");
});

test("svg preview: no script of it runs and nothing outside it loads", async ({ page }) => {
  const reached: string[] = [];
  const hostile = svg(
    'width="30" height="20" onload="fetch(\'https://example.com/onload\')"',
    `<style>@import url("https://example.com/style.css");</style>${RED}
     <image href="https://example.com/image.png" width="5" height="5"/>
     <script>
       document.getElementById("r").setAttribute("fill", "#0f0");
       fetch("https://example.com/script");
     </script>`,
  );
  await page.context().route("https://example.com/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/page.svg") return route.fulfill({ body: hostile, contentType: "image/svg+xml" });
    reached.push(path);
    return route.fulfill({ body: "", headers: { "Access-Control-Allow-Origin": "*" } });
  });
  const app = await start(page);
  await draw(page, app, hostile);
  await expect.poll(() => natural(app.image)).toEqual([30, 20]);
  // Still as its text draws it: its script would have painted it green.
  const colour = await app.image.evaluate((e: HTMLImageElement) => {
    const context = document.createElement("canvas").getContext("2d");
    context?.drawImage(e, 0, 0);
    return [...(context?.getImageData(20, 15, 1, 1).data ?? [])];
  });
  expect(colour).toEqual([255, 0, 0, 255]);
  await page.waitForTimeout(300);
  expect(reached).toEqual([]);

  // Opened as a document it does all of it, so the checks above would have seen it.
  const other = await page.context().newPage();
  await other.goto("https://example.com/page.svg");
  await expect(other.locator("#r")).toHaveAttribute("fill", "#0f0");
  await expect
    .poll(() => [...new Set(reached)].sort())
    .toEqual(["/image.png", "/onload", "/script", "/style.css"]);
});

test("svg preview: an invalid text and an empty one say so in words", async ({ page }) => {
  const app = await start(page);
  const said = app.view.locator(".file-why");
  // Cut short, with no namespace (no engine draws it as an image), and no SVG at all.
  for (const text of [svg('width="9" height="9"', RED).slice(0, -3), "<svg></svg>", "hello"]) {
    await draw(page, app, text);
    await expect(said).toHaveText("Not a valid SVG: there is no image to show.");
    await expect(app.image).toHaveCount(0);
  }
  await expectNoAxeViolations(page, [".file-view"]);
  await page.screenshot({ path: "target/e2e/svg-preview-invalid.png" });
  await draw(page, app, svg('width="9" height="9"', RED));
  await expect.poll(() => natural(app.image)).toEqual([9, 9]);
  await expect(said).toHaveCount(0);
  await draw(page, app, " ");
  await expect(said).toHaveText("The file is empty: there is no image to show.");
});

test("svg preview: any size fits the view, one with no size of its own too", async ({ page }) => {
  const app = await start(page);
  const { view, image } = app;
  // Both side panels at their narrowest, so the smallest window leaves the file a pane.
  await page.evaluate(async () => {
    const store = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ store);
    useHive.setState({ panelWidth: 280, sidebarWidth: 180 });
  });
  for (const [attributes, ratio] of [
    ['viewBox="0 0 24 24"', 1],
    ['viewBox="0 0 400 100"', 4],
    ['width="100%" height="100%" viewBox="0 0 24 24"', 1],
    // No size and no `viewBox`: the engine gives it a box, and it has no proportion to keep.
    ["", null],
    ['width="100000" height="50000"', 2],
  ] as const) {
    await page.setViewportSize({ width: 1440, height: 900 });
    await draw(page, app, svg(attributes, RED));
    await expectFits(view, image, ratio);
    await page.setViewportSize({ width: 640, height: 500 });
    await expectFits(view, image, ratio);
  }
  await page.screenshot({ path: "target/e2e/svg-preview-narrow.png" });
});

/** The colours ("r,g,b", each once) of the page's `shot` in the `width` × `height` box at `x`, `y`. */
async function colours(page: Page, shot: Buffer, x: number, y: number, width = 1, height = 1) {
  const box = [x, y, width, height].map(Math.round) as [number, number, number, number];
  return page.evaluate(
    async ({ png, box }) => {
      const picture = new Image();
      picture.src = `data:image/png;base64,${png}`;
      await picture.decode();
      const context = new OffscreenCanvas(picture.width, picture.height).getContext("2d");
      if (!context) throw new Error("no 2D context");
      context.drawImage(picture, 0, 0);
      const { data } = context.getImageData(...box);
      const found = new Set<string>();
      for (let i = 0; i < data.length; i += 4) found.add([...data.slice(i, i + 3)].join());
      return [...found];
    },
    { png: shot.toString("base64"), box },
  );
}

/** Whether a colour is one of the checks', or a mix of the two: a grey between them. */
const ofChecks = (colour: string) =>
  colour.split(",").every((c) => Number(c) >= 0x74 && Number(c) <= 0x8c);

test("svg preview: dark and light drawings show, on checks no theme shows through", async ({
  page,
}) => {
  const app = await start(page);
  const line = (colour: string, y: number) =>
    `<path d="M2 ${y}h20" stroke="${colour}" stroke-width="3"/>`;
  await draw(page, app, svg('viewBox="0 0 24 16"', line("#111", 4) + line("#fff", 11)));
  await expect(app.image).toBeVisible();
  for (const theme of ["hive-dark", "one-light"]) {
    await pickTheme(page, theme);
    await expectNoAxeViolations(page, [".file-view"]);
    // Of the page: WebKit's conic gradient left some pixels to the theme in it, and none in a
    // shot of the image alone.
    const shot = await page.screenshot({ path: `target/e2e/svg-preview-${theme}.png` });
    const box = await app.image.boundingBox();
    if (!box) throw new Error("not laid out");
    const middle = box.x + box.width / 2;
    expect(await colours(page, shot, middle, box.y + (box.height * 4) / 16)).toEqual(["17,17,17"]);
    expect(await colours(page, shot, middle, box.y + (box.height * 11) / 16)).toEqual([
      "255,255,255",
    ]);
    // The left edge, clear of the drawing and of the box's own fractional border.
    const edge = await colours(page, shot, box.x + 2, box.y + 2, 40, box.height - 6);
    expect(edge.length).toBeGreaterThan(1);
    expect(edge.filter((colour) => !ofChecks(colour))).toEqual([]);
  }
});

test("svg preview: an encoding the text declares does not change it", async ({ page }) => {
  const app = await start(page);
  const text = svg('width="200" height="40"', '<text x="2" y="30" font-size="30">éé</text>');
  const drawn = () =>
    app.image.evaluate((e: HTMLImageElement) => {
      const canvas = document.createElement("canvas");
      const context = canvas.getContext("2d");
      if (!context) throw new Error("no 2D context");
      context.drawImage(e, 0, 0);
      return canvas.toDataURL();
    });
  await draw(page, app, text);
  await expect.poll(() => natural(app.image)).toEqual([200, 40]);
  const plain = await drawn();
  // The buffer is text, sent as UTF-8 whatever the file's own encoding: WebKit would obey this.
  for (const encoding of ["ISO-8859-1", "UTF-16"]) {
    await draw(page, app, `<?xml version="1.0" encoding="${encoding}"?>${text}`);
    await expect.poll(() => natural(app.image)).toEqual([200, 40]);
    expect(await drawn()).toBe(plain);
  }
  await draw(page, app, text.replace("éé", "Ã©Ã©"));
  await expect.poll(() => natural(app.image)).toEqual([200, 40]);
  expect(await drawn()).not.toBe(plain);
});

test("svg preview: a remote host's file", async ({ page }) => {
  await page.goto("/?mock=remote");
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · gpu-box", exact: true }).click();
  const app = await open(page);
  await draw(page, app, svg('width="30" height="20"', RED));
  await expect.poll(() => natural(app.image)).toEqual([30, 20]);
});

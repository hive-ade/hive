import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";

// 38.26: the editor, Markdown and Settings' sections load after the first paint. Opened before
// their code came, a view shows its frame at once, with the keyboard right and nothing moving as
// the code comes; one whose code does not come says so, and loads it when asked again.

const PARTS = {
  editor: "**/src/viewer/editorPart.ts*",
  markdown: "**/src/shell/Markdown.tsx*",
  settings: "**/src/shell/SettingsSections.tsx*",
};

/** Holds a part's code until `come`, or refuses it until then (`fail`). */
async function hold(page: Page, url: string, fail = false) {
  let come = () => {};
  const waiting = new Promise<void>((resolve) => {
    come = resolve;
  });
  await page.route(url, async (route) => {
    if (fail) return route.abort();
    await waiting;
    await route.continue();
  });
  return async () => {
    come();
    if (fail) await page.unroute(url);
  };
}

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });

/** Opens `name` of fix-login from the Files view. */
async function openFile(page: Page, name: string) {
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  const row = page
    .getByRole("region", { name: "Files" })
    .getByRole("treeitem", { name, exact: true });
  await row.click();
  return page.getByRole("region", { name });
}

const box = (page: Page, selector: string) =>
  page.locator(selector).evaluate((el) => {
    const { x, y, width, height } = el.getBoundingClientRect();
    return { x, y, width, height };
  });

test("the parts load by themselves, after the projects show", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (/editorPart|shell\/Markdown|SettingsSections/.test(pathname)) asked.push(pathname);
  });
  const early = page.evaluate.bind(page);
  await page.addInitScript(() => {
    const w = window as unknown as { rowsFirst?: boolean };
    new MutationObserver((_, observer) => {
      if (!document.querySelector('nav[aria-label="Projects"] .tree-row')) return;
      observer.disconnect();
      // None of them was asked for before the rows were there.
      const names = performance.getEntriesByType("resource").map((entry) => entry.name);
      w.rowsFirst = !names.some((name) => /editorPart|SettingsSections/.test(name));
    }).observe(document, { subtree: true, childList: true });
  });
  await page.goto("/");
  await expect(tree(page).locator(".tree-row").first()).toBeVisible();
  await expect
    .poll(() => asked)
    .toEqual([
      "/src/viewer/editorPart.ts",
      "/src/shell/Markdown.tsx",
      "/src/shell/SettingsSections.tsx",
    ]);
  expect(await early(() => (window as unknown as { rowsFirst?: boolean }).rowsFirst)).toBe(true);
});

test("a file opened before the editor came: its header at once, then its text in place", async ({
  page,
}) => {
  const come = await hold(page, PARTS.editor);
  await page.goto("/");
  const file = await openFile(page, "package.json");
  await expect(file.getByText("Loading…")).toBeVisible();
  await expect(file.getByTitle("Open in external editor", { exact: false })).toBeVisible();
  const before = await box(page, ".file-view-bar");
  const body = await box(page, ".file-view-body");
  // The keyboard given to the file meanwhile: what is typed goes nowhere, then to the text.
  await page.evaluate(async () => {
    const url = "/src/shell/RightPanel.tsx";
    (await import(/* @vite-ignore */ url)).focusShownFile();
  });
  await expect(file).toBeFocused();
  await page.keyboard.type("lost");
  await come();
  const text = file.locator(".cm-content");
  await expect(text).toBeFocused();
  await expect(text).not.toContainText("lost");
  await expect(file.getByText("Loading…")).toHaveCount(0);
  expect(await box(page, ".file-view-bar")).toEqual(before);
  expect(await box(page, ".file-view-body")).toEqual(body);
  await page.keyboard.type("x");
  await expect(file.getByRole("button", { name: "Save" })).toBeEnabled();
});

test("Settings opened before its sections came: searched at once, and Esc closes it", async ({
  page,
}) => {
  const come = await hold(page, PARTS.settings);
  await page.goto("/");
  await expect(tree(page).locator(".tree-row").first()).toBeVisible();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await page.keyboard.press(`${mod}+Comma`);
  await expect(settings.getByText("Loading…")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);

  await page.keyboard.press(`${mod}+Comma`);
  const search = settings.getByRole("searchbox", { name: "Search settings" });
  await expect(search).toBeFocused();
  await page.keyboard.type("cursor");
  const before = await box(page, ".dialog.settings");
  await come();
  await expect(settings.getByText("Loading…")).toHaveCount(0);
  await expect(settings.locator(".settings-body .field").first()).toContainText(/cursor/i);
  await expect(search).toBeFocused();
  await expect(search).toHaveValue("cursor");
  expect(await box(page, ".dialog.settings")).toEqual(before);
});

test("a file rendered before Markdown came shows once it did", async ({ page }) => {
  const come = await hold(page, PARTS.markdown);
  await page.goto("/");
  const file = await openFile(page, "README.md");
  const eye = file.getByRole("button", { name: "Show rendered Markdown" });
  if ((await eye.getAttribute("aria-pressed")) === "false") await eye.click();
  await expect(file.getByText("Loading…")).toBeVisible();
  await come();
  await expect(file.locator(".markdown-doc > *").first()).toBeVisible();
});

test("a part that does not come says so in its place, and comes when tried again", async ({
  page,
}) => {
  const editor = await hold(page, PARTS.editor, true);
  const settings = await hold(page, PARTS.settings, true);
  await page.goto("/");
  const file = await openFile(page, "package.json");
  const why = file.getByRole("alert");
  await expect(why).toContainText("Hive could not load the editor.");
  // The rest of the window is as it was.
  await expect(tree(page).locator(".tree-row").first()).toBeVisible();
  await page.screenshot({ path: "target/e2e/late-parts-failed.png" });
  const again = why.getByRole("button", { name: "Try again" });
  await again.focus();
  await page.keyboard.press("Enter");
  await expect(why).toContainText("still could not load the editor (tried 2 times)");
  await expect(again).toBeFocused();
  await editor();
  await page.keyboard.press("Enter");
  await expect(file.locator(".cm-content")).toBeFocused();
  await expect(why).toHaveCount(0);

  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog.getByRole("alert")).toContainText("Hive could not load the settings.");
  await page.screenshot({ path: "target/e2e/late-parts-settings.png" });
  await settings();
  await dialog.getByRole("button", { name: "Try again" }).click();
  await expect(dialog.locator(".settings-body .field").first()).toBeVisible();
});

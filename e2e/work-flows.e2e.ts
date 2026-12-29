import { expect, type Page, test } from "@playwright/test";
import { mod } from "./host";

// 38.15: following agents and reviewing their work from one end to the other, where the walk
// stopped: a keyboard left on the page, a tab or a field out of sight, a view over what was asked.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const side = (page: Page) => page.getByRole("complementary", { name: "Side panel" });
const icon = (page: Page, name: string) =>
  side(page).getByRole("tablist", { name: "Panel" }).getByRole("tab", { name });
const typed = (page: Page) => page.locator(".terminal-pane:visible textarea");
const tabs = (page: Page) => page.getByRole("tablist", { name: "Open terminals and files" });

async function terminal(page: Page) {
  const count = await tabs(page).getByRole("tab").count();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(tabs(page).getByRole("tab")).toHaveCount(count + 1);
  await expect(typed(page)).toBeFocused();
}

/** Opens the changed session.ts of fix-login from the Diff. */
async function openChange(page: Page) {
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  await icon(page, "Diff").click();
  const files = side(page).getByRole("tree", { name: "Files" });
  await files.getByRole("treeitem", { name: "src" }).click();
  await files.getByRole("treeitem", { name: "auth" }).click();
  await files.getByRole("treeitem", { name: "session.ts" }).click();
}

/** Runs the palette's command `name`, by keyboard. */
async function palette(page: Page, name: string) {
  await page.keyboard.press(`${mod}+Shift+P`);
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.type(name);
  await expect(page.getByRole("option", { name })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Enter");
}

test("a comment saved or cancelled leaves the keyboard on the lines", async ({ page }) => {
  await page.goto("/");
  await openChange(page);
  const file = page.getByRole("region", { name: "src/auth/session.ts" });
  const text = file.locator(".cm-content");
  await file.locator(".cm-line").nth(3).click();
  for (const key of ["Enter", "Escape"]) {
    await page.keyboard.press("Shift+ArrowDown");
    await page.keyboard.press(`${mod}+Shift+M`);
    await expect(file.getByPlaceholder(/^Comment for the agent/)).toBeFocused();
    await page.keyboard.type("rename this");
    await page.keyboard.press(key);
    await expect(file.getByPlaceholder(/^Comment for the agent/)).toHaveCount(0);
    await expect(text).toBeFocused();
  }

  // An edit of it gives the keyboard back to its Edit button.
  await icon(page, "Comments").click();
  const edit = side(page).getByRole("button", { name: "Edit" });
  for (const key of ["Enter", "Escape"]) {
    await edit.focus();
    await page.keyboard.press("Enter");
    await expect(side(page).getByLabel("Edit comment")).toBeFocused();
    await page.keyboard.press(key);
    await expect(edit).toBeFocused();
  }
});

test("comments a program would run line by line stay unsent, and it says why", async ({ page }) => {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  await terminal(page);
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree(page).locator(".tree-row.agent")).toHaveCount(1);
  await page.evaluate(async () => {
    const url = "/src/transport/index.ts";
    const { transport } = await import(/* @vite-ignore */ url);
    const worktree = "/home/user/projects/shop/.claude/worktrees/fix-login";
    for (const line of [39, 40])
      await transport.addComment(worktree, "src/auth/session.ts", line, line, `rename ${line}`);
  });
  await icon(page, "Comments").click();
  const send = side(page).getByRole("button", { name: "Send all open (2)" });
  await send.click();
  await expect(page.getByText(/without which each line could run on its own/)).toBeVisible();
  await expect(page.locator(".terminal-pane:visible .xterm-rows")).not.toContainText("rename");
  await expect(send).toBeEnabled();
});

test("once pushed, the keyboard is back on Push…", async ({ page }) => {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "feat-checkout" }).click();
  await icon(page, "Diff").click();
  const open = side(page).getByRole("button", { name: "Push…" });
  await open.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Push" });
  await expect(dialog.getByRole("button", { name: "Push" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(open).toBeFocused();
});

test("from a terminal, the palette takes the keyboard into a view of the side panel", async ({
  page,
}) => {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  await terminal(page);
  await palette(page, "Show Comments");
  await expect(icon(page, "Comments")).toBeFocused();
  await expect(icon(page, "Comments")).toHaveAttribute("aria-selected", "true");
});

test("closing the side panel's view gives the keyboard to the terminal", async ({ page }) => {
  await page.goto("/");
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  await terminal(page);
  await icon(page, "Files").click();
  await side(page).getByLabel("Find files").focus();
  await page.keyboard.press(`${mod}+Shift+B`);
  await expect(typed(page)).toBeFocused();
});

test("the tab shown stays in sight in a strip that scrolls", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await page.goto("/");
  await tree(page).getByRole("button", { name: "fix-login" }).click();
  for (let n = 0; n < 5; n++) await terminal(page);
  /** Whether the tab shown is cut by either side of the strip. */
  const out = () =>
    tabs(page).evaluate((strip) => {
      const room = strip.getBoundingClientRect();
      const tab = strip.querySelector('[data-active="true"]')?.getBoundingClientRect() as DOMRect;
      // A scroll is in whole pixels, a tab's width is not.
      return Math.max(room.left - tab.left, tab.right - room.right, 0) > 1;
    });
  await expect.poll(out).toBe(false);
  // Its name grows, as an agent's that gets a title.
  await page.keyboard.type("claude\ntitle write the tests\n".replaceAll("\n", "\r"));
  await expect(tabs(page).getByRole("tab", { name: "write the tests" })).toBeVisible();
  await expect.poll(out).toBe(false);
  await tabs(page).getByRole("tab").first().click();
  await expect.poll(out).toBe(false);
  // Scrolled by the user, the strip stays.
  await tabs(page).evaluate((strip) => {
    strip.scrollLeft = 200;
  });
  await page.waitForTimeout(100);
  expect(await tabs(page).evaluate((strip) => strip.scrollLeft)).toBe(200);
});

for (const width of [900, 1440]) {
  test(`what is searched in a terminal can be read (${width} px)`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await tree(page).getByRole("button", { name: "fix-login" }).click();
    await terminal(page);
    const bar = page.getByRole("search", { name: "Search the terminal" });
    const measure = async () => {
      await page.keyboard.press(`${mod}+Shift+F`);
      const field = bar.getByRole("textbox");
      await expect(field).toBeFocused();
      await page.keyboard.type("mock");
      await expect(bar).toContainText(/\d of \d/);
      const found = await bar.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const pane = (el.closest(".terminal-pane") as HTMLElement).getBoundingClientRect();
        const parts = [...el.querySelectorAll("input, button")].map((e) =>
          e.getBoundingClientRect(),
        );
        return {
          field: Math.round(parts[0]?.width ?? 0),
          height: Math.round(box.height),
          fits:
            box.left >= pane.left - 1 &&
            parts.every(
              (p) => p.left >= box.left && p.right <= box.right && p.bottom <= box.bottom,
            ),
        };
      });
      await page.keyboard.press("Escape");
      return found;
    };
    const alone = await measure();
    expect(alone.fits).toBe(true);
    expect(alone.field).toBeGreaterThanOrEqual(72);
    // With room, one line and its usual field.
    if (width === 1440) expect(alone).toEqual({ field: 180, height: 32, fits: true });
    await page.keyboard.press(`${mod}+Shift+D`);
    await expect(page.locator(".terminal-pane:visible")).toHaveCount(2);
    const half = await measure();
    expect(half.fits).toBe(true);
    expect(half.field).toBeGreaterThanOrEqual(60);
  });
}

test("in a 640 px window what the user opens is not left under the side panel", async ({
  page,
}) => {
  await page.setViewportSize({ width: 640, height: 500 });
  await page.goto("/");
  // Looking at another worktree keeps the view.
  await openChange(page);
  const file = page.getByRole("region", { name: "src/auth/session.ts" });
  await expect(file.locator(".cm-line").first()).toBeInViewport();
  await expect(icon(page, "Diff")).toHaveAttribute("aria-selected", "false");
  // One click brings the list back, at the file it was on.
  await icon(page, "Diff").click();
  const files = side(page).getByRole("tree", { name: "Files" });
  await expect(files.getByRole("treeitem", { name: "session.ts" })).toBeVisible();
  await tree(page).getByRole("button", { name: "feat-checkout" }).click();
  await expect(icon(page, "Diff")).toHaveAttribute("aria-selected", "true");
  // A terminal, opened and then shown again from the tree.
  await page.keyboard.press(`${mod}+Shift+T`);
  await page.getByRole("dialog").getByRole("option", { name: "fix-login" }).click();
  await expect(typed(page)).toBeFocused();
  await expect(icon(page, "Diff")).toHaveAttribute("aria-selected", "false");
  expect((await page.locator(".terminal-pane:visible").boundingBox())?.width).toBeGreaterThan(200);
});

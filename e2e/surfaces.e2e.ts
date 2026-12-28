import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mac, mod } from "./host";
import { pickTheme } from "./theme";

// The dialogs, Settings, the palette and the menus (36.1): WCAG's checks in the four themes of
// the app, the focus back where it was, and nothing outside a small window.

const tree = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const row = (page: Page, name: string) => tree(page).getByRole("button", { name, exact: true });

for (const theme of ["hive-dark", "hive-light", "one-dark", "one-light"]) {
  test(`every section of Settings, the palette, a menu and a dialog pass WCAG AA in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/");
    await expect(row(page, "fix-login")).toBeVisible();
    await pickTheme(page, theme);
    await page.keyboard.press(`${mod}+Comma`);
    const settings = page.getByRole("dialog", { name: "Settings" });
    const sections = settings.getByRole("navigation").getByRole("button");
    await expect(sections).toHaveCount(13);
    for (const section of await sections.all()) {
      await section.click();
      await expect(section).toHaveAttribute("aria-current", "page");
      await expectNoAxeViolations(page, [".settings"]);
    }
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);

    await page.keyboard.press(`${mod}+Shift+P`);
    // A row is pressed as a button is, and points like one (7.10; macOS keeps the arrow).
    await expect(page.getByRole("option").first()).toHaveCSS("cursor", mac ? "default" : "pointer");
    await expectNoAxeViolations(page, [".palette"]);
    await page.keyboard.press("Escape");

    await row(page, "fix-login").click({ button: "right" });
    await expect(page.getByRole("menu").first()).toBeVisible();
    await expectNoAxeViolations(page, [".context-menu"]);
    await page.getByRole("menuitem", { name: "Delete…" }).click();
    await expect(page.getByRole("dialog", { name: "Delete worktree" })).toBeVisible();
    await expectNoAxeViolations(page, ["dialog"]);
  });
}

test("the focus goes back to what opened a dialog, by Cancel, by Esc and by its submit", async ({
  page,
}) => {
  await page.goto("/");
  const add = page.getByRole("button", { name: "Project", exact: true });
  const dialog = page.getByRole("dialog", { name: "Add project" });
  for (const close of [
    () => dialog.getByRole("button", { name: "Cancel" }).click(),
    () => page.keyboard.press("Escape"),
  ]) {
    await add.focus();
    await page.keyboard.press("Enter");
    await expect(dialog).toBeVisible();
    await close();
    // Out of the page, not only closed: Esc closes it a moment before the app hears of it.
    await expect(page.locator("dialog")).toHaveCount(0);
    await expect(add).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await dialog.getByLabel("Folder", { exact: true }).fill("/home/user/projects/shop");
  await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(add).toBeFocused();
});

/** The colour behind an open dialog, as the browser computes it. */
const behind = (dialog: Locator) =>
  dialog.evaluate((el) => getComputedStyle(el, "::backdrop").backgroundColor);
const opacity = (color: string) => Number(/[/,] ?([\d.]+)\)$/.exec(color)?.[1] ?? 1);

test("the themes' list dims nothing: a preview is the window itself (30.5)", async ({ page }) => {
  await page.goto("/");
  await expect(row(page, "fix-login")).toBeVisible();
  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  expect(opacity(await behind(palette))).toBeCloseTo(0.78);
  await page.keyboard.type("Theme: Select");
  await page.keyboard.press("Enter");
  const themes = page.getByRole("dialog", { name: "Select a theme" });
  await expect(themes).toBeVisible();
  expect(opacity(await behind(themes))).toBe(0);
});

for (const theme of ["hive-dark", "hive-light"]) {
  test(`what is behind Settings is dimmed little, and the terminal is in view beside it and under it, in ${theme} (#47)`, async ({
    page,
  }) => {
    await page.goto("/");
    await expect(row(page, "fix-login")).toBeVisible();
    await pickTheme(page, theme);
    await row(page, "fix-login").click();
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    const terminal = page.locator(".xterm");
    await expect(terminal).toBeVisible();
    await page.keyboard.press(`${mod}+Comma`);
    const settings = page.getByRole("dialog", { name: "Settings" });
    await expect(settings).toBeVisible();
    expect(opacity(await behind(settings))).toBeCloseTo(0.3);
    // The terminal goes on beside it and under it.
    const [shown, over] = [await terminal.boundingBox(), await settings.boundingBox()];
    if (!shown || !over) throw new Error("no box");
    expect(shown.x).toBeLessThan(over.x);
    expect(shown.y + shown.height).toBeGreaterThan(over.y + over.height);
  });
}

test("what was typed in Settings just before Esc or Close is kept (37.21)", async ({ page }) => {
  await page.goto("/");
  await expect(row(page, "fix-login")).toBeVisible();
  const size = page.getByLabel("Font size", { exact: true });
  for (const [value, leave] of [
    ["15", () => page.keyboard.press("Escape")],
    ["17", () => page.getByRole("dialog").getByRole("button", { name: "Close" }).click()],
  ] as const) {
    await page.keyboard.press(`${mod}+Comma`);
    await size.fill(value);
    await leave();
    await expect(page.locator("dialog")).toHaveCount(0);
    await page.keyboard.press(`${mod}+Comma`);
    await expect(size).toHaveValue(value);
    await page.keyboard.press("Escape");
    await expect(page.locator("dialog")).toHaveCount(0);
  }
});

test("Settings gives the focus back to what opened it: the palette's, the menu's, a link (37.18)", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, "fix-login").click();
  // WebKit on macOS gives a clicked button no focus.
  await row(page, "fix-login").focus();
  const settings = page.getByRole("dialog", { name: "Settings" });
  const closed = async (back: Locator) => {
    await expect(page.locator("dialog")).toHaveCount(0);
    await expect(back).toBeFocused();
  };
  // The palette, itself opened from the row.
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("opset");
  await page.keyboard.press("Enter");
  await expect(settings.getByRole("searchbox", { name: "Search settings" })).toBeFocused();
  await settings.getByRole("button", { name: "Close" }).click();
  await closed(row(page, "fix-login"));
  // The macOS menu's item runs the command, with the focus where it was.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { openModal } = await import(/* @vite-ignore */ url);
    openModal("settings");
  });
  await expect(settings).toBeVisible();
  // Esc from a field being edited leaves too.
  await settings.getByRole("button", { name: "Terminal", exact: true }).click();
  await settings.getByLabel("Scrollback lines", { exact: true }).fill("6000");
  await page.keyboard.press("Escape");
  await closed(row(page, "fix-login"));
  // A link in a view of the side panel, on its own section.
  await page.getByRole("tab", { name: /^Scripts/ }).click();
  const link = page.getByRole("button", { name: "Edit this project's scripts in Settings" });
  await link.focus();
  await page.keyboard.press("Enter");
  await expect(settings.getByRole("heading", { name: "Projects" })).toBeVisible();
  await page.keyboard.press("Escape");
  await closed(link);
});

/** An error as a failed request leaves it: it stays until dismissed. */
const fail = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/store.ts";
    const { showNotice } = await import(/* @vite-ignore */ url);
    showNotice("error", "Could not save", "the disk is full");
  });

test("a message by an open dialog is dimmed less, so it can be read", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Project", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Add project" });
  await expect(dialog).toBeVisible();
  expect(opacity(await behind(dialog))).toBeCloseTo(0.78);
  await fail(page);
  await expect(page.locator(".toast")).toBeVisible();
  expect(opacity(await behind(dialog))).toBeCloseTo(0.45);
});

test("a message in Settings is above its foot, whose Close can be clicked", async ({ page }) => {
  await page.goto("/");
  await expect(row(page, "fix-login")).toBeVisible();
  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await fail(page);
  await fail(page);
  const toasts = settings.locator(".toast");
  await expect(toasts).toHaveCount(2);
  const foot = await settings.locator("footer").boundingBox();
  for (const toast of await toasts.all()) {
    const box = await toast.boundingBox();
    expect((box?.y ?? 0) + (box?.height ?? 0)).toBeLessThanOrEqual(foot?.y ?? 0);
  }
  await settings.getByRole("button", { name: "Close", exact: true }).click();
  await expect(settings).toHaveCount(0);
});

test("a Settings checkbox ends where the other controls do, its words as the others'", async ({
  page,
}) => {
  await page.goto("/");
  await expect(row(page, "fix-login")).toBeVisible();
  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Terminal", exact: true }).click();
  const look = await settings.locator(".settings-body").evaluate((body) => {
    const right = (el: Element | null) => el?.getBoundingClientRect().right;
    const color = (el: Element | null) => el && getComputedStyle(el).color;
    return {
      box: right(body.querySelector(".setting > .checkbox input")),
      control: right(body.querySelector(".setting > .segmented")),
      words: color(body.querySelector(".setting > .checkbox")),
      name: color(body.querySelector(".setting > label:not(.checkbox)")),
    };
  });
  expect(look.box).toBeCloseTo(look.control ?? 0, 0);
  expect(look.words).toBe(look.name);
});

test("the bell's list and the agents' menu keep their own widths over a menu's", async ({
  page,
}) => {
  await page.goto("/");
  await page.locator(".pending-bell").click();
  const list = page.getByRole("menu", { name: "Notifications" });
  await expect(list).toHaveCSS("width", "400px");
  // 60vh, whatever is in it.
  const height = page.viewportSize()?.height ?? 0;
  await expect(list).toHaveCSS("max-height", `${height * 0.6}px`);
  await list.evaluate((el) => el.classList.replace("inbox", "send-menu"));
  await expect(list).toHaveCSS("max-width", "340px");
});

/** Asks for `target`'s menu with the pointer at `x`, wherever the target itself is. */
const menuAt = (target: Locator, x: number) =>
  target.evaluate((el, clientX) => {
    const at = { clientX, clientY: 200, bubbles: true, cancelable: true };
    el.dispatchEvent(new MouseEvent("contextmenu", at));
  }, x);

/** A session's title longer than any menu. */
const LONG = "refactor the checkout flow so that every payment method is validated twice";

test("a long title in a menu is one line, whole in its tooltip, and its submenu flips clear", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, "fix-login").click();
  const tabs = page.locator(".tabs").getByRole("tab");
  for (let n = 1; n <= 3; n++) {
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(tabs).toHaveCount(n);
  }
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await page.keyboard.type(`title ${LONG}`);
  await page.keyboard.press("Enter");
  await expect(tabs.last()).toContainText("refactor");
  await tabs.first().click({ button: "right" });
  await page.getByRole("menuitem", { name: "Split right" }).click();
  await tabs.first().click({ button: "right" });
  const menu = page.getByRole("menu", { name: "Terminal" });
  const open = menu.getByRole("menuitem", { name: "Replace with" });
  await open.click();
  const sub = page.getByRole("menu", { name: "Replace with" });
  const item = sub.getByRole("menuitem", { name: LONG });
  const label = item.locator(".menu-label");
  await expect(label).toHaveAttribute("title", LONG);
  const size = await label.evaluate((el) => ({
    cut: el.scrollWidth > el.clientWidth,
    lines: Math.round(
      el.getBoundingClientRect().height / parseFloat(getComputedStyle(el).lineHeight),
    ),
  }));
  expect(size).toEqual({ cut: true, lines: 1 });
  const wide = await sub.boundingBox();

  // With no room on its right, it is as wide on the other side of the menu.
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await menuAt(tabs.first(), (page.viewportSize()?.width ?? 0) - 10);
  await open.click();
  await expect(sub).toBeVisible();
  const [flipped, menuBox] = [await sub.boundingBox(), await menu.boundingBox()];
  expect(flipped?.width).toBe(wide?.width);
  // Side by side, their borders one.
  expect((flipped?.x ?? 0) + (flipped?.width ?? 0)).toBe((menuBox?.x ?? 0) + 1);
});

test("a menu of the terminal on the right is over the side panel, its submenu too", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, "fix-login").click();
  const tabs = page.locator(".tabs").getByRole("tab");
  for (let n = 1; n <= 3; n++) {
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(tabs).toHaveCount(n);
  }
  await tabs.first().click({ button: "right" });
  await page.getByRole("menuitem", { name: "Split right" }).click();
  const right = page.locator(".terminal-pane:not([hidden])").last();
  await right.click({ button: "right", position: { x: 250, y: 200 } });
  await page.getByRole("menuitem", { name: "Replace with" }).click();
  const sub = page.getByRole("menu", { name: "Replace with" });
  const panel = await page.getByRole("complementary", { name: "Side panel" }).boundingBox();
  expect((await sub.boundingBox())?.x).toBeGreaterThan(panel?.x ?? Number.POSITIVE_INFINITY);
  // The browser refuses a click on what is under something else.
  await sub.getByRole("menuitem").click();
  await expect(sub).toHaveCount(0);
});

test("a menu is as wide by the window's edge as anywhere", async ({ page }) => {
  await page.goto("/");
  const edge = page.viewportSize()?.width ?? 0;
  const box = async (x: number) => {
    await menuAt(row(page, "fix-login"), x);
    const menu = page.getByRole("menu").first();
    const box = await menu.boundingBox();
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    return box;
  };
  // Its path asks for the widest a menu gets.
  expect(await box(200)).toMatchObject({ x: 200, width: 320 });
  expect(await box(edge - 10)).toMatchObject({ x: edge - 320 - 8, width: 320 });
});

test("a file's menu says its name, then its folder", async ({ page }) => {
  await page.goto("/");
  await row(page, "fix-login").click();
  for (const name of ["src", "auth"]) await page.getByRole("treeitem", { name }).click();
  await page.getByRole("treeitem", { name: "session.ts" }).click({ button: "right" });
  const menu = page.getByRole("menu").first();
  await expect(menu.locator(".menu-name")).toHaveText("session.ts");
  await expect(menu.locator(".menu-path")).toHaveText("src/auth");
});

test("a path cut in a menu starts under the name", async ({ page }) => {
  await page.goto("/");
  await row(page, "fix-login").click({ button: "right" });
  const chars = await page
    .getByRole("menu")
    .first()
    .locator(".menu-path")
    .evaluate((el) => {
      const probe = document.createElement("span");
      probe.textContent = "0".repeat(100);
      el.append(probe);
      const one = probe.getBoundingClientRect().width / 100;
      probe.remove();
      return { cut: el.scrollWidth > el.clientWidth, of: el.getBoundingClientRect().width / one };
    });
  // Whole characters, the "…" one of them: nothing is left over before it.
  expect(chars.cut).toBe(true);
  expect(Math.abs(chars.of - Math.round(chars.of))).toBeLessThan(0.05);
});

test("the alert volume shows the keyboard's focus with a ring", async ({ page }) => {
  await page.goto("/");
  await expect(row(page, "fix-login")).toBeVisible();
  await page.keyboard.press(`${mod}+Comma`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Notifications" }).click();
  const volume = settings.getByRole("slider", { name: "Alert volume" });
  const outline = () =>
    volume.evaluate((el) => {
      const { outlineStyle, outlineWidth } = getComputedStyle(el);
      return `${outlineStyle} ${outlineWidth}`;
    });
  expect(await outline()).toMatch(/^none/);
  // A key first, then the focus: on a Mac, WebKit's Tab goes to a slider only if the system says so.
  await page.keyboard.press("Tab");
  await volume.focus();
  await expect(volume).toBeFocused();
  expect(await outline()).toBe("solid 2px");
});

test("a menu at the corner of a small window stays inside it, and scrolls", async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 360 });
  await page.goto("/");
  await row(page, "fix-login").click({ button: "right" });
  const menu = page.getByRole("menu").first();
  // Its scripts are in: the menu is as tall as it gets.
  await expect(menu.getByRole("menuitem", { name: "Run dev" })).toBeAttached();
  const box = await menu.evaluate((el) => {
    const { top, bottom, left, right } = el.getBoundingClientRect();
    const inside = top >= 8 && left >= 8 && bottom <= innerHeight - 8 && right <= innerWidth - 8;
    return { inside, scrolls: el.scrollHeight > el.clientHeight };
  });
  expect(box).toEqual({ inside: true, scrolls: true });
  // The keyboard brings its last item into view.
  await page.keyboard.press("ArrowUp");
  await expect(page.getByRole("menuitem", { name: "Delete…" })).toBeFocused();
  await expect(page.getByRole("menuitem", { name: "Delete…" })).toBeInViewport({ ratio: 1 });
});

import { expect, type Locator, type Page, test } from "@playwright/test";
import { mac, mod } from "./host";

// 23.9: a dialog taller than the room under its usual top is centred in the window, its body
// scrolling with the footer on screen; a short one stays where it always was.
test.use({ viewport: { width: 1440, height: 700 } });

/** The space above and below `dialog`, and its footer's buttons on screen. */
async function place(dialog: Locator) {
  return dialog.evaluate((el) => {
    const box = el.getBoundingClientRect();
    const buttons = [
      ...el.querySelectorAll(":scope > footer button, :scope > form > footer button"),
    ];
    const shown = buttons.every((b) => {
      const r = b.getBoundingClientRect();
      const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
      return r.bottom <= window.innerHeight && hit !== null && b.contains(hit);
    });
    return {
      above: box.top,
      below: window.innerHeight - box.bottom,
      buttons: buttons.length,
      shown,
    };
  });
}

/** Once `dialog` has finished gliding into place. */
const settled = (dialog: Locator) =>
  dialog.evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));

/** `dialog` is centred within a few pixels, at least 24px from each edge, its footer usable. */
async function centred(dialog: Locator) {
  // Placed once its height is known, gliding into place.
  await expect
    .poll(async () => {
      const { above, below } = await place(dialog);
      return Math.abs(above - below);
    })
    .toBeLessThanOrEqual(3);
  await settled(dialog);
  const { above, below, buttons, shown } = await place(dialog);
  expect(above).toBeGreaterThanOrEqual(24);
  expect(below).toBeGreaterThanOrEqual(24);
  expect(buttons).toBeGreaterThan(0);
  expect(shown).toBe(true);
}

async function editSpace(page: Page) {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("combobox", { name: "Space" })
    .click();
  await page.getByRole("option", { name: "Edit space…" }).click();
  return page.getByRole("dialog", { name: "Edit space" });
}

test("Edit space at a short window is centred, its body scrolls, its footer shows", async ({
  page,
}) => {
  // Without its gh folder list (24.13), the dialog fits 700px: a shorter window.
  await page.setViewportSize({ width: 1440, height: 440 });
  const dialog = await editSpace(page);
  await expect(dialog).toBeVisible();
  await centred(dialog);
  // Taller than the window: the body scrolls between the header and the footer.
  const body = dialog.locator(".dialog-body");
  const scrolls = await body.evaluate((el) => el.scrollHeight > el.clientHeight);
  expect(scrolls).toBe(true);
  await dialog.getByRole("button", { name: /^Save/ }).click();
  await expect(dialog).toHaveCount(0);
});

test("a dialog that grows while open moves up, and stays there when it shrinks back", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "api", exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Remove project…" }).click();
  const dialog = page.getByRole("dialog", { name: "Remove project?" });
  await expect(dialog).toBeVisible();
  // Content that comes and goes (a warning, a list), as the dialog's own would.
  const grow = (px: number) =>
    dialog.locator(".dialog-body").evaluate((body, height) => {
      body.querySelector(".test-filler")?.remove();
      if (height === 0) return;
      const filler = document.createElement("div");
      filler.className = "test-filler";
      filler.style.height = `${height}px`;
      body.append(filler);
    }, px);
  await grow(420);
  await centred(dialog);
  const grown = await place(dialog);
  expect(grown.above).toBeLessThan(88);
  await grow(0);
  await page.waitForTimeout(300);
  await settled(dialog);
  expect((await place(dialog)).above).toBeCloseTo(grown.above, 0);
});

/** Opens Settings with its keys, from a page with a worktree shown. */
async function openSettings(page: Page) {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();
  return dialog;
}

test("Settings at 640 × 500 has every section and its foot in reach, by mouse and keyboard (37.18)", async ({
  page,
  browserName,
}) => {
  await page.setViewportSize({ width: 640, height: 500 });
  const dialog = await openSettings(page);
  await centred(dialog);
  // Every section is in view, clear of the foot: nothing to scroll before a click.
  const nav = dialog.getByRole("navigation", { name: "Settings sections" });
  const hidden = await nav.getByRole("button").evaluateAll((sections) =>
    sections
      .filter((el) => {
        const r = el.getBoundingClientRect();
        return !el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      })
      .map((el) => el.textContent),
  );
  expect(hidden).toEqual([]);
  const last = nav.getByRole("button").last();
  await last.click();
  await expect(last).toHaveAttribute("aria-current", "page");

  // The longest one: only its body scrolls, to its end, and nothing passes its sides, once laid
  // out: while the fonts load, WebKit still gives the width from before the scroll bar's 10 px.
  await nav.getByRole("button", { name: "Keyboard" }).click();
  const body = dialog.locator(".settings-body");
  const box = () =>
    body.evaluate((el) => ({
      down: el.scrollHeight > el.clientHeight,
      across: el.scrollWidth > el.clientWidth,
    }));
  await expect.poll(box).toEqual({ down: true, across: false });
  await body.locator("tr").last().scrollIntoViewIfNeeded();
  await expect(body.locator("tr").last()).toBeInViewport({ ratio: 1 });

  // From the search to the last section and to the foot, by the keyboard alone: WebKit on macOS
  // goes to buttons with Option+Tab, unless the system's keyboard navigation is on.
  const tab = mac && browserName === "webkit" ? "Alt+Tab" : "Tab";
  await dialog.getByRole("searchbox", { name: "Search settings" }).focus();
  for (const _ of await nav.getByRole("button").all()) await page.keyboard.press(tab);
  await expect(last).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(last).toHaveAttribute("aria-current", "page");
  await page.keyboard.press(tab);
  await page.keyboard.press(tab);
  await expect(dialog.getByRole("button", { name: "Close" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
});

test("Settings is a dialog in the others' place, of one size for every section (37.18)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const dialog = await openSettings(page);
  const nav = dialog.getByRole("navigation", { name: "Settings sections" });
  for (const section of await nav.getByRole("button").all()) {
    await section.click();
    expect(await dialog.boundingBox()).toEqual({ x: 340, y: 88, width: 760, height: 608 });
  }
});

test("a short confirm dialog and the palette keep their places", async ({ page }) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "api", exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Remove project…" }).click();
  const confirm = page.getByRole("dialog", { name: "Remove project?" });
  await expect(confirm).toBeVisible();
  await page.waitForTimeout(300);
  const short = await place(confirm);
  expect(short.above).toBe(88);
  expect(short.shown).toBe(true);
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(confirm).toHaveCount(0);

  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.locator(".dialog.palette");
  await expect(palette).toBeVisible();
  await page.waitForTimeout(300);
  expect((await place(palette)).above).toBe(88);
});

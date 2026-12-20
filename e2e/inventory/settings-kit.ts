import { pickTheme } from "../theme";
import { expect, type Locator, type Page, type Shot, state } from "./shots";

// What the Settings inventory's two files share (`settings.inv.ts`, `settings-linux.inv.ts`):
// a state with its pictures' rules, and the dialog's parts.

const AREA = "settings";

/** What a state's path gets: the page, `snap` (a picture with the pointer parked) and `shot`. */
export type Reach = (page: Page, snap: Shot, shot: Shot, theme: string) => Promise<void>;

/**
 * A state of Settings in both themes. `snap` parks the pointer first, so no hover shows that
 * the state does not mean; `shot` is the harness' own, for the pictures of a hover. The text
 * cursor is hidden: it blinks, and the pictures are compared pixel by pixel. `remote`: a page
 * of `?mock=remote`, whose status bar never says "connected" (the harness waits for that word):
 * opened as a page with no service, then themed here once its hosts item shows. `asked`: a
 * page that first asks something (`?mock=choose`): the path answers, then picks `theme` itself.
 */
export function settingsState(
  title: string,
  url: string,
  reach: Reach,
  options: { remote?: boolean; asked?: boolean } = {},
) {
  state(
    AREA,
    title,
    url,
    async (page, shot, theme) => {
      if (options.remote) {
        await expect(page.locator(".hosts-item")).toBeVisible();
        await pickTheme(page, theme.id);
      }
      await page.addStyleTag({ content: "* { caret-color: transparent !important; }" });
      const snap: Shot = async (name, target, pad) => {
        await page.mouse.move(1, 1);
        // The harness clips to where the element is: brought into the section's view first.
        if (target) await target.scrollIntoViewIfNeeded();
        await shot(name, target, pad);
      };
      await reach(page, snap, shot, theme.id);
    },
    { connected: !options.remote && !options.asked },
  );
}

/** Opens Settings with `key` (⌘, on a Mac, Ctrl+, elsewhere) on `section`. */
export async function openSettings(page: Page, key: string, section?: string): Promise<Locator> {
  await page.keyboard.press(key);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();
  if (section) await go(dialog, section);
  return dialog;
}

/**
 * Shows `section` from the navigation. The click is the element's own: at the smallest windows
 * the last rows sit under the dialog's footer, where the pointer cannot reach them.
 */
export async function go(dialog: Locator, section: string) {
  const row = dialog.locator(".settings-nav").getByRole("button", { name: section, exact: true });
  await row.dispatchEvent("click");
  await expect(row).toHaveAttribute("aria-current", "page");
}

export const body = (dialog: Locator) => dialog.locator(".settings-body");

/** The field (label, control and help) that holds `inside`. */
export const field = (_dialog: Locator, inside: Locator) =>
  inside.locator(
    "xpath=ancestor::*[contains(concat(' ', normalize-space(@class), ' '), ' field ')][1]",
  );

/** Scrolls the section so `target` is at its top, or to its end without one. */
export async function scroll(dialog: Locator, target?: Locator) {
  if (target) {
    await target.evaluate((e) => e.scrollIntoView({ block: "start" }));
  } else {
    await body(dialog).evaluate((e) => {
      e.scrollTop = e.scrollHeight;
    });
  }
}

/** Gives `target` the keyboard's focus, so its focus ring shows as after a Tab. */
export async function keyFocus(page: Page, target: Locator) {
  // A Tab first: after a click, a focus from script shows no ring unless it comes from an
  // element the keyboard reached.
  await page.keyboard.press("Tab");
  await target.focus();
  await expect.poll(() => target.evaluate((e) => e.matches(":focus-visible"))).toBe(true);
}

/** Opens the select named `name` and gives its list. */
export async function openSelect(page: Page, dialog: Locator, name: string): Promise<Locator> {
  await dialog.getByRole("combobox", { name, exact: true }).click();
  const list = page.getByRole("listbox", { name, exact: true });
  await expect(list).toBeVisible();
  return list;
}

/** Scrolls the section back to its start. */
export const top = (dialog: Locator) =>
  body(dialog).evaluate((e) => {
    e.scrollTop = 0;
  });

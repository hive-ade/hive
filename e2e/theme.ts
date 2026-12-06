import { expect, type Page } from "@playwright/test";
import fixture from "../src/transport/mockThemes.json" with { type: "json" };

// Themes in the specs (30.5d): picked as the Theme select picks them (the app's own `showTheme`,
// from the dev server), so the mock service sends the theme and the app applies it as it would.

type Theme = { vars: Record<string, string>; appearance: "dark" | "light" };
/** The mock service's themes as it resolves them, by id (`src/transport/mockThemes.json`). */
export const THEMES = fixture.dark as unknown as Record<string, Theme>;
export const ONE_LIGHT = fixture.light["one-light"] as unknown as Theme;

/** The CSS variable `name` on the page's root, as computed. */
export const cssVar = (page: Page, name: string) =>
  page.evaluate((name) => getComputedStyle(document.documentElement).getPropertyValue(name), name);

/** Shows theme `id` (a built-in or one of the mock's), once the page has applied it. */
export async function pickTheme(page: Page, id: string): Promise<void> {
  await page.evaluate(async (id) => {
    const url = "/src/shell/Palette.tsx";
    const { showTheme } = await import(/* @vite-ignore */ url);
    showTheme(id);
  }, id);
  const theme = id === "one-light" ? ONE_LIGHT : THEMES[id];
  await expect(page.locator("html")).toHaveAttribute("data-appearance", theme?.appearance ?? "");
  await expect.poll(() => cssVar(page, "--bg")).toBe(theme?.vars["--bg"]);
}

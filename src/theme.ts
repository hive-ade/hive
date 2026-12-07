import { safeStorage } from "./persist";
import type { ResolvedTheme } from "./protocol";
import { type HiveState, showNotice, useHive } from "./store";
import { nativeTheme } from "./window";

// The theme the service resolved (30.5, docs/spike/themes.md §8): its CSS variables in one
// `<style id="theme">`, its appearance on the root element, kept for the next launch. The app
// never reads a theme file; it applies what the service checked and wrote.

export type Appearance = ResolvedTheme["appearance"];
/** What the page applies: the appearance and the CSS variables, by name. */
export type Look = { appearance: Appearance; vars: Record<string, string> };

/**
 * §8's patterns, the only names and values that reach the `<style>`: nothing in a value can end
 * the declaration or the rule. Values are matched without case, as font families hold capitals
 * ("IBM Plex Sans").
 */
const NAME = /^--[a-z0-9-]+$/;
const VALUE = /^[#a-z0-9 .,"'-]+$/i;

/** Where the last look shown is kept for the launch (18.33), and its most characters. */
export const LOOK_STORAGE = "hive.theme.vars";
export const LOOK_LIMIT = 32 * 1024;

const safe = ([name, value]: [string, unknown]) =>
  NAME.test(name) && typeof value === "string" && VALUE.test(value);

/** The theme shown: the setting's slot, or with System the system's appearance's. */
export const shownTheme = (s: Pick<HiveState, "theme" | "systemAppearance">) => {
  const theme = s.theme;
  if (!theme) return null;
  return theme[theme.shown === "system" ? s.systemAppearance : theme.shown] ?? null;
};

/** The appearance shown: the theme's, dark until the service sends one. */
export const shownAppearance = (s: Pick<HiveState, "theme" | "systemAppearance">): Appearance =>
  shownTheme(s)?.appearance ?? "dark";

/** `theme`'s look, its colour-blind diff colours instead of the standard ones when asked (28.6). */
export function lookOf(theme: ResolvedTheme, colorBlind: boolean): Look {
  const vars = colorBlind ? { ...theme.vars, ...theme.colorblind_vars } : theme.vars;
  return { appearance: theme.appearance, vars };
}

/**
 * Shows `look`: the text of the one `<style id="theme">` replaced (one style recalculation), only
 * the variables whose name and value pass §8's patterns, and `data-appearance` for the rules that
 * follow light or dark (`color-scheme`, font smoothing).
 */
export function applyLook(look: Look, doc: Document = document): void {
  let style = doc.getElementById("theme");
  if (!style) {
    style = doc.createElement("style");
    style.id = "theme";
    doc.head.append(style);
  }
  const vars = Object.entries(look.vars).filter(safe);
  style.textContent = `:root{${vars.map(([name, value]) => `${name}:${value};`).join("")}}`;
  doc.documentElement.dataset.appearance = look.appearance;
}

/**
 * What is kept for the launch: the look shown, or with System both of its looks (or, when both
 * are too long, the one shown marked `system`, so the window's appearance stays the system's).
 */
export type Kept = Look | (Look & { system: true }) | { dark: Look; light: Look };

/** `value` as a look when its appearance is one and every name and value passes §8's patterns. */
function checked(value: unknown): Look | null {
  const { appearance, vars } = (value ?? {}) as Partial<Look>;
  if (appearance !== "dark" && appearance !== "light") return null;
  if (typeof vars !== "object" || vars === null || Array.isArray(vars)) return null;
  return Object.entries(vars).every(safe) ? { appearance, vars } : null;
}

/**
 * The look kept by the last run, System's for the system's appearance now (`dark`), or null when
 * there is none, it is too long, or any of its names or values fails §8's patterns: anything in
 * the webview could have written it. `system`: whether it was System's.
 */
export function savedLook(
  dark: boolean,
  storage: Pick<Storage, "getItem"> | null = safeStorage(),
): (Look & { system: boolean }) | null {
  try {
    const text = storage?.getItem(LOOK_STORAGE);
    if (!text || text.length > LOOK_LIMIT) return null;
    const kept = JSON.parse(text) as Partial<Record<"dark" | "light" | "system", unknown>> | null;
    const pair = kept !== null && typeof kept === "object" && "dark" in kept && "light" in kept;
    const look = checked(pair ? kept[dark ? "dark" : "light"] : kept);
    return look && { ...look, system: pair || kept?.system === true };
  } catch {
    return null;
  }
}

/** Keeps `kept` for the next launch; one over the limit is not kept. */
export function saveLook(kept: Kept, storage: Pick<Storage, "setItem"> | null = safeStorage()) {
  try {
    const text = JSON.stringify(kept);
    if (text.length > LOOK_LIMIT) return false;
    storage?.setItem(LOOK_STORAGE, text);
    return true;
  } catch {
    // A full or blocked storage only loses the launch's colours.
    return false;
  }
}

/**
 * Before the first render (18.33): the kept look, System's by the system's appearance now, on the
 * page and the window (its native parts and background), until the service's theme comes.
 */
export function showSavedLook(
  dark = window.matchMedia("(prefers-color-scheme: dark)").matches,
  storage: Pick<Storage, "getItem"> | null = safeStorage(),
): void {
  const look = savedLook(dark, storage);
  if (!look) return;
  applyLook(look);
  nativeTheme(look.system ? "system" : look.appearance, look.appearance, look.vars["--bg"]);
}

/** The problems already shown as a toast: a theme falling back says so once per problem. */
const toasted = new Set<string>();

/**
 * Applies the theme shown whenever it, the diff colours or the system's appearance change: the
 * page's look (kept for the launch), the window's (`nativeTheme`), and a toast the first time a
 * problem makes it fall back. Returns the cleanup.
 */
export function followTheme(): () => void {
  let shown: { theme: ResolvedTheme; colorBlind: boolean } | null = null;
  const follow = (s: HiveState) => {
    const theme = shownTheme(s);
    const colorBlind = s.settings.appearance.diff_colors === "color-blind";
    if (!theme || (theme === shown?.theme && colorBlind === shown.colorBlind)) return;
    shown = { theme, colorBlind };
    const look = lookOf(theme, colorBlind);
    applyLook(look);
    // With System, both looks, so a launch after the system's appearance changed starts right.
    const { dark, light } = s.theme ?? {};
    const both = s.theme?.shown === "system" && dark && light;
    const pair = both ? { dark: lookOf(dark, colorBlind), light: lookOf(light, colorBlind) } : null;
    if (!pair) saveLook(look);
    else if (!saveLook(pair)) saveLook({ ...look, system: true });
    nativeTheme(s.settings.appearance.theme, look.appearance, theme.vars["--bg"]);
    const problem = theme.fallback ? theme.problems[0] : undefined;
    if (problem && !toasted.has(problem)) {
      toasted.add(problem);
      showNotice("error", problem);
    }
  };
  follow(useHive.getState());
  return useHive.subscribe(follow);
}

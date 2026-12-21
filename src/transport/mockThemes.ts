import type { ResolvedTheme, ServiceMessage, Settings, ThemeInfo } from "../protocol";
import fixture from "./mockThemes.json";

// The mock service's themes (30.5d): the built-ins, a fine `dusk` and a `broken` one that can't
// be used, as the service resolves them (`mockThemes.json`, written by `hive::theme`'s tests,
// never by hand). `edited` is `dusk` after an edit of its file, for the live reload.

type Slot = "dark" | "light";
type Fixture = {
  themes: { themes: ThemeInfo[]; problems: string[] };
  dark: Record<string, ResolvedTheme>;
  light: Record<string, ResolvedTheme>;
  edited: ResolvedTheme;
};
const THEMES = fixture as unknown as Fixture;

/** The built-ins as the service resolves them, for the tests that read their colours. */
export const ONE_DARK = THEMES.dark["one-dark"] as ResolvedTheme;
export const ONE_LIGHT = THEMES.light["one-light"] as ResolvedTheme;
/** Hive's own pair (33.20), a new install's themes. */
export const HIVE_DARK = THEMES.dark["hive-dark"] as ResolvedTheme;
export const HIVE_LIGHT = THEMES.light["hive-light"] as ResolvedTheme;

/** A themes folder of the mock service: what it lists and resolves, and what it may write. */
export function mockThemes() {
  const list = [...THEMES.themes.themes];
  const slots: Record<Slot, Record<string, ResolvedTheme>> = {
    dark: { ...THEMES.dark },
    light: { ...THEMES.light },
  };
  /** Theme `id` for `slot`: an unknown id is the slot's built-in, as the service's fallback. */
  const resolve = (id: string, slot: Slot) =>
    slots[slot][id] ?? (THEMES[slot][slot === "dark" ? "one-dark" : "one-light"] as ResolvedTheme);
  return {
    themes: (): ServiceMessage => ({ type: "themes", themes: list, problems: [] }),
    /** The `theme` message for the settings, as `Catalog::message`. */
    theme(a: Settings["appearance"]): ServiceMessage {
      if (a.theme === "system") {
        const dark = resolve(a.dark_theme, "dark");
        return { type: "theme", shown: "system", dark, light: resolve(a.light_theme, "light") };
      }
      const theme = resolve(a.theme, "dark");
      return { type: "theme", shown: theme.appearance, [theme.appearance]: theme };
    },
    has: (id: string) => list.some((t) => t.id === id),
    builtin: (id: string) => list.some((t) => t.id === id && t.builtin),
    /** Writes theme `id`, a copy of `extends_` named `name`, as `create_theme` does. */
    create(id: string, name: string, extends_: string) {
      const parent = resolve(extends_, "dark");
      // A new file has no hint of its own; on One's pair it gets the identity's, as One's do
      // (33.20), and on Hive's none.
      const hints = parent.hints.filter((hint) => ONE_DARK.hints.includes(hint));
      const theme = { ...parent, id, name, fallback: false, problems: [], hints, warnings: [] };
      slots.dark[id] = theme;
      slots.light[id] = theme;
      const info = {
        id,
        name,
        appearance: parent.appearance,
        builtin: false,
        problems: 0,
        plugin: null,
      };
      list.push(info);
    },
    /**
     * A plugin's theme listed and resolved while the plugin is in use, else gone (31.2k): a
     * setting that still names it then shows the built-in, as the service's fallback.
     */
    plugin(theme: { info: ThemeInfo; resolved: ResolvedTheme }, inUse: boolean) {
      const { id } = theme.info;
      const at = list.findIndex((t) => t.id === id);
      if (at >= 0) list.splice(at, 1);
      delete slots.dark[id];
      delete slots.light[id];
      if (!inUse) return;
      list.push(theme.info);
      slots.dark[id] = theme.resolved;
      slots.light[id] = theme.resolved;
    },
    /** `dusk.json` edited on disk: what the watch then resolves. */
    edit() {
      slots.dark.dusk = THEMES.edited;
      slots.light.dusk = THEMES.edited;
    },
  };
}

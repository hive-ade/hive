import { afterEach, expect, spyOn, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { stubStorage } from "../test/storage";
import type { ResolvedTheme } from "./protocol";
import { initialState, setSystemAppearance, useHive } from "./store";
import {
  applyLook,
  followTheme,
  LOOK_LIMIT,
  LOOK_STORAGE,
  lookOf,
  savedLook,
  saveLook,
  shownAppearance,
  shownTheme,
} from "./theme";
import { mockThemes, ONE_DARK, ONE_LIGHT } from "./transport/mockThemes";
import { watchColorScheme } from "./window";

// 30.5d: the theme the service resolved, applied in one <style>, kept for the launch (§8).

afterEach(() => {
  useHive.setState(initialState, true);
  document.getElementById("theme")?.remove();
  delete document.documentElement.dataset.appearance;
});

const style = () => document.getElementById("theme")?.textContent;
const themeOf = (theme: string, dark_theme = "one-dark", light_theme = "one-light") => {
  const message = mockThemes().theme({ theme, dark_theme, light_theme, diff_colors: "standard" });
  const { type: _, ...rest } = message as Extract<typeof message, { type: "theme" }>;
  return rest;
};

test("the theme shown is the setting's slot, or the system's appearance's with System", () => {
  expect(shownTheme({ theme: null, systemAppearance: "dark" })).toBeNull();
  expect(shownAppearance({ theme: null, systemAppearance: "light" })).toBe("dark");
  expect(shownTheme({ theme: themeOf("one-light"), systemAppearance: "dark" })?.id).toBe(
    "one-light",
  );
  const system = themeOf("system", "dusk");
  expect(shownTheme({ theme: system, systemAppearance: "dark" })?.id).toBe("dusk");
  expect(shownTheme({ theme: system, systemAppearance: "light" })?.id).toBe("one-light");
  expect(shownAppearance({ theme: system, systemAppearance: "light" })).toBe("light");
  // A named theme fills only its slot.
  expect(shownTheme({ theme: themeOf("one-light"), systemAppearance: "light" })?.id).toBe(
    "one-light",
  );
  setSystemAppearance("light");
  expect(useHive.getState().systemAppearance).toBe("light");
});

test("a look is the theme's variables, its colour-blind diff colours when asked", () => {
  const standard = lookOf(ONE_LIGHT, false);
  expect(standard).toEqual({ appearance: "light", vars: ONE_LIGHT.vars });
  const blind = lookOf(ONE_LIGHT, true);
  expect(blind.vars["--diff-added"]).toBe(ONE_LIGHT.colorblind_vars["--diff-added"] as string);
  expect(blind.vars["--bg"]).toBe("#f0f0ee");
});

test("one <style> holds the variables, only the names and values §8's patterns allow", () => {
  applyLook({
    appearance: "light",
    vars: { "--bg": "#f0f0ee", "--font-sans": '"IBM Plex", sans' },
  });
  expect(style()).toBe(':root{--bg:#f0f0ee;--font-sans:"IBM Plex", sans;}');
  expect(document.documentElement.dataset.appearance).toBe("light");
  // Replaced, not added to: still one element.
  applyLook({
    appearance: "dark",
    vars: {
      "--bg": "#282c33",
      "--x": "red;}body{display:none",
      "--Y": "#000",
      bg: "#000",
      "--u": "url(x)",
      "--n": 3 as unknown as string,
    },
  });
  expect(document.querySelectorAll("style#theme")).toHaveLength(1);
  expect(style()).toBe(":root{--bg:#282c33;}");
  expect(document.documentElement.dataset.appearance).toBe("dark");
});

test("the launch's look is kept, and read back only when every name and value passes", () => {
  expect(savedLook()).toBeNull();
  const look = lookOf(ONE_LIGHT, false);
  saveLook(look);
  expect(savedLook()).toEqual(look);
  const saved = (value: unknown) => {
    localStorage.setItem(LOOK_STORAGE, typeof value === "string" ? value : JSON.stringify(value));
    return savedLook();
  };
  expect(saved({ appearance: "dim", vars: {} })).toBeNull();
  expect(saved({ appearance: "dark", vars: null })).toBeNull();
  expect(saved({ appearance: "dark", vars: ["#000"] })).toBeNull();
  expect(saved({ appearance: "dark" })).toBeNull();
  expect(saved({ appearance: "dark", vars: { "--bg": "#000", "--x": "a;b" } })).toBeNull();
  expect(saved({ appearance: "dark", vars: { "--BG": "#000" } })).toBeNull();
  expect(saved({ appearance: "dark", vars: { "--bg": 1 } })).toBeNull();
  expect(saved("{")).toBeNull();
  expect(saved("null")).toBeNull();
  expect(saved({ appearance: "light", vars: {} })).toEqual({ appearance: "light", vars: {} });
  // At most 32 KiB.
  const long = { appearance: "dark", vars: { "--x": "a".repeat(LOOK_LIMIT) } };
  expect(saved(long)).toBeNull();
  saved({ appearance: "light", vars: {} });
  saveLook({ appearance: "dark", vars: { "--x": "a".repeat(LOOK_LIMIT) } });
  expect(savedLook()).toEqual({ appearance: "light", vars: {} });
  // A missing, blocked or full storage only loses the look.
  expect(savedLook(null)).toBeNull();
  const blocked = {
    getItem: () => {
      throw new Error("blocked");
    },
  };
  expect(savedLook(blocked)).toBeNull();
  const full = stubStorage(true);
  expect(() => saveLook(look)).not.toThrow();
  expect(full).toHaveBeenCalledWith(LOOK_STORAGE, JSON.stringify(look));
});

test("the theme shown is applied as it changes, kept, and a fallback says so once", () => {
  const stop = followTheme();
  // Nothing before the service sends a theme: the style sheet's One Dark (or the launch's).
  expect(style()).toBeUndefined();
  useHive.setState({ theme: themeOf("one-light") });
  expect(style()).toContain("--bg:#f0f0ee;");
  expect(document.documentElement.dataset.appearance).toBe("light");
  expect(savedLook()?.appearance).toBe("light");
  // The colour-blind diff colours (28.6) replace the standard ones.
  const settings = useHive.getState().settings;
  const blind = { ...settings.appearance, diff_colors: "color-blind" as const };
  useHive.setState({ settings: { ...settings, appearance: blind } });
  expect(style()).toContain(`--diff-added:${ONE_LIGHT.colorblind_vars["--diff-added"]};`);
  // An unrelated change applies nothing again.
  const text = style();
  document.getElementById("theme")?.replaceChildren();
  useHive.setState({ focused: true });
  expect(style()).toBe("");
  useHive.setState({
    settings: { ...settings, appearance: { ...blind } },
    theme: structuredClone(themeOf("one-light")),
  });
  expect(style()).toBe(text);
  // A theme that can't be used shows its built-in, and a toast the first time only.
  const broken = themeOf("broken");
  useHive.setState({ theme: broken });
  const problem = (broken.dark as ResolvedTheme).problems[0];
  expect(problem).toStartWith("Broken can't be used");
  const toasts = () => useHive.getState().notices.filter((n) => n.text === problem);
  expect(toasts()).toHaveLength(1);
  useHive.setState({ theme: themeOf("one-dark") });
  useHive.setState({ theme: themeOf("broken") });
  expect(toasts()).toHaveLength(1);
  expect(style()).toContain(`--bg:${ONE_DARK.vars["--bg"]};`);
  stop();
});

test("the system's appearance is followed live (prefers-color-scheme)", () => {
  const listeners = new Set<() => void>();
  const query = {
    matches: true,
    addEventListener: (_: string, f: () => void) => listeners.add(f),
    removeEventListener: (_: string, f: () => void) => listeners.delete(f),
  };
  const media = spyOn(window, "matchMedia").mockImplementation(
    () => query as unknown as MediaQueryList,
  );
  try {
    const seen: string[] = [];
    const stop = watchColorScheme((t) => seen.push(t));
    expect(media).toHaveBeenCalledWith("(prefers-color-scheme: dark)");
    query.matches = false;
    for (const f of listeners) f();
    stop();
    expect(listeners.size).toBe(0);
    expect(seen).toEqual(["dark", "light"]);
  } finally {
    media.mockRestore();
  }
});

// The drift guard (§8): the style sheet's `:root`, the look before the service answers, is
// One Dark's as the service resolves it (also checked in Rust, `hive::theme`'s tests).
test("styles.css's :root is One Dark's every variable", () => {
  const css = readFileSync(join(import.meta.dir, "styles.css"), "utf8");
  const root = css.slice(
    css.indexOf("\n:root {\n"),
    css.indexOf("\n}\n", css.indexOf("\n:root {\n")),
  );
  const declared = new Map(
    [...root.matchAll(/^\s*(--[a-z0-9-]+):\s*([^;]+);/gm)].map((m) => [m[1], m[2]?.trim()]),
  );
  const hex = (value: string) => {
    const rgba = /^rgba\((\d+), (\d+), (\d+), ([\d.]+)\)$/.exec(value);
    if (!rgba) return value;
    const [r, g, b, a] = rgba.slice(1).map(Number) as [number, number, number, number];
    return `#${[r, g, b, Math.round(a * 255)].map((n) => n.toString(16).padStart(2, "0")).join("")}`;
  };
  for (const [name, value] of Object.entries(ONE_DARK.vars)) {
    expect(hex(declared.get(name) ?? "missing"), name).toBe(value);
  }
  expect(declared.size).toBe(Object.keys(ONE_DARK.vars).length);
});

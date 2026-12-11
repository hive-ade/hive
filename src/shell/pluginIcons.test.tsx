import { afterEach, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { cleanup, render } from "@testing-library/react";
import { PLUGIN_ICONS, PluginIcon, stateColor } from "./pluginIcons";
import names from "./pluginNames.json";

// 31.2h: the icons and state colours a plugin may name are the service's lists
// (`hive::plugins::view`, written to `pluginNames.json`), each one the app draws.

afterEach(cleanup);

test("the app draws every icon the service lets a plugin name, and no other", () => {
  expect(Object.keys(PLUGIN_ICONS).sort()).toEqual([...names.icons].sort());
  for (const name of names.icons) {
    const { container } = render(<PluginIcon name={name} />);
    const svg = container.querySelector("svg");
    expect(svg?.getAttribute("aria-hidden")).toBe("true");
    cleanup();
  }
  expect(render(<PluginIcon name={null} />).container.innerHTML).toBe("");
  expect(render(<PluginIcon name="rocketship" />).container.innerHTML).toBe("");
  for (const inherited of ["constructor", "__proto__", "toString", "hasOwnProperty"])
    expect(render(<PluginIcon name={inherited} />).container.innerHTML).toBe("");
});

test("every state colour is a token of the theme", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  for (const state of names.states) {
    const color = stateColor(state) as string;
    const token = color.slice("var(".length, -1);
    expect(css).toContain(`${token}:`);
  }
  expect(stateColor("git.added")).toBe("var(--git-added)");
  expect(stateColor(null)).toBeUndefined();
});

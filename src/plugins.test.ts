import { afterEach, expect, test } from "bun:test";
import type { PluginGrammar, PluginInfo, PluginProblem } from "./protocol";
import { apply } from "./reduce";
import { hostKey, initialState, stopGrammar, stopKey, useHive } from "./store";

// 31.2a: the store keeps the service's `plugins` and `plugin_problems` for Settings → Plugins;
// 31.2b its `plugin_grammars` for the editor, and the grammars the app stopped.

afterEach(() => useHive.setState(initialState, true));

const none = { files: false, network: [], process: [], agents: false, notify: false };

const dusk: PluginInfo = {
  id: "dusk",
  name: "Dusk",
  version: "1.0.0",
  description: "",
  source: { kind: "folder", path: "/src/dusk" },
  enabled: true,
  usable: false,
  permissions: { ...none, process: ["docker"] },
  granted: none,
  contributes: {
    grammars: 0,
    themes: 1,
    servers: 0,
    commands: 0,
    views: 0,
    status: 0,
    layout: 0,
    settings: 0,
    code: false,
  },
  commands: [],
  stopped: null,
};

const problem: PluginProblem = { plugin: "dusk", message: "hive-plugin.json: id is missing" };

test("each message keeps its part of the plugins, never another's", () => {
  expect(useHive.getState().plugins).toEqual({ plugins: [], problems: [], grammars: [] });
  apply({ type: "plugins", plugins: [dusk] });
  expect(useHive.getState().plugins).toEqual({ plugins: [dusk], problems: [], grammars: [] });
  apply({ type: "plugin_problems", problems: [problem] });
  expect(useHive.getState().plugins).toEqual({
    plugins: [dusk],
    problems: [problem],
    grammars: [],
  });
  // A new list keeps the problems; new problems keep the list.
  apply({ type: "plugins", plugins: [] });
  expect(useHive.getState().plugins).toEqual({ plugins: [], problems: [problem], grammars: [] });
  apply({ type: "plugins", plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [] });
  expect(useHive.getState().plugins).toEqual({ plugins: [dusk], problems: [], grammars: [] });
  // 31.2b: the grammars keep both.
  apply({ type: "plugin_grammars", grammars: [grammar] });
  expect(useHive.getState().plugins).toEqual({
    plugins: [dusk],
    problems: [],
    grammars: [grammar],
  });
  apply({ type: "plugins", plugins: [] });
  expect(useHive.getState().plugins.grammars).toEqual([grammar]);
});

const grammar: PluginGrammar = {
  plugin: "dusk",
  file: "grammars/dusk.json",
  name: "Dusk",
  files: ["*.dusk"],
  comment: { line: "#" },
  states: { start: [{ match: "#.*", token: "comment" }] },
};

test("a stopped grammar stays off until it changes (31.2b)", () => {
  apply({ type: "plugin_grammars", grammars: [grammar] });
  stopGrammar(grammar, "Dusk highlighting stopped: too slow on line 3");
  // Stopped once: a second stop of the same grammar keeps the first reason.
  stopGrammar(grammar, "again");
  const stop = {
    key: stopKey(grammar),
    plugin: "dusk",
    file: "grammars/dusk.json",
    message: "Dusk highlighting stopped: too slow on line 3",
  };
  expect(useHive.getState().grammarStops).toEqual([stop]);
  // Sent again unchanged (another plugin changed): still off.
  apply({ type: "plugin_grammars", grammars: [{ ...grammar }] });
  expect(useHive.getState().grammarStops).toEqual([stop]);
  // Changed: on again.
  const changed = { ...grammar, files: ["*.dusk", "*.dk"] };
  apply({ type: "plugin_grammars", grammars: [changed] });
  expect(useHive.getState().grammarStops).toEqual([]);
});

test("this Mac's plugins are the app's: taken while a remote host is shown (31.2d)", () => {
  useHive.setState({ host: "gpu-box" });
  apply({ type: "plugins", plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [problem] });
  expect(useHive.getState().plugins).toEqual({
    plugins: [dusk],
    problems: [problem],
    grammars: [],
  });
  // 31.2b: the grammars too, and a stop of a grammar that changed goes.
  stopGrammar(grammar, "stopped");
  apply({ type: "plugin_grammars", grammars: [{ ...grammar, name: "Dusk 2" }] });
  expect(useHive.getState().plugins.grammars).toEqual([{ ...grammar, name: "Dusk 2" }]);
  expect(useHive.getState().grammarStops).toEqual([]);
  // Nothing of them is kept as this Mac's host data.
  const local = useHive.getState().stash[hostKey(undefined)];
  expect(local).toBeDefined();
  expect(local).not.toHaveProperty("plugins");
  expect(local).not.toHaveProperty("grammarStops");
});

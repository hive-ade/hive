import { afterEach, expect, test } from "bun:test";
import type {
  ListedPlugin,
  PluginGrammar,
  PluginInfo,
  PluginProblem,
  PluginReview,
} from "./protocol";
import { apply } from "./reduce";
import { hostKey, initialState, NO_PLUGINS, stopGrammar, stopKey, useHive } from "./store";
import { MOCK_LIST } from "./transport/mockList";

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
  adds: "1 theme",
  asks: [{ permission: "process", text: "Run docker", granted: "nothing" }],
  commands: [],
  stopped: null,
  withdrawn: null,
  listed: false,
  views: [],
  status: [],
};

const problem: PluginProblem = { plugin: "dusk", message: "hive-plugin.json: id is missing" };

test("each message keeps its part of the plugins, never another's", () => {
  expect(useHive.getState().plugins).toEqual(NO_PLUGINS);
  apply({ type: "plugins", plugins: [dusk] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
    plugins: [dusk],
    problems: [],
    grammars: [],
  });
  apply({ type: "plugin_problems", problems: [problem] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
    plugins: [dusk],
    problems: [problem],
    grammars: [],
  });
  // A new list keeps the problems; new problems keep the list.
  apply({ type: "plugins", plugins: [] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
    plugins: [],
    problems: [problem],
    grammars: [],
  });
  apply({ type: "plugins", plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
    plugins: [dusk],
    problems: [],
    grammars: [],
  });
  // 31.2b: the grammars keep both.
  apply({ type: "plugin_grammars", grammars: [grammar] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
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

const review: PluginReview = {
  review: 4,
  id: "dusk",
  name: "Dusk",
  version: "1.1.0",
  description: "",
  source: { kind: "folder", path: "/src/dusk" },
  adds: "1 theme",
  asks: ["Run docker"],
  problems: [],
  update: null,
};

test("a review opens the install dialog over Settings or nothing, else waits", () => {
  useHive.setState({
    modal: "settings",
    plugins: { ...NO_PLUGINS, waiting: "install", error: "x" },
  });
  apply({ type: "plugin_review", review });
  expect(useHive.getState().modal).toBe("plugin-install");
  expect(useHive.getState().plugins).toEqual({ ...NO_PLUGINS, reviews: [review] });
  // A second one while the first is shown waits behind it, the first kept.
  const second = { ...review, review: 5, id: "dawn" };
  apply({ type: "plugin_review", review: second });
  expect(useHive.getState().plugins.reviews).toEqual([review, second]);
  useHive.setState({ modal: null, plugins: NO_PLUGINS });
  apply({ type: "plugin_review", review });
  expect(useHive.getState().modal).toBe("plugin-install");
  // Over another dialog it waits, kept for Settings → Plugins to offer.
  useHive.setState({ modal: "push", plugins: NO_PLUGINS });
  apply({ type: "plugin_review", review });
  expect(useHive.getState().modal).toBe("push");
  expect(useHive.getState().plugins.reviews).toEqual([review]);
});

test("updates, failures and a new list end the wait", () => {
  useHive.setState({ plugins: { ...NO_PLUGINS, waiting: "updates" } });
  const update = { id: "dusk", url: "https://x.com/dusk", ref: "v2.0.0" };
  apply({ type: "plugin_updates", updates: [update], problems: ["gone: no"] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
    updates: [update],
    updateProblems: ["gone: no"],
  });
  useHive.setState({ plugins: { ...NO_PLUGINS, waiting: "install" } });
  apply({ type: "plugin_failed", message: "dusk: no" });
  expect(useHive.getState().plugins).toEqual({ ...NO_PLUGINS, error: "dusk: no" });
  apply({ type: "plugins", plugins: [dusk] });
  expect(useHive.getState().plugins).toEqual({ ...NO_PLUGINS, plugins: [dusk] });
});

test("each plugin's last log is kept by its id (31.2f)", () => {
  useHive.setState({ plugins: NO_PLUGINS });
  apply({ type: "plugin_log", id: "docker", text: "one\n" });
  apply({ type: "plugin_log", id: "dusk", text: "" });
  apply({ type: "plugin_log", id: "docker", text: "two\n" });
  expect(useHive.getState().plugins.logs).toEqual({ docker: "two\n", dusk: "" });
});

test("this Mac's plugins are the app's: taken while a remote host is shown (31.2d)", () => {
  useHive.setState({ host: "gpu-box" });
  apply({ type: "plugins", plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [problem] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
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

test("Hive's list is kept, and one plugin of it replaced as it changes (39.12f)", () => {
  const [docker, zig] = [MOCK_LIST.plugins[0], MOCK_LIST.plugins[4]] as [
    ListedPlugin,
    ListedPlugin,
  ];
  // Before the window asked for the list there is none to change.
  apply({ type: "listed_plugin", plugin: zig });
  expect(useHive.getState().pluginList).toBeNull();
  apply({ type: "plugin_list", list: { ...MOCK_LIST, plugins: [docker, zig] } });
  const installing = { ...docker, installing: true };
  apply({ type: "listed_plugin", plugin: installing });
  expect(useHive.getState().pluginList).toEqual({ ...MOCK_LIST, plugins: [installing, zig] });
  // What is withdrawn is for the remote hosts: nothing here changes.
  const before = useHive.getState();
  apply({
    type: "plugin_withdrawals",
    serial: 1,
    withdrawals: [{ id: "zig", versions: null, why: "w" }],
  });
  expect(useHive.getState()).toEqual(before);
});

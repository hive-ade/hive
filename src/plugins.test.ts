import { afterEach, expect, test } from "bun:test";
import type { PluginInfo, PluginProblem, PluginReview } from "./protocol";
import { apply } from "./reduce";
import { hostKey, initialState, NO_PLUGINS, useHive } from "./store";

// 31.2a: the store keeps the service's `plugins` and `plugin_problems` for Settings → Plugins.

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
};

const problem: PluginProblem = { plugin: "dusk", message: "hive-plugin.json: id is missing" };

test("each message keeps its half of the plugins, never the other's", () => {
  expect(useHive.getState().plugins).toEqual(NO_PLUGINS);
  apply({ type: "plugins", plugins: [dusk] });
  expect(useHive.getState().plugins).toEqual({ ...NO_PLUGINS, plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [problem] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
    plugins: [dusk],
    problems: [problem],
  });
  // A new list keeps the problems; new problems keep the list.
  apply({ type: "plugins", plugins: [] });
  expect(useHive.getState().plugins).toEqual({ ...NO_PLUGINS, problems: [problem] });
  apply({ type: "plugins", plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [] });
  expect(useHive.getState().plugins).toEqual({ ...NO_PLUGINS, plugins: [dusk] });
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

test("this Mac's plugins are the app's: taken while a remote host is shown (31.2d)", () => {
  useHive.setState({ host: "gpu-box" });
  apply({ type: "plugins", plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [problem] });
  expect(useHive.getState().plugins).toEqual({
    ...NO_PLUGINS,
    plugins: [dusk],
    problems: [problem],
  });
  // Nothing of them is kept as this Mac's host data.
  const local = useHive.getState().stash[hostKey(undefined)];
  expect(local).toBeDefined();
  expect(local).not.toHaveProperty("plugins");
});

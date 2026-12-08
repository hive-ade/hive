import { afterEach, expect, test } from "bun:test";
import type { PluginInfo, PluginProblem } from "./protocol";
import { apply } from "./reduce";
import { initialState, useHive } from "./store";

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
  stopped: null,
};

const problem: PluginProblem = { plugin: "dusk", message: "hive-plugin.json: id is missing" };

test("each message keeps its half of the plugins, never the other's", () => {
  expect(useHive.getState().plugins).toEqual({ plugins: [], problems: [] });
  apply({ type: "plugins", plugins: [dusk] });
  expect(useHive.getState().plugins).toEqual({ plugins: [dusk], problems: [] });
  apply({ type: "plugin_problems", problems: [problem] });
  expect(useHive.getState().plugins).toEqual({ plugins: [dusk], problems: [problem] });
  // A new list keeps the problems; new problems keep the list.
  apply({ type: "plugins", plugins: [] });
  expect(useHive.getState().plugins).toEqual({ plugins: [], problems: [problem] });
  apply({ type: "plugins", plugins: [dusk] });
  apply({ type: "plugin_problems", problems: [] });
  expect(useHive.getState().plugins).toEqual({ plugins: [dusk], problems: [] });
});

import { expect, test } from "bun:test";
import type { PluginInfo, PluginReview, ServiceMessage } from "../protocol";
import {
  addsOf,
  asksOf,
  asksOfGranted,
  MOCK_EXAMPLE,
  MOCK_PLUGIN_LOG,
  mockPlugins,
} from "./mockPlugins";

// 31.2i: the mock service's plugins answer as `hive::plugins` would.

const listed = (messages: ServiceMessage[]): PluginInfo[] => {
  const list = messages.find((m) => m.type === "plugins");
  return list?.type === "plugins" ? list.plugins : [];
};

const reviewOf = (messages: ServiceMessage[]): PluginReview => {
  const [m] = messages;
  if (m?.type !== "plugin_review") throw new Error(`no review: ${JSON.stringify(m)}`);
  return m.review;
};

const none = { files: false, network: [], process: [], agents: false, notify: false };

test("permissions read as the install dialog's words", () => {
  expect(asksOf(none)).toEqual([]);
  const all = {
    files: true,
    network: ["a.com", "b.com", "c.com"],
    process: ["docker"],
    agents: true,
    notify: true,
  };
  expect(asksOf(all)).toEqual([
    "Read files in your projects' worktrees",
    "Connect to a.com, b.com and c.com",
    "Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can",
    "See your agents' states, titles and activity",
    "Show notifications",
  ]);
});

test("a process grant says what its programs can do, as `plugins::runs`", () => {
  const run = (process: string[]) => asksOf({ ...none, process });
  expect(run(["git"])).toEqual([
    "Run git with any arguments: the plugin can do whatever git can, including running other commands",
  ]);
  expect(run(["git", "gh"])).toEqual([
    "Run git and gh with any arguments: the plugin can do whatever they can, including running other commands",
  ]);
  expect(run(["sh", "node"])).toEqual([
    "Run sh and node with any arguments: they run any program or code they are given, so the plugin can do anything you can",
  ]);
  expect(run(["git", "sh", "python"])).toEqual([
    "Run git, sh and python with any arguments: sh and python run any program or code they are given, so the plugin can do anything you can",
  ]);
});

test("a folder is reviewed, then installed once confirmed", () => {
  const plugins = mockPlugins();
  const [list, problems] = plugins.messages();
  expect(listed([list as ServiceMessage]).map((p) => p.id)).toEqual(["broken", "docker", "dusk"]);
  expect(problems).toEqual({
    type: "plugin_problems",
    problems: [{ plugin: "broken", message: "hive-plugin.json: there is none" }],
  });
  const review = reviewOf(plugins.install({ kind: "folder", path: "/src/Prisma Dusk" }));
  expect(review).toMatchObject({ id: "prisma-dusk", adds: "1 grammar, 1 theme", problems: [] });
  expect(review.update).toBeNull();
  const after = listed(plugins.confirm(review.review));
  expect(after.map((p) => p.id)).toEqual(["broken", "docker", "dusk", "prisma-dusk"]);
  // Confirmed once only.
  expect(plugins.confirm(review.review)).toEqual([
    { type: "plugin_failed", message: "This install is no longer waiting: start it again" },
  ]);
  // A folder with a problem is shown, never kept.
  const bad = reviewOf(plugins.install({ kind: "folder", path: "/src/bad" }));
  expect(bad.problems).toHaveLength(1);
  expect(plugins.confirm(bad.review)[0]).toMatchObject({ type: "plugin_failed" });
  expect(plugins.install({ kind: "folder", path: "/missing" })).toEqual([
    { type: "plugin_failed", message: "/missing: No such file or directory" },
  ]);
  const cancelled = reviewOf(plugins.install({ kind: "folder", path: "/" }));
  expect(cancelled.id).toBe("plugin");
  plugins.cancel(cancelled.review);
  expect(plugins.confirm(cancelled.review)[0]).toMatchObject({ type: "plugin_failed" });
});

test("a folder named example-prisma-dusk is Hive's example plugin, in use once confirmed (31.2k)", () => {
  const plugins = mockPlugins();
  const path = "/home/mock/plugins/example-prisma-dusk";
  const review = reviewOf(plugins.install({ kind: "folder", path }));
  expect(review).toMatchObject({
    id: "prisma-dusk",
    name: "Prisma Dusk",
    source: { kind: "folder", path },
    adds: "1 grammar, 1 theme, 1 layout change",
    asks: [],
    problems: [],
  });
  expect(plugins.inUse("prisma-dusk")).toBe(false);
  const after = listed(plugins.confirm(review.review));
  expect(after.find((p) => p.id === "prisma-dusk")).toMatchObject({
    enabled: true,
    usable: true,
    source: { kind: "folder", path },
    adds: "1 grammar, 1 theme, 1 layout change",
  });
  expect(plugins.inUse("prisma-dusk")).toBe(true);
  plugins.enable("prisma-dusk", false);
  expect(plugins.inUse("prisma-dusk")).toBe(false);
  // What it adds, as the service sends it.
  expect(MOCK_EXAMPLE.grammars.map((g) => [g.plugin, g.name, g.files])).toEqual([
    ["prisma-dusk", "Prisma", ["*.prisma"]],
  ]);
  expect(MOCK_EXAMPLE.theme.info).toMatchObject({
    id: "prisma-dusk.dusk",
    name: "Dusk",
    plugin: { id: "prisma-dusk", name: "Prisma Dusk" },
  });
  expect(MOCK_EXAMPLE.layout.changes).toEqual([
    { id: "panel.scripts", by: "prisma-dusk", to: "panel.rail", order: 1 },
  ]);
});

test("Git: https only, docker's URL updates it with one more host", () => {
  const plugins = mockPlugins();
  expect(plugins.install({ kind: "git", url: "http://x.com/a", ref: null })).toEqual([
    { type: "plugin_failed", message: "http://x.com/a: only https:// Git URLs are installed" },
  ]);
  const other = reviewOf(
    plugins.install({ kind: "git", url: "https://x.com/lint", ref: "v2.0.0" }),
  );
  expect(other.source).toEqual({
    kind: "git",
    url: "https://x.com/lint",
    ref: "v2.0.0",
    commit: "0c4d2e8",
  });
  expect(plugins.updates()).toEqual([
    {
      type: "plugin_updates",
      updates: [{ id: "docker", url: "https://github.com/hive-ade/example-docker", ref: "v1.1.0" }],
      problems: [],
    },
  ]);
  const url = "https://github.com/hive-ade/example-docker";
  const update = reviewOf(plugins.install({ kind: "git", url, ref: null }));
  expect(update.version).toBe("1.1.0");
  expect(update.update).toEqual({
    version: "1.0.0",
    asks: ["Connect to hub.docker.com"],
    drops: [],
    off: [],
  });
  const docker = listed(plugins.confirm(update.review)).find((p) => p.id === "docker");
  // Granted the new host; notify, revoked before, still revoked.
  expect(docker?.granted).toEqual({ ...none, process: ["docker"], network: ["hub.docker.com"] });
  expect(docker?.version).toBe("1.1.0");
  expect(plugins.updates()).toEqual([{ type: "plugin_updates", updates: [], problems: [] }]);
});

test("switches, grants and removal", () => {
  const plugins = mockPlugins();
  const dusk = listed(plugins.enable("dusk", false)).find((p) => p.id === "dusk");
  expect(dusk?.enabled).toBe(false);
  let docker = listed(plugins.grant("docker", "notify", true)).find((p) => p.id === "docker");
  expect(docker?.granted.notify).toBe(true);
  docker = listed(plugins.grant("docker", "process", false)).find((p) => p.id === "docker");
  expect(docker?.granted.process).toEqual([]);
  docker = listed(plugins.grant("docker", "process", true)).find((p) => p.id === "docker");
  expect(docker?.granted.process).toEqual(["docker"]);
  expect(plugins.enable("broken", true)).toEqual([
    {
      type: "plugin_failed",
      message: "broken was not installed by Hive: install it from its folder",
    },
  ]);
  const removed = plugins.remove("broken");
  expect(listed(removed).map((p) => p.id)).toEqual(["docker", "dusk"]);
  expect(removed[1]).toEqual({ type: "plugin_problems", problems: [] });
  expect(plugins.remove("broken")).toEqual([
    { type: "plugin_failed", message: "No plugin broken" },
  ]);
});

test("docker's code has a log; turned on again, a plugin stopped for its crashes runs", () => {
  const plugins = mockPlugins();
  expect(plugins.log("docker")).toEqual([
    { type: "plugin_log", id: "docker", text: MOCK_PLUGIN_LOG },
  ]);
  expect(plugins.log("dusk")).toEqual([{ type: "plugin_log", id: "dusk", text: "" }]);
  const why = "it crashed 3 times in 10 minutes, last: it ended";
  const [docker] = listed(plugins.messages()).filter((p) => p.id === "docker");
  const stopped = mockPlugins([{ ...(docker as PluginInfo), stopped: why }]);
  const off = listed(stopped.enable("docker", false))[0];
  expect([off?.enabled, off?.stopped]).toEqual([false, why]);
  const on = listed(stopped.enable("docker", true))[0];
  expect([on?.enabled, on?.stopped]).toEqual([true, null]);
});

test("each kind is worded with how much of it is granted, and what a plugin adds", () => {
  const asked = {
    files: true,
    network: ["a.com", "b.com"],
    process: ["x"],
    agents: false,
    notify: true,
  };
  const granted = { files: false, network: ["a.com"], process: ["x"], agents: false, notify: true };
  expect(asksOfGranted(asked, granted)).toEqual([
    { permission: "files", text: "Read files in your projects' worktrees", granted: "nothing" },
    { permission: "network", text: "Connect to a.com and b.com", granted: "part" },
    {
      permission: "process",
      text: "Run x with any arguments: the plugin can do whatever x can, including running other commands",
      granted: "whole",
    },
    { permission: "notify", text: "Show notifications", granted: "whole" },
  ]);
  const none = {
    grammars: 0,
    themes: 0,
    servers: 0,
    commands: 0,
    views: 0,
    status: 0,
    layout: 0,
    settings: 0,
    code: false,
  };
  expect(addsOf(none)).toBe("nothing");
  expect(
    addsOf({
      ...none,
      grammars: 1,
      themes: 2,
      servers: 1,
      commands: 2,
      views: 1,
      status: 3,
      layout: 1,
      settings: 1,
      code: true,
    }),
  ).toBe(
    "1 grammar, 2 themes, 1 language server, 2 commands, 1 view, 3 status items, 1 layout change, 1 setting, code",
  );
});

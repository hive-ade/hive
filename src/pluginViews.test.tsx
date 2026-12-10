import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import { pluginInfo } from "../test/plugins";
import { detachAfterAll } from "../test/transport";
import { DEFAULT_LAYOUT } from "./layout";
import {
  actOn,
  closeViewTab,
  findStatus,
  findView,
  followShownViews,
  inUse,
  isPluginView,
  openPluginView,
  panelShown,
  placeViewTabs,
  runPluginCommand,
  shownViews,
  showViewTab,
  statusPlace,
  useShownViews,
  viewId,
  viewKey,
} from "./pluginViews";
import type { PluginInfo, ViewContent } from "./protocol";
import { apply } from "./reduce";
import { type HiveState, initialState, terminalShown, useHive } from "./store";
import { shownPane, shownViewTab, type ViewTab, viewTabKey } from "./tabs";
import { PluginStatusItem, PluginView } from "./shell/PluginView";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";

// 31.2h: where the app shows a plugin's views and status items, what it tells the service it
// shows, and what the service rendered.

detachAfterAll();

const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
const W = shop.worktrees[1]?.path as string;

const views: PluginInfo["views"] = [
  { id: "containers", label: "Containers", icon: "box", place: "panel" },
  { id: "logs", label: "Logs", icon: "terminal", place: "tab" },
];
const status: PluginInfo["status"] = [{ id: "running", side: "right" }];
const commands = [
  { id: "restart", label: "Restart" },
  { id: "show-logs", label: "Show logs", view: "logs" },
  { id: "show-panel", label: "Show panel", view: "containers" },
];
const docker = pluginInfo("docker", "Docker", commands, { views, status });
const off = pluginInfo("off", "Off", [], { enabled: false, views, status });

/** The store with docker in use, its elements in the layout, and worktree `W` selected. */
function setUp(patch: Partial<HiveState> = {}) {
  const slots = {
    ...DEFAULT_LAYOUT.slots,
    "panel.rail": [...(DEFAULT_LAYOUT.slots["panel.rail"] ?? []), "docker.containers"],
    "statusbar.right": ["docker.running", "off.running", "statusbar.version"],
  };
  useHive.setState({
    plugins: { ...initialState.plugins, plugins: [docker, off] },
    layout: { ...DEFAULT_LAYOUT, slots },
    projects: { [shop.id]: shop },
    selection: W,
    connection: { status: "connected", version: "1", distro: null },
    ...patch,
  });
}

const s = () => useHive.getState();
const place = (view: string, worktree: string | null = W) => ({
  plugin: "docker",
  view,
  host: null,
  worktree,
});

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

test("a view is named by its plugin, and its content kept by its place", () => {
  expect(viewId("docker", "containers")).toBe("docker.containers");
  expect(viewKey(place("containers"))).toBe(`docker.containers\n\n${W}`);
  expect(viewKey({ plugin: "a", view: "b", host: "gpu", worktree: null })).toBe("a.b\ngpu\n");
  expect(inUse(docker)).toBe(true);
  expect(inUse(off)).toBe(false);
  expect(inUse({ ...docker, stopped: "it crashed" })).toBe(false);
  expect(inUse({ ...docker, usable: false })).toBe(false);
  expect(isPluginView("files")).toBe(false);
  expect(isPluginView("docker.containers")).toBe(true);
  const plugins = [off, docker];
  expect(findView(plugins, "docker.containers")?.view.label).toBe("Containers");
  expect(findView(plugins, "docker.containers", "tab")).toBeNull();
  expect(findView(plugins, "docker.logs", "tab")?.plugin.id).toBe("docker");
  expect(findView(plugins, "docker.nothing")).toBeNull();
  expect(findStatus(plugins, "docker.running")?.id).toBe("docker");
  expect(findStatus(plugins, "off.running")).toBeNull();
});

test("the panel shows a plugin view picked in the rail, or opened, for its worktree", () => {
  setUp();
  expect(panelShown(s())).toBeNull();
  act(() => useHive.setState({ panelView: "docker.containers", rightPanel: "files" }));
  expect(panelShown(s())).toEqual(place("containers"));
  // Closed, or a view of Hive's, or one of no plugin in use: none.
  act(() => useHive.setState({ rightPanel: null }));
  expect(panelShown(s())).toBeNull();
  act(() => useHive.setState({ rightPanel: "files", panelView: "off.containers" }));
  expect(panelShown(s())).toBeNull();
  // Not in the rail (the layout hides it): only once a command opened it.
  const hidden = { ...s().layout, slots: { ...s().layout.slots, "panel.rail": [] } };
  act(() => useHive.setState({ panelView: "docker.containers", layout: hidden }));
  expect(panelShown(s())).toBeNull();
  act(() => useHive.setState({ panelViewOpened: "docker.containers" }));
  expect(panelShown(s())).toEqual(place("containers"));
  // No worktree to show it for.
  act(() => useHive.setState({ selection: null, projects: {} }));
  expect(panelShown(s())).toBeNull();
});

test("every view and status item shown is told, once each time it changes", () => {
  const show = spyOn(transport, "showPluginViews");
  setUp();
  // The status items of the plugins in use, with the worktree selected.
  expect(statusPlace(s(), "docker.running")).toEqual(place("running"));
  expect(statusPlace(s(), "off.running")).toBeNull();
  expect(shownViews(s())).toEqual([place("running")]);
  // Then the panel's and the plugin tab shown.
  const tab: ViewTab = { host: null, worktree: W, plugin: "docker", view: "logs" };
  act(() =>
    useHive.setState({
      panelView: "docker.containers",
      viewTabs: [tab],
      openView: tab,
    }),
  );
  expect(shownViews(s())).toEqual([place("containers"), place("logs"), place("running")]);
  // A tab of a view no longer in use still is: the service says why it shows nothing.
  act(() => useHive.setState({ openView: { ...tab, view: "gone" } }));
  expect(shownViews(s())).toEqual([place("containers"), place("gone"), place("running")]);
  // Told once connected, again only once it changes; the contents of places not shown go.
  const old: ViewContent = { kind: "error", message: "old" };
  act(() => useHive.setState({ pluginViews: { gone: old, [viewKey(place("running"))]: old } }));
  followShownViews(s());
  expect(show).toHaveBeenLastCalledWith([place("containers"), place("gone"), place("running")]);
  expect(Object.keys(s().pluginViews)).toEqual([viewKey(place("running"))]);
  followShownViews(s());
  expect(show).toHaveBeenCalledTimes(1);
  // Disconnected: nothing; connected again, told again.
  act(() => useHive.setState({ connection: { status: "connecting" } }));
  followShownViews(s());
  expect(show).toHaveBeenCalledTimes(1);
  act(() => useHive.setState({ connection: { status: "connected", version: "1", distro: null } }));
  followShownViews(s());
  expect(show).toHaveBeenCalledTimes(2);
  // Nothing to forget: the contents stay as they are.
  const before = s().pluginViews;
  act(() => useHive.setState({ panelView: "files" }));
  followShownViews(s());
  expect(show).toHaveBeenCalledTimes(3);
  expect(s().pluginViews).toBe(before);
  show.mockRestore();
});

/** The app's root, as far as the plugin views go. */
function Root() {
  useShownViews();
  return null;
}

test("the app's root keeps the service told while it is mounted", () => {
  const show = spyOn(transport, "showPluginViews");
  setUp({ panelView: "docker.containers" });
  const { unmount } = render(<Root />);
  // Told at once: the last test told another list.
  expect(show).toHaveBeenLastCalledWith([place("containers"), place("running")]);
  act(() => useHive.setState({ panelView: "files" }));
  expect(show).toHaveBeenLastCalledWith([place("running")]);
  unmount();
  act(() => useHive.setState({ panelView: "docker.containers" }));
  expect(show).toHaveBeenCalledTimes(2);
  show.mockRestore();
});

test("a render replaces the place's content and ends its view's failed action", () => {
  const tree: ViewContent = { kind: "tree", nodes: [] };
  // The places shown: the logs tab, in a remote space, and the status item.
  const remote = { plugin: "docker", view: "logs", host: "gpu", worktree: "/r" };
  const tab: ViewTab = { ...remote, worktree: "/r" };
  setUp({ host: "gpu", viewTabs: [tab], openView: tab, selection: null });
  followShownViews(s());
  act(() => apply({ type: "plugin_action_failed", plugin: "docker", view: "logs", message: "no" }));
  expect(s().pluginActionErrors).toEqual({ "docker.logs": "no" });
  // A place in a remote space keeps its host.
  act(() => apply({ type: "plugin_view", place: remote, content: tree }));
  expect(s().pluginViews).toEqual({ [viewKey(remote)]: tree });
  expect(s().pluginActionErrors).toEqual({});
  // A render of a place not shown (any longer) is dropped.
  act(() => apply({ type: "plugin_view", place: place("logs"), content: tree }));
  expect(s().pluginViews).toEqual({ [viewKey(remote)]: tree });
  // A status item's is kept as its last too; a tree never is.
  const item: ViewContent = {
    kind: "status",
    item: { text: "2 up", icon: null, tooltip: null, state: null, command: null },
  };
  const running = { ...place("running", null), host: "gpu" };
  act(() => apply({ type: "plugin_view", place: running, content: item }));
  expect(s().pluginStatusLast).toEqual({ "docker.running": item });
});

test("a status item keeps its last content while its new place renders", () => {
  setUp();
  followShownViews(s());
  const item: ViewContent = {
    kind: "status",
    item: { text: "2 up", icon: null, tooltip: null, state: null, command: null },
  };
  act(() => apply({ type: "plugin_view", place: place("running"), content: item }));
  const { getByText } = render(<PluginStatusItem id="docker.running" />);
  expect(getByText("2 up")).toBeTruthy();
  // Another worktree selected: its place has no content yet, the last one shows meanwhile.
  const other = shop.worktrees[0]?.path as string;
  act(() => useHive.setState({ selection: other }));
  followShownViews(s());
  expect(s().pluginViews[viewKey(place("running", other))]).toBeUndefined();
  expect(getByText("2 up")).toBeTruthy();
});

test("a tab stays open when its plugin leaves use, and says why", () => {
  setUp();
  const tab: ViewTab = { host: null, worktree: W, plugin: "docker", view: "logs" };
  act(() => useHive.setState({ viewTabs: [tab], openView: tab }));
  // Turned off: the tab is still shown and told, so the service answers why.
  const disabled = { ...docker, enabled: false };
  act(() => useHive.setState({ plugins: { ...s().plugins, plugins: [disabled, off] } }));
  expect(shownViews(s())).toEqual([place("logs")]);
  followShownViews(s());
  const why: ViewContent = {
    kind: "error",
    message: 'No plugin in use has the view "docker.logs"',
  };
  act(() => apply({ type: "plugin_view", place: place("logs"), content: why }));
  const { getByRole } = render(<PluginView place={place("logs")} />);
  expect(getByRole("alert").textContent).toContain("No plugin in use has the view");
});

test("an action goes to the service with its place", () => {
  const act_ = spyOn(transport, "pluginAction");
  actOn({ plugin: "docker", view: "logs", host: "gpu", worktree: "/r" }, "stop:web");
  expect(act_).toHaveBeenCalledWith("docker", "logs", "stop:web", "gpu", "/r");
  act_.mockRestore();
});

test("a command that opens a view opens it here, any other runs in the service", () => {
  const run = spyOn(transport, "runPluginCommand");
  setUp();
  act(() => runPluginCommand("docker", "show-panel"));
  expect(s()).toMatchObject({
    panelView: "docker.containers",
    panelViewOpened: "docker.containers",
    rightPanel: "files",
  });
  act(() => runPluginCommand("docker", "show-logs"));
  const tab: ViewTab = { host: null, worktree: W, plugin: "docker", view: "logs" };
  expect(s()).toMatchObject({ viewTabs: [tab], openView: tab });
  expect(run).not.toHaveBeenCalled();
  act(() => runPluginCommand("docker", "restart"));
  expect(run).toHaveBeenCalledWith("docker", "restart", null, W);
  // A plugin not in use runs nothing here: the service says why.
  act(() => runPluginCommand("off", "show-logs"));
  expect(run).toHaveBeenLastCalledWith("off", "show-logs", null, W);
  run.mockRestore();
});

test("a plugin tab shows over the bar's own, and closes as a tab", () => {
  setUp({ tabs: [{ id: 7, cwd: W }], activeTab: 7 });
  expect(terminalShown(s())).toBe(true);
  act(() => openPluginView("docker", "logs"));
  const tab = s().openView as ViewTab;
  expect(shownViewTab(s())).toEqual(tab);
  expect(shownPane(s())).toBe(viewTabKey(tab));
  expect(terminalShown(s())).toBe(false);
  expect(placeViewTabs(s())).toEqual([tab]);
  // Opened again: the same tab.
  act(() => openPluginView("docker", "logs"));
  expect(s().viewTabs).toHaveLength(1);
  // Another worktree, or another host, shows its own tabs.
  act(() => useHive.setState({ selection: shop.worktrees[0]?.path ?? null }));
  expect(shownViewTab(s())).toBeNull();
  expect(placeViewTabs(s())).toEqual([]);
  act(() => useHive.setState({ selection: W, host: "gpu" }));
  expect(shownViewTab(s())).toBeNull();
  act(() => useHive.setState({ host: null }));
  // Showing the terminal hides it; the tab shows it again.
  act(() => useHive.setState({ openView: null }));
  expect(shownPane(s())).toBe(7);
  act(() => showViewTab(tab));
  expect(shownPane(s())).toBe(viewTabKey(tab));
  // Closing another tab keeps it shown; closing it shows the terminal.
  const other: ViewTab = { ...tab, view: "other" };
  act(() => useHive.setState({ viewTabs: [tab, other] }));
  act(() => closeViewTab(other));
  expect(s().openView).toEqual(tab);
  act(() => closeViewTab(tab));
  expect(s()).toMatchObject({ viewTabs: [], openView: null });
  expect(shownPane(s())).toBe(7);
});

test("a view opens only when its plugin has it in use, a tab only in a worktree", () => {
  act(() => openPluginView("docker", "logs"));
  expect(s().viewTabs).toEqual([]);
  setUp({ selection: null, projects: {} });
  act(() => openPluginView("docker", "logs"));
  expect(s().viewTabs).toEqual([]);
  act(() => openPluginView("docker", "nothing"));
  expect(s().panelView).toBe("files");
});

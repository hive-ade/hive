import { useEffect } from "react";
import { inSlot } from "./layout";
import type { PluginInfo, PluginViewInfo, ShownView, ViewContent } from "./protocol";
import {
  type HiveState,
  makeRoom,
  type PanelView,
  panelOpen,
  panelWorktree,
  useHive,
} from "./store";
import { inPlace, shownViewTab, tabsPlace, type ViewTab } from "./tabs";
import { transport } from "./transport";

// The plugins' views and status items (31.2h, `docs/spike/plugins.md` §5.4): where the app shows
// them (a panel view in the rail, a tab view in the worktree's bar, a status item in the status
// bar), what it tells the service it shows (`show_plugin_views`), and what the service rendered
// (`plugin_view`). The service checks and caps every render; the app only draws it.

/** A view's or status item's id as the layout names it: `<plugin>.<id>`. */
export const viewId = (plugin: string, view: string) => `${plugin}.${view}`;

/** The key of a place's content in `pluginViews`. */
export const viewKey = (p: ShownView) =>
  `${viewId(p.plugin, p.view)}\n${p.host ?? ""}\n${p.worktree ?? ""}`;

/** Whether `p` is in use: switched on, usable, and not turned off for its crashes. */
export const inUse = (p: PluginInfo) =>
  p.enabled && p.usable && p.stopped === null && p.withdrawn === null;

/** Whether the panel view `view` is a plugin's (`<plugin>.<id>`; Hive's have no `.`). */
export const isPluginView = (view: PanelView) => view.includes(".");

/** A plugin view in use with its plugin, by its id (`<plugin>.<id>`), of `place` when given. */
export function findView(
  plugins: readonly PluginInfo[],
  id: string,
  place?: PluginViewInfo["place"],
): { plugin: PluginInfo; view: PluginViewInfo } | null {
  for (const plugin of plugins.filter(inUse)) {
    const view = plugin.views.find((v) => viewId(plugin.id, v.id) === id);
    if (view && (place === undefined || view.place === place)) return { plugin, view };
  }
  return null;
}

/** The status item `id` (`<plugin>.<id>`) of a plugin in use, with its plugin. */
export function findStatus(plugins: readonly PluginInfo[], id: string): PluginInfo | null {
  const has = (p: PluginInfo) => p.status.some((item) => viewId(p.id, item.id) === id);
  return plugins.filter(inUse).find(has) ?? null;
}

/**
 * The plugin view the right panel shows (31.2h), when it shows one: open, a panel view in use
 * picked in the rail or opened by a command (as `RightPanel` picks it), for the panel's worktree.
 */
export function panelShown(s: HiveState): ShownView | null {
  const id = s.panelView;
  if (!panelOpen(s) || !isPluginView(id)) return null;
  const found = findView(s.plugins.plugins, id, "panel");
  const picked = inSlot(s.layout, "panel.rail").includes(id) || s.panelViewOpened === id;
  const worktree = panelWorktree(s)?.worktree.path;
  if (!found || !picked || !worktree) return null;
  return { plugin: found.plugin.id, view: found.view.id, host: s.host, worktree };
}

/** The place of the plugin tab `t`. */
export const tabPlace = (t: ViewTab): ShownView => ({
  plugin: t.plugin,
  view: t.view,
  host: t.host,
  worktree: t.worktree,
});

/** The status items the layout shows (31.2h), each where the user is. */
export function statusShown(s: HiveState): ShownView[] {
  const worktree = panelWorktree(s)?.worktree.path ?? null;
  const ids = [...inSlot(s.layout, "statusbar.left"), ...inSlot(s.layout, "statusbar.right")];
  return ids.flatMap((id) => {
    const plugin = findStatus(s.plugins.plugins, id);
    return plugin
      ? [{ plugin: plugin.id, view: id.slice(plugin.id.length + 1), host: s.host, worktree }]
      : [];
  });
}

/** The place of the status item `id` (`<plugin>.<id>`) the layout shows, when it does. */
export const statusPlace = (s: HiveState, id: string): ShownView | null =>
  statusShown(s).find((p) => viewId(p.plugin, p.view) === id) ?? null;

/** Every plugin view and status item the app shows now. */
export function shownViews(s: HiveState): ShownView[] {
  const panel = panelShown(s);
  const tab = shownViewTab(s);
  // A tab stays shown when its plugin leaves use: the service then says why it shows nothing.
  return [...(panel ? [panel] : []), ...(tab ? [tabPlace(tab)] : []), ...statusShown(s)];
}

/** The last list sent, so a change only is sent. */
let sent: string | null = null;
/** The places of the last list sent: a render of any other is no longer wanted. */
let sentPlaces = new Set<string>();

/**
 * Tells the service what the app shows when that changed (`show_plugin_views`), once connected,
 * and forgets the contents of the places no longer shown. Called on every change of the store.
 */
export function followShownViews(s: HiveState): void {
  if (s.connection.status !== "connected") {
    sent = null;
    sentPlaces = new Set();
    return;
  }
  const shown = shownViews(s);
  const now = JSON.stringify(shown);
  if (now === sent) return;
  sent = now;
  const keys = new Set(shown.map(viewKey));
  sentPlaces = keys;
  void transport.showPluginViews(shown);
  const kept = Object.entries(s.pluginViews).filter(([key]) => keys.has(key));
  if (kept.length !== Object.keys(s.pluginViews).length)
    useHive.setState({ pluginViews: Object.fromEntries(kept) });
}

/**
 * `plugin_view`: what a place shows now; the view's failed action is no longer shown. A render
 * of a place not in the last list sent (one shown no longer) is dropped. A status item's (any
 * content but a tree) is kept as its last too.
 */
export function viewRendered(
  s: HiveState,
  place: ShownView,
  content: ViewContent,
): Partial<HiveState> {
  if (!sentPlaces.has(viewKey(place))) return {};
  const id = viewId(place.plugin, place.view);
  const { [id]: _, ...errors } = s.pluginActionErrors;
  return {
    pluginViews: { ...s.pluginViews, [viewKey(place)]: content },
    pluginActionErrors: errors,
    ...(content.kind === "tree"
      ? {}
      : { pluginStatusLast: { ...s.pluginStatusLast, [id]: content } }),
  };
}

/** `plugin_action_failed`: why an action of a view failed, shown in the view. */
export const actionFailed = (
  s: HiveState,
  plugin: string,
  view: string,
  message: string,
): Partial<HiveState> => ({
  pluginActionErrors: { ...s.pluginActionErrors, [viewId(plugin, view)]: message },
});

/** Acts on `action` of the view at `place` (31.2h): its plugin's `on-action` runs. */
export const actOn = (place: ShownView, action: string) =>
  void transport.pluginAction(place.plugin, place.view, action, place.host, place.worktree);

/**
 * Opens the view `view` of `plugin` (31.2h, a command that only opens a view): a panel view in
 * the right panel, a tab view as a tab of the worktree shown; nothing when it has no view so
 * named in use, or a tab with no worktree to be in.
 */
export function openPluginView(plugin: string, view: string): void {
  useHive.setState((s) => {
    const found = findView(s.plugins.plugins, viewId(plugin, view));
    if (!found) return {};
    const id = viewId(plugin, view) as PanelView;
    if (found.view.place === "panel")
      return { panelView: id, panelViewOpened: id, rightPanel: "files", panelAside: false };
    const worktree = tabsPlace(s) || panelWorktree(s)?.worktree.path;
    if (!worktree) return {};
    const tab: ViewTab = { host: s.host, worktree, plugin, view };
    const open = s.viewTabs.find((t) => sameTab(t, tab));
    const viewTabs = open ? s.viewTabs : [...s.viewTabs, tab];
    return { viewTabs, openView: open ?? tab, ...makeRoom(s) };
  });
}

/** Whether `a` and `b` are the same plugin tab. */
const sameTab = (a: ViewTab, b: ViewTab) =>
  a.host === b.host && a.worktree === b.worktree && a.plugin === b.plugin && a.view === b.view;

/** Shows the plugin tab `t` over the bar's own. */
export const showViewTab = (t: ViewTab) =>
  useHive.setState((s) => ({ openView: t, ...makeRoom(s) }));

/** Closes the plugin tab `t`: the bar's own tab shows again when it was shown. */
export const closeViewTab = (t: ViewTab) =>
  useHive.setState((s) => ({
    viewTabs: s.viewTabs.filter((x) => !sameTab(x, t)),
    openView: s.openView && "plugin" in s.openView && sameTab(s.openView, t) ? null : s.openView,
  }));

/** The plugin tabs of the place the bar shows (31.2h), after its own tabs. */
export const placeViewTabs = (s: HiveState): ViewTab[] => s.viewTabs.filter((t) => inPlace(s, t));

/** Keeps the service told what the app shows, while mounted (the app's root). */
export function useShownViews(): void {
  useEffect(() => {
    followShownViews(useHive.getState());
    return useHive.subscribe(followShownViews);
  }, []);
}

/**
 * Runs a plugin's command (31.2d): the service runs it, with where the user is as its context
 * (the shown host, the selected worktree); why it did not run comes back as a toast. A command
 * that only opens a view (31.2h) opens it here: no code of the plugin's runs for it.
 */
export function runPluginCommand(plugin: string, command: string): void {
  const s = useHive.getState();
  const owner = s.plugins.plugins.find((p) => p.id === plugin && inUse(p));
  const view = owner?.commands.find((c) => c.id === command)?.view;
  if (view) {
    openPluginView(plugin, view);
    return;
  }
  const worktree = panelWorktree(s)?.worktree.path ?? null;
  void transport.runPluginCommand(plugin, command, s.host, worktree);
}

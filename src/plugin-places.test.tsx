import { afterEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { pluginInfo } from "../test/plugins";
import { App } from "./App";
import { DEFAULT_LAYOUT } from "./layout";
import { savedPlaces } from "./persist";
import { runPluginCommand, viewKey } from "./pluginViews";
import type { ViewContent } from "./protocol";
import { apply } from "./reduce";
import { closeActiveTab } from "./shortcuts";
import { initialState, select, useHive } from "./store";
import { closeTerminal } from "./terminals";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";

// 31.2h: a plugin's views in their places in the app: the right panel's rail, a tab of the
// worktree's bar, the status bar.

const [shop] = MOCK_REPOS;
const fixLogin = shop?.worktrees[1] as NonNullable<typeof shop>["worktrees"][number];

afterEach(() => {
  for (const tab of useHive.getState().tabs) closeTerminal(tab.id);
  cleanup();
  useHive.setState(initialState, true);
});

const docker = pluginInfo(
  "docker",
  "Docker",
  [
    { id: "show-logs", label: "Show logs", view: "logs" },
    { id: "restart", label: "Restart" },
  ],
  {
    views: [
      { id: "containers", label: "Containers", icon: "box", place: "panel" },
      { id: "logs", label: "Logs", icon: "terminal", place: "tab" },
    ],
    status: [{ id: "running", side: "left" }],
  },
);

/** The app with docker in use, its elements in the layout, and `fix-login` selected. */
function show() {
  render(<App />);
  const slots = {
    ...DEFAULT_LAYOUT.slots,
    "panel.rail": [...(DEFAULT_LAYOUT.slots["panel.rail"] ?? []), "docker.containers"],
    "statusbar.left": ["statusbar.connection", "docker.running"],
  };
  act(() => {
    apply({ type: "projects", projects: [shop as NonNullable<typeof shop>] });
    apply({ type: "plugins", plugins: [docker] });
    apply({ type: "layout", ...DEFAULT_LAYOUT, slots });
    select(fixLogin.id);
  });
}

const place = (view: string) => ({ plugin: "docker", view, host: null, worktree: fixLogin.id });
const tree = (text: string): ViewContent => ({
  kind: "tree",
  nodes: [{ kind: "text", text, children: [] }],
});
const shows = (view: string, content: ViewContent) =>
  act(() =>
    useHive.setState((s) => ({
      pluginViews: { ...s.pluginViews, [viewKey(place(view))]: content },
    })),
  );

test("a plugin's panel view is in the rail after Hive's, and shows for the worktree", () => {
  show();
  const rail = screen.getByRole("tablist", { name: "Panel" });
  const tabs = within(rail).getAllByRole("tab");
  expect(tabs.at(-1)?.getAttribute("aria-label")).toBe("Containers");
  fireEvent.click(within(rail).getByRole("tab", { name: "Containers" }));
  const view = screen.getByRole("region", { name: "Containers" });
  expect(within(view).getByRole("status").textContent).toBe("Loading…");
  shows("containers", tree("3 containers"));
  expect(within(view).getByText("3 containers")).not.toBeNull();
  // Kept for the next run as any panel view.
  expect(
    savedPlaces({
      getItem: () =>
        JSON.stringify({ panelViews: { a: "docker.containers", b: "x.y.z", c: "nope" } }),
    }).panelViews,
  ).toEqual({ a: "docker.containers" });
});

test("a command opens a plugin's tab over the bar's own; ⌘W and its × close it", () => {
  show();
  const run = spyOn(transport, "runPluginCommand");
  const bar = () => within(screen.getByRole("tablist", { name: "Open terminals and files" }));
  act(() => runPluginCommand("docker", "show-logs"));
  expect(run).not.toHaveBeenCalled();
  const logs = bar().getByRole("tab", { name: "Logs" });
  expect(logs.getAttribute("aria-selected")).toBe("true");
  shows("logs", tree("listening"));
  expect(screen.getByRole("region", { name: "logs" }).textContent).toContain("listening");
  // ⌘W closes it.
  act(() => closeActiveTab());
  expect(bar().queryByRole("tab", { name: "Logs" })).toBeNull();
  // Opened again, hidden by a terminal, shown by its tab, closed by its ×.
  act(() => runPluginCommand("docker", "show-logs"));
  act(() => useHive.setState({ openView: null }));
  expect(bar().getByRole("tab", { name: "Logs" }).getAttribute("aria-selected")).toBe("false");
  expect(screen.queryByRole("region", { name: "logs" })).toBeNull();
  fireEvent.click(bar().getByRole("tab", { name: "Logs" }));
  expect(screen.getByRole("region", { name: "logs" })).not.toBeNull();
  fireEvent.click(bar().getByRole("button", { name: "Close Docker: Logs" }));
  expect(bar().queryByRole("tab", { name: "Logs" })).toBeNull();
  // Its plugin no longer in use: its tab keeps the view's id, and shows why it shows nothing.
  act(() => runPluginCommand("docker", "show-logs"));
  act(() => apply({ type: "plugins", plugins: [{ ...docker, enabled: false }] }));
  expect(bar().getByRole("tab", { name: "logs" })).not.toBeNull();
  // A tab whose pane names no open tab shows nothing.
  act(() => useHive.setState({ viewTabs: [] }));
  expect(screen.queryByRole("region", { name: "logs" })).toBeNull();
  run.mockRestore();
});

test("a plugin's status item is in the status bar where the layout puts it", () => {
  show();
  shows("running", {
    kind: "status",
    item: { text: "2 up", icon: "box", tooltip: null, state: null, command: null },
  });
  const item = document.querySelector('[data-layout-id="docker.running"]') as HTMLElement;
  expect(item.textContent).toBe("2 up");
});

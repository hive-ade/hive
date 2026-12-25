import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { pluginInfo } from "../../test/plugins";
import { detachAfterAll } from "../../test/transport";
import { DEFAULT_LAYOUT } from "../layout";
import { viewKey } from "../pluginViews";
import type { ShownView, StatusItem, TreeNode, ViewContent, ViewNode } from "../protocol";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { pluginUrl } from "./Markdown";
import { PluginStatusItem, PluginView } from "./PluginView";
import { StatusBar } from "./StatusBar";

// 31.2h: a plugin's view drawn with Hive's own elements, every node of it, its errors and
// actions; its status item in the status bar.

detachAfterAll();

const place: ShownView = { plugin: "docker", view: "containers", host: "gpu", worktree: "/w" };
const tree = (node: ViewNode, children: TreeNode[] = []): TreeNode => ({ ...node, children });
const row = {
  kind: "row" as const,
  label: "web",
  detail: "Up 2 hours",
  icon: "box",
  badge: "8080",
  state: "state.idle",
  actions: [{ id: "restart:web", label: "Restart" }],
};

/** `content` as what `place` shows. */
const shows = (content: ViewContent, at: ShownView = place) =>
  act(() => useHive.setState({ pluginViews: { [viewKey(at)]: content } }));

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  cleanup();
  clearMocks();
  useHive.setState(initialState, true);
});

test("every node is drawn with the app's own elements", () => {
  const act_ = spyOn(transport, "pluginAction");
  const { container } = render(<PluginView place={place} />);
  // Nothing yet: it says so, quietly.
  expect(screen.getByRole("status").textContent).toBe("Loading…");
  shows({
    kind: "tree",
    nodes: [
      tree({ kind: "section", title: "Compose" }, [
        tree({ kind: "list" }, [
          tree(row),
          tree({
            ...row,
            label: "db",
            detail: null,
            icon: null,
            badge: null,
            state: null,
            actions: [],
          }),
        ]),
      ]),
      tree({ kind: "table", columns: ["Name", "Port"], rows: [["web", "8080"], ["db"]] }),
      tree({ kind: "text", text: "<b>plain</b>\nsecond line" }),
      tree({ kind: "markdown", text: "**bold** [docs](https://docs.example.com)" }),
      tree({ kind: "button", label: "Pull", action: "pull", style: "primary" }),
      tree({ kind: "button", label: "Refresh", action: "refresh", style: "normal" }),
      tree({ kind: "button", label: "Prune", action: "prune", style: "danger" }),
      tree({ kind: "empty", message: "No volumes" }),
      tree({ kind: "progress", label: "Pulling", value: 40 }),
      tree({ kind: "progress", label: "Waiting", value: null }),
    ],
  });
  expect(screen.queryByRole("status")).toBeNull();
  const section = screen.getByRole("region", { name: "Compose" });
  expect(section.querySelector("h3")?.textContent).toBe("Compose");
  const items = section.querySelectorAll(".plugin-view-list > li");
  expect([...items].map((li) => li.querySelector(".plugin-row-label")?.textContent)).toEqual([
    "web",
    "db",
  ]);
  const web = items[0] as HTMLElement;
  expect(web.querySelector(".plugin-row-detail")?.textContent).toBe("Up 2 hours");
  expect(web.querySelector(".plugin-badge")?.textContent).toBe("8080");
  expect(web.querySelector("svg")).not.toBeNull();
  const dot = web.querySelector(".plugin-state") as HTMLElement;
  expect(dot.style.background).toBe("var(--state-idle)");
  expect((items[1] as HTMLElement).querySelector(".plugin-state, svg, button")).toBeNull();
  // A row's button is named with its row, and acts on its action at the view's place.
  fireEvent.click(screen.getByRole("button", { name: "Restart web" }));
  expect(act_).toHaveBeenLastCalledWith("docker", "containers", "restart:web", "gpu", "/w");
  // The table: its headings, its cells (a missing one empty).
  const cells = [...container.querySelectorAll("td")].map((td) => td.textContent);
  expect(cells).toEqual(["web", "8080", "db", ""]);
  expect(screen.getAllByRole("columnheader").map((th) => th.textContent)).toEqual(["Name", "Port"]);
  // Text is text: no HTML of the plugin's.
  const text = container.querySelector(".plugin-text") as HTMLElement;
  expect(text.textContent).toBe("<b>plain</b>\nsecond line");
  expect(text.querySelector("b")).toBeNull();
  expect(container.querySelector(".markdown strong")?.textContent).toBe("bold");
  // Buttons in Hive's styles, each acting.
  const pull = screen.getByRole("button", { name: "Pull" });
  expect(pull.className).toBe("primary plugin-button");
  expect(screen.getByRole("button", { name: "Refresh" }).className).toBe("secondary plugin-button");
  const prune = screen.getByRole("button", { name: "Prune" });
  expect(prune.className).toBe("primary danger plugin-button");
  // A danger button asks first.
  fireEvent.click(prune);
  expect(act_).toHaveBeenCalledTimes(1);
  const question = useHive.getState().question;
  expect(question).toMatchObject({ title: "Prune?", action: "Prune" });
  act(() => question?.run());
  expect(act_).toHaveBeenLastCalledWith("docker", "containers", "prune", "gpu", "/w");
  fireEvent.click(pull);
  expect(act_).toHaveBeenLastCalledWith("docker", "containers", "pull", "gpu", "/w");
  expect(container.querySelector(".plugin-empty")?.textContent).toBe("No volumes");
  const [pulling, waiting] = screen.getAllByRole("progressbar") as HTMLProgressElement[];
  expect(pulling?.getAttribute("aria-label")).toBe("Pulling");
  expect(pulling?.getAttribute("value")).toBe("40");
  expect(waiting?.hasAttribute("value")).toBe(false);
  // Only the one that cannot say how far sweeps: an empty track would read as 0 %.
  expect([pulling, waiting].map((p) => p?.parentElement?.dataset.busy)).toEqual([
    undefined,
    "true",
  ]);
  act_.mockRestore();
});

test("a plugin's Markdown has no HTML and opens only https links, as the app opens any", async () => {
  expect(pluginUrl(" https://a.dev/x ")).toBe("https://a.dev/x");
  for (const refused of ["http://a.dev", "javascript:alert(1)", "mailto:a@b.c", "/x", "data:x"])
    expect(pluginUrl(refused)).toBe("");
  const calls: [string, unknown][] = [];
  mockIPC((cmd, args) => {
    calls.push([cmd, args]);
  });
  const global = window as unknown as { isTauri?: boolean };
  global.isTauri = true;
  render(<PluginView place={place} />);
  shows({
    kind: "tree",
    nodes: [
      tree({
        kind: "markdown",
        text: "<b>raw</b> [docs](https://docs.example.com) [mail](mailto:a@b.c) www.example.com",
      }),
    ],
  });
  const md = document.querySelector(".markdown") as HTMLElement;
  expect(md.querySelector("b")).toBeNull();
  const links = [...md.querySelectorAll("a")].map((a) => a.getAttribute("href"));
  expect(links).toEqual(["https://docs.example.com"]);
  fireEvent.click(screen.getByRole("link", { name: "docs" }));
  await act(async () => {});
  expect(calls).toEqual([["open_url", { url: "https://docs.example.com", markdown: false }]]);
  // A middle click opens it too.
  const aux = new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 });
  screen.getByRole("link", { name: "docs" }).dispatchEvent(aux);
  await act(async () => {});
  expect(calls).toHaveLength(2);
  delete global.isTauri;
});

test("why a view shows nothing of its own, and why its action failed, are said in it", () => {
  render(<PluginView place={place} />);
  shows({ kind: "error", message: "Docker: its view is more than 16 nodes deep" });
  expect(screen.getByRole("alert").textContent).toBe("Docker: its view is more than 16 nodes deep");
  act(() =>
    useHive.setState({
      pluginViews: {
        [viewKey(place)]: { kind: "tree", nodes: [tree({ kind: "text", text: "t" })] },
      },
      pluginActionErrors: { "docker.containers": "Docker: permission denied" },
    }),
  );
  expect(screen.getByRole("alert").textContent).toBe("Docker: permission denied");
  expect(screen.getByText("t")).not.toBeNull();
  // A status item's content in a view (never sent so): its text.
  const item: StatusItem = { text: "3 up", icon: null, tooltip: null, state: null, command: null };
  shows({ kind: "status", item });
  expect(screen.getByText("3 up")).not.toBeNull();
});

test("a status item shows its text, colour and tooltip, and runs its command", () => {
  const run = spyOn(transport, "runPluginCommand");
  const running = { plugin: "docker", view: "running", host: null, worktree: null };
  const docker = pluginInfo("docker", "Docker", [{ id: "restart", label: "Restart" }], {
    status: [{ id: "running", side: "right" }],
  });
  const slots = { ...DEFAULT_LAYOUT.slots, "statusbar.right": ["docker.running"] };
  useHive.setState({
    plugins: { ...initialState.plugins, plugins: [docker] },
    layout: { ...DEFAULT_LAYOUT, slots },
  });
  const { container } = render(<StatusBar />);
  // Nothing until rendered.
  expect(container.querySelector(".plugin-status")).toBeNull();
  const item: StatusItem = {
    text: "2 up",
    icon: "box",
    tooltip: "2 of 3 running",
    state: "state.permission",
    command: "restart",
  };
  shows({ kind: "status", item }, running);
  const button = screen.getByRole("button", { name: "2 up" });
  expect(button.title).toBe("2 of 3 running");
  const dot = button.querySelector(".plugin-state") as HTMLElement;
  expect(dot.style.background).toBe("var(--state-permission)");
  fireEvent.click(button);
  expect(run).toHaveBeenCalledWith("docker", "restart", null, null);
  // No command: text only.
  shows({ kind: "status", item: { ...item, command: null, tooltip: null, state: null } }, running);
  expect(screen.queryByRole("button", { name: "2 up" })).toBeNull();
  const shown = container.querySelector("span.plugin-status") as HTMLElement;
  expect(shown.textContent).toBe("2 up");
  expect(shown.querySelector(".plugin-state")).toBeNull();
  // Icon only: its tooltip names it, as a button or an image.
  shows({ kind: "status", item: { ...item, text: "" } }, running);
  const iconOnly = screen.getByRole("button", { name: "2 of 3 running" });
  expect(iconOnly.querySelector(".plugin-status-text")).toBeNull();
  shows({ kind: "status", item: { ...item, text: "", command: null } }, running);
  expect(screen.getByRole("img", { name: "2 of 3 running" }).title).toBe("2 of 3 running");
  // Why it shows nothing: a mark, its tooltip saying it.
  shows({ kind: "error", message: "Docker crashed" }, running);
  expect(screen.getByRole("img", { name: "Docker crashed" }).title).toBe("Docker crashed");
  // A tree for a status item is no status item; nor is one of no plugin in use.
  shows({ kind: "tree", nodes: [] }, running);
  expect(container.querySelector(".plugin-status")).toBeNull();
  run.mockRestore();
  cleanup();
  render(<PluginStatusItem id="other.running" />);
  expect(document.querySelector(".plugin-status")).toBeNull();
});

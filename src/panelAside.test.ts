import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { rememberTerminal, undoClose } from "./closed";
import { follow, stopFollowing } from "./following";
import { goBack } from "./jumps";
import { goToMention } from "./notify";
import { savedLayout } from "./persist";
import { openPluginView, showViewTab } from "./pluginViews";
import type { PluginInfo, PresencePerson } from "./protocol";
import { showEdit } from "./provenance";
import { apply } from "./reduce";
import { goToAgent } from "./shortcuts";
import {
  activateTab,
  addTab,
  type HiveState,
  initialState,
  LEAST_ROOM,
  panelOpen,
  select,
  setOpenFile,
  setRightPanel,
  showPanelView,
  toggleSidebar,
  useHive,
} from "./store";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";

// 38.15: in a window with no room beside the side panel, its view is put aside for what the user
// shows, and comes back once there is room.

const [shop] = MOCK_REPOS;
const [main, login] = shop.worktrees as [(typeof shop.worktrees)[0], (typeof shop.worktrees)[0]];
const file = { worktree: login.path, path: "a.ts" };
const { sidebarWidth, panelWidth } = initialState;
const width = window.innerWidth;
const s = () => useHive.getState();

/** The window leaves the terminal area `px` beside both sides. */
const room = (px: number) => {
  window.innerWidth = sidebarWidth + panelWidth + px;
  window.dispatchEvent(new Event("resize"));
};
const reset = (more: Partial<HiveState> = {}) => {
  useHive.setState({
    ...initialState,
    projects: { [shop.id]: shop },
    selection: login.id,
    ...more,
  });
  room(LEAST_ROOM - 1);
};

beforeEach(() => {
  window.localStorage.clear();
  reset();
});
afterEach(() => {
  window.innerWidth = width;
  useHive.setState(initialState, true);
  window.localStorage.clear();
});

const agent = { id: "a", terminal: 1, project: shop.id, worktree: login.id, cwd: login.path };
const tab = { id: 1, cwd: login.path };
const docker = {
  id: "docker",
  enabled: true,
  usable: true,
  stopped: null,
  withdrawn: null,
  commands: [],
  status: [],
  views: [
    { id: "logs", label: "Logs", place: "tab" },
    { id: "containers", label: "Containers", place: "panel" },
  ],
} as unknown as PluginInfo;
const logs = { host: null, worktree: login.path, plugin: "docker", view: "logs" };
const plugins = { ...initialState.plugins, plugins: [docker] };

/** Every way the user shows something in the terminal area. */
const SHOWS: [string, Partial<HiveState>, () => void][] = [
  ["a tab", { tabs: [tab] }, () => activateTab(tab)],
  ["a file", {}, () => setOpenFile(file)],
  ["a new terminal", {}, () => addTab(9, login.path)],
  ["an agent", { tabs: [tab], agents: { a: agent } }, () => goToAgent(agent)],
  [
    "a file just created",
    {},
    () => apply({ type: "file_created", worktree: login.path, path: "new.ts" }),
  ],
  ["a plugin's tab opened", { plugins }, () => openPluginView("docker", "logs")],
  ["a plugin's tab", { plugins, viewTabs: [logs] }, () => showViewTab(logs)],
  ["a mention's comment", {}, () => goToMention(null, login.id, "a.ts", 3)],
];

for (const [what, state, show] of SHOWS) {
  test(`${what} puts the view aside where there is no room, and only there`, () => {
    reset(state);
    show();
    expect(panelOpen(s())).toBe(false);
    // It is no choice of the user's: not saved, so the next run has it open.
    expect(s().rightPanel).toBe("files");
    expect(savedLayout().rightPanel).toBe("files");
    // More room brings it back as it was.
    room(LEAST_ROOM);
    expect(panelOpen(s())).toBe(true);
    reset(state);
    room(LEAST_ROOM);
    show();
    expect(panelOpen(s())).toBe(true);
    // The sidebar hidden, its width is the terminals'.
    reset({ ...state, sidebarShown: false });
    show();
    expect(panelOpen(s())).toBe(true);
  });
}

test("Undo of a closed tab, and going back after a jump, put it aside too", () => {
  const undo = spyOn(transport, "undoClose").mockResolvedValue();
  reset({ tabs: [tab] });
  rememberTerminal(1);
  useHive.setState((now) => ({
    tabs: [],
    closed: now.closed.map((c) => ({ ...c, offered: true })),
  }));
  expect(panelOpen(s())).toBe(true);
  undoClose();
  expect([s().activeTab, panelOpen(s())]).toEqual([1, false]);
  undo.mockRestore();

  const other = { id: 2, cwd: main.path };
  reset({ tabs: [tab, other], activeTab: 2, selection: main.id, agents: { a: agent } });
  goToAgent(agent);
  showPanelView("comments");
  goBack();
  expect([s().activeTab, panelOpen(s())]).toEqual([2, false]);
  // Back to a place that shows nothing: nothing needs the room.
  reset({ tabs: [tab], activeTab: null, selection: main.id, agents: { a: agent } });
  goToAgent(agent);
  showPanelView("comments");
  goBack();
  expect([s().selection, panelOpen(s())]).toEqual([main.id, true]);
});

test("a mention's file shows, its Comments behind it for when there is room", () => {
  goToMention(null, login.id, "a.ts", 3);
  expect(s()).toMatchObject({ fileShown: true, panelView: "comments", panelAside: true });
});

test("what the user did not show, or what shows nothing, leaves the view", () => {
  setOpenFile(null);
  addTab(10, login.path, undefined, false);
  select(main.id);
  goToAgent(agent);
  expect(panelOpen(s())).toBe(true);
});

test("the user's own choice ends it: opened, it stays; closed, more room brings nothing back", () => {
  const aside = () => {
    reset();
    setOpenFile(file);
    expect(s().panelAside).toBe(true);
  };
  const opens: (() => void)[] = [
    () => setRightPanel("files"),
    () => showPanelView("comments"),
    () => openPluginView("docker", "containers"),
    () => useHive.setState(showEdit(s(), { session: "x" } as never, "a.ts")),
  ];
  for (const open of opens) {
    aside();
    useHive.setState({ plugins });
    open();
    expect(panelOpen(s())).toBe(true);
  }
  setRightPanel(null);
  room(LEAST_ROOM);
  expect([s().rightPanel, panelOpen(s())]).toEqual([null, false]);
  expect(savedLayout().rightPanel).toBeNull();
  // Closed already, nothing is put aside.
  room(0);
  setOpenFile(file);
  expect(s().panelAside).toBe(false);
  // The sidebar's width is room too.
  aside();
  toggleSidebar();
  expect(panelOpen(s())).toBe(true);
});

test("following a person puts nothing aside: the moves are theirs", () => {
  const bob = {
    name: "bob",
    app: "a1",
    worktree: login.path,
    tab: { kind: "file", path: "a.ts" },
    line: null,
  } as unknown as PresencePerson;
  useHive.setState({ presence: [bob], tabs: [tab] });
  follow(bob);
  expect([s().openFile?.path, panelOpen(s())]).toEqual(["a.ts", true]);
  follow({ ...bob, tab: { kind: "terminal" } } as PresencePerson);
  expect([s().activeTab, panelOpen(s())]).toEqual([1, true]);
  // The user's own move after it does.
  stopFollowing();
  activateTab(tab);
  expect(panelOpen(s())).toBe(false);
});

import { afterAll, afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, render, screen } from "@testing-library/react";
import { asMac } from "../test/mac";
import { pluginInfo } from "../test/plugins";
import { detachAfterAll } from "../test/transport";
import { onMessage } from "./connect";
import { enterSpace, goBack } from "./jumps";
import { goToClicked } from "./notify";
import { openPluginView } from "./pluginViews";
import type { AgentState, AgentStatus, Alert, HostMessage, Project, Space } from "./protocol";
import { apply } from "./reduce";
import { TerminalArea } from "./shell/TerminalArea";
import { goToAgent, installShortcuts, nextPending, shortcut } from "./shortcuts";
import {
  activateTab,
  addTab,
  focusPane,
  initialState,
  keepFile,
  pendingAgents,
  removeTab,
  select,
  setOpenFile,
  setSplit,
  showHost,
  unsplit,
  useHive,
} from "./store";
import { fileKey, shownPane } from "./tabs";
import { transport } from "./transport";
import { agentStatus, MOCK_REPOS } from "./transport/mock";

// 36.14: F8 goes by urgency, then by the longest wait, and one key returns to where the user was
// before a run of jumps.

detachAfterAll();

const [shop, api] = MOCK_REPOS;
const [main, fixLogin, checkout] = shop.worktrees as [
  Project["worktrees"][0],
  Project["worktrees"][0],
  Project["worktrees"][0],
];
const s = () => useHive.getState();
const NO_ENV = { git_name: null, git_email: null, gh_account: null, claude_account: null };
const space = (id: string, projects: string[]): Space => ({ id, name: id, projects, env: NO_ENV });
const HOME = space("home", [shop.id]);
const WORK = space("work", [api.id]);
const to = (current: string) => apply({ type: "spaces", spaces: [HOME, WORK], current });

const ask = spyOn(transport, "selectSpace");
beforeEach(() => {
  useHive.setState(initialState, true);
  ask.mockReset().mockResolvedValue();
  apply({ type: "projects", projects: [shop, api] });
  to("home");
});
afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});
afterAll(() => ask.mockRestore());

/** Agent `id`'s state, begun at `since`: one that needs the user alerts, as the service says. */
const state = (id: string, is: AgentState, since = 0, extra: Partial<AgentStatus> = {}) => {
  const { alert: _, ...status } = agentStatus(is, null, since);
  const calls: Alert = is === "waiting_you" ? "waiting" : "action";
  const alert = status.pending ? calls : null;
  apply({ type: "agent_state", id, ...status, alert, subagents: [], ...extra });
};
/** The user looked at `id`, which only waits for them: it is seen, so no longer pending. */
const seen = (id: string, since = 0) =>
  state(id, "waiting_you", since, { pending: false, alert: null });
/** Agent `id` in a terminal of `worktree`, its tab open. */
const agent = (id: string, terminal: number, worktree: string, is: AgentState, since = 0) => {
  const project = worktree.startsWith(api.path) ? api.id : shop.id;
  apply({ type: "agent_detected", channel: terminal, id, project, worktree, cwd: worktree });
  addTab(terminal, worktree);
  state(id, is, since);
};
const at = () => [s().selection, shownPane(s())];
const jump = () => {
  nextPending();
  return s().selection;
};

test("the most urgent agent comes first, then the one waiting longest, then the tree's order", () => {
  agent("done-late", 1, main.id, "waiting_you", 300);
  agent("plan", 2, main.id, "waiting_plan", 900);
  agent("done-b", 3, checkout.id, "waiting_you", 100);
  agent("done-a", 4, fixLogin.id, "waiting_you", 100);
  agent("ask-late", 5, checkout.id, "waiting_permission", 800);
  agent("ask", 6, api.id, "waiting_permission", 700);
  agent("failed", 7, main.id, "error", 50);
  agent("works", 8, main.id, "working", 1);
  const order = () => pendingAgents(s()).map((a) => a.id);
  expect(order()).toEqual(["ask", "ask-late", "plan", "failed", "done-a", "done-b", "done-late"]);
  // Kept pending while idle (36.9): among those that wait for the user, by its wait.
  state("works", "idle", 200, { pending: true, kept: true });
  expect(order().slice(4)).toEqual(["done-a", "done-b", "works", "done-late"]);
  // Put off: it leaves the list.
  state("ask", "waiting_permission", 700, { pending: false, remind_at: 9 });
  expect(order()[0]).toBe("ask-late");
});

test("the waits are the service's, so a reloaded page has the same order", () => {
  const messages = () => {
    agent("b", 2, main.id, "waiting_you", 200);
    agent("a", 1, fixLogin.id, "waiting_you", 100);
  };
  messages();
  expect(pendingAgents(s()).map((a) => a.id)).toEqual(["a", "b"]);
  // A new page: an empty store, and the service's messages again, whenever it is.
  useHive.setState(initialState, true);
  apply({ type: "projects", projects: [shop, api] });
  messages();
  expect(pendingAgents(s()).map((a) => a.id)).toEqual(["a", "b"]);
});

test("another question in the same state restarts its wait, as the bell's row says it", () => {
  const asks = (id: string, asks: string, asks_since_ms: number, alert: { alert?: null } = {}) =>
    state(id, "waiting_permission", 100, { asks, asks_since_ms, ...alert });
  agent("a", 1, main.id, "waiting_permission", 100);
  agent("b", 2, fixLogin.id, "waiting_permission", 100);
  agent("c", 3, checkout.id, "waiting_permission", 250);
  asks("a", "make", 200);
  asks("b", "ls", 300);
  // c's question has no text: it waits since its state began.
  const order = () => pendingAgents(s()).map((a) => a.id);
  expect(order()).toEqual(["a", "c", "b"]);
  select(null);
  activateTab({ id: 9, cwd: main.path });
  expect(jump()).toBe("a");
  // a's next dialog opens in the same state, with no alert, once the user is at c.
  expect(jump()).toBe("c");
  asks("a", "rm x", 400, { alert: null });
  expect(order()).toEqual(["c", "b", "a"]);
  // The round goes on, then the next one follows the new waits.
  expect([jump(), jump(), jump(), jump()]).toEqual(["b", "c", "b", "a"]);
});

test("F8 visits every pending agent once before any again, though looking at one ends its wait", () => {
  agent("ask", 1, main.id, "waiting_permission");
  agent("one", 2, main.id, "waiting_you", 1);
  agent("two", 3, fixLogin.id, "waiting_you", 2);
  agent("three", 4, checkout.id, "waiting_you", 3);
  select(checkout.id);
  activateTab({ id: 9, cwd: checkout.path });
  const visited: (string | null)[] = [];
  for (let i = 0; i < 4; i++) {
    const id = jump();
    visited.push(id);
    // The dialog stays pending in view; the others are seen.
    if (id !== "ask") seen(id as string);
  }
  expect(visited).toEqual(["ask", "one", "two", "three"]);
  // Only the dialog is left.
  expect([jump(), jump()]).toEqual(["ask", "ask"]);
});

test("a more urgent agent that arrives meanwhile is next, then the ones not visited yet", () => {
  agent("ask", 1, main.id, "waiting_permission", 1);
  agent("fail", 2, main.id, "error", 1);
  agent("done", 3, fixLogin.id, "waiting_you", 1);
  agent("late", 4, checkout.id, "working");
  select(checkout.id);
  expect([jump(), jump()]).toEqual(["ask", "fail"]);
  state("late", "waiting_permission", 9);
  expect([jump(), jump()]).toEqual(["late", "done"]);
  // Every one visited: a new round, in the order again.
  expect([jump(), jump(), jump(), jump(), jump()]).toEqual(["ask", "late", "fail", "done", "ask"]);
  // Visited, then answered and asking again: a new wait, visited again before the others.
  expect(jump()).toBe("late");
  state("ask", "working", 10);
  state("ask", "waiting_permission", 11);
  expect([jump(), jump(), jump()]).toEqual(["ask", "fail", "done"]);
});

test("what the agent in view asked while the user was there is no new wait", () => {
  agent("ask", 1, main.id, "waiting_permission", 1);
  agent("one", 2, main.id, "waiting_you", 1);
  agent("two", 3, fixLogin.id, "waiting_you", 2);
  select(checkout.id);
  expect(jump()).toBe("ask");
  state("ask", "working", 10);
  state("ask", "waiting_permission", 11);
  expect([jump(), jump()]).toEqual(["one", "two"]);
});

test("F8 leaves the agent shown; under a file, its terminal is not shown, so it may be next", () => {
  agent("done", 2, fixLogin.id, "waiting_you", 1);
  agent("ask", 1, main.id, "waiting_permission", 1);
  // The terminal of "ask" shows (the last opened).
  expect(jump()).toBe("done");
  activateTab({ id: 1, cwd: main.path });
  setOpenFile({ worktree: main.path, path: "a.ts" });
  expect(jump()).toBe("ask");
  expect(s().fileShown).toBe(false);
  // Selected itself too, and the file opened over it.
  setOpenFile({ worktree: main.path, path: "a.ts" });
  expect(s().selection).toBe("ask");
  expect(jump()).toBe("ask");
  expect(s().fileShown).toBe(false);
  // The only one pending: it stays.
  seen("done", 1);
  expect(jump()).toBe("ask");
});

test("going back returns to the tab, the place and the selection before the first jump, once", () => {
  agent("ask", 1, api.id, "waiting_permission");
  agent("fail", 2, checkout.id, "error");
  addTab(7, fixLogin.path);
  addTab(8, fixLogin.path);
  activateTab({ id: 7, cwd: fixLogin.path });
  // Nothing jumped yet: nowhere to go back to.
  const before = s();
  goBack();
  expect(s()).toBe(before);
  const was = at();
  expect(was).toEqual([fixLogin.id, 7]);
  expect([jump(), jump()]).toEqual(["ask", "fail"]);
  goBack();
  expect(at()).toEqual(was);
  expect(s().fileShown).toBe(false);
  const back = s();
  goBack();
  expect(s()).toBe(back);
});

test("the bell's, the palette's and a notification's jump count too, and an agent row selected stays", () => {
  agent("here", 1, main.id, "working");
  agent("there", 2, checkout.id, "waiting_you");
  agent("ask", 3, fixLogin.id, "waiting_permission");
  select("here");
  activateTab({ id: 1, cwd: main.path });
  useHive.setState({ selection: "here" });
  goToAgent(s().agents.there as never);
  goToClicked("ask");
  goBack();
  expect(at()).toEqual(["here", 1]);
});

test("a project selected, or nothing, is a place to go back to", () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  select(api.id);
  jump();
  goBack();
  expect(at()).toEqual([api.id, null]);
  useHive.setState({ selection: null, activeTab: null });
  jump();
  goBack();
  expect(s().selection).toBeNull();
});

test("going back shows a file again, beside its pair, and a plugin's tab", () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  const a = { worktree: fixLogin.path, path: "a.ts" };
  const b = { worktree: fixLogin.path, path: "b.ts" };
  addTab(7, fixLogin.path);
  setOpenFile(b);
  keepFile(b);
  setOpenFile(a, true);
  keepFile(a);
  setSplit({ left: 7, right: fileKey(a) });
  jump();
  expect(at()).toEqual(["ask", 1]);
  goBack();
  expect(at()).toEqual([fixLogin.id, fileKey(a)]);
  // The terminal beside it is the shown worktree's, not the agent's.
  expect(s()).toMatchObject({ activeTab: 7, editing: true });

  const views = [{ id: "board", label: "Board", icon: "box", place: "tab" as const }];
  const plugins = [pluginInfo("kit", "Kit", [], { views })];
  useHive.setState({ plugins: { ...s().plugins, plugins } });
  openPluginView("kit", "board");
  const shown = shownPane(s());
  expect(shown).toBe(`view:${fixLogin.path}\nkit.board`);
  jump();
  expect(shownPane(s())).toBe(1);
  goBack();
  expect(shownPane(s())).toBe(shown);
});

test("the tab closed meanwhile: its worktree shows, else its project, else nothing moves", () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  addTab(7, fixLogin.path);
  addTab(8, fixLogin.path);
  jump();
  removeTab(8);
  goBack();
  expect(at()).toEqual([fixLogin.id, 7]);
  // The worktree removed too.
  jump();
  removeTab(7);
  const left = { ...shop, worktrees: shop.worktrees.filter((w) => w !== fixLogin) };
  apply({ type: "projects", projects: [left, api] });
  goBack();
  expect(s().selection).toBe(shop.id);
  // Its project too: the agent stays shown.
  select(api.id);
  jump();
  apply({ type: "projects", projects: [left] });
  goBack();
  expect(at()).toEqual(["ask", 1]);
  goBack();
  expect(at()).toEqual(["ask", 1]);
});

test("an agent that ended meanwhile: its terminal shows, in its worktree", () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  agent("here", 2, fixLogin.id, "working");
  useHive.setState({ selection: "here" });
  jump();
  apply({ type: "agent_removed", channel: 2, id: "here" });
  goBack();
  expect(at()).toEqual([fixLogin.id, 2]);
});

test("a move by hand ends the run: the next jump starts from there", () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  agent("fail", 2, main.id, "error");
  addTab(7, fixLogin.path);
  addTab(8, api.path);
  const moves = [
    () => activateTab({ id: 8, cwd: api.path }),
    () => select(api.id),
    () => setOpenFile({ worktree: checkout.path, path: "a.ts" }),
    () => to("work"),
  ];
  for (const move of moves) {
    activateTab({ id: 7, cwd: fixLogin.path });
    expect(jump()).toBe("ask");
    move();
    const moved = at();
    goBack();
    expect(at()).toEqual(moved);
  }
  // From there on, the round starts again too, with the most urgent.
  to("home");
  activateTab({ id: 7, cwd: fixLogin.path });
  expect(jump()).toBe("ask");
  activateTab({ id: 8, cwd: api.path });
  expect(jump()).toBe("ask");
  goBack();
  expect(at()).toEqual([api.id, 8]);
});

test("what the service changes, a closed tab, and the panes shown do not end the run", () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  addTab(3, checkout.path);
  setSplit({ left: 1, right: 3 });
  addTab(7, fixLogin.path);
  jump();
  // The other pane of the pair shown, the agent's own terminal clicked, its session cleared.
  focusPane(3);
  activateTab({ id: 1, cwd: checkout.path });
  apply({ type: "agent_removed", channel: 1, id: "ask" });
  apply({
    type: "agent_detected",
    channel: 1,
    id: "next",
    project: shop.id,
    worktree: checkout.id,
    cwd: null,
  });
  // The agent's terminal closed: another shows in its place.
  removeTab(1);
  expect(shownPane(s())).toBe(3);
  // The worktree shown removed.
  const left = { ...shop, worktrees: shop.worktrees.filter((w) => w !== checkout) };
  apply({ type: "projects", projects: [left, api] });
  goBack();
  expect(at()).toEqual([fixLogin.id, 7]);
});

test("back to another space asks the service for it, and each keeps its place", () => {
  agent("ask", 1, api.id, "waiting_permission");
  addTab(7, fixLogin.path);
  jump();
  expect(ask.mock.calls).toEqual([["work"]]);
  to("work");
  expect(s().selection).toBe("ask");
  goBack();
  expect(ask.mock.calls).toEqual([["work"], ["home"]]);
  to("home");
  expect(at()).toEqual([fixLogin.id, 7]);
  expect(s().spacePlaces).toMatchObject({ work: { place: "ask" } });
});

test("a terminal outside every project is gone back to in the space it was shown in", () => {
  agent("ask", 1, api.id, "waiting_permission");
  addTab(7, "/outside");
  jump();
  to("work");
  goBack();
  expect(ask.mock.calls).toEqual([["work"], ["home"]]);
  to("home");
  expect(shownPane(s())).toBe(7);
});

test("back before the service answered the jump's space: it is asked again, and no answer moves", () => {
  agent("ask", 1, api.id, "waiting_permission");
  addTab(7, fixLogin.path);
  jump();
  goBack();
  // Both are on their way, in this order.
  expect(ask.mock.calls).toEqual([["work"], ["home"]]);
  to("work");
  expect(at()).toEqual([fixLogin.id, 7]);
  to("home");
  expect(at()).toEqual([fixLogin.id, 7]);
  expect(s().spacePlaces.home).toEqual({ place: fixLogin.id, project: shop.id });
  // A space the user picks afterwards shows as always.
  to("work");
  expect(s().selection).toBe(api.id);
});

test("three spaces asked for before any answer: none of the answers moves the selection", () => {
  agent("ask", 1, api.id, "waiting_permission", 1);
  agent("also", 2, api.worktrees[1]?.id as string, "error");
  addTab(7, fixLogin.path);
  jump();
  goBack();
  jump();
  expect(ask.mock.calls).toEqual([["work"], ["home"], ["work"]]);
  for (const [current, left] of [
    ["work", ["home", "work"]],
    ["home", ["work"]],
    ["work", []],
  ] as const) {
    to(current);
    expect(at()).toEqual(["ask", 1]);
    expect(s().spaceAsked.map((a) => a.id)).toEqual([...left]);
  }
  // Each refusal answers the oldest one too.
  goBack();
  jump();
  apply({ type: "space_failed", message: "no space" });
  expect(s().spaceAsked.map((a) => a.id)).toEqual(["work"]);
});

test("two quick jumps between spaces keep the run, and the way back", () => {
  agent("ask", 1, api.id, "waiting_permission");
  agent("fail", 2, checkout.id, "error");
  addTab(7, fixLogin.path);
  expect([jump(), jump()]).toEqual(["ask", "fail"]);
  expect(ask.mock.calls).toEqual([["work"], ["home"]]);
  to("work");
  to("home");
  expect(s().selection).toBe("fail");
  goBack();
  expect(at()).toEqual([fixLogin.id, 7]);
});

test("spaces picked by hand one after the other each show their own place, and keep it", () => {
  addTab(7, fixLogin.path);
  to("work");
  select(api.worktrees[1]?.id as string);
  to("home");
  enterSpace("work", false);
  enterSpace("home", false);
  // The one already asked for is not asked again.
  enterSpace("home", false);
  expect(ask.mock.calls).toEqual([["work"], ["home"]]);
  to("work");
  expect(s().selection).toBe(api.worktrees[1]?.id as string);
  to("home");
  expect(at()).toEqual([fixLogin.id, 7]);
  expect(s().spacePlaces.work?.place).toBe(api.worktrees[1]?.id as string);
});

test("a space refused, or a link lost, is no longer awaited", () => {
  agent("ask", 1, api.id, "waiting_permission");
  addTab(7, fixLogin.path);
  jump();
  apply({ type: "space_failed", message: "no space" });
  expect(s().spaceAsked).toEqual([]);
  // Asked for again by the next jump.
  jump();
  expect(ask.mock.calls).toEqual([["work"], ["work"]]);
  expect(s().spaceAsked).toEqual([{ id: "work", moved: true }]);
  apply({ type: "disconnected", reason: "gone", bundled: false });
  expect(s().spaceAsked).toEqual([]);
});

const HOST = "gpu-box";
const remote = (m: object) => onMessage({ ...m, host: HOST } as HostMessage);
/** A remote host with one project, and agent `r` asking there in terminal 40. */
function linked() {
  onMessage({ type: "host_link", host: HOST, state: "connected" } as HostMessage);
  const there = { ...main, id: "/m", path: "/m", name: "main" };
  const models = { ...shop, id: "/m", path: "/m", name: "models", worktrees: [there] };
  remote({ type: "spaces", spaces: [space("t", ["/m"])], current: "t" });
  remote({ type: "projects", projects: [models] });
  addTab(40, "/m", HOST);
  const place = { project: "/m", worktree: "/m", cwd: "/m" };
  remote({ type: "agent_detected", channel: 40, id: "r", ...place });
  const status = agentStatus("waiting_permission", null, 5);
  remote({ type: "agent_state", id: "r", ...status, subagents: [] });
}

test("back from another host's agent shows this Mac's place; and back to a host's, that host's", () => {
  linked();
  agent("ask", 1, checkout.id, "waiting_you");
  addTab(7, fixLogin.path);
  expect(jump()).toBe("gpu-box r");
  expect(s().host).toBe(HOST);
  goBack();
  expect(s().host).toBeNull();
  expect(at()).toEqual([fixLogin.id, 7]);
  // The host removed while its agent shows: this Mac's spaces show, and the way back stays.
  expect(jump()).toBe("gpu-box r");
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
  expect(s().host).toBeNull();
  goBack();
  expect(at()).toEqual([fixLogin.id, 7]);
  linked();
  // The other way: from the remote's place.
  showHost(HOST);
  select("/m");
  goToAgent(s().stash[""]?.agents.ask as never);
  expect(s().host).toBeNull();
  goBack();
  expect(s().host).toBe(HOST);
  expect(at()).toEqual(["/m", 40]);
  // The host removed meanwhile: nothing moves.
  goToAgent(s().stash[""]?.agents.ask as never);
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
  goBack();
  expect(s().host).toBeNull();
  expect(at()).toEqual(["ask", 1]);
});

test("the way back stays when the host of an agent shown without its tab is removed", () => {
  linked();
  addTab(7, fixLogin.path);
  useHive.setState((x) => ({ tabs: x.tabs.filter((t) => t.id !== 40) }));
  expect(jump()).toBe("gpu-box r");
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
  expect(s().host).toBeNull();
  expect(s().jumps).not.toBeNull();
  goBack();
  expect(at()).toEqual([fixLogin.id, 7]);
});

test("a remote's space asked for is forgotten with its link", () => {
  linked();
  showHost(HOST);
  useHive.setState({ spaceAsked: [{ id: "u", moved: true }] });
  onMessage({ type: "host_link", host: HOST, state: "reconnecting", reason: "x", retry_secs: 1 });
  expect(s().spaceAsked).toEqual([]);
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
});

test("a space that could not be asked for is not awaited, on the host it was asked of", async () => {
  linked();
  remote({ type: "spaces", spaces: [space("t", ["/m"]), space("u", [])], current: "t" });
  showHost(HOST);
  const sent = Promise.withResolvers<void>();
  ask.mockReturnValueOnce(sent.promise);
  enterSpace("u", false);
  enterSpace("t", false);
  // Another host shows when it fails, and awaits a space of its own.
  showHost(null);
  enterSpace("work", false);
  sent.reject(new Error("not connected"));
  await settle();
  expect(s().spaceAsked.map((a) => a.id)).toEqual(["work"]);
  // Only that request: the later one is still awaited.
  showHost(HOST);
  expect(s().spaceAsked.map((a) => a.id)).toEqual(["t"]);
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
});

test("a space asked for while the link is down can be picked again after it is back", async () => {
  linked();
  remote({ type: "spaces", spaces: [space("t", ["/m"]), space("u", [])], current: "t" });
  showHost(HOST);
  const down = { host: HOST, state: "reconnecting", reason: "x", retry_secs: 1 } as const;
  onMessage({ type: "host_link", ...down });
  ask.mockRejectedValueOnce(new Error("not connected"));
  enterSpace("u", false);
  await settle();
  expect(s().spaceAsked).toEqual([]);
  // One the app took, that no service answers: the new link forgets it, whichever host shows.
  for (const shown of [HOST, null]) {
    showHost(HOST);
    onMessage({ type: "host_link", ...down });
    enterSpace("u", false);
    showHost(shown);
    onMessage({ type: "host_link", host: HOST, state: "connected" } as HostMessage);
    showHost(HOST);
    expect(s().spaceAsked).toEqual([]);
  }
  ask.mockClear();
  enterSpace("u", false);
  expect(ask.mock.calls).toEqual([["u"]]);
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
});

test("a new link forgets the spaces asked for and the silences of its own host alone", () => {
  linked();
  const until = { until_ms: 5, except_actions: true };
  apply({ type: "silences", spaces: { home: until } });
  enterSpace("work", false);
  remote({ type: "silences", spaces: { t: until } });
  showHost(HOST);
  expect(s().silences).toEqual({ t: until });
  useHive.setState({ spaceAsked: [{ id: "u", moved: true }] });
  onMessage({ type: "host_link", host: HOST, state: "reconnecting", reason: "x", retry_secs: 1 });
  onMessage({ type: "host_link", host: HOST, state: "connected" } as HostMessage);
  expect([s().silences, s().spaceAsked]).toEqual([{}, []]);
  showHost(null);
  expect(s().silences).toEqual({ home: until });
  expect(s().spaceAsked.map((a) => a.id)).toEqual(["work"]);
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
});

test("a silence set or refused while a space is awaited leaves the space's answer to come", () => {
  agent("ask", 1, api.id, "waiting_permission");
  addTab(7, fixLogin.path);
  jump();
  const silence = { until_ms: null, except_actions: true };
  useHive.setState({ silencing: { id: "home", silence } });
  apply({ type: "silences", spaces: { home: silence } });
  expect(s().spaceAsked).toEqual([{ id: "work", moved: true }]);
  // Its answer keeps where the jump went; the silence refused after it is no answer to a space.
  to("work");
  apply({ type: "space_failed", message: "That space is no longer there" });
  enterSpace("home", false);
  expect([s().selection, s().spaceAsked.map((a) => a.id)]).toEqual(["ask", ["home"]]);
});

test("a space the user's role may not show is not awaited; another refusal changes nothing", () => {
  enterSpace("work", false);
  apply({ type: "not_allowed", request: "save_file" });
  expect(s().spaceAsked).toHaveLength(1);
  apply({ type: "not_allowed", request: "select_space" });
  expect(s().spaceAsked).toEqual([]);
  // Its toast still shows: a second refusal adds none, and is an answer all the same.
  enterSpace("work", false);
  apply({ type: "not_allowed", request: "select_space" });
  expect(s().spaceAsked).toEqual([]);
  expect(s().notices).toHaveLength(2);
});

test("another host picked by hand ends the run, though a file was beside the terminal", () => {
  linked();
  agent("ask", 1, checkout.id, "waiting_permission");
  const file = { worktree: checkout.path, path: "a.ts" };
  setOpenFile(file, true);
  keepFile(file);
  setSplit({ left: 1, right: fileKey(file) });
  addTab(7, fixLogin.path);
  goToAgent(s().agents.ask as never);
  expect(s().jumps).not.toBeNull();
  showHost(HOST);
  expect(s().jumps).toBeNull();
  onMessage({ type: "host_link", host: HOST, state: "removed" } as HostMessage);
});

test("separating the pair shown is no move: the way back stays", () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  addTab(3, checkout.path);
  setSplit({ left: 1, right: 3 });
  addTab(7, fixLogin.path);
  jump();
  unsplit(3);
  expect(shownPane(s())).toBe(1);
  goBack();
  expect(at()).toEqual([fixLogin.id, 7]);
});

const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

test("the focus returns to where it was, or to the file shown", async () => {
  agent("ask", 1, checkout.id, "waiting_permission");
  render(
    <>
      <input aria-label="Filter" />
      <TerminalArea />
    </>,
  );
  const a = { worktree: fixLogin.path, path: "a.ts" };
  act(() => {
    select(fixLogin.id);
    setOpenFile(a, true);
    const text = { content: "x\n", base: null, version: "v1", binary: false, too_large: false };
    apply({ type: "file", ...a, ...text, error: null });
  });
  const editor = () => document.querySelector<HTMLElement>(".cm-content");
  editor()?.focus();
  act(nextPending);
  expect(editor()).toBeNull();
  act(goBack);
  await settle();
  expect(editor()).not.toBeNull();
  expect(document.activeElement).toBe(editor());
  // A field still there takes it back itself.
  const field = screen.getByRole("textbox", { name: "Filter" });
  field.focus();
  act(nextPending);
  field.blur();
  act(goBack);
  await settle();
  expect(document.activeElement).toBe(field);
});

test("⇧⌘R on macOS, Ctrl+Shift+R elsewhere, goes back, from any field; Shift+F8 is no key", () => {
  const key = (init: KeyboardEventInit) => shortcut(new KeyboardEvent("keydown", init));
  expect(key({ key: "R", ctrlKey: true, shiftKey: true })).toBe(goBack);
  expect(key({ key: "r", metaKey: true, shiftKey: true })).toBeNull();
  expect(key({ key: "r", ctrlKey: true })).toBeNull();
  expect(key({ key: "F8", shiftKey: true })).toBeNull();
  const stop = installShortcuts();
  render(<div className="cm-editor" contentEditable="true" data-testid="editor" />);
  agent("ask", 1, checkout.id, "waiting_permission");
  addTab(7, fixLogin.path);
  const press = (init: KeyboardEventInit) => {
    const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
    act(() => {
      screen.getByTestId("editor").dispatchEvent(event);
    });
    return event.defaultPrevented;
  };
  expect(press({ key: "F8" })).toBe(true);
  expect(s().selection).toBe("ask");
  expect(press({ key: "R", ctrlKey: true, shiftKey: true })).toBe(true);
  expect(at()).toEqual([fixLogin.id, 7]);
  stop();
  asMac();
  expect(key({ key: "r", metaKey: true, shiftKey: true })).toBe(goBack);
  expect(key({ key: "R", ctrlKey: true, shiftKey: true })).toBeNull();
});

test("in a window with no room beside the side panel, a jump closes its view, unless there is no tab to show (38.15)", () => {
  const width = window.innerWidth;
  agent("ask", 1, checkout.id, "waiting_permission");
  window.innerWidth = 640;
  try {
    useHive.setState({ rightPanel: "files" });
    jump();
    expect([s().selection, s().rightPanel]).toEqual(["ask", null]);
    useHive.setState({ rightPanel: "files", tabs: [] });
    goToAgent(s().agents.ask as never);
    expect(s().rightPanel).toBe("files");
  } finally {
    window.innerWidth = width;
  }
});

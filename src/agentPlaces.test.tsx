import { afterEach, beforeEach, expect, jest, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { asMac } from "../test/mac";
import { stubStorage } from "../test/storage";
import { detachAfterAll } from "../test/transport";
import { App } from "./App";
import {
  agentIn,
  followPlaced,
  placeCommands,
  placeOf,
  putHere,
  putInPlace,
  RECENT_LIMIT,
  recentAgents,
  VISIT_MS,
} from "./agentPlaces";
import { onMessage } from "./connect";
import { goBack } from "./jumps";
import { commandChords } from "./keymap";
import { saveAgentPlaces, savedAgentPlaces, VISITS_LIMIT } from "./persist";
import type { HostMessage, Project, Space } from "./protocol";
import { apply } from "./reduce";
import { paletteCommands, recentItems } from "./shell/Palette";
import { goToPlace, installShortcuts, nextPending, shortcut } from "./shortcuts";
import {
  activateTab,
  addTab,
  DEFAULT_SETTINGS,
  initialState,
  openModal,
  removeTab,
  select,
  setFocused,
  setOpenFile,
  useHive,
} from "./store";
import { shownPane } from "./tabs";
import { transport } from "./transport";
import { agentStatus, MOCK_REPOS } from "./transport/mock";

// 36.16: a switcher of the agents last visited, and nine numbered places to put agents in.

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

const ask = spyOn(transport, "selectSpace");
beforeEach(() => {
  jest.useFakeTimers();
  useHive.setState(initialState, true);
  localStorage.clear();
  ask.mockReset().mockResolvedValue();
  apply({ type: "projects", projects: [shop, api] });
  apply({ type: "spaces", spaces: [HOME, WORK], current: "home" });
  setFocused(true);
});
afterEach(() => {
  jest.useRealTimers();
  cleanup();
  useHive.setState(initialState, true);
  localStorage.clear();
});

const detected = (id: string, terminal: number, worktree: string) => {
  const project = worktree.startsWith(api.path) ? api.id : shop.id;
  apply({ type: "agent_detected", channel: terminal, id, project, worktree, cwd: worktree });
};
const removed = (id: string, channel: number) => apply({ type: "agent_removed", channel, id });
/** Agent `id`, named "<id> agent", in terminal `terminal` of `worktree`, its tab open and shown. */
const agent = (id: string, terminal: number, worktree: string = main.id) => {
  detected(id, terminal, worktree);
  apply({ type: "agent_title", channel: terminal, id, title: `${id} agent` });
  addTab(terminal, worktree);
};
/** The user shows terminal `id`, for `ms`. */
const look = (id: number, ms = VISIT_MS) => {
  activateTab(s().tabs.find((t) => t.id === id) as never);
  jest.advanceTimersByTime(ms);
};
const recent = () => recentAgents(s()).map((a) => a.id);
const place = (n: number) => agentIn(s(), n)?.id;
const toast = () => s().notices.at(-1)?.text;

test("the switcher lists the agents by the user's visits, not by their activity, without the one shown", () => {
  agent("a", 1);
  agent("b", 2, fixLogin.id);
  agent("c", 3, checkout.id);
  for (const id of [1, 2, 3]) look(id);
  expect(recent()).toEqual(["b", "a"]);
  // a works and asks meanwhile: the order stays the visits'.
  apply({ type: "agent_state", id: "a", ...agentStatus("waiting_permission"), subagents: [] });
  expect(recent()).toEqual(["b", "a"]);
  look(1);
  expect(recent()).toEqual(["c", "b"]);
  // Another place with no agent shown: the last one visited comes first.
  addTab(9, main.path);
  expect(recent()).toEqual(["a", "c", "b"]);
});

test("a visit is a second in the focused window, not a tab passed on the way", () => {
  agent("a", 1);
  agent("b", 2);
  look(1);
  look(2, VISIT_MS - 1);
  look(1);
  addTab(9, main.path);
  expect(recent()).toEqual(["a"]);
  // Out of focus, or under a file, it is not seen.
  setFocused(false);
  look(2);
  expect(recent()).toEqual(["a"]);
  setOpenFile({ worktree: main.path, path: "a.ts" });
  setFocused(true);
  jest.advanceTimersByTime(VISIT_MS);
  expect(recent()).toEqual(["a"]);
  look(2);
  look(9);
  expect(recent()).toEqual(["b", "a"]);
  // Coming back to the last one visited changes nothing.
  const { agentVisits } = s();
  look(2);
  expect(s().agentVisits).toBe(agentVisits);
});

test("what changes elsewhere while an agent is in view does not start its second again", () => {
  agent("a", 1);
  look(1, VISIT_MS - 1);
  apply({ type: "agent_state", id: "a", ...agentStatus("working"), subagents: [] });
  expect(s().agentVisits).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(s().agentVisits).toEqual(["a"]);
});

test("the visits kept and listed are bounded", () => {
  const old = Array.from({ length: VISITS_LIMIT }, (_, i) => `old${i}`);
  useHive.setState({ agentVisits: old });
  agent("a", 1);
  look(1);
  expect(s().agentVisits).toEqual(["a", ...old.slice(0, -1)]);
  for (let i = 0; i < RECENT_LIMIT + 5; i++) agent(`old${i}`, 100 + i);
  expect(recent()).toHaveLength(RECENT_LIMIT);
});

test("an agent that ended, or whose tab closed, is not gone to; back, it is again", () => {
  agent("a", 1);
  agent("b", 2);
  agent("c", 3);
  for (const id of [1, 2, 3]) look(id);
  putInPlace("a", 1);
  putInPlace("b", 2);
  removed("a", 1);
  // b's tab closed, its agent not told gone yet (36.20 holds the terminal).
  removeTab(2);
  expect(recent()).toEqual([]);
  expect([place(1), place(2)]).toEqual([undefined, undefined]);
  const before = s().selection;
  goToPlace(1);
  expect(toast()).toBe("No agent runs in place 1");
  goToPlace(2);
  expect(s().selection).toBe(before);
  // Undo: b's tab is back with its agent. a's session is resumed, in another terminal.
  removed("b", 2);
  detected("b", 2, main.id);
  addTab(2, main.path);
  agent("a", 7, fixLogin.id);
  expect([place(1), place(2)]).toEqual(["a", "b"]);
  look(3);
  expect(recent()).toEqual(["b", "a"]);
  goToPlace(1);
  expect([s().selection, shownPane(s())]).toEqual(["a", 7]);
});

test("a place holds one agent and an agent has one place; its own number again empties it", () => {
  agent("a", 1);
  agent("b", 2);
  look(1);
  putHere(3);
  expect([place(3), placeOf(s(), "a"), toast()]).toEqual(["a", 3, "a agent is in place 3"]);
  // Another place: it leaves the first.
  putHere(5);
  expect([place(3), place(5)]).toEqual([undefined, "a"]);
  // Taken by another.
  look(2);
  putHere(5);
  expect([place(5), placeOf(s(), "a")]).toEqual(["b", null]);
  putHere(5);
  expect([place(5), toast()]).toEqual([undefined, "b agent left place 5"]);
  expect(s().agentPlaces).toEqual({});
  // No agent shown: nothing is put.
  addTab(9, main.path);
  putHere(1);
  expect([s().agentPlaces, toast()]).toEqual([{}, "Show an agent to put it in a place"]);
  // One that runs in no tab of this app is not put either; one without a name is "Claude".
  detected("d", 40, main.id);
  putInPlace("d", 1);
  expect(s().agentPlaces).toEqual({});
  addTab(40, main.path);
  putInPlace("d", 1);
  expect(toast()).toBe("Claude is in place 1");
});

test("/clear keeps the place with the terminal, whichever message comes first", () => {
  agent("a", 1);
  putInPlace("a", 4);
  removed("a", 1);
  detected("b", 1, main.id);
  expect(place(4)).toBe("b");
  detected("c", 1, main.id);
  expect(place(4)).toBe("b");
  removed("b", 1);
  expect(place(4)).toBe("c");
});

test("a session in the terminal of an ended one takes no place when it has its own, nor two", () => {
  agent("a", 1);
  agent("b", 2);
  putInPlace("a", 1);
  putInPlace("b", 2);
  removed("a", 1);
  removed("b", 2);
  // b resumed where a was: it keeps its own place, and a's waits for a.
  detected("b", 1, main.id);
  expect([place(1), place(2)]).toEqual([undefined, "b"]);
  // Then /clear there: b's place goes on, a's does not.
  removed("b", 1);
  detected("c", 1, main.id);
  expect([place(1), place(2)]).toEqual([undefined, "c"]);
  agent("a", 5);
  expect([place(1), place(2)]).toEqual(["a", "c"]);
  // The tab closed: a terminal that comes to its number is another.
  removeTab(5);
  removed("a", 5);
  agent("d", 5);
  expect(place(1)).toBeUndefined();
  expect(s().agentPlaces[1]).toEqual({ agent: "a", terminal: null });
  // Nothing about agents changed: nothing is worked out.
  const { agentPlaces } = s();
  followPlaced(s(), s());
  expect(s().agentPlaces).toBe(agentPlaces);
});

test("places and visits outlive a restart, by session id only; what cannot be read is none", () => {
  agent("a", 1);
  agent("b", 2);
  look(1);
  look(2);
  putInPlace("a", 1);
  const kept = localStorage.getItem("hive.agentPlaces") ?? "";
  expect(JSON.parse(kept)).toEqual({ places: { 1: "a" }, visits: ["b", "a"] });
  // Never a name, a path or a worktree.
  expect(kept).not.toContain('agent"');
  useHive.setState({ ...initialState, ...savedAgentPlaces() }, true);
  expect(s().agentPlaces).toEqual({ 1: { agent: "a", terminal: null } });
  expect(recent()).toEqual([]);
  apply({ type: "projects", projects: [shop, api] });
  // Another terminal first gets the number a's had: it is not a's.
  agent("x", 1);
  expect(place(1)).toBeUndefined();
  agent("a", 6);
  expect(place(1)).toBe("a");
  addTab(9, main.path);
  expect(recent()).toEqual(["a"]);

  const read = (text: string | null) => savedAgentPlaces({ getItem: () => text });
  const none = { agentPlaces: {}, agentVisits: [] };
  for (const bad of [null, "not json", "null", "[]", '{"places":3,"visits":"a"}']) {
    expect(read(bad)).toEqual(none);
  }
  expect(read('{"places":{"0":"z","2":7,"3":"c","10":"y"},"visits":["a",1]}')).toEqual({
    agentPlaces: { 3: { agent: "c", terminal: null } },
    agentVisits: ["a"],
  });
  expect(savedAgentPlaces(null)).toEqual(none);
  const setItem = stubStorage(true);
  expect(() => saveAgentPlaces(s(), initialState)).not.toThrow();
  expect(setItem).toHaveBeenCalledTimes(1);
});

test("an agent of another space is gone to in its space, and the way back is kept", () => {
  agent("far", 1, api.id);
  agent("a", 2, fixLogin.id);
  putInPlace("far", 9);
  look(2);
  goToPlace(9);
  expect(ask.mock.calls).toEqual([["work"]]);
  expect([s().selection, shownPane(s())]).toEqual(["far", 1]);
  goBack();
  expect([s().selection, shownPane(s())]).toEqual([fixLogin.id, 2]);
});

test("an agent whose worktree was removed is still gone to while it runs", () => {
  agent("a", 1, checkout.id);
  agent("b", 2);
  putInPlace("a", 1);
  look(1);
  look(2);
  apply({ type: "projects", projects: [{ ...shop, worktrees: [main, fixLogin] }, api] });
  expect(recentItems(s()).map((i) => i.detail)).toEqual([`idle · ${checkout.path} · home`]);
  goToPlace(1);
  expect([s().selection, shownPane(s())]).toEqual(["a", 1]);
});

const HOST = "gpu-box";
const remote = (m: object) => onMessage({ ...m, host: HOST } as HostMessage);
const link = (m: object) => onMessage({ type: "host_link", host: HOST, ...m } as HostMessage);
/** Agent `r` of a remote host, in terminal 40 there. */
function linked() {
  link({ state: "connected" });
  const there = { ...main, id: "/m", path: "/m", name: "main" };
  const models = { ...shop, id: "/m", path: "/m", name: "models", worktrees: [there] };
  remote({ type: "spaces", spaces: [space("train", ["/m"])], current: "train" });
  remote({ type: "projects", projects: [models] });
  addTab(40, "/m", HOST);
  remote({
    type: "agent_detected",
    channel: 40,
    id: "r",
    project: "/m",
    worktree: "/m",
    cwd: "/m",
  });
  remote({ type: "agent_title", channel: 40, id: "r", title: "train it" });
}

test("a remote's agent is gone to on its host, its link up or down; removed, nothing of it is kept", () => {
  linked();
  agent("a", 1);
  look(40);
  expect(s().host).toBe(HOST);
  putHere(2);
  look(1);
  expect(s().host).toBeNull();
  const shown = () => recentItems(s()).map((i) => [i.label, i.detail, i.keys]);
  const keys = "Ctrl+Shift+2";
  expect(shown()).toEqual([["train it", "idle · main · train · gpu-box", keys]]);
  // The link down: its terminal shows, waiting for the link.
  link({ state: "reconnecting", reason: "gone", retry_secs: 5 });
  expect(shown()).toEqual([["train it", "idle · main · train · gpu-box · not connected", keys]]);
  goToPlace(2);
  expect([s().host, s().selection, shownPane(s())]).toEqual([HOST, "gpu-box r", 40]);
  look(40);
  // Ended while its host is not shown, and /clear there.
  look(1);
  remote({ type: "agent_removed", channel: 40, id: "r" });
  remote({
    type: "agent_detected",
    channel: 40,
    id: "q",
    project: "/m",
    worktree: "/m",
    cwd: "/m",
  });
  expect(place(2)).toBe("gpu-box q");
  putInPlace("a", 3);
  link({ state: "removed" });
  expect(Object.values(s().agentPlaces).map((p) => p.agent)).toEqual(["a"]);
  expect(s().agentVisits).toEqual(["a"]);
  expect(localStorage.getItem("hive.agentPlaces")).not.toContain(HOST);
});

test("a teammate's agent this app may no longer see is not listed, named nor kept by name", () => {
  linked();
  link({ state: "connected", owner: { login: "alice", name: "Alice" } });
  look(40);
  putHere(1);
  agent("a", 1);
  look(1);
  expect(localStorage.getItem("hive.agentPlaces")).not.toContain("train it");
  // Its project is no longer shared: the service says its agents are gone.
  remote({ type: "agent_removed", channel: 40, id: "r" });
  expect(recentItems(s())).toEqual([]);
  expect(placeCommands(s()).get("go-to-place-1")).toBeUndefined();
  expect(placeCommands(s()).has("go-to-place-1")).toBe(false);
  expect(
    paletteCommands(s())
      .map((c) => `${c.label} ${c.detail}`)
      .join("\n"),
  ).not.toContain("train it");
});

test("the palette offers only the places that have an agent, and to put the one shown", () => {
  const offered = () =>
    paletteCommands(s())
      .filter((c) => c.label.includes("place"))
      .map((c) => [c.label, c.detail, c.keys]);
  expect(offered()).toEqual([]);
  agent("a", 1);
  putInPlace("a", 2);
  expect(offered()[0]).toEqual(["Go to the agent in place 2", "a agent", "Ctrl+Shift+2"]);
  expect(offered().slice(1, 4)).toEqual([
    ["Put the agent in place 1", undefined, "Ctrl+Alt+1"],
    ["Put the agent in place 2", "a agent", "Ctrl+Alt+2"],
    ["Put the agent in place 3", undefined, "Ctrl+Alt+3"],
  ]);
  expect(offered()).toHaveLength(10);
  addTab(9, main.path);
  expect(offered()).toHaveLength(1);
});

const press = (init: KeyboardEventInit) => {
  const action = shortcut(new KeyboardEvent("keydown", init));
  action?.();
  return action !== null;
};

test("the keys: the digits by their place on any layout, on each platform, and rebound", () => {
  agent("a", 1);
  agent("b", 2);
  look(1);
  const ctrl = { ctrlKey: true };
  // ABNT2 and AZERTY without AltGr's characters, and US.
  expect(press({ ...ctrl, altKey: true, key: "7", code: "Digit7" })).toBe(true);
  expect(place(7)).toBe("a");
  look(2);
  for (const key of ["&", "7", "è"]) {
    look(2);
    expect(press({ ...ctrl, shiftKey: true, key, code: "Digit7" })).toBe(true);
    expect(s().selection).toBe("a");
  }
  // ABNT2's Shift+6 is a dead ¨, which Ctrl+Shift+6 does not type.
  look(2);
  press({ ...ctrl, altKey: true, key: "6", code: "Digit6" });
  look(1);
  expect(press({ ...ctrl, shiftKey: true, key: "Dead", code: "Digit6" })).toBe(true);
  expect(s().selection).toBe("b");
  // A layout with its digits in another order: the place counts, once.
  expect(press({ ...ctrl, shiftKey: true, key: "6", code: "Digit7" })).toBe(true);
  expect(s().selection).toBe("a");
  // AltGr's character is the terminal's (ABNT2's AltGr+1 is ¹).
  expect(press({ ...ctrl, altKey: true, key: "¹", code: "Digit1" })).toBe(false);
  // So is its dead key.
  expect(press({ ...ctrl, altKey: true, key: "Dead", code: "Digit1" })).toBe(false);
  expect(press({ ...ctrl, shiftKey: true, key: "E", code: "KeyE" })).toBe(true);
  expect(s().modal).toBe("agents");
  openModal(null);
  // Rebound: the new keys, no longer the default.
  apply({
    type: "settings",
    settings: { ...DEFAULT_SETTINGS, keymap: { "go-to-place-7": "Alt+7" } },
  } as HostMessage);
  expect(press({ ...ctrl, shiftKey: true, key: "&", code: "Digit7" })).toBe(false);
  look(2);
  expect(press({ altKey: true, key: "7", code: "Digit7" })).toBe(true);
  expect(s().selection).toBe("a");
});

test("macOS' keys: ⇧⌘E, ⌃⌘1–9 and ⌃⌥⌘1–9", () => {
  asMac();
  agent("a", 1);
  agent("b", 2);
  look(1);
  const keys = { ctrlKey: true, metaKey: true };
  expect(press({ ...keys, altKey: true, key: "¡", code: "Digit1" })).toBe(true);
  expect(place(1)).toBe("a");
  look(2);
  expect(press({ ...keys, key: "1", code: "Digit1" })).toBe(true);
  expect(s().selection).toBe("a");
  // A layout where Option and a digit is a dead key: ⌘ types nothing, so it is the shortcut.
  expect(press({ ...keys, altKey: true, key: "Dead", code: "Digit3" })).toBe(true);
  expect([place(1), place(3)]).toEqual([undefined, "a"]);
  // ⌘1 is still the first tab's, ⌃1 the terminal's.
  expect(press({ ctrlKey: true, key: "1", code: "Digit1" })).toBe(false);
  expect(commandChords("tab-1")).toEqual(["Cmd+1"]);
  expect(press({ metaKey: true, shiftKey: true, key: "e", code: "KeyE" })).toBe(true);
  expect(s().modal).toBe("agents");
});

test("the switcher: open and Enter go to the previous agent, again and again; it filters", () => {
  agent("a", 1);
  agent("b", 2, fixLogin.id);
  agent("c", 3, api.id);
  for (const id of [1, 2, 3]) look(id);
  render(<App />);
  const open = () => {
    act(() => openModal("agents"));
    return screen.getByRole("dialog", { name: "Switch agent" });
  };
  const field = () => screen.getByRole("combobox", { name: "Search the agents last visited" });
  const rows = () =>
    within(screen.getByRole("dialog"))
      .queryAllByRole("option")
      .map((b) => b.textContent);
  const enter = () => {
    fireEvent.keyDown(field(), { key: "Enter" });
    act(() => {
      jest.advanceTimersByTime(VISIT_MS);
    });
  };
  open();
  expect(rows()).toEqual(["b agentidle · fix-login · home", "a agentidle · main · home"]);
  // Each with its state's cell, which the row's words name: a screen reader hears it once.
  const dialog = screen.getByRole("dialog");
  expect(dialog.querySelectorAll('.state-icon[data-state="idle"]')).toHaveLength(2);
  expect(within(dialog).queryAllByRole("img", { name: "idle" })).toEqual([]);
  enter();
  expect(s().selection).toBe("b");
  open();
  enter();
  expect(s().selection).toBe("c");
  open();
  fireEvent.change(field(), { target: { value: "main" } });
  expect(rows()).toEqual(["a agentidle · main · home"]);
  fireEvent.change(field(), { target: { value: "zzz" } });
  expect(screen.getByRole("dialog").textContent).toContain("No matches");
  // "@" is no outline here.
  fireEvent.change(field(), { target: { value: "@" } });
  expect(screen.getByRole("dialog").textContent).toContain("No matches");
  act(() => {
    openModal(null);
    useHive.setState({ agentVisits: [] });
  });
  expect(open().textContent).toContain("No other agent visited yet");
});

test("an agent's row says its number to the eye and to a screen reader, with the keys", () => {
  agent("a", 1);
  agent("b", 2);
  render(<App />);
  const rows = () => [...document.querySelectorAll(".tree-row.agent .label")];
  expect(rows().map((r) => r.textContent)).toEqual(["a agent", "b agent"]);
  act(() => putInPlace("b", 3));
  const number = rows()[1]?.querySelector(".agent-place");
  expect(number?.querySelector("[aria-hidden]")?.textContent).toBe("3");
  expect(number?.querySelector(".sr-only")?.textContent).toBe("Place 3, ");
  expect(number?.getAttribute("title")).toBe("Place 3 (Ctrl+Shift+3)");
  expect(screen.getByRole("button", { name: /Place 3, b agent/ })).toBeTruthy();
  act(() =>
    apply({
      type: "settings",
      settings: { ...DEFAULT_SETTINGS, keymap: { "go-to-place-3": [] } },
    } as HostMessage),
  );
  expect(number?.getAttribute("title")).toBe("Place 3");
});

test("an agent's menu puts it in a place, says whose each is, and moves along them", () => {
  agent("a", 1);
  agent("b", 2);
  detected("away", 50, main.id);
  putInPlace("a", 2);
  render(<App />);
  const row = (n: number) =>
    document.querySelectorAll(".tree-row.agent .row-main")[n] as HTMLElement;
  const open = (n: number) => {
    fireEvent.contextMenu(row(n));
    return within(screen.getByRole("menu"));
  };
  let menu = open(1);
  const item = (name: string) => menu.getByRole("menuitemcheckbox", { name });
  expect(menu.getAllByRole("menuitemcheckbox")).toHaveLength(9);
  expect(item("Place 2, now a agent").title).toBe("Place 2, now a agent (Ctrl+Alt+2)");
  expect(item("Place 2, now a agent").getAttribute("aria-checked")).toBe("false");
  item("Place 1").focus();
  const arrow = (key: string) => fireEvent.keyDown(document.activeElement as Element, { key });
  arrow("ArrowRight");
  expect(document.activeElement).toBe(item("Place 2, now a agent"));
  arrow("ArrowLeft");
  arrow("ArrowLeft");
  expect(document.activeElement).toBe(item("Place 1"));
  fireEvent.click(item("Place 2, now a agent"));
  expect(screen.queryByRole("menu")).toBeNull();
  expect(place(2)).toBe("b");
  // Its own, checked: chosen again, it leaves it. Without keys, no hint.
  act(() =>
    apply({
      type: "settings",
      settings: { ...DEFAULT_SETTINGS, keymap: { "put-in-place-2": [] } },
    } as HostMessage),
  );
  menu = open(1);
  expect(item("Place 2").getAttribute("aria-checked")).toBe("true");
  expect(item("Place 2").title).toBe("Place 2");
  fireEvent.click(item("Place 2"));
  expect(s().agentPlaces).toEqual({});
  // An agent in no tab of this app has no place.
  expect(open(2).queryAllByRole("menuitemcheckbox")).toEqual([]);
});

test("the keys work with the focus in a terminal or the editor", () => {
  const stop = installShortcuts();
  render(
    <>
      <div className="cm-editor" contentEditable="true" data-testid="editor" />
      <div className="xterm">
        <textarea aria-label="Terminal input" />
      </div>
    </>,
  );
  agent("a", 1);
  agent("b", 2);
  putInPlace("a", 1);
  for (const field of [screen.getByTestId("editor"), screen.getByRole("textbox")]) {
    look(2);
    const init = { key: "!", code: "Digit1", ctrlKey: true, shiftKey: true };
    const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
    field.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    expect(s().selection).toBe("a");
  }
  stop();
});

/** Three agents that ask, "one" the longest, then the others, with "one" and "two" in places. */
function asking() {
  for (const [i, id] of ["one", "two", "three"].entries()) {
    agent(id, i + 1, [main, fixLogin, checkout][i]?.id);
    const status = agentStatus("waiting_permission", null, i + 1);
    apply({ type: "agent_state", id, ...status, subagents: [] });
  }
  putInPlace("one", 1);
  putInPlace("two", 2);
  addTab(9, fixLogin.path);
  select(fixLogin.id);
}
const at = () => [s().selection, shownPane(s())];
const next = () => {
  nextPending();
  return s().selection;
};
/** The switcher's row of agent `id`, run. */
const switchTo = (id: string) =>
  recentItems(s())
    .find((i) => i.label === `${id} agent`)
    ?.run();

test("a jump to a place is no visit of F8's round: the most urgent agent left unanswered is next", () => {
  asking();
  goToPlace(1);
  goToPlace(2);
  expect([next(), next()]).toEqual(["one", "two"]);
  // In the middle of a round, it ends it: F8 starts again from the most urgent but the one shown.
  goToPlace(1);
  expect([next(), next()]).toEqual(["two", "one"]);
  // So does a jump to the one shown.
  goToPlace(1);
  expect(next()).toBe("two");
});

test("the way back from a place is where the user was just before it, not where a round began", () => {
  asking();
  // In the middle of an F8 round.
  expect([next(), next()]).toEqual(["one", "two"]);
  goToPlace(1);
  goBack();
  expect(at()).toEqual(["two", 2]);
  // One jump back, and no further.
  goBack();
  expect(at()).toEqual(["two", 2]);
  goToPlace(1);
  goToPlace(2);
  // Already there: nothing moves, so the way back stays.
  goToPlace(2);
  goBack();
  expect(at()).toEqual(["one", 1]);
  // F8 after a place goes on from it: one way back, to before the place.
  select(null);
  addTab(9, fixLogin.path);
  select(fixLogin.id);
  goToPlace(2);
  expect(next()).toBe("one");
  goBack();
  expect(at()).toEqual([fixLogin.id, 9]);
});

test("a jump from the switcher starts F8's round and the way back again too", () => {
  asking();
  for (const id of [1, 2, 3]) look(id);
  look(9);
  select(fixLogin.id);
  expect([next(), next()]).toEqual(["one", "two"]);
  switchTo("three");
  expect(at()).toEqual(["three", 3]);
  goBack();
  expect(at()).toEqual(["two", 2]);
  switchTo("three");
  switchTo("one");
  switchTo("three");
  expect([next(), next()]).toEqual(["one", "two"]);
});

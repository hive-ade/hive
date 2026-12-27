import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { asMac } from "../../test/mac";
import { App } from "../App";
import { goBack } from "../jumps";
import { forgetTone, notify } from "../notify";
import type { AgentState, HostMessage, Stop } from "../protocol";
import { apply } from "../reduce";
import { nextPending } from "../shortcuts";
import { initialState, pendingAgents, select, useHive } from "../store";
import { transport } from "../transport";
import { agentStatus, MOCK_REPOS } from "../transport/mock";
import { trayOf } from "../tray";

// 36.11: the agents that stopped together are one row of the bell, which opens to their own.

// The last tone is one for every test file: another's clock may be ahead of this one's.
beforeEach(forgetTone);
afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const LIMIT: Stop = { reason: "rate_limit", group: 7, account: "Work" };
const bell = () => document.querySelector(".pending-bell") as HTMLButtonElement;
const menu = () => screen.getByRole("menu", { name: "Notifications" });
const items = () => screen.getAllByRole("menuitem");
const texts = () => items().map((i) => i.textContent);
const press = (key: string) => fireEvent.keyDown(document.activeElement as Element, { key });
const focused = () => document.activeElement as HTMLElement;

/** The agent `id` in `state`, for `secs`, as the service says it. */
const says = (id: string, state: AgentState, secs: number, extra: object = {}) =>
  act(() => {
    const status = agentStatus(state, null, Date.now() - secs * 1000 - 500);
    const message = { type: "agent_state", id, ...status, subagents: [], ...extra } as HostMessage;
    apply(message);
    notify(message);
  });

/** Agents a, b, c and d, named after themselves: b waits, a and c stopped together. */
function open() {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    for (const [i, id] of ["a", "b", "c", "d"].entries()) {
      const channel = i + 1;
      apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
      apply({ type: "agent_title", channel, id, title: id });
    }
  });
  says("a", "error", 40, { stop: LIMIT });
  says("b", "waiting_you", 30);
  says("c", "error", 20, { stop: LIMIT });
}

test("agents that stopped together are one row, which opens to them and goes to one", () => {
  open();
  // The count, the bell and its head count agents, never rows.
  expect(bell().querySelector(".pending-count")?.textContent).toBe("3");
  fireEvent.click(bell());
  expect(menu().querySelector(".inbox-head")?.textContent).toContain("3 pending");
  expect(texts()).toEqual(["2 agents stopped: Work's limit40s", "bwaiting for you30s"]);
  const row = items()[0] as HTMLElement;
  expect(row.getAttribute("aria-expanded")).toBe("false");
  expect(row.querySelector(".state-icon")?.getAttribute("aria-label")).toBe("error");
  fireEvent.click(row);
  expect(row.getAttribute("aria-expanded")).toBe("true");
  const group = screen.getByRole("group", { name: "2 agents stopped: Work's limit" });
  expect(group.id).toBe(row.getAttribute("aria-controls") as string);
  expect(texts()).toEqual([
    "2 agents stopped: Work's limit40s",
    "aerror40s",
    "cerror20s",
    "bwaiting for you30s",
  ]);
  fireEvent.click(row);
  expect(screen.queryByRole("group")).toBeNull();
  fireEvent.click(row);
  fireEvent.click(items()[2] as HTMLElement);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().selection).toBe("c");
});

test("the group's row opens, and is left, with the arrows", () => {
  open();
  fireEvent.click(bell());
  const [row] = items();
  expect(focused()).toBe(row as HTMLElement);
  press("ArrowRight");
  expect(texts()).toHaveLength(4);
  expect(focused()).toBe(row as HTMLElement);
  press("ArrowRight");
  expect(focused().textContent).toBe("aerror40s");
  press("ArrowDown");
  expect(focused().textContent).toBe("cerror20s");
  // ← from one of them closes it and goes back to its row; there, it changes nothing more.
  press("ArrowLeft");
  expect([focused(), texts().length]).toEqual([row as HTMLElement, 2]);
  press("ArrowLeft");
  expect(texts()).toHaveLength(2);
  // → on one of its agents opens that agent's menu, as on any other row (36.9).
  press("ArrowRight");
  press("ArrowRight");
  press("ArrowRight");
  expect(screen.getByRole("menu").getAttribute("aria-label")).toBe("Agent a");
});

test("one answered leaves the group, one alone is a plain row, the focus still in the list", () => {
  open();
  says("d", "error", 10, { stop: LIMIT });
  fireEvent.click(bell());
  expect(texts()[0]).toBe("3 agents stopped: Work's limit40s");
  press("ArrowRight");
  press("ArrowRight");
  says("a", "working", 0);
  expect(texts()).toEqual([
    "2 agents stopped: Work's limit20s",
    "cerror20s",
    "derror10s",
    "bwaiting for you30s",
  ]);
  // Its row held the focus: the one now in its place takes it, and the arrows go on from there.
  expect(focused().textContent).toBe("cerror20s");
  press("ArrowDown");
  expect(focused().textContent).toBe("derror10s");
  // D is drawn anew, as a plain row: the focus stays with it.
  says("c", "working", 0);
  expect(screen.queryByRole("group")).toBeNull();
  expect(texts()).toEqual(["derror10s", "bwaiting for you30s"]);
  expect(focused().textContent).toBe("derror10s");
});

test("the focus stays in its place when a row becomes a group, and a group a row", () => {
  open();
  says("c", "working", 0);
  says("b", "working", 0);
  fireEvent.click(bell());
  expect(focused().textContent).toBe("aerror40s");
  says("c", "error", 0, { stop: LIMIT });
  expect(focused().textContent).toBe("2 agents stopped: Work's limit40s");
  says("a", "working", 0);
  expect(focused().textContent).toBe("cerror0s");
  // The last place's gone: the one before it.
  says("d", "waiting_you", 0);
  press("ArrowDown");
  says("d", "working", 0);
  expect(focused().textContent).toBe("cerror0s");
  // None left: the list itself, where the arrows go to its ends.
  says("c", "working", 0);
  expect(focused()).toBe(menu());
  for (const id of ["a", "b", "c"]) says(id, "waiting_you", 0);
  press("ArrowUp");
  expect(focused()).toBe(items().at(-1) as HTMLElement);
  act(() => menu().focus());
  press("ArrowDown");
  expect(focused()).toBe(items()[0] as HTMLElement);
});

test("one that Claude Code's idle notice made wait is still in its group", () => {
  open();
  says("a", "waiting_you", 1, { stop: LIMIT });
  fireEvent.click(bell());
  const icon = () => items()[0]?.querySelector(".state-icon")?.getAttribute("aria-label");
  expect(texts()[0]).toBe("2 agents stopped: Work's limit20s");
  expect(icon()).toBe("error");
  says("c", "waiting_you", 1, { stop: LIMIT });
  expect(icon()).toBe("waiting for you");
});

test("the open list keeps its rows' places; opened again, they are in the order they have", () => {
  open();
  says("a", "working", 0);
  fireEvent.click(bell());
  // The most urgent first (36.14), until one that is more so comes.
  expect(texts()).toEqual(["cerror20s", "bwaiting for you30s"]);
  says("a", "waiting_permission", 5);
  const late = "awaiting for permission5s";
  expect(texts()).toEqual(["cerror20s", "bwaiting for you30s", late]);
  fireEvent.click(bell());
  fireEvent.click(bell());
  expect(texts()).toHaveLength(3);
  const names = pendingAgents(useHive.getState()).map((a) => a.id);
  expect(texts().map((text) => text?.[0])).toEqual(names);
  expect(texts()[0]).toBe(late);
});

test("the bell, F8 and the menu bar have one order; a group is where its most urgent agent is", () => {
  open();
  says("b", "waiting_permission", 10);
  says("d", "error", 30);
  fireEvent.click(bell());
  fireEvent.click(items()[1] as HTMLElement);
  expect(texts()).toEqual([
    "bwaiting for permission10s",
    "2 agents stopped: Work's limit40s",
    "aerror40s",
    "cerror20s",
    "derror30s",
  ]);
  fireEvent.click(bell());
  // F8's is each agent's own place: d has waited longer than c.
  const order = ["b", "a", "d", "c"];
  expect(trayOf(useHive.getState()).agents.map(([id]) => id)).toEqual(order);
  const visited = order.map(() => {
    act(nextPending);
    return useHive.getState().selection;
  });
  expect(visited).toEqual(order);
});

test("a row of a group is a jump as any other: F8 goes on from it, and one key goes back", () => {
  open();
  act(() => apply({ type: "projects", projects: MOCK_REPOS }));
  const worktree = MOCK_REPOS[0]?.worktrees[1]?.id as string;
  act(() => select(worktree));
  says("a", "error", 40, { stop: LIMIT });
  fireEvent.click(bell());
  fireEvent.click(items()[0] as HTMLElement);
  fireEvent.click(items()[1] as HTMLElement);
  expect(useHive.getState().selection).toBe("a");
  // The round has a already: c, the other one that stopped, then b, which only waits.
  act(nextPending);
  expect(useHive.getState().selection).toBe("c");
  act(nextPending);
  expect(useHive.getState().selection).toBe("b");
  act(goBack);
  expect(useHive.getState().selection).toBe(worktree);
});

test("one that leaves its group, or begins one, while it is pending stays where it was", () => {
  open();
  says("d", "error", 10, { stop: LIMIT });
  fireEvent.click(bell());
  const names = () => texts().map((text) => text?.replace(/\d+s$/, ""));
  expect(names()).toEqual(["3 agents stopped: Work's limit", "bwaiting for you"]);
  // The subagents of c, then of a, ask for a permission: neither shows that it stopped.
  says("c", "waiting_permission", 0);
  const asks = (id: string) => `${id}waiting for permission`;
  expect(names()).toEqual(["2 agents stopped: Work's limit", asks("c"), "bwaiting for you"]);
  says("a", "waiting_permission", 0);
  expect(names()).toEqual(["derror", asks("a"), asks("c"), "bwaiting for you"]);
  // Answered, they show it again: back in their group.
  for (const id of ["a", "c"]) says(id, "error", 0, { stop: LIMIT });
  expect(names()).toEqual(["3 agents stopped: Work's limit", "bwaiting for you"]);
  // All at once, each in its order.
  act(() => {
    const s = useHive.getState();
    const status = agentStatus("waiting_permission", null, Date.now() - 500);
    const asking = { ...status, subagents: [] };
    useHive.setState({ agentStates: { ...s.agentStates, a: asking, c: asking, d: asking } });
  });
  expect(names()).toEqual([asks("a"), asks("c"), asks("d"), "bwaiting for you"]);
  // One waiting that stops with nobody else is a row, and a group once another does.
  const other = { ...LIMIT, group: 8 };
  says("a", "error", 0, { stop: other });
  expect(names()[0]).toBe("aerror");
  says("b", "error", 0, { stop: other });
  expect(names()).toEqual(["2 agents stopped: Work's limit", asks("c"), asks("d")]);
});

test("the alerts of a group are one row of the log, and one tone and notification", () => {
  // On macOS the app plays the tone.
  asMac();
  const plays = spyOn(transport, "playTone").mockResolvedValue();
  const shows = spyOn(transport, "showNotification").mockResolvedValue();
  open();
  const alert = { alert: "action" as const };
  says("a", "error", 0, { ...alert, stop: LIMIT, notify: true });
  says("c", "error", 0, { ...alert, stop: LIMIT, notify: false, quiet: true });
  says("b", "error", 0, { ...alert, notify: true });
  expect(shows.mock.calls.map(([title]) => title)).toEqual(["a failed", "b failed"]);
  // B's is within the first one's half second.
  expect(plays).toHaveBeenCalledTimes(1);
  plays.mockRestore();
  shows.mockRestore();
  for (const id of ["a", "b", "c"]) says(id, "working", 0);
  fireEvent.click(bell());
  // The log says what happened, whoever works again since.
  expect(texts()).toEqual(["b failed0s ago", "2 agents stopped: Work's limit0s ago"]);
  fireEvent.click(items()[1] as HTMLElement);
  expect(texts().slice(2)).toEqual(["c failed0s ago", "a failed0s ago"]);
  fireEvent.click(items()[3] as HTMLElement);
  expect(useHive.getState().selection).toBe("a");
});

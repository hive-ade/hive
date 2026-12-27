import { afterEach, beforeEach, expect, setSystemTime, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { App } from "../App";
import { followAway } from "../away";
import { goBack } from "../jumps";
import { notify } from "../notify";
import type { AgentState, Alert, HostMessage, Stop } from "../protocol";
import { apply } from "../reduce";
import { followReturns } from "../resumeCard";
import { nextPending } from "../shortcuts";
import { addTab, DEFAULT_SETTINGS, initialState, select, setFocused, useHive } from "../store";
import { transport } from "../transport";
import { agentStatus, MOCK_REPOS } from "../transport/mock";

// 36.13: the bell's row of what happened while the window was without the focus.

const START = Date.UTC(2026, 11, 27, 9);
const MINUTE = 60_000;
const LIMIT: Stop = { reason: "rate_limit", group: 7, account: "Work" };
let now = START;
let stop = () => {};

beforeEach(() => {
  now = START;
  setSystemTime(now);
  const notifications = { ...DEFAULT_SETTINGS.notifications, volume: 0 };
  useHive.setState({ settings: { ...DEFAULT_SETTINGS, notifications }, focused: true });
  stop = followAway();
});
afterEach(() => {
  cleanup();
  stop();
  setSystemTime();
  useHive.setState(initialState, true);
});

const bell = () => document.querySelector(".pending-bell") as HTMLButtonElement;
const list = () => screen.getByRole("menu", { name: "Notifications" });
const summary = () => screen.getByRole("menuitem", { name: /^While you were away/ });
const lines = () => screen.getByRole("group", { name: "While you were away" });
const texts = (of: Element) =>
  Array.from(of.querySelectorAll("[role=menuitem]"), (row) => row.textContent);
const press = (key: string) => fireEvent.keyDown(document.activeElement as Element, { key });
const focused = () => document.activeElement as HTMLElement;

const on = (message: HostMessage) =>
  act(() => {
    notify(message, useHive.getState(), now, now);
    apply(message);
  });
const says = (id: string, state: AgentState, alert: Alert, extra: object = {}) => {
  const status = agentStatus(state, null, now, alert);
  on({ type: "agent_state", id, ...status, subagents: [], ...extra });
};
const pass = (ms: number) => {
  now += ms;
  setSystemTime(now);
};

/** Agents named by their ids; `what` happens as the user leaves, for 12 minutes. */
function away(ids: string[], what: () => void) {
  render(<App />);
  on({ type: "welcome", version: "0.1.0", distro: null });
  on({ type: "projects", projects: MOCK_REPOS });
  for (const [i, id] of ids.entries()) {
    const channel = i + 1;
    on({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
    on({ type: "agent_title", channel, id, title: id });
  }
  act(() => setFocused(false));
  what();
  pass(12 * MINUTE);
  act(() => setFocused(true));
}
const [project] = MOCK_REPOS as [(typeof MOCK_REPOS)[number]];
const worktree = project.worktrees[1] as (typeof project.worktrees)[number];

test("the return opens nothing and takes no focus; the bell's list has the summary", () => {
  const sound = spyOn(transport, "showNotification");
  const before = document.activeElement;
  away(["a", "b", "c"], () => {
    says("a", "waiting_you", "finished");
    says("b", "error", "action");
    says("c", "waiting_permission", "action", { asks: "make", asks_since_ms: now });
    on({
      type: "pull_ended",
      project: project.id,
      worktree: worktree.id,
      number: 12,
      title: "Fix it",
      state: "merged",
    });
  });
  expect(document.activeElement).toBe(before);
  expect(screen.queryByRole("menu")).toBeNull();
  // The three alerts' own notifications, none of the summary's; the count is the agents'.
  expect(sound).toHaveBeenCalledTimes(3);
  sound.mockRestore();
  expect(bell().querySelector(".pending-count")?.textContent).toBe("3");
  pass(MINUTE);
  fireEvent.click(bell());
  expect(summary().textContent).toBe(
    "While you were away1 waiting · 1 failed · 1 finished · 1 PR ended1m ago",
  );
  // Neutral: no agent's state is its icon.
  expect(summary().querySelector(".state-icon")).toBeNull();
  expect(summary().getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(summary());
  // The one that waits as the list has it: its state, its wait and what it asks.
  expect(texts(lines())).toEqual([
    "cwaiting for permission13mmake",
    "b failed13m ago",
    "a finished13m ago",
    `#12 merged: remove ${worktree.name}?${project.name} · 13m ago`,
  ]);
});

test("each line opens its agent, or its pull request's dialog, with the keyboard too", () => {
  away(["a", "b"], () => {
    says("a", "waiting_you", "finished");
    says("b", "waiting_permission", "action");
    on({
      type: "pull_ended",
      project: project.id,
      worktree: worktree.id,
      number: 12,
      title: "Fix it",
      state: "closed",
    });
  });
  const open = () => {
    act(() => bell().focus());
    fireEvent.click(bell());
    // Two pending rows are above it.
    for (let i = 0; i < 2; i++) press("ArrowDown");
    expect(focused()).toBe(summary());
    press("ArrowRight");
    press("ArrowRight");
  };
  open();
  expect(focused().textContent).toStartWith("bwaiting for permission");
  // ← leaves the lines.
  press("ArrowLeft");
  expect(focused()).toBe(summary());
  expect(summary().getAttribute("aria-expanded")).toBe("false");
  press("ArrowRight");
  press("ArrowRight");
  press("ArrowDown");
  fireEvent.click(focused());
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().selection).toBe("a");
  open();
  fireEvent.click(focused());
  expect(useHive.getState().selection).toBe("b");
  open();
  press("ArrowDown");
  press("ArrowDown");
  fireEvent.click(focused());
  expect(useHive.getState()).toMatchObject({ modal: "remove-worktree" });
});

test("a line is a jump as any row of the bell: F8 goes on from it, and one key goes back", () => {
  away(["a", "b", "c"], () => {
    says("a", "waiting_you", "finished");
    says("b", "waiting_permission", "action");
    says("c", "error", "action");
  });
  const at = () => useHive.getState().selection;
  const line = (name: string) => {
    fireEvent.click(bell());
    fireEvent.click(summary());
    const row = Array.from(lines().querySelectorAll("button")).find((x) =>
      x.textContent?.startsWith(name),
    );
    fireEvent.click(row as HTMLElement);
  };
  act(() => select(worktree.id));
  // The one that waits, live, then one that failed: each is visited, so F8 has the last one.
  line("bwaiting");
  expect(at()).toBe("b");
  line("c failed");
  expect(at()).toBe("c");
  act(nextPending);
  expect(at()).toBe("a");
  act(goBack);
  expect(at()).toBe(worktree.id);
});

test("the resume card opens over the agent of a line, and of a group's row, gone to (36.12)", () => {
  const unfollow = followReturns(transport, () => now);
  away(["a", "b", "c"], () => {
    for (const id of ["a", "b"]) says(id, "error", "action", { stop: LIMIT });
    says("c", "waiting_you", "finished");
    act(() => [1, 2, 3, 9].forEach((id) => void addTab(id, "/r")));
  });
  const cards = () => Object.keys(useHive.getState().resumeCards);
  expect(cards()).toEqual([]);
  const row = (of: Element, name: string) =>
    [...of.querySelectorAll("button")].find((x) => x.textContent?.startsWith(name)) as HTMLElement;
  // The stopped ones' row above the summary.
  fireEvent.click(bell());
  fireEvent.click(row(list(), "2 agents stopped"));
  fireEvent.click(row(list(), "aerror"));
  expect([useHive.getState().activeTab, cards()]).toEqual([1, ["a"]]);
  // The summary's own.
  fireEvent.click(bell());
  fireEvent.click(summary());
  fireEvent.click(row(lines(), "c finished"));
  expect([useHive.getState().activeTab, cards()]).toEqual([3, ["a", "c"]]);
  unfollow();
});

test("→ on one that waits opens its menu, as in the list", () => {
  away(["a"], () => says("a", "waiting_permission", "action"));
  fireEvent.click(bell());
  fireEvent.click(summary());
  fireEvent.keyDown(lines().querySelector("button") as Element, { key: "ArrowRight" });
  expect(useHive.getState().agentMenu).toMatchObject({ agent: "a" });
});

test("agents stopped by one cause are one line, which opens to them and closes alone", () => {
  away(["a", "b", "c"], () => {
    for (const id of ["a", "b"]) says(id, "error", "action", { stop: LIMIT });
    says("c", "error", "action");
  });
  fireEvent.click(bell());
  expect(summary().textContent).toContain("3 failed");
  fireEvent.click(summary());
  expect(texts(lines())).toEqual(["c failed12m ago", "2 agents stopped: Work's limit12m ago"]);
  const group = lines().querySelector(".inbox-group") as HTMLElement;
  act(() => group.focus());
  press("ArrowRight");
  press("ArrowRight");
  expect(focused().textContent).toBe("b failed12m ago");
  // ← goes up one group at a time.
  press("ArrowLeft");
  expect(focused()).toBe(group);
  expect(group.getAttribute("aria-expanded")).toBe("false");
  press("ArrowLeft");
  expect(focused()).toBe(summary());
  expect(summary().getAttribute("aria-expanded")).toBe("false");
});

test("a line whose agent or worktree is gone is disabled", () => {
  away(["a"], () => {
    says("a", "waiting_you", "finished");
    on({ type: "agent_removed", channel: 1, id: "a" });
    on({
      type: "pull_ended",
      project: project.id,
      worktree: "/gone",
      number: 3,
      title: "Old",
      state: "merged",
    });
  });
  fireEvent.click(bell());
  fireEvent.click(summary());
  const rows = Array.from(lines().querySelectorAll("button"));
  expect(rows.map((row) => [row.disabled, row.title])).toEqual([
    [true, "This agent has ended"],
    [true, "This worktree is gone"],
  ]);
});

test("one answered while the list is open leaves it; with nothing left to say, so does the summary", () => {
  away(["a"], () => says("a", "waiting_permission", "action"));
  fireEvent.click(bell());
  fireEvent.click(summary());
  expect(texts(lines())).toHaveLength(1);
  const row = lines().querySelector("button") as HTMLElement;
  act(() => row.focus());
  on({ type: "agent_state", id: "a", ...agentStatus("working"), subagents: [] });
  expect(screen.queryByText("While you were away")).toBeNull();
  // The list keeps the focus.
  expect(list().contains(focused())).toBe(true);
});

test("the focus on a pending row never goes to the same agent's line in the summary", () => {
  away(["a", "b"], () => {
    says("a", "error", "action", { stop: LIMIT });
    // Less urgent (36.14), so its row is the one under a's.
    says("b", "waiting_you", "waiting");
  });
  fireEvent.click(bell());
  fireEvent.click(summary());
  expect(texts(lines())[0]).toStartWith("bwaiting for you");
  const row = list().querySelector(".inbox-pending[data-item=b]") as HTMLElement;
  act(() => row.focus());
  // It is drawn in a group now, a closed one: the row in its place takes the focus (36.11).
  says("b", "error", "action", { stop: LIMIT });
  expect(focused()).toBe(summary());
});

test("turned off, the summary shown goes; alone in the list, it is no empty list", () => {
  away([], () =>
    on({
      type: "pull_ended",
      project: project.id,
      worktree: worktree.id,
      number: 12,
      title: "Fix it",
      state: "merged",
    }),
  );
  act(() => useHive.setState({ inbox: [] }));
  fireEvent.click(bell());
  expect(list().textContent).toContain("Nothing pending");
  expect(list().textContent).not.toContain("No notifications");
  expect(summary().textContent).toContain("1 PR ended");
  act(() =>
    useHive.setState((s) => ({
      settings: {
        ...s.settings,
        notifications: { ...s.settings.notifications, away_minutes: 0 },
      },
    })),
  );
  expect(list().textContent).toContain("No notifications");
});

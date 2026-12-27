import { afterEach, expect, spyOn, test } from "bun:test";
import type { AgentState, AgentStatus } from "./protocol";
import {
  markAgent,
  REMIND_CHOICES,
  reminderLine,
  reminderNote,
  reminderTime,
  rests,
} from "./remind";
import { initialState, mostUrgent, muted, useHive } from "./store";
import { transport } from "./transport";
import { agentStatus } from "./transport/mock";

afterEach(() => useHive.setState(initialState, true));

const status = (state: AgentState, extra: Partial<AgentStatus> = {}): AgentStatus => ({
  ...agentStatus(state),
  subagents: [],
  ...extra,
});

test("the choices are 30 minutes, 1 hour and 09:00 of the next local day", () => {
  const at = (now: Date) => REMIND_CHOICES.map((c) => new Date(c.at(now)));
  const evening = new Date(2026, 11, 31, 23, 45);
  expect(at(evening)).toEqual([
    new Date(2027, 0, 1, 0, 15),
    new Date(2027, 0, 1, 0, 45),
    new Date(2027, 0, 1, 9, 0),
  ]);
  // After midnight, tomorrow is still the next day.
  expect(at(new Date(2026, 5, 1, 0, 30))[2]).toEqual(new Date(2026, 5, 2, 9, 0));
});

test("a reminder's time says the day only when it is not today", () => {
  const now = new Date(2026, 11, 26, 14, 0);
  const said = (...at: [number, number, number, number, number]) =>
    reminderTime(new Date(...at).getTime(), now);
  expect(said(2026, 11, 26, 14, 30)).toBe("at 14:30");
  expect(said(2026, 11, 27, 0, 5)).toBe("tomorrow at 00:05");
  expect(said(2027, 0, 2, 9, 0)).toBe("on Jan 2 at 09:00");
  const at = new Date();
  at.setHours(23, 59, 0, 0);
  const waits = status("waiting_you", { remind_at: at.getTime() });
  expect(reminderNote(waits)).toBe("reminder at 23:59");
  expect(reminderLine(waits)).toBe("Reminder at 23:59");
  expect(reminderNote(status("waiting_you"))).toBeUndefined();
  expect(reminderLine(undefined)).toBeUndefined();
});

test("an agent that waits or is idle may be marked, one at work or over may not", () => {
  const all: AgentState[] = [
    "waiting_permission",
    "waiting_plan",
    "waiting_answer",
    "waiting_you",
    "error",
    "idle",
    "working",
    "with_subagents",
    "ended",
  ];
  expect(all.filter((s) => rests(status(s)))).toEqual(all.slice(0, 6));
  expect(rests(undefined)).toBe(false);
});

test("the mark goes to the agent's own host, by its session id", () => {
  const sent = spyOn(transport, "markAgent").mockResolvedValue();
  markAgent("s1", { kind: "keep" });
  markAgent("gpu-box s1", { kind: "clear" });
  expect(sent.mock.calls).toEqual([
    ["s1", { kind: "keep" }, null],
    ["s1", { kind: "clear" }, "gpu-box"],
  ]);
  sent.mockRestore();
});

test("an agent put off is muted in any state, and a collapsed node shows any other first", () => {
  const off = status("waiting_permission", { pending: false, remind_at: 9 });
  expect(muted(off)).toBe(true);
  expect(muted(status("waiting_permission"))).toBe(false);
  expect(muted(status("idle", { pending: true }))).toBe(false);
  expect(muted(status("idle"))).toBe(false);
  expect(muted(status("waiting_you", { pending: false }))).toBe(true);
  expect(muted(undefined)).toBe(false);
  const agent = (id: string) => ({ id, project: null, worktree: null, cwd: null, terminal: 1 });
  const idle = status("idle");
  useHive.setState({ agentStates: { a: off, b: idle } });
  const top = (...ids: string[]) => mostUrgent(useHive.getState(), ids.map(agent));
  expect(top("a", "b")).toBe(idle);
  expect(top("b", "a")).toBe(idle);
  expect(top("a")).toBe(off);
});

test("one kept pending while idle ranks as one that waits for you, above one at work", () => {
  const agent = (id: string) => ({ id, project: null, worktree: null, cwd: null, terminal: 1 });
  const kept = status("idle", { pending: true, kept: true });
  const works = status("with_subagents");
  const seen = status("waiting_you", { pending: false });
  const failed = status("error");
  useHive.setState({ agentStates: { kept, works, seen, failed, idle: status("idle") } });
  const top = (...ids: string[]) => mostUrgent(useHive.getState(), ids.map(agent));
  for (const other of ["works", "seen", "idle"]) {
    expect(top("kept", other)).toBe(kept);
    expect(top(other, "kept")).toBe(kept);
  }
  expect(top("kept", "failed")).toBe(failed);
  expect(top("idle", "works")).toBe(works);
});

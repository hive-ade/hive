import { afterEach, beforeEach, expect, test } from "bun:test";
import { attention } from "./attention";
import type { AgentState } from "./protocol";
import { apply } from "./reduce";
import { initialState, markInboxRead, useHive } from "./store";
import { agentStatus } from "./transport/mock";

beforeEach(() => useHive.setState(initialState, true));
// The next test file starts from a clean store too.
afterEach(() => useHive.setState(initialState, true));

/** What the user asked of the agent (36.9), and whether the state alerts. */
type Asked = { kept?: boolean; remind_at?: number; alert?: "finished" };
const detect = (id: string, channel: number) =>
  apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
const state = (id: string, s: AgentState, pending?: boolean, asked: Asked = {}) => {
  const status = agentStatus(s);
  apply({
    type: "agent_state",
    id,
    ...status,
    pending: pending ?? status.pending,
    subagents: [],
    ...asked,
  });
};

test("nothing needs the user without agents", () => {
  expect(attention(useHive.getState())).toEqual({ pending: [], unseen: 0, urgent: null });
});

test("counts the service's pending agents, not a seen 🟠, and names the most urgent", () => {
  for (const [i, id] of ["work", "ask", "fail", "seen", "done"].entries()) detect(id, i + 1);
  state("work", "working");
  state("ask", "waiting_permission");
  state("fail", "error");
  state("seen", "waiting_you", false); // 15.6: looked at, no longer pending
  state("done", "waiting_you");
  const a = attention(useHive.getState());
  expect(a.pending.map((x) => x.id)).toEqual(["ask", "fail", "done"]);
  expect(a.unseen).toBe(3);
  expect(a.urgent?.state).toBe("waiting_permission");
  // Opening the bell clears its count; the pending list stays until the states change.
  markInboxRead();
  expect(attention(useHive.getState()).unseen).toBe(0);
  expect(attention(useHive.getState()).pending).toHaveLength(3);
  // A new 🟡 counts again.
  state("fail", "waiting_answer");
  expect(attention(useHive.getState()).unseen).toBe(1);
});

test("an agent kept pending stays counted after the bell opens, until its state changes (36.9)", () => {
  const unseen = () => attention(useHive.getState()).unseen;
  detect("a", 1);
  detect("b", 2);
  state("a", "waiting_you");
  state("b", "waiting_you");
  markInboxRead();
  expect(unseen()).toBe(0);
  // Kept after it was seen: it counts again, and opening the bell changes nothing.
  state("a", "waiting_you", true, { kept: true });
  expect(unseen()).toBe(1);
  markInboxRead();
  expect(unseen()).toBe(1);
  // The same state sent again (looked at) neither.
  state("a", "waiting_you", true, { kept: true });
  markInboxRead();
  expect(unseen()).toBe(1);
  // Kept no more: it needs the user still, seen.
  state("a", "waiting_you", true);
  expect(unseen()).toBe(0);
  expect(attention(useHive.getState()).pending).toHaveLength(2);
  // A turn that ends in the same state is news, and so is another state.
  state("a", "waiting_you", true, { kept: true });
  state("a", "waiting_you", true, { alert: "finished" });
  expect(unseen()).toBe(1);
  state("a", "waiting_you", true, { kept: true });
  state("a", "error");
  expect(unseen()).toBe(1);
});

test("the most urgent is a pending agent while there is one, whatever the others show (36.9)", () => {
  const urgent = () => attention(useHive.getState()).urgent;
  for (const [i, id] of ["off", "theirs", "work", "idle"].entries()) detect(id, i + 1);
  state("work", "working");
  // Put off: calm, even on a dialog.
  state("off", "waiting_permission", false, { remind_at: 9 });
  expect(urgent()?.state).toBe("working");
  // A teammate's dialog, which does not alert this user, and an idle agent kept pending.
  state("theirs", "waiting_permission", false);
  expect([urgent()?.state, urgent()?.pending]).toEqual(["waiting_permission", false]);
  state("idle", "idle", true, { kept: true });
  expect([urgent()?.state, urgent()?.pending]).toEqual(["idle", true]);
});

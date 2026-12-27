import { afterEach, beforeEach, expect, setSystemTime, test } from "bun:test";
import { AWAY_LIMIT, awayLines, awayText, followAway, LATE_MS, noteAgent, notePull } from "./away";
import { agentKey, keyed } from "./hosts";
import { forgetMentions, notify, SUMMARY_MS, summarize } from "./notify";
import type { AgentState, AgentStatus, Alert, HostMessage, Stop } from "./protocol";
import { apply } from "./reduce";
import {
  DEFAULT_SETTINGS,
  INBOX_LIMIT,
  initialState,
  pendingAgents,
  setFocused,
  useHive,
} from "./store";
import { agentStatus } from "./transport/mock";

// 36.13: what happens while the window is without the focus, as the bell's summary.

const START = Date.UTC(2026, 11, 27, 9);
const MINUTE = 60_000;
const LIMIT: Stop = { reason: "rate_limit", group: 7 };
let now = START;
let stop = () => {};

/** The clock moves `ms` ahead; nothing waits. */
const pass = (ms: number) => {
  now += ms;
  setSystemTime(now);
};
const minutes = (away_minutes: number) =>
  useHive.setState((s) => ({
    settings: { ...s.settings, notifications: { ...s.settings.notifications, away_minutes } },
  }));

beforeEach(() => {
  now = START;
  setSystemTime(now);
  // No tone, so no audio is asked for.
  const notifications = { ...DEFAULT_SETTINGS.notifications, volume: 0 };
  useHive.setState({ settings: { ...DEFAULT_SETTINGS, notifications }, focused: true });
  stop = followAway();
});
afterEach(() => {
  stop();
  forgetMentions();
  setSystemTime();
  useHive.setState(initialState, true);
});

/** `m` as the app takes it: presented, then stored (`connect.ts`). */
function on(m: HostMessage) {
  const message = keyed(m);
  notify(message, useHive.getState(), now, now);
  apply(message);
}
const agent = (id: string, host?: string) => {
  on({ type: "agent_detected", channel: 1, id, project: null, worktree: null, cwd: null, host });
  on({ type: "agent_title", channel: 1, id, title: id, host });
};
/** What the service says a new state alerts as (`Alert::entering`). */
const ALERT: Partial<Record<AgentState, Alert>> = {
  waiting_you: "waiting",
  waiting_permission: "action",
  waiting_plan: "action",
  waiting_answer: "action",
  error: "action",
};
type Extra = Partial<AgentStatus> & { host?: string };
const says = (id: string, state: AgentState, extra: Extra = {}) => {
  const status = agentStatus(state, null, now, ALERT[state] ?? null);
  on({ type: "agent_state", id, ...status, subagents: [], ...extra });
};
/** `id` ends its turn, as the service says it. */
const finishes = (id: string, extra: Extra = {}) =>
  says(id, "waiting_you", { alert: "finished", ...extra });
const ended = (number: number, host?: string) =>
  on({
    type: "pull_ended",
    project: "/repo",
    worktree: "/repo/w",
    number,
    title: "Fix",
    state: "merged",
    host,
  });

/** The summary shown, by kind: names, and the pull requests' numbers. */
function shown() {
  const s = useHive.getState();
  if (!s.away) return null;
  const { waiting, failed, finished, pulls } = awayLines(s.away, pendingAgents(s));
  return {
    waiting,
    failed: failed.map((x) => x.text),
    finished: finished.map((x) => x.text),
    pulls: pulls.map((x) => x.offer.number),
  };
}
const nothing = { waiting: [], failed: [], finished: [], pulls: [] };

/** Away for `ms`, in which `what` happens at its start. */
function away(ms: number, what: () => void = () => finishes("a")) {
  setFocused(false);
  what();
  pass(ms);
  setFocused(true);
}

test("an absence counts from the setting's minutes, not a moment less", () => {
  agent("a");
  away(10 * MINUTE - 1);
  expect(useHive.getState().away).toBeNull();
  away(10 * MINUTE);
  expect(useHive.getState().away).toMatchObject({ at: now });
  expect(shown()).toEqual({ ...nothing, finished: ["a finished"] });
  // Its line is the alert the bell keeps.
  const { id: _, ...alert } = useHive.getState().inbox[0] as { id: number };
  expect(useHive.getState().away?.agents[0]?.ended).toEqual(alert as never);
});

test("the focus back for a moment starts another absence, without what came before it", () => {
  agent("a");
  agent("b");
  away(6 * MINUTE);
  away(6 * MINUTE, () => finishes("b"));
  expect(useHive.getState().away).toBeNull();
  away(10 * MINUTE, () => finishes("b"));
  expect(shown()?.finished).toEqual(["b finished"]);
});

test("off, there is no summary, however long; another time is that time", () => {
  agent("a");
  minutes(0);
  away(600 * MINUTE);
  expect(useHive.getState().away).toBeNull();
  minutes(1);
  away(MINUTE);
  expect(shown()?.finished).toEqual(["a finished"]);
});

test("what happens with the focus is no news, and an absence with none keeps the last summary", () => {
  agent("a");
  finishes("a");
  away(20 * MINUTE, () => {});
  expect(useHive.getState().away).toBeNull();
  away(20 * MINUTE);
  const last = useHive.getState().away;
  expect(shown()?.finished).toEqual(["a finished"]);
  away(20 * MINUTE, () => says("a", "working"));
  expect(useHive.getState().away).toBe(last);
  // One with something takes its place.
  away(20 * MINUTE, () => says("a", "error"));
  expect(shown()).toEqual({ ...nothing, failed: ["a failed"] });
});

test("a page loaded without the focus is away since then, and knows nothing of before", () => {
  agent("a");
  setFocused(false);
  finishes("a");
  pass(9 * MINUTE);
  stop();
  stop = followAway();
  pass(9 * MINUTE);
  setFocused(true);
  expect(useHive.getState().away).toBeNull();
  // The snapshot after a reload alerts for nothing, so it is no news.
  setFocused(false);
  stop();
  stop = followAway();
  says("a", "waiting_you", { alert: null });
  pass(10 * MINUTE);
  setFocused(true);
  expect(useHive.getState().away).toBeNull();
});

test("an agent is one line, its last outcome", () => {
  for (const id of ["a", "b", "c", "d"]) agent(id);
  away(30 * MINUTE, () => {
    // It finished, then failed; the other way round; it finished twice.
    finishes("a");
    says("a", "working");
    pass(MINUTE);
    says("a", "error");
    says("b", "error");
    says("b", "working");
    finishes("b");
    finishes("c");
    says("c", "working");
    finishes("c");
    // It finished, then asks.
    finishes("d");
    says("d", "working");
    says("d", "waiting_permission");
  });
  expect(shown()).toEqual({
    waiting: ["d"],
    failed: ["a failed"],
    finished: ["c finished", "b finished"],
    pulls: [],
  });
  expect(useHive.getState().away?.agents.find((x) => x.agent === "a")?.ended?.at).toBe(
    START + MINUTE,
  );
});

test("one that waits is read live: answered before or after the return, it says so no more", () => {
  for (const id of ["a", "b", "c", "d"]) agent(id);
  says("d", "waiting_plan");
  away(20 * MINUTE, () => {
    says("a", "waiting_permission");
    says("b", "waiting_answer");
    // Answered elsewhere, and nothing else to say of it.
    says("a", "working");
    // It finished before it asked: that is still so.
    finishes("c");
    says("c", "waiting_plan");
  });
  // `d` waited before the absence: the list has it, the summary does not.
  expect(shown()).toEqual({ ...nothing, waiting: ["c", "b"] });
  says("b", "working");
  says("c", "working");
  expect(shown()).toEqual({ ...nothing, finished: ["c finished"] });
  // Waiting again is after the absence.
  says("b", "waiting_answer");
  says("c", "waiting_answer");
  expect(shown()).toEqual({ ...nothing, finished: ["c finished"] });
});

test("one told idle after it failed still failed; one that waits otherwise waits", () => {
  for (const id of ["a", "b", "c", "d"]) agent(id);
  says("b", "error");
  away(20 * MINUTE, () => {
    says("a", "error", { stop: LIMIT });
    says("a", "waiting_you", { stop: LIMIT, failed: true });
    // It failed before the absence.
    says("b", "waiting_you", { failed: true });
    // It worked in between.
    says("c", "error");
    says("c", "working");
    says("c", "waiting_you");
    // It ended a turn since, whose prompt was not heard: the service's mark is gone.
    says("d", "error");
    says("d", "waiting_you");
  });
  expect(shown()).toEqual({ ...nothing, waiting: ["d", "c", "b"], failed: ["a failed"] });
});

test("an agent that is gone keeps how it ended, not that it waited", () => {
  for (const id of ["a", "b"]) agent(id);
  away(20 * MINUTE, () => {
    finishes("a");
    on({ type: "agent_removed", channel: 1, id: "a" });
    says("b", "waiting_permission");
    on({ type: "agent_removed", channel: 1, id: "b" });
  });
  expect(shown()).toEqual({ ...nothing, finished: ["a finished"] });
  // Nothing else happened: no summary at all.
  agent("c");
  const last = useHive.getState().away;
  away(20 * MINUTE, () => {
    says("c", "waiting_permission");
    says("c", "working");
    // Seen as it came: it is not pending.
    says("c", "waiting_you", { pending: false });
  });
  expect(useHive.getState().away).toBe(last);
});

test("a silenced or grouped alert is in it, and the inbox's cap drops none of it", () => {
  agent("a");
  agent("b");
  away(20 * MINUTE, () => {
    finishes("a", { quiet: true });
    says("b", "error", { quiet: true, stop: LIMIT });
    for (let i = 0; i < INBOX_LIMIT; i++) {
      on({ type: "terminal_notification", channel: 9, title: "", body: `${i}`, notify: false });
    }
  });
  expect(useHive.getState().inbox.some((x) => "agent" in x)).toBe(false);
  expect(shown()).toEqual({ ...nothing, failed: ["b failed"], finished: ["a finished"] });
  expect(useHive.getState().away?.agents[0]?.ended?.stop).toEqual(LIMIT);
});

test("a pull request's end learned within 30 s of the return joins the summary", () => {
  agent("a");
  away(20 * MINUTE, () => {
    // Reopened, it ended again: one line.
    ended(1);
    ended(1);
    finishes("a");
  });
  const { at } = useHive.getState().away as { at: number };
  pass(LATE_MS);
  ended(2);
  expect(shown()).toEqual({ ...nothing, finished: ["a finished"], pulls: [2, 1] });
  expect(useHive.getState().away?.at).toBe(at);
  pass(1);
  ended(3);
  expect(shown()?.pulls).toEqual([2, 1]);
});

test("a late end alone makes the summary, in place of an older one", () => {
  ended(1);
  expect(useHive.getState().away).toBeNull();
  agent("a");
  away(20 * MINUTE);
  away(20 * MINUTE, () => {});
  pass(1000);
  ended(2);
  expect(shown()).toEqual({ ...nothing, pulls: [2] });
  expect(useHive.getState().away?.at).toBe(now - 1000);
  // Gone again within those seconds: it is news of both.
  setFocused(false);
  ended(3);
  expect(shown()?.pulls).toEqual([3, 2]);
  pass(10 * MINUTE);
  setFocused(true);
  expect(shown()).toEqual({ ...nothing, pulls: [3] });
  // Not after an absence too short to count.
  pass(MINUTE);
  away(MINUTE, () => {});
  ended(4);
  expect(shown()?.pulls).toEqual([3]);
});

test("the agents and pull requests of every host count, each its own", () => {
  const host = "gpu-box";
  apply({ type: "host_link", host, state: "connected" });
  agent("a");
  agent("a", host);
  away(20 * MINUTE, () => {
    finishes("a");
    says("a", "error", { host });
    ended(1);
    ended(1, host);
  });
  expect(shown()).toEqual({
    ...nothing,
    failed: ["a failed"],
    finished: ["a finished"],
    pulls: [1, 1],
  });
  expect(useHive.getState().away?.pulls.map((p) => p.host)).toEqual([host, undefined]);
});

/** A link of `host`'s, up once; then what its agents say as it drops and comes back. */
function linkOf(host: string) {
  const link = (state: "connected" | "reconnecting") =>
    on({ type: "host_link", host, state, reason: "gone", retry_secs: 1 } as HostMessage);
  link("connected");
  return (what: () => void) => {
    link("reconnecting");
    link("connected");
    what();
    pass(SUMMARY_MS);
    summarize(host, now);
  };
}

test("what a host's agents came to while its link was down is in it", () => {
  const host = "gpu-box";
  const relinked = linkOf(host);
  for (const id of ["a", "b", "c"]) agent(id, host);
  says("c", "waiting_permission", { host });
  away(20 * MINUTE, () =>
    relinked(() => {
      // The snapshot alerts for nothing, but one finishes just then.
      says("a", "error", { host, alert: null });
      says("c", "waiting_permission", { host, alert: null });
      finishes("b", { host });
    }),
  );
  expect(shown()).toEqual({ ...nothing, failed: ["a failed"], finished: ["b finished"] });
});

test("a teammate's agent told not pending until this app says whom it is alerted for still waits", () => {
  const host = "shared";
  const relinked = linkOf(host);
  for (const id of ["a", "b"]) agent(id, host);
  const [a] = [agentKey(host, "a")];
  // The snapshot after the welcome comes before `alert_for`'s answer (29.16).
  const again = () =>
    relinked(() => {
      for (const id of ["a", "b"]) {
        says(id, "waiting_permission", { host, pending: false, alert: null });
      }
      // B was answered while the link was down.
      says("b", "working", { host });
      says("a", "waiting_permission", { host, alert: null });
    });
  away(20 * MINUTE, () => {
    says("a", "waiting_permission", { host });
    says("b", "waiting_permission", { host });
    again();
  });
  expect(shown()).toEqual({ ...nothing, waiting: [a] });
  // The same with the summary shown.
  again();
  expect(shown()).toEqual({ ...nothing, waiting: [a] });
  // The link gone again before its summary: nothing is known to be answered.
  on({ type: "host_link", host, state: "reconnecting", reason: "gone", retry_secs: 1 });
  on({ type: "host_link", host, state: "connected" });
  says("a", "waiting_permission", { host, pending: false, alert: null });
  on({ type: "host_link", host, state: "reconnecting", reason: "gone", retry_secs: 1 });
  summarize(host, now);
  says("a", "waiting_permission", { host, alert: null });
  expect(shown()).toEqual({ ...nothing, waiting: [a] });
});

test("a host whose link comes back within 30 s of the return joins the summary", () => {
  const host = "late";
  const relinked = linkOf(host);
  for (const id of ["a", "b"]) agent(id, host);
  agent("c");
  away(20 * MINUTE, () => finishes("c"));
  const { at } = useHive.getState().away as { at: number };
  pass(LATE_MS);
  relinked(() => says("a", "waiting_permission", { host, alert: null }));
  const joined = { ...nothing, waiting: [agentKey(host, "a")], finished: ["c finished"] };
  expect(shown()).toEqual(joined);
  expect(useHive.getState().away?.at).toBe(at);
  // Later, the host's own summary says it.
  relinked(() => says("b", "error", { host, alert: null }));
  expect(shown()).toEqual(joined);
  // One back just before the return, whose summary comes just after it.
  setFocused(false);
  pass(20 * MINUTE);
  relinked(() => {
    says("b", "waiting_plan", { host, alert: null });
    setFocused(true);
  });
  expect(shown()).toEqual({ ...nothing, waiting: [agentKey(host, "b")] });
});

test("a reminder of one that had failed is no new failure", () => {
  for (const id of ["a", "b", "c"]) agent(id);
  says("a", "error");
  away(20 * MINUTE, () => {
    says("a", "error");
    // It failed in the absence, and was put off from another app: it still failed then.
    says("b", "error");
    pass(MINUTE);
    says("b", "error", { pending: false, alert: null });
    says("b", "error");
    // It failed, worked and failed.
    says("c", "error");
    says("c", "working");
    says("c", "error");
  });
  expect(shown()).toEqual({ ...nothing, waiting: ["a"], failed: ["c failed", "b failed"] });
  const at = (id: string) => useHive.getState().away?.agents.find((x) => x.agent === id)?.ended?.at;
  expect([at("b"), at("c")]).toEqual([START, START + MINUTE]);
});

test("each host has its own cap: one that floods it takes nobody else's lines", () => {
  const host = "flood";
  agent("mine");
  // One the app was never told of is no agent of anyone's.
  const flood = Array.from({ length: AWAY_LIMIT + 1 }, (_, i) => `a${i}`);
  // The first, which the cap drops, and the last come as the app's messages. Those between are
  // noted as `notify` notes them: each message copies the store, which grows with the flood.
  const told = (i: number) => i === 0 || i >= AWAY_LIMIT - 1;
  for (const [i, id] of flood.entries()) if (told(i)) agent(id, host);
  away(20 * MINUTE, () => {
    says("mine", "error");
    ended(1);
    for (const [i, id] of flood.entries()) {
      if (told(i)) {
        finishes(id, { host });
        ended(i + 10, host);
        continue;
      }
      const line = { agent: agentKey(host, id), state: "waiting_you", at: now } as const;
      const status = { alert: "finished", pending: true, failed: false } as const;
      noteAgent({ ...line, text: `${id} finished` }, status, undefined);
      const offer = { worktree: "/repo/w", number: i + 10, title: "Fix", state: "merged" } as const;
      notePull({ at: now, text: "", host, offer });
    }
    finishes("unknown", { host });
  });
  const lines = shown();
  expect(lines?.failed).toEqual(["mine failed"]);
  expect(lines?.finished).toHaveLength(AWAY_LIMIT);
  expect(lines?.finished.slice(0, 1)).toEqual([`a${AWAY_LIMIT} finished`]);
  expect(lines?.finished).not.toContain("a0 finished");
  expect(lines?.pulls).toHaveLength(AWAY_LIMIT + 1);
  expect(lines?.pulls.at(-1)).toBe(1);
  expect(lines?.pulls).not.toContain(10);
});

test("the summary counts each kind", () => {
  const item = { agent: "a", state: "error", at: 0, text: "" } as const;
  const offer = { worktree: "w", number: 1, title: "", state: "merged" } as const;
  const pull = { at: 0, text: "", offer };
  expect(awayText({ waiting: [], failed: [], finished: [], pulls: [] })).toBe("");
  expect(awayText({ waiting: ["a", "b"], failed: [item], finished: [], pulls: [pull] })).toBe(
    "2 waiting · 1 failed · 1 PR ended",
  );
  expect(awayText({ waiting: [], failed: [], finished: [item], pulls: [pull, pull] })).toBe(
    "1 finished · 2 PRs ended",
  );
});

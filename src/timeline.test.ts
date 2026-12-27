import { expect, test } from "bun:test";
import type { Bar, BarState, Lane } from "./protocol";
import {
  barAt,
  barLasted,
  barName,
  barTime,
  clockSeconds,
  endedIn,
  exactly,
  grown,
  grows,
  how,
  known,
  laneName,
  lasted,
  marks,
  moved,
  placeOf,
  rows,
  totalled,
  turnLabel,
  turnTime,
  untold,
  waits,
} from "./timeline";

const S = 1000;
const MIN = 60 * S;
const HOUR = 60 * MIN;

const ALIVE = { ended: false, inIt: false };
let made = 0;
const bar = (start: number, end: number | null, how: BarState = "ok", by?: string): Bar => ({
  n: ++made,
  start,
  end,
  how,
  ...(by && { by }),
});
const lane = (bars: Bar[], kind: Lane["kind"] = "tool", name: string | null = "Bash"): Lane => ({
  kind,
  name,
  total: { ms: 0, running: false, unsure: false },
  calls: 0,
  bars,
});

test("a time reads in its two largest units, at a glance and to the tenth", () => {
  const said: [number, string, string][] = [
    [0, "0 ms", "0 ms"],
    [120.4, "120 ms", "120 ms"],
    [999, "999 ms", "999 ms"],
    [S, "1 s", "1 s"],
    [3299, "3.2 s", "3.2 s"],
    [9999, "9.9 s", "9.9 s"],
    [10 * S, "10 s", "10 s"],
    [42_350, "42 s", "42.3 s"],
    [MIN - 1, "59 s", "59.9 s"],
    [MIN, "1 min", "1 min"],
    [14 * MIN + 3200, "14 min 3 s", "14 min 3.2 s"],
    [HOUR - 1, "59 min 59 s", "59 min 59.9 s"],
    [HOUR, "1 h", "1 h"],
    [2 * HOUR + 5 * MIN + 3 * S, "2 h 5 min", "2 h 5 min 3 s"],
    [26 * HOUR + 1 * S, "26 h", "26 h 1 s"],
  ];
  for (const [ms, glance, exact] of said) {
    expect([ms, lasted(ms), exactly(ms)]).toEqual([ms, glance, exact]);
  }
});

test("a turn's hour names its day when that is not today's", () => {
  const at = new Date(2026, 11, 26, 9, 5, 7).getTime();
  expect(clockSeconds(at)).toBe("09:05:07");
  expect(turnTime(at, new Date(2026, 11, 26, 23))).toBe("09:05");
  expect(turnTime(at, new Date(2026, 11, 27, 1))).toBe("Dec 26, 09:05");
  const turn = { n: 1, start_ms: at, ms: 41 * MIN, prompted: true, calls: 34 };
  const today = new Date(at);
  expect(turnLabel({ ...turn, how: "ok" }, { since: 5000, inIt: false }, today)).toBe(
    "09:05 · 41 min · 34 calls · finished",
  );
  // Only the one that goes on grows.
  const running = { ...turn, how: "running" as const, calls: 1 };
  expect(turnLabel(running, { since: 5000, inIt: false }, today)).toBe(
    "09:05 · 41 min 5 s · 1 call · going on",
  );
  // Its agent ended in it: it goes on no more.
  expect(turnLabel(running, { since: 0, inIt: true }, today)).toBe(
    "09:05 · 41 min · 1 call · until the agent ended",
  );
});

test("an axis has at most five marks past its start, a round step apart", () => {
  expect(marks(1)).toEqual([0, 1]);
  expect(marks(MIN)).toEqual([0, 15, 30, 45, 60].map((n) => n * S));
  expect(marks(5 * MIN)).toEqual([0, 1, 2, 3, 4, 5].map((n) => n * MIN));
  expect(marks(5 * MIN + 1)).toEqual([0, 2, 4].map((n) => n * MIN));
  // Longer than any step there is.
  expect(marks(1000 * 24 * HOUR)).toHaveLength(6);
  for (let ms = 1; ms < 1e12; ms = Math.ceil(ms * 1.37)) {
    const all = marks(ms);
    expect(all.length).toBeLessThanOrEqual(6);
    expect(all.length).toBeGreaterThanOrEqual(2);
    expect(all.at(-1)).toBeLessThanOrEqual(ms);
  }
});

test("what goes on grows with the time since, the rest does not", () => {
  expect(grown({ ms: 5, running: true }, 7)).toBe(12);
  expect(grown({ ms: 5, running: false }, 7)).toBe(5);
  const shown = (bars: Bar[]) => ({
    n: 1,
    ms: 1,
    partial: false,
    waited: { ms: 0, running: false, unsure: false },
    lanes: [lane([bar(0, 1)]), lane(bars)],
  });
  expect(grows(null, undefined)).toBe(false);
  expect(grows(null, "running")).toBe(true);
  expect(grows(shown([bar(0, 1)]), "ok")).toBe(false);
  expect(grows(shown([bar(0, 1), bar(0, null, "running")]), "ok")).toBe(true);
});

test("a bar says what it is, when, for how long and how it went", () => {
  const from = new Date(2026, 11, 26, 9, 0, 0).getTime();
  const say = (of: Lane) => {
    const one = of.bars[0] as Bar;
    return [
      barName(of, one),
      barTime(of, one, from),
      barLasted(of, one, 65 * S),
      how(of, one, ALIVE),
    ];
  };
  expect(say(lane([bar(5 * S, 8 * S, "failed")]))).toEqual([
    "Bash",
    "09:00:05 – 09:00:08",
    "3 s",
    "failed",
  ]);
  expect(say(lane([bar(5 * S, null, "running")], "subagent", "Explore"))).toEqual([
    "Subagent Explore",
    "since 09:00:05",
    "1 min",
    "running",
  ]);
  expect(say(lane([bar(5 * S, 9 * S, "unfinished")], "subagent", null))).toEqual([
    "Subagent",
    "09:00:05 – 09:00:09",
    "at most 4 s",
    "its end was not reported",
  ]);
  expect(say(lane([bar(5 * S, 5 * S, "asking")]))).toEqual([
    "Bash",
    "asked at 09:00:05",
    "—",
    "asked for your permission, not known to run",
  ]);
  expect(say(lane([bar(5 * S, null, "running", "Explore")], "permission", null))).toEqual([
    "Waiting: permission (Explore)",
    "since 09:00:05",
    "1 min",
    "no answer known yet",
  ]);
  expect(say(lane([bar(5 * S, 6 * S)], "plan", null))).toEqual([
    "Waiting: plan",
    "09:00:05 – 09:00:06",
    "1 s",
    "answered",
  ]);
  // One stamped after now has taken no time yet.
  expect(barLasted(lane([]), bar(9, null, "running"), 5)).toBe("0 ms");
  expect(laneName(lane([], "compaction", null))).toBe("Compaction");
  const kinds = ["tool", "subagent", "compaction", "permission", "plan", "answer"] as const;
  expect(kinds.filter(waits)).toEqual(["permission", "plan", "answer"]);
});

test("a wait and a run that cannot be told apart are said as the bounds they are", () => {
  const say = (of: Lane, one: Bar) => [barLasted(of, one, 65 * S), how(of, one, ALIVE)];
  const unsure = (end: number | null, how: BarState) => ({ ...bar(5 * S, end, how), unsure: true });
  const [bash, permission] = [lane([]), lane([], "permission", null)];
  expect(say(permission, unsure(null, "running"))).toEqual(["up to 1 min", "no answer known yet"]);
  expect(say(permission, unsure(7 * S, "ok"))).toEqual(["up to 2 s", "answered, not known when"]);
  // The agent did something else beside it: no bound at all.
  const lost = [bar(5 * S, null, "unfinished"), bar(5 * S, 7 * S, "unfinished")] as const;
  for (const one of lost) {
    expect(say(permission, one)).toEqual(["—", "not known when it was answered"]);
    expect(barTime(permission, one, 0)).toStartWith("since ");
  }
  expect(untold([bash, lane([lost[0]], "permission", null)])).toBe(true);
  expect(untold([lane([lost[1]]), lane([bar(0, 1)], "permission", null)])).toBe(false);
  // A command that did not say how long it ran: its end is all there is.
  const over = { ...bar(7 * S, 7 * S, "failed"), unsure: true };
  expect(say(bash, over)).toEqual(["—", "failed"]);
  expect(barTime(bash, over, 0)).toStartWith("ended at ");
  expect(known(lane([over]))).toBe(false);
  expect(known(lane([{ ...over, how: "ok" }], "permission", null))).toBe(true);
  const total = { ms: MIN, running: true, unsure: true };
  expect(totalled(total, S, "permission")).toBe("up to 1 min 1 s");
  expect(totalled(total, S, "tool")).toBe("at least 1 min 1 s");
  expect(totalled({ ...total, running: false, unsure: false }, S, "permission")).toBe("1 min");
});

test("what the agent's end cut short says so, and only that", () => {
  const [bash, permission] = [lane([]), lane([], "permission", null)];
  const open = bar(0, null, "running");
  const cut = bar(0, 5, "interrupted");
  const said = (ended: boolean, inIt: boolean) =>
    [how(bash, open, { ended, inIt }), how(permission, open, { ended, inIt })].concat(
      how(permission, cut, { ended, inIt }),
      how(permission, { ...cut, by: "Explore" }, { ended, inIt }),
      how(bash, cut, { ended, inIt }),
    );
  const [agent, its] = ["until the agent ended", "until its turn ended"];
  expect(said(false, false)).toEqual(["running", "no answer known yet", its, its, "interrupted"]);
  expect(said(true, false)).toEqual([agent, agent, its, its, "interrupted"]);
  expect(said(true, true)).toEqual([agent, agent, agent, its, "interrupted"]);
  const turn = (n: number, how: BarState) => ({
    ...{ n, start_ms: 0, ms: 1, prompted: true, calls: 0 },
    how,
  });
  const [last, first] = [turn(9, "unfinished"), turn(1, "unfinished")];
  // They ended at 1 ms.
  expect(endedIn([last, first], last, 1)).toBe(true);
  expect(endedIn([last, first], last, 2001)).toBe(true);
  expect(endedIn([last, first], last, 2002)).toBe(false);
  expect(endedIn([last, first], last, null)).toBe(false);
  expect(endedIn([last, first], first, 1)).toBe(false);
  expect(endedIn([turn(9, "ok")], turn(9, "ok"), 1)).toBe(false);
  expect(endedIn([turn(9, "running")], turn(9, "running"), HOUR)).toBe(true);
});

test("a lane's total is known when the end of something in it is", () => {
  expect(known(lane([bar(0, 1, "unfinished"), bar(1, 1, "asking")]))).toBe(false);
  expect(known(lane([bar(0, 1, "unfinished"), bar(1, 2)]))).toBe(true);
});

test("the keys go from bar to bar in a lane, and to the nearest in time of the next", () => {
  const lanes = [
    lane([bar(0, 1), bar(50, 60), bar(100, 110)]),
    lane([bar(10, 20), bar(45, 50), bar(56, 58), bar(300, 310)]),
  ];
  const at = { lane: 0, bar: 1 };
  expect(moved(lanes, at, "ArrowLeft")).toEqual({ lane: 0, bar: 0 });
  expect(moved(lanes, { lane: 0, bar: 0 }, "ArrowLeft")).toEqual({ lane: 0, bar: 0 });
  expect(moved(lanes, at, "ArrowRight")).toEqual({ lane: 0, bar: 2 });
  expect(moved(lanes, { lane: 0, bar: 2 }, "ArrowRight")).toEqual({ lane: 0, bar: 2 });
  expect(moved(lanes, at, "Home")).toEqual({ lane: 0, bar: 0 });
  expect(moved(lanes, at, "End")).toEqual({ lane: 0, bar: 2 });
  expect(moved(lanes, at, "ArrowDown")).toEqual({ lane: 1, bar: 1 });
  expect(moved(lanes, { lane: 1, bar: 3 }, "ArrowUp")).toEqual({ lane: 0, bar: 2 });
  expect(moved(lanes, at, "ArrowUp")).toEqual(at);
  expect(moved(lanes, { lane: 1, bar: 3 }, "ArrowDown")).toEqual({ lane: 1, bar: 3 });
  expect(moved(lanes, at, "a")).toBeUndefined();
  // A turn with nothing in it yet.
  expect(moved([], { lane: 0, bar: 0 }, "ArrowDown")).toEqual({ lane: 0, bar: 0 });
  expect(moved([], { lane: 0, bar: 0 }, "End")).toEqual({ lane: 0, bar: 0 });
});

test("a bar is found by its number wherever it is now", () => {
  const [a, b, c] = [bar(0, 1), bar(5, 6), bar(3, 4)];
  const lanes = [lane([a]), lane([c, b])];
  expect(placeOf(lanes, a.n)).toEqual({ lane: 0, bar: 0 });
  expect(placeOf(lanes, b.n)).toEqual({ lane: 1, bar: 1 });
  expect(placeOf([lane([b])], b.n)).toEqual({ lane: 0, bar: 0 });
  expect(placeOf([lane([b])], a.n)).toBeUndefined();
  expect(placeOf(lanes, undefined)).toBeUndefined();
});

test("the pointer takes the bar on top under it, else the nearest within reach", () => {
  const of = lane([bar(0, 1000), bar(100, 101), bar(1200, 1201), bar(1500, null, "running")]);
  const at = (ms: number) => barAt(of, ms, 1600, { slack: 20, least: 30 });
  expect(at(100)).toBe(1);
  expect(at(50)).toBe(0);
  // Inside the long one, the short one is as wide as it is drawn: 30 ms here.
  expect(at(99)).toBe(0);
  expect(at(130)).toBe(1);
  expect(at(131)).toBe(0);
  expect(at(1019)).toBe(0);
  expect(at(1020)).toBe(0);
  expect(at(1021)).toBeUndefined();
  expect(at(1180)).toBe(2);
  expect(at(1179)).toBeUndefined();
  expect(at(1250)).toBe(2);
  expect(at(1251)).toBeUndefined();
  expect(at(1600)).toBe(3);
  expect(at(1700)).toBeUndefined();
  // Of two there, the later: it is drawn over the other.
  const none = { slack: 0, least: 0 };
  expect(barAt(lane([bar(0, 10), bar(0, 10)]), 5, 10, none)).toBe(1);
  expect(barAt(lane([bar(0, 5), bar(1, 9)]), 5, 10, { slack: 0, least: 20 })).toBe(1);
  // But a failed one is over the later ones, and a dashed one under the earlier.
  const three = lane([
    bar(0, 9, "failed"),
    bar(1, 9),
    bar(2, 9, "unfinished"),
    bar(3, 9, "asking"),
  ]);
  expect(barAt(three, 5, 10, none)).toBe(0);
  expect(barAt(lane(three.bars.slice(1)), 5, 10, none)).toBe(0);
  expect(barAt(lane(three.bars.slice(2)), 5, 10, none)).toBe(1);
  // Two as near: the same; out of the reach of both: none.
  expect(barAt(lane([bar(0, 10), bar(20, 100)]), 15, 100, { slack: 5, least: 0 })).toBe(1);
  expect(barAt(lane([bar(0, 10), bar(20, 100)]), 15, 100, { slack: 4, least: 0 })).toBeUndefined();
});

test("the table has every bar of every lane, by its start", () => {
  const a = lane([bar(5, 6), bar(30, 31)]);
  const b = lane([bar(10, 11)], "compaction", null);
  expect(rows([a, b]).map(({ lane, bar }) => [lane.kind, bar.start])).toEqual([
    ["tool", 5],
    ["compaction", 10],
    ["tool", 30],
  ]);
});

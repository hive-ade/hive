import type { Bar, BarState, Lane, ServiceMessage, Timeline, TurnLanes } from "../protocol";
import type { Transport } from "./index";

// The fake service's timelines (37.8), as `hive::timeline`: every fake agent did the same three
// turns, the last of which goes on.

const S = 1000;
const MIN = 60 * S;

/** How long after it was asked for the running turn makes another call, which is sent. */
export const MORE_MS = 1500;
/** How long the running turn had lasted when it was first asked for. */
export const RUNNING_MS = 4 * MIN + 10 * S;

/** A bar, numbered once it is in its turn. */
const bar = (start: number, end: number | null, how: BarState = "ok", by?: string): Bar => ({
  n: 0,
  start,
  end,
  how,
  ...(by !== undefined && { by }),
});

/** A lane of bars that do not overlap, `ms` into its turn; a tool's calls are its bars. */
function lane(kind: Lane["kind"], name: string | null, ms: number, bars: Bar[], calls = 0): Lane {
  const known = bars.filter((b) => b.how !== "unfinished" && b.how !== "asking");
  const total = {
    ms: known.reduce((sum, b) => sum + (b.end ?? ms) - b.start, 0),
    running: known.some((b) => b.how === "running"),
    unsure: known.some((b) => b.unsure),
  };
  return { kind, name, total, calls: kind === "tool" ? bars.length : calls, bars };
}

/** When the running turn asked for a permission. */
const ASKED = 200 * S;

const reads = (from: number, count: number) =>
  Array.from({ length: count }, (_, i) => bar(from + i * 7 * S, from + i * 7 * S + 40 + i * 9));

/** `lanes` with a number for each bar that stays its own as its lane grows. */
const numbered = (turn: number, lanes: Lane[]): Lane[] =>
  lanes.map((lane, l) => ({
    ...lane,
    bars: lane.bars.map((bar, i) => ({ ...bar, n: turn * 1000 + l * 100 + i })),
  }));

/** The finished turns: one whose first calls are gone, and one the user stopped. */
const FIRST: Omit<TurnLanes, "n"> = {
  ms: 6 * MIN,
  partial: true,
  waited: { ms: 0, running: false, unsure: false },
  lanes: numbered(1, [lane("tool", "Grep", 0, [bar(5 * MIN, 5 * MIN + 300)])]),
};
const SECOND: Omit<TurnLanes, "n"> = {
  ms: 14 * MIN + 3 * S,
  partial: false,
  waited: { ms: 3 * MIN + 20 * S, running: false, unsure: true },
  lanes: numbered(2, [
    lane("tool", "Read", 0, reads(4 * S, 9)),
    lane("tool", "Bash", 0, [
      bar(75 * S, 3 * MIN, "failed"),
      bar(6 * MIN, 9 * MIN),
      bar(13 * MIN, 14 * MIN + 3 * S, "interrupted"),
    ]),
    lane("permission", null, 0, [
      bar(3 * MIN + 10 * S, 6 * MIN),
      { ...bar(8 * MIN, 8 * MIN + 30 * S, "ok", "Explore"), unsure: true },
    ]),
    lane("subagent", "Explore", 0, [bar(7 * MIN, 11 * MIN + 12 * S)], 23),
    lane("compaction", null, 0, [bar(11 * MIN + 20 * S, 12 * MIN + 5 * S)]),
    lane("tool", "Edit", 0, [bar(12 * MIN + 10 * S, 13 * MIN, "unfinished")]),
  ]),
};

/**
 * The turn that goes on, `ms` into it, with a call `more` than it had: a command runs while another
 * asks for a permission, or runs already; the call more leaves nobody to tell which.
 */
function third(ms: number, more: boolean): Omit<TurnLanes, "n"> {
  const read = reads(3 * S, 6);
  if (more) read.push(bar(ms - 200, ms - 150));
  return {
    ms,
    partial: false,
    waited: more
      ? { ms: 0, running: false, unsure: false }
      : { ms: ms - ASKED, running: true, unsure: true },
    lanes: numbered(3, [
      lane("tool", "Read", ms, read),
      lane("tool", "Bash", ms, [
        bar(50 * S, 65 * S, "failed"),
        bar(70 * S, 130 * S),
        bar(150 * S, null, "running"),
      ]),
      lane("tool", "Write", ms, [bar(ASKED, ASKED, "asking")]),
      lane("permission", null, ms, [
        more ? bar(ASKED, null, "unfinished") : { ...bar(ASKED, null, "running"), unsure: true },
      ]),
    ]),
  };
}

/** `later` sends an answer; `now` is the service's clock. */
export function mockTimeline(later: (message: ServiceMessage) => void, now = Date.now) {
  /** When each agent's running turn began, from when it was first asked for. */
  const began = new Map<string, number>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const send = (id: string, turn: number | null, more: boolean) => {
    const at_ms = now();
    const start = began.get(id) ?? at_ms - RUNNING_MS;
    began.set(id, start);
    const ms = at_ms - start;
    const lanes = [FIRST, SECOND, third(ms, more)];
    const told = (n: number, before: number, how: BarState, calls: number) => ({
      n,
      start_ms: start - before,
      ms: lanes[n - 1]?.ms ?? 0,
      how,
      prompted: n > 1,
      calls,
    });
    const shown = turn ?? 3;
    const of = lanes[shown - 1];
    const timeline: Timeline = {
      at_ms,
      turns: [
        told(3, 0, "running", more ? 11 : 10),
        told(2, 20 * MIN, "interrupted", 36),
        told(1, 30 * MIN, "ok", 1),
      ],
      earlier: true,
      shown: of ? { n: shown, ...of } : null,
    };
    later({ type: "timeline", id, timeline });
  };
  return {
    async watchTimeline(id, turn) {
      clearTimeout(timer);
      send(id, turn, false);
      timer = setTimeout(() => send(id, turn, true), MORE_MS);
    },
    async unwatchTimeline() {
      clearTimeout(timer);
    },
  } satisfies Pick<Transport, "watchTimeline" | "unwatchTimeline">;
}

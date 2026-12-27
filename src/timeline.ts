import type { Bar, BarState, Lane, Timeline, TurnLanes } from "./protocol";

// What an agent's timeline says and where it draws (37.8). The service builds the turns, their
// lanes and totals (`hive::timeline`, #37); here is only how a time reads and how the picture
// grows between two answers.

const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** `ms` from hours down to `last`, the parts that are 0 left out: "2 h 5 min". */
function parts(ms: number, last: string): string {
  const hours = Math.floor(ms / HOUR);
  const minutes = Math.floor((ms % HOUR) / MINUTE);
  const said = [hours > 0 && `${hours} h`, minutes > 0 && `${minutes} min`, last];
  return said.filter(Boolean).join(" ");
}

/** How long, at a glance: "120 ms", "3.2 s", "42 s", "14 min 3 s", "2 h 5 min". */
export function lasted(ms: number): string {
  if (ms < SECOND) return `${Math.round(ms)} ms`;
  if (ms < 10 * SECOND) return `${Math.floor(ms / 100) / 10} s`;
  const seconds = Math.floor((ms % MINUTE) / SECOND);
  return parts(ms, ms < HOUR && seconds > 0 ? `${seconds} s` : "");
}

/** The same to the tenth of a second: "14 min 3.2 s". */
export function exactly(ms: number): string {
  if (ms < SECOND) return lasted(ms);
  const seconds = Math.floor((ms % MINUTE) / 100) / 10;
  return parts(ms, seconds > 0 ? `${seconds} s` : "");
}

const CLOCK = new Intl.DateTimeFormat("en", {
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hourCycle: "h23",
});
/** "14:32:05", on the user's clock. */
export const clockSeconds = (ms: number): string => CLOCK.format(ms);

/** "14:32", with its day when that is not `now`'s: "Dec 26, 14:32". */
export function turnTime(ms: number, now = new Date()): string {
  const at = new Date(ms);
  const time = clockSeconds(ms).slice(0, 5);
  if (at.toDateString() === now.toDateString()) return time;
  return `${at.toLocaleDateString("en", { month: "short", day: "numeric" })}, ${time}`;
}

/** Steps between two marks of the axis. */
const STEPS = [
  ...[1, 2, 5, 10, 20, 50, 100, 200, 500],
  ...[1, 2, 5, 10, 15, 30].map((n) => n * SECOND),
  ...[1, 2, 5, 10, 15, 30].map((n) => n * MINUTE),
  ...[1, 2, 3, 6, 12].map((n) => n * HOUR),
  ...[1, 2, 7, 30].map((n) => n * DAY),
];
/** The marks an axis holds past its start. */
const MARKS = 5;

/** The marks of an axis `ms` long, from its start, at most `MARKS` more. */
export function marks(ms: number): number[] {
  const step = STEPS.find((step) => ms / step <= MARKS) ?? Math.ceil(ms / MARKS);
  return Array.from({ length: Math.floor(ms / step) + 1 }, (_, n) => n * step);
}

/** How long an axis is at least while its turn goes on, so the first seconds do not race by. */
export const MIN_AXIS = MINUTE;

/** Whether something of `shown` still goes on, so the picture grows. */
export const grows = (shown: TurnLanes | null, own: BarState | undefined): boolean =>
  own === "running" || !!shown?.lanes.some((lane) => lane.bars.some((bar) => bar.end === null));

/** `total` when `since` more ms went by. */
export const grown = (total: { ms: number; running: boolean }, since: number): number =>
  total.ms + (total.running ? since : 0);

/** Whether how long something in `lane` took is known, so its total says something. */
export const known = (lane: Lane): boolean =>
  lane.bars.some((bar) => bar.how !== "unfinished" && bar.how !== "asking");

/** How the kinds of lanes with no name of their own read. */
const KINDS: Record<Lane["kind"], string> = {
  tool: "Tool",
  subagent: "Subagent",
  compaction: "Compaction",
  permission: "Waiting: permission",
  plan: "Waiting: plan",
  answer: "Waiting: answer",
};
/** The kinds in which the agent waits for the user. */
export const waits = (kind: Lane["kind"]): boolean => KINDS[kind].startsWith("Waiting");

/** What `lane` is of: a tool, a subagent by name, or a kind. */
export const laneName = (lane: Pick<Lane, "kind" | "name">): string =>
  lane.name ?? KINDS[lane.kind];

/** The same in a sentence of its own: "Subagent Explore", "Waiting: permission (Explore)". */
export function barName(lane: Pick<Lane, "kind" | "name">, bar: Bar): string {
  const name = laneName(lane);
  if (lane.kind === "subagent" && lane.name) return `Subagent ${name}`;
  return bar.by === undefined ? name : `${name} (${bar.by})`;
}

/** How a bar reads: what it is, and why it looks so. */
export const HOW: Record<BarState, string> = {
  running: "running",
  // No hook says a permission was given: it may run by now (37.6).
  asking: "asked for your permission, not known to run yet",
  ok: "done",
  failed: "failed",
  interrupted: "interrupted",
  unfinished: "its end was not reported",
};
export const how = (lane: Pick<Lane, "kind">, bar: Bar): string => {
  if (!waits(lane.kind)) return HOW[bar.how];
  return bar.how === "running" ? "no answer known yet" : "answered";
};

/** How long `bar` took, `now` ms into its turn; what is known when nothing told its end. */
export function barLasted(bar: Bar, now: number, say = exactly): string {
  if (bar.how === "asking") return "—";
  const ms = Math.max(0, (bar.end ?? now) - bar.start);
  return bar.how === "unfinished" ? `at most ${say(ms)}` : say(ms);
}

/** When `bar` was, on the user's clock: "14:32:05 – 14:32:08"; its turn began at `from`. */
export function barTime(bar: Bar, from: number): string {
  const start = clockSeconds(from + bar.start);
  if (bar.how === "asking") return `asked at ${start}`;
  return bar.end === null ? `since ${start}` : `${start} – ${clockSeconds(from + bar.end)}`;
}

/** How a turn reads: how it ended, if it did. */
export const TURN: Record<BarState, string> = {
  running: "going on",
  asking: "going on",
  ok: "finished",
  failed: "stopped by an error",
  interrupted: "interrupted",
  unfinished: "its end was not reported",
};

/** A turn as the list names it: "14:32 · 41 min · 34 calls · going on". */
export function turnLabel(turn: Timeline["turns"][number], since: number, now?: Date): string {
  const ms = grown({ ms: turn.ms, running: turn.how === "running" }, since);
  const calls = turn.calls === 1 ? "1 call" : `${turn.calls} calls`;
  const said = [turnTime(turn.start_ms, now), lasted(ms), calls, TURN[turn.how]];
  return said.join(" · ");
}

/** A place in the chart: the bar `bar` of the lane `lane`. */
export type Place = { lane: number; bar: number };

/** The bar the keyboard starts on: the first of the first lane. */
export const FIRST: Place = { lane: 0, bar: 0 };

/** Where `key` goes from `at`; undefined when it is no key of the chart's. */
export function moved(lanes: Lane[], at: Place, key: string): Place | undefined {
  const bars = lanes[at.lane]?.bars ?? [];
  const inLane = (bar: number) => ({ ...at, bar: Math.max(0, Math.min(bars.length - 1, bar)) });
  if (key === "ArrowLeft") return inLane(at.bar - 1);
  if (key === "ArrowRight") return inLane(at.bar + 1);
  if (key === "Home") return inLane(0);
  if (key === "End") return inLane(bars.length - 1);
  if (key !== "ArrowUp" && key !== "ArrowDown") return undefined;
  const lane = at.lane + (key === "ArrowDown" ? 1 : -1);
  const next = lanes[lane];
  const start = bars[at.bar]?.start;
  if (!next || start === undefined) return at;
  // The one nearest in time.
  let bar = 0;
  next.bars.forEach((b, i) => {
    const nearest = next.bars[bar] as Bar;
    if (Math.abs(b.start - start) < Math.abs(nearest.start - start)) bar = i;
  });
  return { lane, bar };
}

/**
 * The bar of `lane` at `ms`, `now` ms into the turn, or the nearest within `slack` ms: the shortest
 * of those there, since a longer one would hide it. Undefined when there is none.
 */
export function barAt(lane: Lane, ms: number, now: number, slack: number): number | undefined {
  let best: number | undefined;
  let least: [far: number, long: number] = [slack, 0];
  lane.bars.forEach((bar, i) => {
    const end = bar.end ?? now;
    const far = Math.max(0, bar.start - ms, ms - end);
    const long = end - bar.start;
    const nearer = far < least[0] || (far === least[0] && (best === undefined || long < least[1]));
    if (nearer) {
      best = i;
      least = [far, long];
    }
  });
  return best;
}

/** Every bar of `lanes` with its lane, by start: the picture as rows. */
export const rows = (lanes: Lane[]): { lane: Lane; bar: Bar; key: string }[] =>
  lanes
    .flatMap((lane, l) => lane.bars.map((bar, b) => ({ lane, bar, key: `${l} ${b}` })))
    .sort((a, b) => a.bar.start - b.bar.start);

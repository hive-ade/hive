import { agentHost } from "./hosts";
import type { AgentState, AgentStatus } from "./protocol";
import {
  type AgentAlert,
  type Alerted,
  type Away,
  type AwayAgent,
  type RemoveOffer,
  useHive,
} from "./store";

// "While you were away" (36.13): what `notify` presents while the window is without the focus is
// noted here too, apart from the bell's inbox and its cap. When the focus comes back after at least
// the setting's minutes (`notifications.away_minutes`), the notes become the bell's summary. The
// service decided every alert (#37): this only gathers them, silenced ones too.

/**
 * How long after the return what is learned late still joins the summary: a pull request's end (its
 * list refreshes then), or a host whose link comes back (after the Mac slept, it does so then).
 */
export const LATE_MS = 30_000;
/** At most this many agents, and as many pull requests, of each host in one summary: the newest. */
export const AWAY_LIMIT = 500;

type Notes = Pick<Away, "agents" | "pulls">;
const NOTHING: Notes = { agents: [], pulls: [] };

/** Since when the window is without the focus (wall clock); null while it has it. */
let left: number | null = null;
/** What happened since `left`. */
let notes = NOTHING;
/** The end of the last absence long enough for a summary. */
let returned: number | null = null;

/** The newest `AWAY_LIMIT` of each host's: one that floods it takes no other's place. */
function capped<T>(items: T[], host: (item: T) => string | null | undefined): T[] {
  const counts = new Map<string, number>();
  return items.filter((item) => {
    const key = host(item) ?? "";
    const count = (counts.get(key) ?? 0) + 1;
    counts.set(key, count);
    return count <= AWAY_LIMIT;
  });
}

/**
 * Applies `change` to the notes while the window is away, and to the summary of an absence that
 * ended at most `LATE_MS` before `late` (null: news of its own time, never late).
 */
function note(change: <T extends Notes>(away: T) => T, late: number | null): void {
  if (left !== null) notes = change(notes);
  if (late === null || returned === null || late - returned > LATE_MS) return;
  const { away } = useHive.getState();
  // With nothing else to say, the summary shown may be an older absence's.
  useHive.setState({ away: change(away?.at === returned ? away : { ...NOTHING, at: returned }) });
}

/** What the notes take of an agent's state. */
type Said = Pick<AgentStatus, "alert" | "pending" | "failed">;

/** `agents` with what `item` says of its own first: how its turn ended, or that it waits. */
function noted(
  agents: AwayAgent[],
  item: AgentAlert,
  { alert, pending, failed }: Said,
  was: AgentState | undefined,
): AwayAgent[] {
  const { agent, state } = item;
  const old = agents.find((a) => a.agent === agent);
  // No new failure: a reminder of the one it had (36.9), or Claude Code telling of it idle.
  const same = state === "error" ? was === "error" : failed;
  if (same && old?.ended?.state === "error") return agents;
  const next =
    alert === "finished" || (state === "error" && !same)
      ? { agent, ended: item, waits: false }
      : { agent, ended: old?.ended ?? null, waits: pending };
  const says = next.ended || next.waits ? [next] : [];
  return capped([...says, ...agents.filter((a) => a !== old)], (a) => agentHost(a.agent));
}

/**
 * An agent alerted, or came to `status` while its host's link was down, which came back at `late`:
 * `was` is the state it was in before.
 */
export function noteAgent(
  item: AgentAlert,
  status: Said,
  was: AgentState | undefined,
  late: number | null = null,
): void {
  note((away) => ({ ...away, agents: noted(away.agents, item, status, was) }), late);
}

/** `away` without `id` waiting; the same one when it did not wait. */
function answered<T extends { agents: AwayAgent[] }>(away: T, id: string): T {
  if (!away.agents.some((a) => a.agent === id && a.waits)) return away;
  const agents = away.agents.flatMap((a) => {
    if (a.agent !== id) return [a];
    return a.ended ? [{ ...a, waits: false }] : [];
  });
  return { ...away, agents };
}

/**
 * An agent waits for the user no more (answered here or elsewhere, put off, ended): neither the
 * notes nor the summary say it does, not even once it waits again, which is after the absence.
 */
export function noLongerWaits(id: string): void {
  notes = answered(notes, id);
  const { away } = useHive.getState();
  const next = away && answered(away, id);
  if (next !== away) useHive.setState({ away: next });
}

/** Of `host`'s agents only those of `pending` wait still: the others were answered meanwhile. */
export function onlyWaiting(host: string, pending: ReadonlyMap<string, unknown>): void {
  const known = [...notes.agents, ...(useHive.getState().away?.agents ?? [])];
  for (const { agent } of known) {
    if (agentHost(agent) === host && !pending.has(agent)) noLongerWaits(agent);
  }
}

/** What names a line's pull request: two hosts may have the same worktree path. */
export const pullKey = ({ host, offer }: Away["pulls"][number]) =>
  `${host ?? ""}\n${offer.worktree}\n${offer.number}`;

/** A worktree's pull request ended, as learned at `item.at`; one reopened may end again. */
export function notePull(item: Alerted<{ offer: RemoveOffer }>): void {
  const add = (pulls: Away["pulls"]) => [
    item,
    ...pulls.filter((p) => pullKey(p) !== pullKey(item)),
  ];
  note((away) => ({ ...away, pulls: capped(add(away.pulls), (p) => p.host) }), item.at);
}

/** The focus came back at `now`: the summary of the absence, if it was one and has something. */
function back(now: number): void {
  const [from, seen] = [left, notes];
  left = null;
  notes = NOTHING;
  const minutes = useHive.getState().settings.notifications.away_minutes;
  if (from === null || minutes === 0 || now - from < minutes * 60_000) return;
  returned = now;
  const any = seen.agents.length + seen.pulls.length > 0;
  if (any) useHive.setState({ away: { ...seen, at: now } });
}

/** Watches the window's focus for absences, from now on. Returns the cleanup, which forgets all. */
export function followAway(): () => void {
  const change = (focused: boolean) => {
    if (focused) back(Date.now());
    else left = Date.now();
  };
  change(useHive.getState().focused);
  const stop = useHive.subscribe((s, prev) => {
    if (s.focused !== prev.focused) change(s.focused);
  });
  return () => {
    stop();
    left = null;
    returned = null;
    notes = NOTHING;
  };
}

/** The lines of a summary, by what they say. */
export type AwayLines = {
  /** The agents that wait for the user since the absence. */
  waiting: string[];
  failed: AgentAlert[];
  finished: AgentAlert[];
  pulls: Away["pulls"];
};

/** One line per agent of `away`, those of `pending` that came to wait then as waiting. */
export function awayLines(away: Away, pending: readonly { id: string }[]): AwayLines {
  const waits = ({ agent, waits }: AwayAgent) => waits && pending.some((p) => p.id === agent);
  const ended = away.agents.flatMap((a) => (a.ended && !waits(a) ? [a.ended] : []));
  return {
    waiting: away.agents.filter(waits).map((a) => a.agent),
    failed: ended.filter((item) => item.state === "error"),
    finished: ended.filter((item) => item.state !== "error"),
    pulls: away.pulls,
  };
}

/** "2 waiting · 1 failed · 3 finished · 1 PR ended"; empty when nothing is left to say. */
export function awayText({ waiting, failed, finished, pulls }: AwayLines): string {
  const prs = pulls.length === 1 ? "PR" : "PRs";
  return [
    waiting.length > 0 && `${waiting.length} waiting`,
    failed.length > 0 && `${failed.length} failed`,
    finished.length > 0 && `${finished.length} finished`,
    pulls.length > 0 && `${pulls.length} ${prs} ended`,
  ]
    .filter(Boolean)
    .join(" · ");
}

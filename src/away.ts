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

/** How long after the return a pull request's end still joins the summary: its list refreshes then. */
export const LATE_MS = 30_000;
/** At most this many agents, and as many pull requests, in one summary: the newest. */
export const AWAY_LIMIT = 500;

const NOTHING: Pick<Away, "agents" | "pulls"> = { agents: [], pulls: [] };

/** Since when the window is without the focus (wall clock); null while it has it. */
let left: number | null = null;
/** What happened since `left`. */
let notes = NOTHING;
/** The end of the last absence long enough for a summary. */
let returned: number | null = null;

/** `agents` with what `item` says of its own first: how its turn ended, or that it waits. */
function noted(
  agents: AwayAgent[],
  item: AgentAlert,
  { alert, pending }: Pick<AgentStatus, "alert" | "pending">,
  was: AgentState | undefined,
): AwayAgent[] {
  const { agent, state } = item;
  const old = agents.find((a) => a.agent === agent);
  // Claude Code tells of a stopped agent that it is idle: it still failed (as in 36.11).
  if (was === "error" && state === "waiting_you" && old?.ended?.state === "error") return agents;
  const next =
    alert === "finished" || state === "error"
      ? { agent, ended: item, waits: false }
      : { agent, ended: old?.ended ?? null, waits: pending };
  const says = next.ended || next.waits ? [next] : [];
  return [...says, ...agents.filter((a) => a !== old)].slice(0, AWAY_LIMIT);
}

/** An agent alerted: `was` is the state it was in before. */
export function noteAgent(
  item: AgentAlert,
  status: Pick<AgentStatus, "alert" | "pending">,
  was: AgentState | undefined,
): void {
  if (left !== null) notes = { ...notes, agents: noted(notes.agents, item, status, was) };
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

/** What names a line's pull request: two hosts may have the same worktree path. */
export const pullKey = ({ host, offer }: Away["pulls"][number]) =>
  `${host ?? ""}\n${offer.worktree}\n${offer.number}`;

/** A worktree's pull request ended, as learned at `item.at`; one reopened may end again. */
export function notePull(item: Alerted<{ offer: RemoveOffer }>): void {
  const others = (pulls: Away["pulls"]) => pulls.filter((p) => pullKey(p) !== pullKey(item));
  const add = <T extends { pulls: Away["pulls"] }>(away: T): T => ({
    ...away,
    pulls: [item, ...others(away.pulls)].slice(0, AWAY_LIMIT),
  });
  if (left !== null) notes = add(notes);
  if (returned === null || item.at - returned > LATE_MS) return;
  const { away } = useHive.getState();
  // With nothing else to say, the summary shown may be an older absence's.
  useHive.setState({ away: add(away?.at === returned ? away : { ...NOTHING, at: returned }) });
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

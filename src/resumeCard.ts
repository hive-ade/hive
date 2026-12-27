// The resume card's logic (36.12): when an agent's strip opens over its terminal, and when it
// closes. The strip itself is `src/shell/ResumeStrip.tsx`; what it says comes from the service.

import { agentHost, sessionOf } from "./hosts";
import type { Agent, AgentState } from "./protocol";
import {
  everyHost,
  type HiveState,
  type ResumeCard,
  showNotice,
  shownRole,
  terminalShown,
  useHive,
} from "./store";
import { shownTerminals } from "./tabs";
import { transport as defaultTransport } from "./transport";

/** How long an agent's terminal is out of view before its card opens on the way back. */
export const AWAY_MS = 10 * 60_000;

/** The states with a dialog on the terminal's screen, which no card covers. */
const DIALOGS: readonly (AgentState | undefined)[] = [
  "waiting_permission",
  "waiting_plan",
  "waiting_answer",
];
/** The states in which a turn is going on: its answer is still to come. */
const BUSY: readonly (AgentState | undefined)[] = ["working", "with_subagents"];

/** Whether an agent in `state` shows a dialog in its terminal. */
export const inDialog = (state: AgentState | undefined): boolean => DIALOGS.includes(state);

/** Whether the agent keyed `key` is of a service this user owns: a teammate gets no card. */
const owned = (s: HiveState, key: string): boolean =>
  shownRole({ host: agentHost(key), links: s.links }) === "owner";

/** `s` with the card of `key` changed to `card` (closed when null). */
function withCard(s: HiveState, key: string, card: ResumeCard | null): Partial<HiveState> {
  const { [key]: _, ...others } = s.resumeCards;
  return { resumeCards: card ? { ...others, [key]: card } : others };
}

const setCard = (key: string, card: ResumeCard | null) =>
  useHive.setState((s) => withCard(s, key, card));

/** Asks the service of the agent keyed `key` for its last turn; the card waits without it. */
function askTurn(key: string, transport: Pick<typeof defaultTransport, "getResumeCard">): void {
  // A link gone down: the card shows the notes, or nothing.
  transport.getResumeCard(sessionOf(key), agentHost(key)).catch(() => {});
}

/** Closes the card of the agent keyed `key` until its next long absence. */
export const closeCard = (key: string): void => setCard(key, null);

/** Opens the whole of the card of `key`, or folds it into its line. */
export const expandCard = (key: string, expanded: boolean): void =>
  useHive.setState((s) => {
    const card = s.resumeCards[key];
    return card ? withCard(s, key, { ...card, expanded }) : {};
  });

/** The agent of the terminal shown that this user may have a card for. */
export function cardAgent(s: HiveState): Agent | null {
  if (!terminalShown(s)) return null;
  const agents = Object.values(everyHost(s).agents);
  return agents.find((a) => a.terminal === s.activeTab && owned(s, a.id)) ?? null;
}

/**
 * The "Show or hide the resume card" command, for the terminal shown: opens the whole card with
 * the keyboard in it, or closes one already open so. Never over a dialog of the agent's.
 */
export function toggleCard(transport = defaultTransport): "opened" | "closed" | null {
  const s = useHive.getState();
  const agent = cardAgent(s);
  if (!agent) return null;
  const card = s.resumeCards[agent.id];
  if (card?.expanded) {
    closeCard(agent.id);
    return "closed";
  }
  if (inDialog(everyHost(s).agentStates[agent.id]?.state)) {
    showNotice("info", "The agent is asking you something: answer it first");
    return null;
  }
  setCard(agent.id, { expanded: true, asked: true, turn: card?.turn ?? null });
  askTurn(agent.id, transport);
  return "opened";
}

/**
 * Opens an agent's card, folded, when its terminal comes back into view after `AWAY_MS` out of
 * it: in view is shown in a focused window, as the service counts it. An agent then waiting on a
 * dialog has its card once that is answered. The time away is kept here only: an app just
 * started counts from then. A card open is read again when the agent's turn ends and when its
 * host's link is back. `now` is the clock. Returns the unsubscribe.
 */
export function followReturns(
  transport: Pick<typeof defaultTransport, "getResumeCard">,
  now: () => number = Date.now,
): () => void {
  /** When each agent was last in view; null while it is. */
  const seen = new Map<string, number | null>();
  /** The agents back in view behind a dialog, whose cards are still to open. */
  const owed = new Set<string>();
  const states = new Map<string, AgentState | undefined>();
  let last: unknown[] = [];
  let links: HiveState["links"] = {};
  const sync = (s: HiveState) => {
    const inView = s.focused && s.visible ? shownTerminals(s) : [];
    const inputs = [s.agents, s.agentStates, s.stash, s.links, inView.join(" ")];
    if (inputs.every((input, i) => input === last[i])) return;
    last = inputs;
    const before = links;
    links = s.links;
    const all = everyHost(s);
    for (const key of [...seen.keys()].filter((key) => !all.agents[key])) {
      seen.delete(key);
      owed.delete(key);
      states.delete(key);
    }
    for (const { id, terminal } of Object.values(all.agents)) {
      const state = all.agentStates[id]?.state;
      const settled = BUSY.includes(states.get(id)) && !BUSY.includes(state);
      states.set(id, state);
      const host = agentHost(id) ?? "";
      const linked = links[host]?.state === "connected" && before[host]?.state !== "connected";
      const since = seen.get(id);
      const viewed = inView.includes(terminal);
      if (!viewed && typeof since !== "number") seen.set(id, now());
      if (viewed) seen.set(id, null);
      if (viewed && typeof since === "number" && now() - since >= AWAY_MS) owed.add(id);
      if (viewed && owed.has(id) && !inDialog(state)) {
        owed.delete(id);
        if (!owned(s, id)) continue;
        setCard(id, { expanded: false, asked: false, turn: null });
        askTurn(id, transport);
      } else if ((settled || linked) && s.resumeCards[id]) askTurn(id, transport);
    }
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

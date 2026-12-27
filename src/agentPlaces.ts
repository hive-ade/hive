import { agentHost } from "./hosts";
import { currentAgent } from "./jumps";
import { spaceName } from "./notify";
import { PLACE_NUMBERS, VISITS_LIMIT } from "./persist";
import type { Agent } from "./protocol";
import {
  everyHost,
  type HiveState,
  hostView,
  linkDown,
  showNotice,
  terminalShown,
  useHive,
} from "./store";

// Jumping to agents (36.16): the ones last visited, which the switcher lists, and nine numbered
// places. UI state only (#37), by session id as the agents' order: this window's, kept between runs,
// never sent to a service. An agent can be gone to while it runs in a tab of this app: one that
// ended, or whose tab was closed (36.20), is in neither until it is back.

/** How long an agent's terminal shows in the focused window to count as visited. */
export const VISIT_MS = 1000;
/** How many agents the switcher lists. */
export const RECENT_LIMIT = 20;

/** Agent `id` of any host, while it runs in a tab of this app. */
function running(s: HiveState, id = ""): Agent | null {
  const agent = hostView(s, agentHost(id)).agents[id];
  return agent && s.tabs.some((t) => t.id === agent.terminal) ? agent : null;
}

/** The agent's name, "Claude" until it has one. */
const nameOf = (s: HiveState, id: string): string =>
  hostView(s, agentHost(id)).agentTitles[id] ?? "Claude";

/** The number of the place agent `id` is in, null when in none. */
export const placeOf = (s: HiveState, id: string): number | null =>
  PLACE_NUMBERS.find((n) => s.agentPlaces[n]?.agent === id) ?? null;

/** The agent in place `n`, while it can be gone to. */
export const agentIn = (s: HiveState, n: number): Agent | null =>
  running(s, s.agentPlaces[n]?.agent);

/** The agent the keys put in a place: the one shown. */
export const agentHere = (s: HiveState): Agent | null => running(s, currentAgent(s) ?? undefined);

/**
 * The agents last visited, of every space and host, the latest first; not the one shown, so the
 * first is the one before it.
 */
export function recentAgents(s: HiveState): Agent[] {
  const here = currentAgent(s);
  return s.agentVisits
    .flatMap((id) => (id === here ? [] : (running(s, id) ?? [])))
    .slice(0, RECENT_LIMIT);
}

/** Where agent `agent` runs: its worktree, its space when there are several, its host's link. */
export function whereabouts(s: HiveState, agent: Agent): string {
  const host = agentHost(agent.id);
  const projects = Object.values(hostView(s, host).projects ?? {});
  const worktree = projects.flatMap((p) => p.worktrees).find((w) => w.id === agent.worktree);
  const down = linkDown(s, host) && "not connected";
  return [worktree?.name ?? agent.cwd, spaceName(s, agent.id), down].filter(Boolean).join(" · ");
}

/**
 * Puts agent `id` in place `n`: it takes the place of the one there, and leaves its own; put where
 * it already is, it leaves it. Its row may not be in view, so a toast says which.
 */
export function putInPlace(id: string, n: number): void {
  const s = useHive.getState();
  const agent = running(s, id);
  if (!agent) return;
  const { [n]: old, ...others } = s.agentPlaces;
  if (old?.agent === id) {
    useHive.setState({ agentPlaces: others });
    showNotice("info", `${nameOf(s, id)} left place ${n}`);
    return;
  }
  const rest = Object.fromEntries(Object.entries(others).filter(([, p]) => p.agent !== id));
  useHive.setState({ agentPlaces: { ...rest, [n]: { agent: id, terminal: agent.terminal } } });
  showNotice("info", `${nameOf(s, id)} is in place ${n}`);
}

/** The keys: puts the agent shown in place `n`. */
export function putHere(n: number): void {
  const agent = agentHere(useHive.getState());
  if (agent) putInPlace(agent.id, n);
  else showNotice("info", "Show an agent to put it in a place");
}

/**
 * The place commands the palette offers now, by id, each with the agent of its place: going to the
 * places that have one, and putting the agent shown, if any, in each.
 */
export function placeCommands(s: HiveState): Map<string, string | undefined> {
  const here = agentHere(s);
  const offered = new Map<string, string | undefined>();
  for (const n of PLACE_NUMBERS) {
    const agent = agentIn(s, n);
    const name = agent ? nameOf(s, agent.id) : undefined;
    if (agent) offered.set(`go-to-place-${n}`, name);
    if (here) offered.set(`put-in-place-${n}`, name);
  }
  return offered;
}

/** Whether command `id` is one of the places'. */
export const isPlaceCommand = (id: string): boolean => /^(go-to|put-in)-place-/.test(id);

/**
 * Keeps the places with their agents: a session that starts in the terminal of one that ended
 * (`/clear`, which the service says in either order) takes its place, unless it has its own. A
 * terminal whose tab closed, or that an agent of another place took, is no longer the ended one's.
 */
export function followPlaced(changed: HiveState, prev: HiveState): void {
  if (changed.agents === prev.agents && changed.stash === prev.stash) return;
  // Another listener may have changed the store since: the places are worked out from it as it is.
  const s = useHive.getState();
  const placed = Object.entries(s.agentPlaces);
  if (placed.length === 0) return;
  const { agents } = everyHost(s);
  const next = placed.map(([, place]): typeof place => {
    const terminal = agents[place.agent]?.terminal;
    if (terminal !== undefined) return terminal === place.terminal ? place : { ...place, terminal };
    if (place.terminal === null) return place;
    if (!s.tabs.some((t) => t.id === place.terminal)) return { ...place, terminal: null };
    const there = Object.values(agents).filter((a) => a.terminal === place.terminal);
    if (there.length === 0) return place;
    const heir = there.find((a) => placeOf(s, a.id) === null);
    return heir ? { ...place, agent: heir.id } : { ...place, terminal: null };
  });
  if (next.every((place, i) => place === placed[i]?.[1])) return;
  const numbered = placed.map(([n], i) => [n, next[i]]);
  useHive.setState({ agentPlaces: Object.fromEntries(numbered) });
}

/** The agent whose terminal shows in the focused window. */
function inView(s: HiveState): string | null {
  if (!s.focused || !terminalShown(s)) return null;
  const id = currentAgent(s);
  return s.agents[id ?? ""]?.terminal === s.activeTab ? id : null;
}

let viewed: string | null = null;
let visit: ReturnType<typeof setTimeout> | undefined;

/** Counts as visited an agent that stays in view for `VISIT_MS`, not one passed on the way. */
export function followVisits(): void {
  const id = inView(useHive.getState());
  if (id === viewed) return;
  viewed = id;
  clearTimeout(visit);
  if (id === null) return;
  visit = setTimeout(() => {
    useHive.setState(({ agentVisits }) => {
      if (agentVisits[0] === id) return {};
      const others = agentVisits.filter((v) => v !== id);
      return { agentVisits: [id, ...others].slice(0, VISITS_LIMIT) };
    });
  }, VISIT_MS);
}
useHive.subscribe(followPlaced);
useHive.subscribe(followVisits);

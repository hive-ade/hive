import { focusShownFile } from "./shell/RightPanel";
import {
  type HiveState,
  hostView,
  type Jumps,
  knownHosts,
  leaveSpace,
  makeRoom,
  onHost,
  owner,
  placeProject,
  type ReturnPlace,
  selected,
  showHost,
  spaceOf,
  terminalShown,
  useHive,
} from "./store";
import {
  barItems,
  itemWorktree,
  opened,
  paneIdOf,
  promptKey,
  shownPane,
  shownPanes,
  tabsPlace,
  viewTabKey,
} from "./tabs";
import { transport } from "./transport";

// Going back from the jumps to agents (36.14): F8, the bell, the palette and a notification take
// the user to an agent (`goToAgent`), and one command returns to where they were before the first
// of them. UI state only (#37), for this window's life: a reload forgets it.

/** Where the user is now. */
function placeNow(s: HiveState): ReturnPlace {
  const focus = document.activeElement;
  return {
    host: s.host,
    space: s.currentSpace,
    selection: s.selection,
    place: tabsPlace(s),
    project: placeProject(s, s.selection),
    pane: shownPane(s),
    focus: focus instanceof HTMLElement && focus !== document.body ? focus : null,
  };
}

/** The run a jump made now is part of: the one the user is in, else one from here. */
export const jumpsFrom = (s: HiveState): Jumps => s.jumps ?? { from: placeNow(s), visited: {} };

/** `run` with agent `id` visited, and what it called for until now seen. */
export const jumped = (s: HiveState, run: Jumps, id: string): Jumps => ({
  ...run,
  visited: { ...run.visited, [id]: s.agentCalls[id] ?? 0 },
});

/** The agent shown: the selected one, its terminal shown or in no tab, else the terminal shown's. */
export function currentAgent(s: HiveState): string | null {
  const terminal = terminalShown(s) ? s.activeTab : null;
  const selected = s.agents[s.selection ?? ""];
  const open = selected && s.tabs.some((t) => t.id === selected.terminal);
  if (selected && (!open || selected.terminal === terminal)) return selected.id;
  return Object.values(s.agents).find((a) => a.terminal === terminal)?.id ?? null;
}

/**
 * Asks the service for space `id` of the host shown, unless it is the current one or the one
 * already asked for; the space left keeps its place (11.5). `moved`: the caller selects a place
 * there itself, else the answer selects the space's own. Every switch goes through here, so an
 * answer to an earlier request never undoes a later one (`spaceAsked`). One that cannot be sent
 * (its toast is the transport's) is not awaited, so the space can be asked for again.
 */
export function enterSpace(id: string | undefined, moved = true): void {
  const s = useHive.getState();
  if (id === undefined || id === (s.spaceAsked.at(-1)?.id ?? s.currentSpace)) return;
  const asked = { id, moved };
  // While another is awaited, what is selected is that one's, not the current space's place.
  useHive.setState({
    ...(s.spaceAsked.length === 0 ? leaveSpace(s) : {}),
    spaceAsked: [...s.spaceAsked, asked],
  });
  transport
    .selectSpace(id)
    .catch(() =>
      useHive.setState((now) =>
        onHost(now, s.host, (view) => ({ spaceAsked: view.spaceAsked.filter((a) => a !== asked) })),
      ),
    );
}

/** Whether pane `pane` is still a tab. */
const isOpen = (s: HiveState, pane: ReturnPlace["pane"]) =>
  [...s.tabs, ...s.openFiles].some((t) => paneIdOf(t) === pane) ||
  s.viewTabs.some((t) => viewTabKey(t) === pane) ||
  s.prompts.some((p) => promptKey(p) === pane);

/**
 * Whether `s` shows the same place as `prev` and no tab `prev` did not: a pair is one place,
 * whichever its focus, and stays it when the pair is separated.
 */
function sameShown(s: HiveState, prev: HiveState): boolean {
  if (s.host !== prev.host || tabsPlace(s) !== tabsPlace(prev)) return false;
  const before = shownPanes(prev);
  return shownPanes(s).every((pane) => before.includes(pane));
}

/**
 * Ends the run of jumps when the user moves by hand: another tab, file, place, space or host shown.
 * Not when what was shown is gone (a tab closed, a worktree or a host removed): what shows instead
 * is no move of theirs.
 */
export function followJumps(s: HiveState, prev: HiveState): void {
  if (s.jumps === null || s.jumps !== prev.jumps || sameShown(s, prev)) return;
  const place = tabsPlace(prev);
  // On the host it was shown on, whose files, plugins' tabs and projects are its own (none once
  // it is removed).
  const there = hostView(s, prev.host);
  const gone =
    shownPanes(prev).some((pane) => !isOpen(there, pane)) ||
    (!!owner(prev.projects, place) && !owner(there.projects, place));
  if (!gone) useHive.setState({ jumps: null });
}
useHive.subscribe(followJumps);

/** What is left of the place left: the selection, else its worktree, else its project, else none. */
function leftOf(s: HiveState, from: ReturnPlace): string | null | undefined {
  // Nothing selected is a place too.
  if (from.selection === null) return null;
  const places = [from.selection, from.place, from.project];
  return places.find((id) => id !== null && (id in s.agents || !!owner(s.projects, id)));
}

/**
 * Goes back to where the user was before the first jump of the run, and ends the run: its host and
 * space, its place and tab, and the focus. With the tab closed meanwhile, its worktree as it shows
 * now; with the worktree gone, its project; with nothing left of it, nothing moves. Does nothing
 * outside a run.
 */
export function goBack(): void {
  const run = useHive.getState().jumps;
  if (!run) return;
  const { from } = run;
  useHive.setState({ jumps: null });
  if (!knownHosts(useHive.getState()).includes(from.host)) return;
  const there = hostView(useHive.getState(), from.host);
  const left = leftOf(there, from);
  if (left === undefined && !isOpen(there, from.pane)) return;
  showHost(from.host);
  const items = [...there.tabs, ...there.openFiles];
  const item = items.find((t) => paneIdOf(t) === from.pane);
  // The selection as it was while it shows the tab; an agent's that ended gives way to its place.
  const shows = item && barItems({ ...there, selection: from.selection }).includes(item);
  const selection = shows ? from.selection : item ? itemWorktree(there, item) : (left ?? null);
  const project = placeProject(there, selection);
  const space = project === null ? from.space : spaceOf(there, project)?.id;
  if (there.spaces?.some((x) => x.id === space)) enterSpace(space ?? undefined);
  useHive.setState((s) => {
    const back = selected(s, selection);
    const place = { ...s, ...back };
    const view =
      place.viewTabs.find((t) => viewTabKey(t) === from.pane) ??
      place.prompts.find((p) => promptKey(p) === from.pane);
    const shown = !item
      ? { openView: view ?? null }
      : "path" in item
        ? opened(place, item, false)
        : { activeTab: item.id, fileShown: false, openView: null };
    return { ...back, ...shown, ...(item || view ? makeRoom(s) : {}) };
  });
  // Once what shows is rendered, and a terminal shown took the keyboard.
  setTimeout(() => {
    from.focus?.focus({ preventScroll: true });
    if (!from.focus || document.activeElement !== from.focus) focusShownFile();
  });
}

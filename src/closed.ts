import { moveNextTo } from "./reorder";
import {
  type FileTab,
  type HiveState,
  hostView,
  inPlaces,
  type PaneId,
  type Split,
  setSplit,
  showFailure,
  switchedHost,
  type Tab,
  useHive,
} from "./store";
import {
  type BarItem,
  barItems,
  barKey,
  fileKey,
  isPinned,
  itemLabel,
  itemWorktree,
  leftFile,
  opened,
  paneIdOf,
  paneKey,
  splitOf,
  tabsPlace,
  withPin,
  worktreeAt,
} from "./tabs";
import { transport } from "./transport";

// The tabs closed a moment ago (36.20), last one last: Undo brings the last back to its place. A
// terminal's stays as long as the service holds it (`terminal_held`); `src/terminals.ts` keeps its
// screen meanwhile.

/** How long a closed file's tab can come back: as long as the service holds a terminal. */
export const CLOSED_MS = 8000;

export type ClosedTab = {
  /** A terminal, with the script it was opened to run; or a file's tab, its edits included. */
  was: { tab: Tab; run?: HiveState["scriptRuns"][number] } | { file: FileTab };
  /** What its tab was called. */
  label: string;
  host: string | null;
  /** The tabs of its bar then, in order, itself included: its place. */
  bar: PaneId[];
  pinned: boolean;
  split: Split | null;
  /** Whether Undo is offered: for a terminal, once the service holds it. */
  offered: boolean;
};

const terminalOf = (closed: ClosedTab): number | null =>
  "tab" in closed.was ? closed.was.tab.id : null;

/** Remembers a tab about to close. */
function remember(s: HiveState, item: BarItem, was: ClosedTab["was"]): ClosedTab {
  const closed = {
    was,
    label: itemLabel(s, item),
    host: "path" in item ? s.host : (item.host ?? null),
    bar: barItems(s).map(paneIdOf),
    pinned: isPinned(s, item),
    split: splitOf(s, paneIdOf(item)),
    offered: "file" in was,
  };
  useHive.setState({ closed: [...s.closed, closed] });
  return closed;
}

/** Terminal `id`'s tab is about to close, held by the service. False when it has no tab. */
export function rememberTerminal(id: number): boolean {
  const s = useHive.getState();
  const tab = s.tabs.find((t) => t.id === id);
  if (!tab) return false;
  const run = s.scriptRuns[id];
  remember(s, tab, run ? { tab, run } : { tab });
  return true;
}

/** File tab `f` is about to close: with its edits as they are, for `CLOSED_MS`. */
export function rememberFile(f: { worktree: string; path: string }): void {
  const s = useHive.getState();
  const tab = s.openFiles.find((t) => fileKey(t) === fileKey(f));
  if (!tab) return;
  const closed = remember(s, tab, { file: leftFile(s, tab) });
  setTimeout(() => {
    useHive.setState((s) => ({ closed: s.closed.filter((c) => c !== closed) }));
  }, CLOSED_MS);
}

/** The service holds terminal `id`: its Undo is offered. */
export const offerUndo = (id: number) =>
  useHive.setState((s) => ({
    closed: s.closed.map((c) => (terminalOf(c) === id ? { ...c, offered: true } : c)),
  }));

/** Forgets the closed terminals that `are` over; which ones they were. */
export function forgetTerminals(are: (tab: Tab) => boolean): number[] {
  const over = (c: ClosedTab) => "tab" in c.was && are(c.was.tab);
  const { closed } = useHive.getState();
  if (!closed.some(over)) return [];
  useHive.setState({ closed: closed.filter((c) => !over(c)) });
  return closed.filter(over).flatMap((c) => terminalOf(c) ?? []);
}

/** The closed tabs Undo brings back, the last one last: never a file whose worktree is gone. */
export const undoable = (s: HiveState): ClosedTab[] =>
  s.closed.filter(
    ({ offered, was, host }) =>
      offered && ("tab" in was || !!worktreeAt(hostView(s, host), was.file.worktree)),
  );

/** `s` with `closed` back in its bar, pinned as it was, and shown. */
function reopened(state: HiveState, closed: ClosedTab): HiveState {
  const { was } = closed;
  const s = {
    ...state,
    ...switchedHost(state, closed.host),
    closed: state.closed.filter((c) => c !== closed),
  };
  const item = "tab" in was ? was.tab : was.file;
  // Its worktree's bar shows, unless it does already.
  const [worktree, place] = [itemWorktree(s, item), tabsPlace(s)];
  const there = { ...s, selection: place === worktree ? s.selection : worktree };
  let next: HiveState;
  if ("tab" in was) {
    const { tab, run } = was;
    const shown = { activeTab: tab.id, fileShown: false, openView: null };
    const scriptRuns = run ? { ...s.scriptRuns, [tab.id]: run } : s.scriptRuns;
    next = { ...there, ...shown, scriptRuns, tabs: [...s.tabs, tab] };
  } else {
    // Opened again meanwhile: that tab is it.
    const open = s.openFiles.some((f) => fileKey(f) === fileKey(was.file));
    const file = { ...was.file, preview: false };
    const back = { ...there, openFiles: open ? s.openFiles : [...s.openFiles, file] };
    next = { ...back, ...opened(back, file, file.editing) };
  }
  next = { ...next, tabOrder: placed(next, paneIdOf(item), closed.bar) };
  return closed.pinned && !isPinned(next, item) ? { ...next, ...withPin(next, item) } : next;
}

/** The order with tab `id` beside the nearest tab still there of those it had around it in `bar`. */
function placed(s: HiveState, id: PaneId, bar: PaneId[]): string[] {
  const items = barItems(s);
  const open = items.map(paneIdOf);
  const at = bar.indexOf(id);
  const before = bar.slice(0, at).filter((p) => open.includes(p));
  const beside = before.at(-1) ?? bar.slice(at + 1).find((p) => open.includes(p));
  const keys = items.map((item) => barKey(s, item));
  if (beside === undefined) return s.tabOrder;
  const moved = moveNextTo(keys, paneKey(s, id), paneKey(s, beside), before.length > 0);
  return inPlaces(s, keys, moved);
}

/** Undo: the last tab closed comes back to its place, its pair and its pin, and shows. */
export function undoClose(): void {
  const last = undoable(useHive.getState()).at(-1);
  if (!last) return;
  useHive.setState((s) => reopened(s, last));
  const id = terminalOf(last);
  if (id !== null) showFailure(transport.undoClose(id), "Cannot reopen the terminal");
  // Its pair again, when the other tab is still there, alone.
  if (!last.split) return;
  const { left, right } = last.split;
  const own = "tab" in last.was ? last.was.tab.id : fileKey(last.was.file);
  const other = own === left ? right : left;
  const s = useHive.getState();
  if (barItems(s).some((t) => paneIdOf(t) === other) && !splitOf(s, other)) {
    setSplit(last.split, own);
  }
}

// Presence on a shared Hive (29.15, `docs/spike/multiplayer.md` §6): who else is on the shown
// host's shared service and where, as its `presence` says, and where this app is, for its
// `view`. The service names only what the shared spaces hold (#37: it sends facts); this picks
// what each place of the UI shows.

import type { EditorView } from "@codemirror/view";
import type { PresencePerson, ViewAt, ViewTab, Worktree } from "./protocol";
import { type HiveState, type OpenFile, panelWorktree, terminalShown, useHive } from "./store";
import { tabWorktree } from "./tabs";
import { topOf } from "./viewer/editor";

/** A `view` that names no place. */
export const NOWHERE: ViewAt = { worktree: null, tab: null, line: null, following: null };

/** The avatar colours the service picks from (`hive_protocol::multiplayer::COLORS`). */
export const COLORS = 8;

/** How long the first line in view waits before it is told, so a scroll sends one `view`. */
export const LINE_WAIT = 200;

/**
 * The other apps on the shown host's shared service, while its link is connected (this Mac's
 * own service is never shared).
 */
export function people(s: HiveState): PresencePerson[] {
  if (s.host === null || s.links[s.host]?.state !== "connected") return [];
  return s.presence;
}

/** The key of a person's app: a person may have two. */
export const personKey = (p: Pick<PresencePerson, "name" | "app">) => `${p.name}\n${p.app}`;

/** A person's name as shown: their display name, else their login. */
export const shownName = (p: PresencePerson) => p.display.trim() || p.name;

/** A person's initials on their chip: the first letters of their first two words, uppercase. */
export function initials(p: PresencePerson): string {
  const words = shownName(p)
    .split(/[\s._-]+/u)
    .filter(Boolean);
  const first = (word: string | undefined) => Array.from(word ?? "")[0] ?? "";
  return (first(words[0]) + first(words[1])).toUpperCase();
}

/** A person's chip colour, a theme token (`--presence-0` to `--presence-7`). */
export function chipColor(color: number): string {
  const index = Number.isInteger(color) && color >= 0 ? color % COLORS : 0;
  return `var(--presence-${index})`;
}

/** The worktree at `path` among the shown host's projects, if this app sees it. */
export function worktreeAt(s: HiveState, path: string | null): Worktree | undefined {
  if (path === null) return undefined;
  const all = Object.values(s.projects ?? {}).flatMap((p) => p.worktrees);
  return all.find((w) => w.path === path);
}

/** The tab a person has open, as their chip's tooltip names it. */
function tabText(tab: ViewTab | null, line: number | null): string | null {
  if (tab === null) return null;
  if (tab.kind === "terminal") return "a terminal";
  const at = line === null ? tab.path : `${tab.path}:${line}`;
  return tab.kind === "diff" ? `the diff of ${at}` : at;
}

/** Where a person is, as their chip's tooltip says: "Bob · redesign · src/a.rs:12 · away". */
export function placeText(s: HiveState, p: PresencePerson): string {
  const where = worktreeAt(s, p.worktree)?.name ?? null;
  const state = p.reconnecting ? "reconnecting" : p.away ? "away" : null;
  const parts = [shownName(p), where, where && tabText(p.tab, p.line), state];
  return parts.filter(Boolean).join(" · ");
}

/** The people in the worktree at `path`. */
export const inWorktree = (list: PresencePerson[], path: string) =>
  list.filter((p) => p.worktree === path);

/** The people on the shared terminal `id` (29.14b), none for a terminal not shared. */
export const onTerminal = (list: PresencePerson[], id: number | undefined) =>
  id === undefined ? [] : list.filter((p) => p.tab?.kind === "terminal" && p.tab.id === id);

/** The people with file `f` open, as its text or its diff. */
export const onFile = (list: PresencePerson[], f: OpenFile) =>
  list.filter(
    (p) => p.worktree === f.worktree && p.tab?.kind !== "terminal" && p.tab?.path === f.path,
  );

/**
 * Where this app is, for its `view` (29.15): the file shown (its diff while it shows as one) and
 * its first line in view; else the terminal shown, in its worktree; else the files panel's
 * worktree. Whom it follows is `followView`'s to add.
 */
export function viewAt(s: HiveState): ViewAt {
  const open = s.fileShown ? s.openFile : null;
  if (open) {
    const changed = s.changes[open.worktree]?.files.some((f) => f.path === open.path);
    const kind = !s.edit && changed ? "diff" : "file";
    const top = s.viewLine;
    const line = top?.worktree === open.worktree && top.path === open.path ? top.line : null;
    return { ...NOWHERE, worktree: open.worktree, tab: { kind, path: open.path }, line };
  }
  const tab = terminalShown(s) ? s.tabs.find((t) => t.id === s.activeTab) : undefined;
  if (tab && (tab.host ?? null) === s.host) {
    return { ...NOWHERE, worktree: tabWorktree(s, tab), tab: { kind: "terminal" } };
  }
  return { ...NOWHERE, worktree: panelWorktree(s)?.worktree.path ?? null };
}

/** The first line in view of a file, waiting [`LINE_WAIT`] since the last one. */
let pending: (OpenFile & { line: number }) | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;

/**
 * File `f`'s first line in view is `line` (a scroll): told once it stays so for `LINE_WAIT` ms (the
 * last one of a scroll), so a scroll sends one `view`.
 */
export function noteLine(f: OpenFile, line: number): void {
  pending = { worktree: f.worktree, path: f.path, line: Math.max(1, Math.floor(line)) };
  if (timer !== undefined) clearTimeout(timer);
  timer = setTimeout(() => {
    timer = undefined;
    const viewLine = pending;
    const kept = useHive.getState().viewLine;
    const same =
      kept?.worktree === viewLine?.worktree &&
      kept?.path === viewLine?.path &&
      kept?.line === viewLine?.line;
    if (!same) useHive.setState({ viewLine });
  }, LINE_WAIT);
}

/** Tells `f`'s first line in `view` now and at every scroll; returns the unsubscribe. */
export function trackLine(view: EditorView, f: OpenFile): () => void {
  const note = () => noteLine(f, topOf(view));
  note();
  view.scrollDOM.addEventListener("scroll", note);
  return () => {
    view.scrollDOM.removeEventListener("scroll", note);
    // A line of this view not told yet is no longer in view.
    if (pending?.worktree === f.worktree && pending.path === f.path) {
      clearTimeout(timer);
      timer = undefined;
      pending = null;
    }
  };
}

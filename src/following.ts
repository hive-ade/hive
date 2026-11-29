// Follow a person on a shared Hive (29.15, `docs/spike/multiplayer.md` §6, Zed's behaviour):
// this app shows the worktree, the tab and, in a file or a diff, the top line of the app it
// follows, as its `presence` moves, until a click, a key or a scroll here. UI state only (#37):
// the service only knows whom this app follows (`view.following`, for 29.16's alerts). It moves
// only to what this app was sent, so never past what its role may see.

import type { EditorView } from "@codemirror/view";
import { useEffect } from "react";
import { people, personKey, worktreeAt } from "./presence";
import type { PresencePerson } from "./protocol";
import { activateTab, type HiveState, type OpenFile, select, setOpenFile, useHive } from "./store";
import { tabWorktree } from "./tabs";
import { watchTerminal } from "./terminals";
import { restoreView } from "./viewer/editor";

/** The person this app follows, while the host it follows them on is shown and they are there. */
export function followed(s: HiveState): PresencePerson | null {
  const f = s.following;
  if (!f || f.host !== s.host) return null;
  return people(s).find((p) => personKey(p) === personKey(f)) ?? null;
}

/** Follows `p`'s app on the host shown: this app goes where it is now, then as it moves. */
export function follow(p: PresencePerson): void {
  useHive.setState((s) => ({ following: { host: s.host, name: p.name, app: p.app } }));
  move(p);
}

/** Stops following. */
export const stopFollowing = () => {
  if (useHive.getState().following) useHive.setState({ following: null });
};

/** The shared terminals a follow is opening a watch of (29.14b), by their id. */
const opening = new Set<number>();

/** Shows where `p` is, of what this app was sent: their worktree, then their tab and line. */
function move(p: PresencePerson): void {
  const s = useHive.getState();
  const worktree = worktreeAt(s, p.worktree);
  if (!worktree) return;
  const tab = p.tab;
  if (tab?.kind === "file" || tab?.kind === "diff") {
    select(worktree.id);
    const file = { worktree: worktree.path, path: tab.path };
    setOpenFile(file);
    if (p.line !== null) useHive.setState({ followTop: { ...file, line: p.line } });
    return;
  }
  // A shared terminal of theirs is watched (29.14b): the tab watching it shows, else a new
  // watch of it; one not shared, one of this app's own in that worktree, else the worktree.
  const id = tab?.kind === "terminal" ? tab.id : null;
  const watching = s.tabs.find(
    (t) => (t.host ?? null) === s.host && id != null && s.terminals[t.id]?.shared === id,
  );
  const shared = s.sharedTerminals.find((t) => id != null && t.id === id);
  if (watching) activateTab(watching);
  else if (shared && !opening.has(shared.id)) {
    // One watch at a time: a move while it opens starts no second one.
    opening.add(shared.id);
    void watchTerminal(shared, s.host).finally(() => opening.delete(shared.id));
  }
  if (watching || shared) return;
  const own = s.tabs.find(
    (t) => (t.host ?? null) === s.host && tabWorktree(s, t) === worktree.path,
  );
  if (tab?.kind === "terminal" && own) activateTab(own);
  else select(worktree.id);
}

/** Where a person is, as `move` follows it. */
const placeOf = (p: PresencePerson) => JSON.stringify([p.worktree, p.tab, p.line]);

/**
 * Keeps this app where the person it follows is: whenever their place changes. Following stops
 * when they are gone from presence (left, or their reconnecting grace ended); a reconnecting
 * person is still followed. Returns the unsubscribe.
 */
export function followPerson(): () => void {
  let last: string | null = null;
  const sync = (s: HiveState) => {
    if (!s.following) {
      last = null;
      return;
    }
    if (s.following.host !== s.host) return;
    const p = followed(s);
    if (!p) return stopFollowing();
    const place = placeOf(p);
    if (place === last) return;
    last = place;
    move(p);
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/** The keys that only modify another: pressed alone, they stop no follow. */
const MODIFIERS = ["Meta", "Control", "Alt", "Shift", "CapsLock", "Fn", "AltGraph"];

/**
 * Stops following at the user's own move in `target`: a click, a key or a scroll (a wheel or a
 * touch; the scrolls following makes are none of these), except in the "Following … · Stop" bar
 * (`data-following`), whose Stop does it. Returns the unsubscribe.
 */
export function stopOnInput(target: Window = window): () => void {
  const events = ["pointerdown", "keydown", "wheel", "touchmove"] as const;
  const stop = (event: Event) => {
    const at = event.target;
    if (at instanceof Element && at.closest("[data-following]")) return;
    // A modifier alone (⌘ before ⌘Tab) is no key of the user's move here.
    if (event instanceof KeyboardEvent && MODIFIERS.includes(event.key)) return;
    stopFollowing();
  };
  for (const e of events) target.addEventListener(e, stop, { capture: true, passive: true });
  return () => {
    for (const e of events) target.removeEventListener(e, stop, { capture: true });
  };
}

/**
 * Brings the followed line (`followTop`) to the top of the view `viewOf` gives, the view of file
 * `f`, once its text is there (`ready` changes with it); then it is taken. Called after the
 * effects that make the view and show its text.
 */
export function useFollowTop(
  viewOf: () => EditorView | undefined,
  f: OpenFile,
  ready: unknown,
): void {
  const top = useHive((s) => s.followTop);
  useEffect(() => {
    const view = viewOf();
    if (!view || !top || !ready || top.worktree !== f.worktree || top.path !== f.path) return;
    restoreView(view, null, top.line);
    useHive.setState({ followTop: null });
  }, [viewOf, top, f.worktree, f.path, ready]);
}

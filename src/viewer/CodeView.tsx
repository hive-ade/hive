import { useEffect, useRef } from "react";
import { useFollowTop } from "../following";
import { hunkBars, type KeptHunks } from "../hunks";
import { movedIn } from "../moved";
import { trackLine } from "../presence";
import type { FileText, MovedBlock } from "../protocol";
import {
  clearGotoLine,
  leaveView,
  saveFileView,
  selectIn,
  setSelectedLines,
  takePlace,
  useHive,
} from "../store";
import { isFor } from "./buffer";
import { createViewer, restoreView, revealLine, snapshot, type Viewer } from "./editor";
import { lineMenu, trackView } from "./lineAuthor";
import { movedCode, revealMoved } from "./moved";
import { sendable } from "./review";

/** Why the service sent no text to show, or null. */
export function notice(text: FileText): string | null {
  if (text.error) return text.error;
  if (text.binary) return "Binary file not shown.";
  if (text.too_large) return "File too large to show.";
  return null;
}

/**
 * The open file in CodeMirror, read-only: a unified diff against its base when `diff` (a deleted
 * file shows all removed, a new one all added), else its text. Key it by the file, so the
 * view is created once per open file and only updated with each new answer. `hunks`, when they are
 * of this text, get their buttons (37.15). In a diff the blocks of lines that moved are told
 * (37.16), `onMoved` going to the other end of one.
 */
export function CodeView(props: {
  text: FileText;
  diff: boolean;
  hunks?: KeptHunks | null;
  awaited?: boolean;
  onMoved?: (worktree: string, block: MovedBlock) => void;
}) {
  const { text, diff, hunks = null, awaited = false, onMoved } = props;
  const parent = useRef<HTMLDivElement>(null);
  const viewer = useRef<Viewer | null>(null);
  // The view as its tab left it (8.21), put back once the text first shows.
  const saved = useRef<unknown>(null);
  // The rendered Markdown's place when the file switched from it (21.3).
  const place = useRef<number | undefined>(undefined);
  const { path, worktree } = text;
  // Whether its diff is with the base: the removed lines of "Since I saw it" (37.12) are not in
  // it, so nothing can say who wrote them.
  const withBase = useRef(true);
  useEffect(() => {
    const file = { worktree, path };
    // Its diff's removed lines are the base's (27.5).
    const menu = lineMenu(file, () => withBase.current);
    const created = createViewer(parent.current as HTMLDivElement, path, selectIn(file), menu);
    viewer.current = created;
    const untrack = trackView(file, created.view);
    // Its first line in view, for presence on a shared Hive (29.15).
    const unline = trackLine(created.view, file);
    saved.current = useHive.getState().openFiles.find((f) => isFor(f, file))?.view;
    place.current = takePlace(file);
    return () => {
      const left = snapshot(created.view);
      saveFileView(file, left);
      leaveView(file, true, left.top);
      untrack();
      unline();
      created.destroy();
      setSelectedLines(null);
    };
  }, [path, worktree]);
  useEffect(() => {
    const original = diff ? (text.base ?? "") : null;
    const view = viewer.current as Viewer;
    withBase.current = !text.since_seen;
    view.show({ content: text.content ?? "", original });
    restoreView(view.view, saved.current, place.current);
    saved.current = null;
    place.current = undefined;
  }, [text, diff]);
  const undoing = useHive((s) => !!s.undoRestore?.undoing);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new text or diff takes the bars away
  useEffect(() => {
    viewer.current?.bars(hunks ? hunkBars(hunks, undoing) : awaited ? null : []);
  }, [hunks, awaited, undoing, text, diff]);
  const moved = useHive((s) => (diff && onMoved ? movedIn(s, text) : null));
  useEffect(() => {
    const go = (block: MovedBlock) => onMoved?.(worktree, block);
    viewer.current?.draw(movedCode(moved && { path, blocks: moved.blocks, go }));
  }, [moved, path, worktree, onMoved]);
  // The top line of the person this app follows (29.15), once the text shows.
  useFollowTop(() => viewer.current?.view, text, text);
  // A search result asked for a line: shown once this file's text is there.
  const goto = useHive((s) => s.gotoLine);
  useEffect(() => {
    const view = viewer.current?.view;
    if (!view || !goto || goto.path !== path || goto.worktree !== text.worktree) return;
    // What "Since I saw it" compared marks no moved line: the whole diff is on its way.
    if (goto.moved && text.since_seen) return;
    if (goto.moved) revealMoved(view, goto.line, goto.moved);
    else revealLine(view, goto.line);
    clearGotoLine();
  }, [goto, text, path]);
  // Review comments on this file (6.7), marked on their lines while open and still there.
  const comments = useHive((s) => s.comments[text.worktree]);
  useEffect(() => {
    viewer.current?.mark((comments ?? []).filter((c) => c.file === path && sendable(c)));
  }, [comments, path]);
  return <div className="code-view" ref={parent} />;
}

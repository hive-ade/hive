import type { ChangeSet } from "@codemirror/state";
import { useEffect, useRef, useState } from "react";
import { useFollowTop } from "../following";
import { trackLine } from "../presence";
import {
  clearGotoLine,
  codeKey,
  diagnosticsOf,
  forgetCodeFile,
  type HiveState,
  leaveView,
  type OpenFile,
  openCodeFile,
  saveFileView,
  selectIn,
  setEdit,
  setSelectedLines,
  shownRole,
  takePlace,
  useHive,
} from "../store";
import { paneState } from "../tabs";
import { transport } from "../transport";
import { type EditBuffer, isFor, resolve } from "./buffer";
import { type CodeSync, keepCodeSync, startCodeSync } from "./codeSync";
import { completion } from "./completion";
import { createEditor, type Editor, restoreView, revealAt, revealLine, snapshot } from "./editor";
import { hoverInfo } from "./hover";
import { lineMenu, trackView } from "./lineAuthor";
import { occurrences } from "./occurrences";
import { navigation } from "./references";
import { saveOpenFile } from "./save";

export { saveOpenFile };

/**
 * The user's edits to file `f` reach the buffer; ignored once it is gone (the file closed) or
 * another file is the open one (a pane of a pair without the focus, 25.1).
 */
function changed(f: OpenFile, doc: EditBuffer["doc"]): void {
  const { edit } = useHive.getState();
  if (edit && isFor(edit, f)) setEdit({ ...edit, doc });
}

/**
 * The open file as editable text (3.5, #31), with the conflict banner when the file changed
 * on disk while the buffer had unsaved edits: Reload (take the disk's text), Keep mine (the
 * next save overwrites it) or View diff (the edits against the disk, read-only). The
 * CodeMirror view is created once per file, outside React state (#30); a reload only swaps
 * its text. Key it by the file.
 */
export function EditView({ edit }: { edit: EditBuffer }) {
  const parent = useRef<HTMLDivElement>(null);
  const editor = useRef<Editor | null>(null);
  // The buffer handed to the file's language server (30.2a), and the text the server has as
  // this buffer knows it: what it opened, then what was typed.
  const sync = useRef<CodeSync | null>(null);
  const known = useRef(edit.doc);
  const [comparing, setComparing] = useState(false);
  const { path, doc, conflict } = edit;
  const latest = useRef(edit);
  latest.current = edit;
  useEffect(() => {
    const { openFiles, host } = useHive.getState();
    const file = latest.current;
    const { worktree } = file;
    known.current = file.doc;
    // The host the file is on now: its edits and close go there, whichever host is shown later.
    const on = host ?? null;
    // The owner's servers are the owner's alone: of a teammate's Hive nothing is asked, which
    // would refuse each file opened (38.21d).
    const owner = () => shownRole({ host: on, links: useHive.getState().links }) === "owner";
    const code = startCodeSync(
      {
        open: (text) => {
          if (!owner()) return;
          openCodeFile(worktree, path);
          void transport.codeOpen(worktree, path, text, on);
        },
        edit: (seq, changes) =>
          owner() && void transport.codeEdit(worktree, path, seq, changes, on),
        close: () => owner() && void transport.codeClose(worktree, path, on),
        outline: (id, seq) => void transport.outline(id, worktree, path, seq, on),
        cancel: (id) => void transport.cancelQuery(id, on),
      },
      file.doc,
    );
    sync.current = code;
    const forget = keepCodeSync(codeKey(worktree, path), code);
    // Its service forgot the file when the link dropped (or it restarted): opened again, with
    // the buffer as it is, once the link is back.
    const linked = (s: HiveState) =>
      on === null ? s.connection.status === "connected" : s.links[on]?.state === "connected";
    const relink = useHive.subscribe((s, prev) => {
      if (!linked(s) || linked(prev)) return;
      known.current = latest.current.doc;
      code.reopen(known.current);
    });
    const events = {
      change: (doc: EditBuffer["doc"], changes: ChangeSet) => {
        known.current = doc;
        code.edit(changes, doc);
        changed(file, doc);
      },
      save: saveOpenFile,
    };
    // "View diff" compares with the disk's text, not the base: its removed lines are not asked
    // about (27.5).
    const menu = lineMenu(file, () => false);
    // Hover (30.4a): asked of the host the file is on, about the buffer as it is now.
    const hover = hoverInfo({ worktree, path, on, seq: code.seq });
    // The symbol under the cursor (30.2b), asked of the file's host about the buffer as it is:
    // its edits still gathering go first. A request that cannot go leaves text matches.
    const found = occurrences({
      on,
      find: (id, offset) => {
        const text = () => found.answer(created.view, { id, ranges: [], source: "text", host: on });
        // A teammate's request is refused (the owner's servers are the owner's alone): text
        // matches at once, never a refusal at each rest of the cursor.
        if (!owner()) return text();
        const asked = transport.findOccurrences(id, worktree, path, code.seq(), offset, on);
        void asked.catch(text);
      },
      cancel: (id) => void transport.cancelQuery(id, on),
    });
    const answers = useHive.subscribe((s, prev) => {
      if (s.occurrences && s.occurrences !== prev.occurrences)
        found.answer(created.view, s.occurrences);
    });
    const at = parent.current as HTMLDivElement;
    // References and definitions (30.3), asked of the same host about the same buffer; not in
    // a folder project, whose rail has no References view (23.1).
    const folder = useHive.getState().projects?.[worktree]?.folder;
    const nav = folder ? [] : navigation({ worktree, path, on, seq: code.seq });
    // Completion (31.5), asked of the same host about the buffer as it is (its edits waiting
    // sent first); never asked of a teammate's Hive, which refuses (as occurrences).
    const complete = completion({
      on,
      allowed: owner,
      complete: (id, offset, explicit) =>
        transport.complete(id, worktree, path, code.seq(), offset, explicit, on),
      resolve: (id, of, index) =>
        transport.resolveCompletion(id, worktree, path, code.seq(), of, index, on),
      cancel: (id) => void transport.cancelQuery(id, on),
    });
    const extra = [menu, hover, found.extension, nav, complete];
    const created = createEditor(at, path, file.doc, { ...events, select: selectIn(file) }, extra);
    editor.current = created;
    const untrack = trackView(file, created.view);
    // Shown again in its tab (8.21): as it was left.
    restoreView(created.view, openFiles.find((f) => isFor(f, file))?.view, takePlace(file));
    // Its first line in view, for presence on a shared Hive (29.15).
    const unline = trackLine(created.view, file);
    // Its diagnostics (30.4b), only those about the text the service has: the ones shown move
    // with what is typed until the next come.
    const show = (s: HiveState) => {
      const found = diagnosticsOf(s, worktree, path);
      // None left (the server stopped, or they were turned off) holds whatever the text.
      const now = found && (found.items.length === 0 || found.seq === code.settled());
      if (now) created.showDiagnostics(found.items);
    };
    show(useHive.getState());
    const undiagnose = useHive.subscribe((s, prev) => {
      if (diagnosticsOf(s, worktree, path) !== diagnosticsOf(prev, worktree, path)) show(s);
    });
    return () => {
      const left = snapshot(created.view);
      saveFileView(file, left);
      // Left for the rendered Markdown (21.3): it starts at the same line.
      leaveView(file, true, left.top);
      untrack();
      unline();
      undiagnose();
      created.destroy();
      setSelectedLines(null);
      relink();
      answers();
      forget();
      code.close();
      forgetCodeFile(worktree, path);
    };
  }, [path]);
  // The buffer took a text that was not typed (a reload from disk): its server gets it anew. A
  // save changes nothing there: the server has the buffer already.
  useEffect(() => {
    editor.current?.load(doc);
    if (doc === known.current) return;
    known.current = doc;
    sync.current?.reopen(doc);
  }, [doc]);
  // The top line of the person this app follows (29.15).
  useFollowTop(() => editor.current?.view, edit, doc);
  // A search result asked for a line: shown once the buffer is there.
  const goto = useHive((s) => s.gotoLine);
  useEffect(() => {
    const view = editor.current?.view;
    if (!view || !goto || goto.path !== path || goto.worktree !== edit.worktree) return;
    if (goto.at === undefined) revealLine(view, goto.line);
    else revealAt(view, goto.at);
    clearGotoLine();
  }, [goto, path, edit.worktree]);
  // The base text the service sent with the file (`HEAD` or the merge-base), for the markers.
  const base = useHive((s) => {
    const text = paneState(s, edit).file;
    return text?.worktree === edit.worktree && text.path === path ? text.base : null;
  });
  useEffect(() => editor.current?.setBase(base), [base]);
  const original = comparing && conflict ? (conflict.content ?? "") : null;
  useEffect(() => editor.current?.compare(original), [original]);
  return (
    <>
      <BufferNotes edit={edit} comparing={comparing} onCompare={setComparing} />
      <div className="code-view" ref={parent} />
    </>
  );
}

/**
 * Over a view of the buffer: the conflict banner when the file changed on disk under unsaved
 * edits (Reload, Keep mine and, where the text shows, View diff), and why a save failed.
 */
export function BufferNotes({
  edit,
  comparing = false,
  onCompare,
}: {
  edit: EditBuffer;
  comparing?: boolean;
  onCompare?: (comparing: boolean) => void;
}) {
  const { conflict } = edit;
  const choose = (keepMine: boolean) => {
    onCompare?.(false);
    setEdit(resolve(edit, keepMine, comparing));
  };
  return (
    <>
      {conflict && (
        <div className="conflict-banner" role="alert">
          <span className="conflict-text">
            {conflict.content === null ? "Deleted on disk." : "Changed on disk."}
          </span>
          <button type="button" className="conflict-choice" onClick={() => choose(false)}>
            Reload
          </button>
          <button
            type="button"
            className="conflict-choice"
            title="The next save overwrites the file"
            onClick={() => choose(true)}
          >
            Keep mine
          </button>
          {onCompare && (
            <button
              type="button"
              className="conflict-choice"
              aria-pressed={comparing}
              onClick={() => onCompare(!comparing)}
            >
              View diff
            </button>
          )}
        </div>
      )}
      {edit.error && <div className="files-error">{edit.error}</div>}
    </>
  );
}

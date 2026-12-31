import { EditorView } from "@codemirror/view";
import { useEffect, useRef, useState } from "react";
import { useKeymap, withKeys } from "../keymap";
import type { ReviewComment } from "../protocol";
import { ago } from "../sessions";
import { CloseIcon } from "../shell/icons";
import { PanelHead } from "../shell/panelParts";
import { useKeptScroll, viewKey } from "../shell/panelPlace";
import { Scroller } from "../shell/Scroller";
import { type HiveState, panelWorktree, setOpenFile, useHive } from "../store";
import { transport } from "../transport";
import { composing } from "../window";
import { pasteToAgent, reference, refuseSend } from "./reference";
import { SendButton } from "./SendButton";
import { terminalIn } from "./target";

// Review comments (6.7, 27.3): notes on lines of a worktree's files, kept by the service, which
// moves each one with its code as the file changes (outdated once the code is gone). Sent to
// an agent of the worktree as pasted text, the one the user picks (28.21), never a plain
// terminal. Nothing is submitted: no Enter.

/**
 * Ctrl+Shift+M and the file view's "Comment": opens the comment input for the selected lines
 * of the shown file.
 */
export function startComment(): void {
  const s = useHive.getState();
  if (!s.fileShown || !s.openFile || !s.selectedLines) return;
  useHive.setState({ commenting: { ...s.openFile, ...s.selectedLines } });
}

/** Closes the comment input, sending `text` (trimmed) to the service unless it is empty. */
export function endComment(text = ""): void {
  const at = useHive.getState().commenting;
  const note = text.trim();
  useHive.setState({ commenting: null });
  if (at && note) void transport.addComment(at.worktree, at.path, at.from, at.to, note);
}

/** A comment the agent can act on: open, with its code still there. */
export const sendable = (c: ReviewComment) => !c.resolved && !c.outdated;

/** One line per comment: its `@` reference, then `— ` and the comment. */
export const reviewText = (comments: ReviewComment[]) =>
  comments.map((c) => `${reference(c.file, c)}— ${c.body}`).join("\n");

const NONE_OPEN = "No open comments to send";

/**
 * Where and what sending `comments` of `worktree` pastes: into an agent's terminal there
 * (`chosen`, a terminal picked in the menu, else the target, 28.21); or why it cannot.
 */
export function commentsTarget(
  s: HiveState,
  worktree: string,
  comments: ReviewComment[],
  chosen?: number,
): { terminal: number; text: string } | { why: string } {
  if (comments.length === 0) return { why: NONE_OPEN };
  const target = terminalIn(s, worktree, chosen);
  if ("why" in target) return target;
  return { ...target, text: reviewText(comments) };
}

/** The shown worktree's open comments whose code is still there (the palette's command). */
export function openComments(s: HiveState): { worktree: string; comments: ReviewComment[] } {
  const worktree = panelWorktree(s)?.worktree.path ?? "";
  return { worktree, comments: (s.comments[worktree] ?? []).filter(sendable) };
}

/**
 * Shows and focuses the agent's terminal (in front of a file's tab: xterm pastes only into a
 * terminal it has shown) and pastes `comments` of `worktree` into it, or says why not. Sent
 * or not, they stay until resolved.
 */
export function sendComments(worktree: string, comments: ReviewComment[], chosen?: number): void {
  const target = commentsTarget(useHive.getState(), worktree, comments, chosen);
  if ("why" in target) return;
  // Another person's, in a shared Hive, is outside text.
  const own = comments.every((c) => c.can_edit);
  const why = pasteToAgent(target.terminal, target.text, own);
  if (why) refuseSend(why);
}

/** The palette's "Paste open comments into agent". */
export function sendOpenComments(): void {
  const { worktree, comments } = openComments(useHive.getState());
  sendComments(worktree, comments);
}

const lines = ({ from, to }: { from: number; to: number }) =>
  from === to ? `${from}` : `${from}–${to}`;

/** The comment input, under the file view's header while a comment is being written. */
export function CommentInput({ worktree, path }: { worktree: string; path: string }) {
  const at = useHive((s) => s.commenting);
  const input = useRef<HTMLDivElement>(null);
  // Saved or cancelled, the keyboard goes back to the lines: the next ones are picked there (38.15).
  const end = (text?: string) => {
    const file = input.current?.closest<HTMLElement>(".file-view");
    endComment(text);
    if (file) EditorView.findFromDOM(file)?.focus();
  };
  if (at?.worktree !== worktree || at.path !== path) return null;
  return (
    <div className="comment-input" ref={input}>
      <label htmlFor="comment-text">{`Line${at.from === at.to ? "" : "s"} ${lines(at)}`}</label>
      <TextField
        id="comment-text"
        placeholder="Comment for the agent… (Enter saves, Shift+Enter a new line, Esc cancels)"
        onSave={end}
        onCancel={() => end()}
      />
    </div>
  );
}

/**
 * A comment's text field, focused when it opens (on the user's own action): Enter saves,
 * Shift+Enter starts a new line, Escape cancels; leaving it keeps what was typed.
 */
function TextField(props: {
  id?: string;
  label?: string;
  placeholder?: string;
  value?: string;
  onInput?: (text: string) => void;
  onSave: (text: string) => void;
  onCancel: () => void;
}) {
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => field.current?.focus(), []);
  return (
    <textarea
      ref={field}
      id={props.id}
      className="comment-text"
      aria-label={props.label}
      rows={2}
      placeholder={props.placeholder}
      defaultValue={props.value}
      onChange={(event) => props.onInput?.(event.currentTarget.value)}
      onKeyDown={(event) => {
        if (composing(event.nativeEvent)) return;
        if (event.key === "Enter" && !event.shiftKey) {
          event.preventDefault();
          props.onSave(event.currentTarget.value);
        } else if (event.key === "Escape") props.onCancel();
      }}
    />
  );
}

/** How a comment's author is shown: their display name, else their login (29.17). */
export const shownAuthor = (c: ReviewComment) => c.author_name || c.author;

/**
 * Ends editing a comment: sends `text` (trimmed) as its new text unless it is empty or the same
 * (29.17).
 */
export function endEdit(worktree: string, c: ReviewComment, text: string): void {
  const body = text.trim();
  if (body && body !== c.body) void transport.editComment(worktree, c.id, body);
}

/**
 * The comments being edited, by host, worktree and id (`draftKey`), with their text so far: kept
 * outside the item, so an edit goes on when its comment moves to another group (resolved,
 * outdated).
 */
const drafts = new Map<string, string>();

/** A comment's key among the `drafts`. */
const draftKey = (host: string | null, worktree: string, id: number) =>
  `${host ?? ""}\n${worktree}\n${id}`;

/** Drops the drafts of `host`'s `worktree` whose comment is no longer in `comments` (deleted). */
export function dropGoneDrafts(host: string | null, worktree: string, comments: ReviewComment[]) {
  const prefix = draftKey(host, worktree, 0).slice(0, -1);
  const kept = new Set(comments.map((c) => draftKey(host, worktree, c.id)));
  for (const key of [...drafts.keys()]) {
    if (key.startsWith(prefix) && !kept.has(key)) drafts.delete(key);
  }
}

/** Whether a comment's edit is open (tests). */
export const drafting = (host: string | null, worktree: string, id: number) =>
  drafts.has(draftKey(host, worktree, id));

/**
 * One comment: where it is (a click opens the file there), its code, author, text and actions;
 * Edit and Delete only when the service says this app may (29.17).
 */
function CommentItem({ worktree, comment: c }: { worktree: string; comment: ReviewComment }) {
  const host = useHive((s) => s.host);
  const key = draftKey(host, worktree, c.id);
  const [editing, setShown] = useState(() => drafts.has(key));
  // Ended by a key, its Edit button comes back with the keyboard (38.15).
  const [edited, setEdited] = useState(false);
  const setEditing = (on: boolean) => {
    setEdited(!on);
    if (on) drafts.set(key, drafts.get(key) ?? c.body);
    else drafts.delete(key);
    setShown(on);
  };
  return (
    <li className="comment-item" data-outdated={c.outdated || undefined}>
      <div className="comment-head">
        <button
          type="button"
          className="comment-where"
          title={c.outdated ? "Its code is gone: where it was" : "Open the file at these lines"}
          onClick={() => setOpenFile({ worktree, path: c.file }, false, c.from)}
        >
          {`${c.file}:${lines(c)}`}
        </button>
        <span className="comment-meta" title={c.author}>
          {`${shownAuthor(c)} · ${ago(c.ms)}`}
          {c.edited != null && (
            <span className="comment-edited" title={`Edited ${ago(c.edited)}`}>
              {" · edited"}
            </span>
          )}
        </span>
      </div>
      {c.code.length > 0 && (
        <Scroller
          as="pre"
          className="comment-code hive-scroll"
          label={`Code of ${c.file}:${lines(c)}`}
        >
          {c.code.join("\n")}
        </Scroller>
      )}
      {editing ? (
        <>
          <TextField
            label="Edit comment"
            value={drafts.get(key)}
            onInput={(text) => drafts.set(key, text)}
            onSave={(text) => {
              endEdit(worktree, c, text);
              setEditing(false);
            }}
            onCancel={() => setEditing(false)}
          />
          {/* Its keys, said (35.2: it had no Save or Cancel and said nothing). */}
          <span className="comment-keys">Enter saves · Shift+Enter a new line · Esc cancels</span>
        </>
      ) : (
        <p className="comment-body">{c.body}</p>
      )}
      <div className="comment-actions">
        {sendable(c) && (
          <SendButton
            worktree={worktree}
            why={null}
            className="ghost text"
            title="Paste the comment into the agent's terminal, without Enter"
            onSend={(chosen) => sendComments(worktree, [c], chosen)}
          >
            Paste into agent
          </SendButton>
        )}
        <button
          type="button"
          className="ghost text"
          onClick={() => void transport.resolveComment(worktree, c.id, !c.resolved)}
        >
          {c.resolved ? "Reopen" : "Resolve"}
        </button>
        {c.can_edit && !editing && (
          <button
            type="button"
            className="ghost text"
            // biome-ignore lint/a11y/noAutofocus: only as the edit ends, in its field's place
            autoFocus={edited}
            onClick={() => setEditing(true)}
          >
            Edit
          </button>
        )}
        {c.can_delete && (
          <button
            type="button"
            className="ghost comment-delete"
            aria-label="Delete comment"
            title="Delete comment"
            onClick={() => void transport.deleteComment(worktree, c.id)}
          >
            <CloseIcon />
          </button>
        )}
      </div>
    </li>
  );
}

/** A titled group of comments, left out when empty. */
function Group(props: { title: string; worktree: string; comments: ReviewComment[] }) {
  if (props.comments.length === 0) return null;
  return (
    <section className="comments-group" aria-label={props.title}>
      <PanelHead title={props.title} count={props.comments.length} />
      <ul>
        {props.comments.map((c) => (
          <CommentItem key={c.id} worktree={props.worktree} comment={c} />
        ))}
      </ul>
    </section>
  );
}

const NONE: ReviewComment[] = [];

/**
 * The right panel's Comments view (27.3): the worktree's comments under Open, Outdated and
 * Resolved, and "Paste all open".
 */
export function CommentsView({ worktree }: { worktree: string }) {
  // Its tooltips name the keymap's chords (28.7).
  useKeymap();
  const comments = useHive((s) => s.comments[worktree]) ?? NONE;
  const open = comments.filter(sendable);
  // Its scroll, as this worktree's comments were left (28.19).
  const host = useHive((s) => s.host);
  // A comment deleted takes its edit along.
  useEffect(() => dropGoneDrafts(host, worktree, comments), [host, worktree, comments]);
  const scroller = useRef<HTMLDivElement>(null);
  const onScroll = useKeptScroll(
    viewKey("comments", host, worktree),
    scroller,
    comments.length > 0,
  );
  if (comments.length === 0) {
    return (
      <div className="comments">
        <div className="hint">
          {`No comments. Select lines of a file and press ${withKeys("Comment", "comment")}.`}
        </div>
      </div>
    );
  }
  return (
    <div className="comments" ref={scroller} onScroll={onScroll}>
      <div className="comments-bar">
        <SendButton
          worktree={worktree}
          why={open.length === 0 ? NONE_OPEN : null}
          className="ghost text"
          title="Paste the open comments into the agent's terminal, without Enter"
          onSend={(chosen) => sendComments(worktree, open, chosen)}
        >
          {`Paste all open (${open.length})`}
        </SendButton>
      </div>
      <Group title="Open" worktree={worktree} comments={open} />
      <Group
        title="Outdated"
        worktree={worktree}
        comments={comments.filter((c) => c.outdated && !c.resolved)}
      />
      <Group title="Resolved" worktree={worktree} comments={comments.filter((c) => c.resolved)} />
    </div>
  );
}

/** The file view header's "Comment" button. */
export function CommentButton({ live = true }: { live?: boolean }) {
  // Its tooltips name the keymap's chords (28.7).
  useKeymap();
  const why = useHive((s) => (live && s.selectedLines ? null : "Select lines to comment on them"));
  return (
    <button
      type="button"
      className="ghost text"
      title={why ?? withKeys("Comment on the selected lines", "comment")}
      disabled={why !== null}
      onClick={startComment}
    >
      Comment
    </button>
  );
}

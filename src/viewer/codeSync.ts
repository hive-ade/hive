import type { ChangeSet, Text } from "@codemirror/state";
import type { CodeChange } from "../protocol";

// The editor's buffer handed to the file's language server (30.2a, spike §6.5): its text at
// `code_open` (unsaved edits included, whatever the disk has by then), then the edits. Which
// server, if any, is the service's to decide (#37); this only sends what the editor did.

/** How long edits gather before they go, at most ten messages a second (spike §6.4). */
export const FLUSH_MS = 100;
/** The most changes in one `code_edit` (the service's `CODE_CHANGES`). */
export const MOST_CHANGES = 1000;
/** The most bytes of text in one `code_edit` (the service's `CODE_EDIT_TEXT`). */
export const MOST_TEXT = 1 << 20;
/** The longest buffer a server may see, in UTF-16 units (the service's `CODE_TEXT_LIMIT`). */
export const MOST_UNITS = 1 << 20;

/**
 * What `code_open` carries for `doc`: its text, or, past `MOST_UNITS`, a NUL (a text no server
 * may see: the service answers `unsupported`), so the message never outgrows the link's frame.
 */
const opened = (doc: Text) => (doc.length > MOST_UNITS ? "\0" : doc.toString());

const bytes = (text: string) => new TextEncoder().encode(text).length;

/**
 * A transaction's changes as the service applies them, in order, each on the text the one
 * before left (LSP's `contentChanges`): from the end of the text to its start, so every offset
 * (UTF-16, CodeMirror's own) is still the old text's.
 */
export function toChanges(set: ChangeSet): CodeChange[] {
  const changes: CodeChange[] = [];
  set.iterChanges((from, to, _fromB, _toB, inserted) => {
    changes.push({ from, to, text: inserted.toString() });
  });
  return changes.reverse();
}

/** `changes` cut into messages of at most `MOST_CHANGES` changes and `MOST_TEXT` bytes. */
export function batches(changes: CodeChange[]): CodeChange[][] {
  const out: CodeChange[][] = [];
  let batch: CodeChange[] = [];
  let size = 0;
  for (const change of changes) {
    const n = bytes(change.text);
    if (batch.length > 0 && (batch.length === MOST_CHANGES || size + n > MOST_TEXT)) {
      out.push(batch);
      batch = [];
      size = 0;
    }
    batch.push(change);
    size += n;
  }
  if (batch.length > 0) out.push(batch);
  return out;
}

/** What the sync sends: the transport's `code_*` requests for one file. */
export type CodeSend = {
  open(text: string): void;
  edit(seq: number, changes: CodeChange[]): void;
  close(): void;
};

/** One open file's sync with its language server. */
export type CodeSync = {
  /** The buffer's transaction changed the text. */
  edit(set: ChangeSet): void;
  /** The buffer is `doc` anew (a reload, a link back): its server gets it, its edits from 0. */
  reopen(doc: Text): void;
  /** The editor no longer shows the file. */
  close(): void;
};

/** Opens the file with the buffer's text `doc` for its server and keeps it in step with it. */
export function startCodeSync(send: CodeSend, doc: Text): CodeSync {
  let seq = 0;
  let pending: CodeChange[] = [];
  let timer: ReturnType<typeof setTimeout> | null = null;
  const flush = () => {
    timer = null;
    const ready = pending;
    pending = [];
    for (const batch of batches(ready)) send.edit(++seq, batch);
  };
  const drop = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
    pending = [];
  };
  send.open(opened(doc));
  return {
    edit(set) {
      pending.push(...toChanges(set));
      timer ??= setTimeout(flush, FLUSH_MS);
    },
    reopen(next) {
      drop();
      seq = 0;
      send.open(opened(next));
    },
    close() {
      drop();
      send.close();
    },
  };
}

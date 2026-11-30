import type { ChangeSet, Text } from "@codemirror/state";
import type { CodeChange } from "../protocol";

// The editor's buffer handed to the file's language server (30.2a, spike §6.5): the service
// reads the file at `code_open`, then gets the edits, not the text. Which server, if any, is
// the service's to decide (#37); this only sends what the editor did.

/** How long edits gather before they go, at most ten messages a second (spike §6.4). */
export const FLUSH_MS = 100;
/** The most changes in one `code_edit` (the service's `CODE_CHANGES`). */
export const MOST_CHANGES = 1000;
/** The most bytes of text in one `code_edit` (the service's `CODE_EDIT_TEXT`). */
export const MOST_TEXT = 1 << 20;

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
  open(version: string | null): void;
  edit(seq: number, changes: CodeChange[]): void;
  close(): void;
};

/** One open file's sync with its language server. */
export type CodeSync = {
  /** The buffer's transaction changed the text. */
  edit(set: ChangeSet): void;
  /** The text is the disk's at `version` again (a save, a reload): the service reads it anew. */
  reopen(version: string | null): void;
  /** The editor no longer shows the file. */
  close(): void;
};

/**
 * Opens the file at `version` for its server and keeps it in step with the buffer: `doc` is the
 * buffer's text, `saved` the disk's as the buffer knows it; unsaved edits are sent at once as
 * one change of the whole text.
 */
export function startCodeSync(
  send: CodeSend,
  version: string | null,
  doc: Text,
  saved: Text | null,
): CodeSync {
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
  send.open(version);
  if (!saved?.eq(doc)) {
    pending = [{ from: 0, to: saved?.length ?? 0, text: doc.toString() }];
    flush();
  }
  return {
    edit(set) {
      pending.push(...toChanges(set));
      timer ??= setTimeout(flush, FLUSH_MS);
    },
    reopen(next) {
      drop();
      send.open(next);
    },
    close() {
      drop();
      send.close();
    },
  };
}

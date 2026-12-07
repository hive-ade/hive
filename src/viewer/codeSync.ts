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
 * The most bytes of a buffer in `code_open` as JSON writes it: a frame is 4 MiB at most
 * (`MAX_PAYLOAD`), and a control character takes 6 bytes there (`\u0001`), so a buffer within
 * `MOST_UNITS` can still outgrow it; the margin is the message's other fields.
 */
export const MOST_OPEN = 3 << 20;

let lastQuery = 0;
/**
 * A new id for a code-intelligence query (hover, occurrences, outline…): one counter for every
 * kind, since the service keys the queries it can cancel by session and id alone.
 */
export function nextQueryId(): number {
  lastQuery += 1;
  return lastQuery;
}

const bytes = (text: string) => new TextEncoder().encode(text).length;
/** The bytes of `text` in a message, as JSON writes it (its quotes left out). */
const encoded = (text: string) => bytes(JSON.stringify(text)) - 2;

/**
 * What `code_open` carries for `doc`: its text, or, past `MOST_UNITS` or `MOST_OPEN`, a NUL (a
 * text no server may see: the service answers `unsupported`), so it is never a message the link
 * refuses, which would leave the service with another text than the buffer.
 */
function opened(doc: Text): string {
  const text = doc.toString();
  return doc.length > MOST_UNITS || encoded(text) > MOST_OPEN ? "\0" : text;
}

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

/**
 * `changes` cut into messages of at most `MOST_CHANGES` changes and `MOST_TEXT` bytes as JSON
 * writes them (never fewer than the text's own); a change past it goes alone.
 */
export function batches(changes: CodeChange[]): CodeChange[][] {
  const out: CodeChange[][] = [];
  let batch: CodeChange[] = [];
  let size = 0;
  for (const change of changes) {
    const n = encoded(change.text);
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
  outline(id: number, seq: number): void;
  /** The query `id` is no longer wanted (`cancel_query`). */
  cancel(id: number): void;
};

/** One open file's sync with its language server. */
export type CodeSync = {
  /** The buffer's transaction changed the text, which is now `doc`. */
  edit(set: ChangeSet, doc: Text): void;
  /** The buffer is `doc` anew (a reload, a link back): its server gets it, its edits from 0. */
  reopen(doc: Text): void;
  /** The editor no longer shows the file. */
  close(): void;
  /**
   * The `seq` the service has the buffer at (30.4b: diagnostics of another are about another
   * text), or null while edits wait to go.
   */
  settled(): number | null;
  /**
   * The `seq` of the text the service has, the edits waiting sent first, so that a query
   * (30.4a) is about the buffer as it is now.
   */
  seq(): number;
  /**
   * Asks for the file's symbols as `id` (30.4c), about the buffer as it is now; what cancels
   * the ask.
   */
  outline(id: number): () => void;
};

/** The open files' syncs, by `codeKey`: the palette's outline asks through them (30.4c). */
const syncs = new Map<string, CodeSync>();

/** `sync` is the open file `key`'s until it is forgotten. */
export function keepCodeSync(key: string, sync: CodeSync): () => void {
  syncs.set(key, sync);
  return () => {
    if (syncs.get(key) === sync) syncs.delete(key);
  };
}

/** The sync of the open file `key` (`codeKey(worktree, path)`), when the editor has it. */
export const codeSyncOf = (key: string): CodeSync | undefined => syncs.get(key);

/** Opens the file with the buffer's text `doc` for its server and keeps it in step with it. */
export function startCodeSync(send: CodeSend, doc: Text): CodeSync {
  let seq = 0;
  let pending: CodeChange[] = [];
  let timer: ReturnType<typeof setTimeout> | null = null;
  // The buffer as the last edit left it.
  let latest = doc;
  const drop = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
    pending = [];
  };
  const reopen = (next: Text) => {
    drop();
    seq = 0;
    send.open(opened(next));
  };
  const flush = () => {
    timer = null;
    const ready = batches(pending);
    pending = [];
    // A change too large for one message: the buffer is handed over whole instead.
    if (ready.some((batch) => batch.some((c) => encoded(c.text) > MOST_TEXT)))
      return reopen(latest);
    for (const batch of ready) send.edit(++seq, batch);
  };
  send.open(opened(doc));
  return {
    edit(set, next) {
      latest = next;
      pending.push(...toChanges(set));
      timer ??= setTimeout(flush, FLUSH_MS);
    },
    reopen,
    close() {
      drop();
      send.close();
    },
    settled: () => (pending.length > 0 ? null : seq),
    seq() {
      if (timer !== null) {
        clearTimeout(timer);
        flush();
      }
      return seq;
    },
    outline(id) {
      send.outline(id, this.seq());
      return () => send.cancel(id);
    },
  };
}

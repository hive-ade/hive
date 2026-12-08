import {
  acceptCompletion,
  autocompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
  closeCompletion,
  moveCompletionSelection,
  pickedCompletion,
  startCompletion,
} from "@codemirror/autocomplete";
import { type ChangeSpec, Prec, type Text } from "@codemirror/state";
import { type EditorView, keymap, type Rect } from "@codemirror/view";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import type { CodeChange, CompletionItem } from "../protocol";
import { Markdown } from "../shell/Markdown";
import { nextQueryId } from "./codeSync";
import { shownEditor } from "./occurrences";

// Completion while typing (31.5, spike §7; the human, 2026-12-08, after Zed): the file's
// language server's items in a popup as a word or a trigger character is typed, or when the
// keymap's "complete" (Ctrl+Space) asks. Which items, in which order, with what text, is the
// service's (`completions`): the popup only matches the typed word against the labels (bold),
// shows each detail after its label, and the selected item's docs below the list
// (`completion_doc`). No server: no popup, never text guesses (the languages' own completions
// are overridden). Accepting applies the item's edit, its imports with it when they are
// before it.

/** A `completions`, with the remote host it came from (none: this Mac's service). */
export type CompletionsAnswer = {
  id: number;
  from: number;
  items: CompletionItem[];
  incomplete: boolean;
  host?: string;
};

/** A `completion_doc`, with its host. */
export type CompletionDocAnswer = {
  id: number;
  markdown: string;
  edits: CodeChange[];
  host?: string;
};

/** How the editor asks its file's service (on the host `on`, about the buffer as it is now). */
export type CompletionAsk = {
  on: string | null;
  /** Whether the service may be asked (a teammate's Hive refuses: no popup, never a refusal). */
  allowed(): boolean;
  /** `complete` `id` at the offset `at`, `explicit` when the keymap asked; refused when it cannot go. */
  complete(id: number, at: number, explicit: boolean): Promise<void>;
  /** `resolve_completion` `id`: item `index` of the completion `of`. */
  resolve(id: number, of: number, index: number): Promise<void>;
  cancel(id: number): void;
};

type Answer = CompletionsAnswer | CompletionDocAnswer;

/** The queries waiting for their answers, by id, each with the host it asked. */
const waiting = new Map<number, { on: string | null; done: (answer: Answer | null) => void }>();

/** A `completions` or `completion_doc` came: the query waiting for it (from its host) gets it. */
export function completionAnswered(answer: Answer): void {
  const query = waiting.get(answer.id);
  if (!query || (answer.host ?? null) !== query.on) return;
  waiting.delete(answer.id);
  query.done(answer);
}

/** Waits for the answer to `id` from `on`; `drop` ends the wait with nothing. */
function wait<T extends Answer>(id: number, on: string | null) {
  let done: (answer: T | null) => void = () => {};
  const answer = new Promise<T | null>((resolve) => {
    done = resolve;
  });
  waiting.set(id, { on, done: done as (answer: Answer | null) => void });
  const drop = () => {
    if (!waiting.delete(id)) return false;
    done(null);
    return true;
  };
  return { answer, drop };
}

/** What the popup keeps of an item's docs: asked once, its answer when it came. */
type Docs = { answer: Promise<CompletionDocAnswer | null>; got?: CompletionDocAnswer | null };

/** Whether `changes` are inside `doc`, each before `before`, apart: an import of the item's. */
function before(changes: readonly CodeChange[], at: number, doc: Text): boolean {
  const sorted = [...changes].sort((a, b) => a.from - b.from);
  return sorted.every(
    (c, i) =>
      0 <= c.from &&
      c.from <= c.to &&
      c.to <= Math.min(at, doc.length) &&
      (i === 0 || (sorted[i - 1] as CodeChange).to <= c.from),
  );
}

/** The changes of `edits` that apply before `at` in `doc`: all of them, or none. */
const imports = (edits: readonly CodeChange[], at: number, doc: Text): ChangeSpec[] =>
  before(edits, at, doc) ? edits.map((e) => ({ from: e.from, to: e.to, insert: e.text })) : [];

/** The docs' box: the Markdown drawn at once, so CodeMirror measures it whole. */
function docsView(markdown: string) {
  const dom = document.createElement("div");
  dom.className = "completion-doc";
  const root = createRoot(dom);
  flushSync(() => root.render(<Markdown text={markdown} document />));
  // Later: CodeMirror may drop it while React handles an event in it.
  return { dom, destroy: () => queueMicrotask(() => root.unmount()) };
}

/** An item's place among the server's: the order of items the popup matches as well. */
const rank = (index: number) => String(index).padStart(4, "0");

/** The words the popup matches against the labels while typing, as the service's words. */
const WORD = /^[\p{L}\p{N}_$]*$/u;

/**
 * The popup's result for `answer`, asked at `pos` of `doc`: its items whose edit lies around
 * `pos` in `doc` (a remote's answer is untrusted), each applied as the service said.
 */
function result(
  answer: CompletionsAnswer,
  pos: number,
  doc: Text,
  ask: CompletionAsk,
): CompletionResult | null {
  const from = 0 <= answer.from && answer.from <= pos ? answer.from : pos;
  /** Each item's docs, asked once: the one asked before it, not answered yet, is cancelled. */
  const docs = new Map<number, Docs>();
  let asking: { index: number; id: number; drop: () => boolean } | null = null;
  const docsOf = (index: number): Docs => {
    const known = docs.get(index);
    if (known) return known;
    if (asking?.drop()) {
      ask.cancel(asking.id);
      docs.delete(asking.index);
    }
    const id = nextQueryId();
    const { answer: got, drop } = wait<CompletionDocAnswer>(id, ask.on);
    const entry: Docs = { answer: got };
    void got.then((doc) => {
      entry.got = doc;
    });
    docs.set(index, entry);
    asking = { index, id, drop };
    // Not sent (the link is down): no docs, asked again when selected again.
    void ask.resolve(id, answer.id, index).catch(() => {
      if (drop()) docs.delete(index);
    });
    return entry;
  };
  const options = answer.items.flatMap((item, index): Completion[] => {
    const { edit } = item;
    if (!(0 <= edit.from && edit.from <= pos && pos <= edit.to && edit.to <= doc.length)) return [];
    return [
      {
        label: item.label,
        detail: item.detail ?? undefined,
        sortText: rank(index),
        info: async () => {
          const got = await docsOf(index).answer;
          return got?.markdown ? docsView(got.markdown) : null;
        },
        apply: (view, completion, start, end) => {
          // The text typed since moved what is past the cursor; nothing before the word.
          const at = start + (edit.from - from);
          const to = end + (edit.to - pos);
          // Its imports: the resolved item's once it came (they hold the list's), else the
          // list's; any of them before the word, the text there unchanged since it was asked.
          const word = Math.min(from, edit.from);
          const resolved = docs.get(index)?.got;
          const edits = resolved ? resolved.edits : item.edits;
          const extra = imports(edits, word, view.state.doc);
          const changes = view.state.changes([...extra, { from: at, to, insert: edit.text }]);
          view.dispatch({
            changes,
            selection: { anchor: changes.mapPos(to, 1) },
            scrollIntoView: true,
            userEvent: "input.complete",
            annotations: pickedCompletion.of(completion),
          });
          if (resolved !== undefined || item.edits.length > 0) return;
          // Its imports may come once it is resolved: added if nothing changed meanwhile.
          const after = view.state.doc;
          void docsOf(index).answer.then((got) => {
            const late = got ? imports(got.edits, word, after) : [];
            if (late.length === 0 || view.state.doc !== after) return;
            view.dispatch({ changes: late, userEvent: "input.complete" });
          });
        },
      },
    ];
  });
  if (options.length === 0) return null;
  return { from, options, validFor: answer.incomplete ? undefined : WORD };
}

/** What the popup asks the service for, at the cursor: `null` when the service may not be asked. */
export function completionSource(ask: CompletionAsk) {
  return (context: CompletionContext): Promise<CompletionResult | null> | null => {
    if (!ask.allowed()) return null;
    const { pos, state } = context;
    const id = nextQueryId();
    const { answer, drop } = wait<CompletionsAnswer>(id, ask.on);
    // Typing on asks again with the text as it is then: this one is no longer wanted, and
    // its answer (about a text gone) never comes.
    const abort = () => {
      if (drop()) ask.cancel(id);
    };
    context.addEventListener("abort", abort, { onDocChange: true });
    // Not sent: no popup.
    void ask.complete(id, pos, context.explicit).catch(drop);
    return answer.then((got) => (got ? result(got, pos, state.doc, ask) : null));
  };
}

/**
 * Where the selected item's docs show: below the list, or above it when there is less room
 * below than above (the list itself above the cursor).
 */
export function belowList(_view: EditorView, list: Rect, _option: Rect, info: Rect, space: Rect) {
  const height = info.bottom - info.top;
  const below = space.bottom - list.bottom;
  const width = `min-width: ${list.right - list.left}px`;
  if (below >= height || below >= list.top - space.top)
    return { style: `top: ${list.bottom - list.top}px; left: 0; ${width}`, class: "below" };
  return { style: `bottom: ${list.bottom - list.top}px; left: 0; ${width}`, class: "above" };
}

/**
 * The editor's completion, asked of its service through `ask`: the popup without the library's
 * own keys (Ctrl+Space is the keymap's "complete", 28.7), with its arrows, pages, Enter and Tab
 * to accept and Esc to close.
 */
export function completion(ask: CompletionAsk) {
  return [
    autocompletion({
      override: [completionSource(ask)],
      defaultKeymap: false,
      icons: false,
      positionInfo: belowList,
      tooltipClass: () => "completion-popup",
    }),
    Prec.highest(
      keymap.of([
        { key: "ArrowDown", run: moveCompletionSelection(true) },
        { key: "ArrowUp", run: moveCompletionSelection(false) },
        { key: "PageDown", run: moveCompletionSelection(true, "page") },
        { key: "PageUp", run: moveCompletionSelection(false, "page") },
        { key: "Enter", run: acceptCompletion },
        { key: "Tab", run: acceptCompletion },
        { key: "Escape", run: closeCompletion },
      ]),
    ),
  ];
}

/** The keymap's "complete" (28.7, Ctrl+Space): the popup in the editor with the focus, else the first shown. */
export function completeHere(): void {
  const view = shownEditor();
  if (view) startCompletion(view);
}

import {
  acceptCompletion,
  autocompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
  closeCompletion,
  completionStatus,
  moveCompletionSelection,
  pickedCompletion,
  startCompletion,
} from "@codemirror/autocomplete";
import { type ChangeSpec, Prec, type Text } from "@codemirror/state";
import { EditorView, keymap, type Rect } from "@codemirror/view";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { markdownPart } from "../parts";
import type { CodeChange, CompletionItem } from "../protocol";
import type { Markdown as MarkdownView } from "../shell/Markdown";
import { nextQueryId } from "./codeSync";
import { shownEditor } from "./occurrences";

// Completion while typing (31.5, spike §7; the human, 2026-12-08, after Zed): the file's
// language server's items in a popup as a word or a trigger character is typed, or when the
// keymap's "complete" (Ctrl+Space) asks. Which items, in which order, with what text, is the
// service's (`completions`): the popup only matches the typed word against the labels (bold),
// shows each detail after its label, and the selected item's docs beside the list
// (`completion_doc`, 32.11; none when they only repeat its label, 32.18). No server: no popup,
// never text guesses (the languages' own completions are overridden). Accepting applies the
// item's edit, its imports with it when they are before it.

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

/**
 * An item's docs asked: its query (`drop` ends the wait), its answer once it came (`null`: none
 * came), whether accepting waits for it (`kept`), and how many times the text had changed when
 * it was asked.
 */
type Docs = {
  id: number;
  answer: Promise<CompletionDocAnswer | null>;
  drop: () => boolean;
  got?: CompletionDocAnswer | null;
  kept: boolean;
  changed: number;
};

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
function docsView(markdown: string, Markdown: typeof MarkdownView) {
  const dom = document.createElement("div");
  dom.className = "completion-doc";
  const root = createRoot(dom);
  flushSync(() => root.render(<Markdown text={markdown} document />));
  // Later: CodeMirror may drop it while React handles an event in it.
  return { dom, destroy: () => queueMicrotask(() => root.unmount()) };
}

/** One fenced code block and nothing else: its fence, its info string, its code. */
const FENCED = /^(`{3,}|~{3,})[^\n]*\n([\s\S]*?)\n\1$/;

/**
 * Whether `markdown` only repeats `label` (32.18, the human: no box for it): the label alone, or
 * alone in one code block (a keyword's docs, e.g. `const`: its detail as a fenced block, 31.5).
 */
export function onlyLabel(markdown: string, label: string): boolean {
  const text = markdown.trim();
  const code = FENCED.exec(text)?.[2] ?? text;
  return code.trim() === label;
}

/** An item's place among the server's: the order of items the popup matches as well. */
const rank = (index: number) => String(index).padStart(4, "0");

/** The words the popup matches against the labels while typing, as the service's words. */
const WORD = /^[\p{L}\p{N}_$]*$/u;

/**
 * The popup's result for `answer`, asked at `pos` of `doc`: its items whose edit lies around
 * `pos` in `doc` (a remote's answer is untrusted), each applied as the service said; and what
 * forgets its docs still asked for, once the popup closes.
 */
function result(
  answer: CompletionsAnswer,
  pos: number,
  doc: Text,
  ask: CompletionAsk,
): { result: CompletionResult; close: () => void } | null {
  const from = 0 <= answer.from && answer.from <= pos ? answer.from : pos;
  /** The word the service matched the items against: only its longer forms keep them. */
  const asked = doc.sliceString(from, pos);
  /** How many times the text changed since the answer: a docs answer is about the text then. */
  let changed = 0;
  /** Each item's docs: one asked at a time, the one asked before it cancelled. */
  const docs = new Map<number, Docs>();
  /** Forgets `entry`, its query cancelled at the service when it was `sent`. */
  const forget = (index: number, entry: Docs, sent = true) => {
    if (entry.drop() && sent) ask.cancel(entry.id);
    if (docs.get(index) === entry) docs.delete(index);
  };
  /** The docs asked for and not answered, but those accepting waits for. */
  const forgetAsked = () => {
    for (const [index, entry] of docs)
      if (entry.got === undefined && !entry.kept) forget(index, entry);
  };
  const docsOf = (index: number): Docs => {
    const known = docs.get(index);
    if (known && known.got !== null) return known;
    forgetAsked();
    const id = nextQueryId();
    const { answer: got, drop } = wait<CompletionDocAnswer>(id, ask.on);
    const entry: Docs = { id, answer: got, drop, kept: false, changed };
    void got.then((doc) => {
      entry.got = doc;
    });
    docs.set(index, entry);
    // Not sent (the link is down): no docs, asked again when selected again.
    void ask.resolve(id, answer.id, index).catch(() => forget(index, entry, false));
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
          if (!got?.markdown || onlyLabel(got.markdown, item.label)) return null;
          const code = await markdownPart.load();
          return code && docsView(got.markdown, code.Markdown);
        },
        apply: (view, completion, start, end) => {
          // The text typed since moved what is past the cursor; nothing before the word.
          const at = start + (edit.from - from);
          const to = end + (edit.to - pos);
          // Its imports: the resolved item's when it came about the text as it is (they hold
          // the list's), else the list's; any of them before the word, the text there unchanged
          // since it was asked.
          const word = Math.min(from, edit.from);
          const entry = docs.get(index);
          const resolved = entry?.got && entry.changed === changed ? entry.got : null;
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
          if (resolved || item.edits.length > 0) return;
          // Not resolved about this text (asked before it changed, not answered, or never
          // asked): asked now, about the text accepting left; its imports added if nothing
          // changed meanwhile. The service answers every resolve (`edits` empty once the text
          // moved on), and one that cannot go ends at once: nothing waits for ever.
          if (entry) forget(index, entry);
          const after = view.state.doc;
          const fresh = docsOf(index);
          fresh.kept = true;
          void fresh.answer.then((got) => {
            const late = got ? imports(got.edits, word, after) : [];
            if (late.length === 0 || view.state.doc !== after) return;
            view.dispatch({ changes: late, userEvent: "input.complete" });
          });
        },
      },
    ];
  });
  if (options.length === 0) return null;
  return {
    result: {
      from,
      options,
      // A shorter word (Backspace) may match items the service left out: asked again.
      validFor: answer.incomplete
        ? undefined
        : (text: string) => WORD.test(text) && text.startsWith(asked),
      // The text changed: docs asked about the text before are no more waited for.
      map: (current) => {
        changed += 1;
        forgetAsked();
        return current;
      },
    },
    close: forgetAsked,
  };
}

/** What forgets each view's open result's docs still asked for, once its popup closes. */
const closers = new WeakMap<EditorView, () => void>();

/** The popup of `view` closed, or another result took its place: its docs asked are forgotten. */
function closed(view: EditorView): void {
  closers.get(view)?.();
  closers.delete(view);
}

/** What the popup asks the service for, at the cursor: `null` when the service may not be asked. */
export function completionSource(ask: CompletionAsk) {
  return (context: CompletionContext): Promise<CompletionResult | null> | null => {
    if (!ask.allowed()) return null;
    const { pos, state, view } = context;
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
    return answer.then((got) => {
      const made = got ? result(got, pos, state.doc, ask) : null;
      if (!made) return null;
      if (view) {
        closed(view);
        closers.set(view, made.close);
      }
      return made.result;
    });
  };
}

/**
 * The sizes the docs' placement needs, read from the CSS so the two cannot drift: the gap
 * between the list and its docs (`--space-2`), the narrowest box beside the list (the list's own
 * least width) and the lowest box worth showing (one line of code, its padding and border).
 */
export type DocsSizes = { gap: number; narrowest: number; least: number };

/** The docs out of sight, as CodeMirror puts them when they have no place. */
const HIDDEN = { style: "top: -1e6px", class: "hidden" };

/**
 * Where the selected item's docs show (32.11, the human's screenshot: never over the typed line
 * or the text the list leaves in view): next to the list on its side of the line (`above`: the
 * list above it). To the list's right when the box fits there, or at least the list's least
 * width does (the box then narrower); else on the list's far edge, away from the line. Its
 * edge on the line's side never passes the list's; `--docs-width` and `--docs-height` are the
 * room it has, the CSS caps it with them. A place lower than one line of code is not taken:
 * the other one, else no box at all, never an empty frame.
 */
export function placeDocs(above: boolean, list: Rect, info: Rect, space: Rect, sizes: DocsSizes) {
  const beside = space.right - list.right - sizes.gap;
  const offset = "calc(100% + var(--border-w) + var(--space-2))";
  const flush = "calc(-1 * var(--border-w))";
  const edge = above ? "bottom" : "top";
  const besideHeight = above ? list.bottom - space.top : space.bottom - list.top;
  const farHeight = (above ? list.top - space.top : space.bottom - list.bottom) - sizes.gap;
  if (beside >= Math.min(info.right - info.left, sizes.narrowest) && besideHeight >= sizes.least)
    return {
      style: `${edge}: ${flush}; left: ${offset}; --docs-width: ${beside}px; --docs-height: ${besideHeight}px`,
      class: "right",
    };
  if (farHeight >= sizes.least)
    return {
      style: `${edge}: ${offset}; left: ${flush}; min-width: ${list.right - list.left}px; --docs-width: ${space.right - list.left}px; --docs-height: ${farHeight}px`,
      class: above ? "above" : "below",
    };
  return HIDDEN;
}

/** A CSS length in pixels (`0` when it is not one). */
const px = (value: string) => Number.parseFloat(value) || 0;

/**
 * CodeMirror's `positionInfo`: the docs placed on the side of the line it put the list on (the
 * popup, its `tooltip`, says which), within the tooltips' `space`: the editor's own box
 * (`editorSpace`, 32.18), as its tooltips rise over its own text only (23.11).
 */
export function docsPlace(
  _view: EditorView,
  list: Rect,
  _option: Rect,
  info: Rect,
  space: Rect,
  tooltip: HTMLElement,
) {
  const above = tooltip.classList.contains("cm-tooltip-above");
  const popup = getComputedStyle(tooltip);
  const box = getComputedStyle(tooltip.querySelector(".cm-completionInfo") as Element);
  const sizes = {
    gap: px(popup.getPropertyValue("--space-2")),
    narrowest: px(getComputedStyle(tooltip.querySelector("ul") as Element).minWidth),
    least:
      px(popup.getPropertyValue("--lh-code")) +
      px(box.paddingTop) +
      px(box.paddingBottom) +
      px(box.borderTopWidth) +
      px(box.borderBottomWidth),
  };
  return placeDocs(above, list, info, space, sizes);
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
      // CodeMirror passes the popup as a sixth argument its types leave out.
      positionInfo: docsPlace as NonNullable<Parameters<typeof autocompletion>[0]>["positionInfo"],
      tooltipClass: () => "completion-popup",
    }),
    // The popup closed: the docs its items asked for and nobody waits for are forgotten.
    EditorView.updateListener.of((u) => {
      if (completionStatus(u.startState) !== null && completionStatus(u.state) === null)
        closed(u.view);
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

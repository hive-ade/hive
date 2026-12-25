import { completionStatus } from "@codemirror/autocomplete";
import { SearchQuery } from "@codemirror/search";
import {
  EditorSelection,
  type EditorState,
  Prec,
  StateEffect,
  StateField,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  type PluginValue,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import type { CodeRange, CodeSource, Occurrences } from "../protocol";
import { nextQueryId } from "./codeSync";

// 30.2b: the occurrences of the symbol under the cursor, painted with their count beside the
// find bar's place. Once the cursor rests on a word, the file's server is asked
// (`find_occurrences`, through `OccurrenceAsk`); without one (no server, not ready, or one that
// does not answer it) the answer says "text" and the whole-word matches of the word in this
// buffer are painted instead, counted as "text matches" (Q3). A query the cursor left is
// cancelled.

/** How long the cursor rests on a word before its occurrences are asked for. */
export const OCCURRENCE_DELAY_MS = 250;
/** The most occurrences painted (the service's `OCCURRENCES_LIMIT`). */
export const MOST_OCCURRENCES = 1000;

/** How the editor asks its file's service. */
export type OccurrenceAsk = {
  /** The host the file is on (null: this Mac): only its answers are taken. */
  on: string | null;
  /** Asks the query `id` about the offset `at` of the buffer as it is now. */
  find(id: number, at: number): void;
  /** The query `id` is no longer wanted. */
  cancel(id: number): void;
};

/** An `occurrences` answer, with the host it came from (absent or null: this Mac's). */
export type Answer = Occurrences & { host?: string | null };

/** The occurrences painted: sorted, within the text. */
export type Shown = { ranges: readonly CodeRange[]; source: CodeSource };

const setShown = StateEffect.define<Shown | null>();

/** Whether `pos` is in (or at an end of) one of `ranges`. */
const inside = (ranges: readonly CodeRange[], pos: number) =>
  ranges.some((r) => r.from <= pos && pos <= r.to);

const mark = Decoration.mark({ class: "cm-occurrence" });

/** Whether the completion's list is open. */
const completing = (state: EditorState) => completionStatus(state) === "active";

/**
 * The occurrences painted: gone once the text changes or the cursor leaves them (a new answer
 * comes after the cursor rests again), and while the completion's list is open: it is about the
 * word being written, not the one marked (35.1).
 */
export const shownOccurrences = StateField.define<Shown | null>({
  create: () => null,
  update(value, tr) {
    if (completing(tr.state)) return null;
    for (const e of tr.effects) if (e.is(setShown)) return e.value;
    if (!value || tr.docChanged) return null;
    const { main } = tr.state.selection;
    return main.empty && inside(value.ranges, main.head) ? value : null;
  },
  // Inside the syntax's spans, so a token keeps its own element and colour.
  provide: (field) =>
    Prec.highest(
      EditorView.decorations.from(
        field,
        (shown): DecorationSet =>
          Decoration.set(
            (shown?.ranges ?? []).flatMap((r) => (r.from < r.to ? [mark.range(r.from, r.to)] : [])),
          ),
      ),
    ),
});

/** The word under the main cursor, or null (a selection, or no word there). */
function wordAtCursor(state: EditorState): CodeRange | null {
  const { main } = state.selection;
  if (!main.empty) return null;
  const word = state.wordAt(main.head);
  return word ? { from: word.from, to: word.to } : null;
}

/** The whole-word, case-sensitive matches of `word` in the text (at most `MOST_OCCURRENCES`). */
export function textMatches(state: EditorState, word: CodeRange): CodeRange[] {
  const search = state.sliceDoc(word.from, word.to);
  const query = new SearchQuery({ search, caseSensitive: true, literal: true, wholeWord: true });
  const cursor = query.getCursor(state);
  const ranges: CodeRange[] = [];
  for (
    let next = cursor.next();
    !next.done && ranges.length < MOST_OCCURRENCES;
    next = cursor.next()
  )
    ranges.push({ from: next.value.from, to: next.value.to });
  return ranges;
}

/** A server's `ranges` as painted: within the text, sorted, at most `MOST_OCCURRENCES`. */
function within(state: EditorState, ranges: readonly CodeRange[]): CodeRange[] {
  const end = state.doc.length;
  return ranges
    .filter((r) => r.from <= r.to && r.to <= end)
    .slice(0, MOST_OCCURRENCES)
    .sort((a, b) => a.from - b.from);
}

/** What the count beside the find bar says: "3 occurrences", "1 text match"; "" for none. */
export function countText(shown: Shown | null): string {
  const n = shown?.ranges.length ?? 0;
  if (n === 0 || !shown) return "";
  const noun = shown.source === "server" ? "occurrence" : "text match";
  return `${n} ${noun}${n === 1 ? "" : shown.source === "server" ? "s" : "es"}`;
}

/** The plugin of a view: asks after the cursor rests, and takes its answer. */
class Asker implements PluginValue {
  timer: ReturnType<typeof setTimeout> | null = null;
  /** The query waiting for its answer, and the word it asked about. */
  pending: { id: number; word: CodeRange } | null = null;
  count: HTMLElement;

  constructor(
    readonly view: EditorView,
    readonly ask: OccurrenceAsk,
  ) {
    this.count = document.createElement("div");
    this.count.className = "cm-occurrence-count";
    this.count.hidden = true;
    // Asked only once the user moves the cursor: opening a file paints nothing.
    view.dom.appendChild(this.count);
  }

  update(u: ViewUpdate) {
    const closed = completing(u.startState) && !completing(u.state);
    if (u.docChanged || u.selectionSet || closed) this.schedule();
    const shown = u.state.field(shownOccurrences);
    if (shown !== u.startState.field(shownOccurrences)) this.draw(shown);
  }

  /** Shows the count of `shown`, or hides it. */
  draw(shown: Shown | null) {
    const text = countText(shown);
    this.count.textContent = text;
    this.count.hidden = text === "";
  }

  /** The cursor moved or the text changed: what was asked is no longer wanted. */
  schedule() {
    this.drop();
    this.timer = setTimeout(() => this.run(), OCCURRENCE_DELAY_MS);
  }

  drop() {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    if (this.pending) this.ask.cancel(this.pending.id);
    this.pending = null;
  }

  run() {
    this.timer = null;
    const word = wordAtCursor(this.view.state);
    if (!word) return;
    // Waited for before it is asked: an answer may come at once.
    const id = nextQueryId();
    this.pending = { id, word };
    this.ask.find(id, this.view.state.selection.main.head);
  }

  /** The service's answer: painted if it is the one waited for. */
  answer(o: Answer) {
    // Another query's, or the same id from a host it was not asked of.
    if (o.id !== this.pending?.id || (o.host ?? null) !== this.ask.on) return;
    const { word } = this.pending;
    this.pending = null;
    const { state } = this.view;
    const ranges = o.source === "server" ? within(state, o.ranges) : textMatches(state, word);
    // The cursor may rest on a word the server sees otherwise (a keyword): nothing to paint.
    const shown = inside(ranges, state.selection.main.head) ? { ranges, source: o.source } : null;
    this.view.dispatch({ effects: setShown.of(shown) });
  }

  destroy() {
    this.drop();
    this.count.remove();
  }
}

const theme = EditorView.theme({
  ".cm-occurrence": { backgroundColor: "color-mix(in srgb, var(--text) 16%, transparent)" },
  // A small pane at the bottom right of the text, clear of its two scrollbars (35.1, as the in-pane
  // bars of 34.2): at the top it covered the first lines, the conflict banner's edge and a
  // completion beside them.
  ".cm-occurrence-count": {
    position: "absolute",
    right: "var(--space-7)",
    bottom: "var(--space-7)",
    zIndex: "300",
    padding: "0 var(--space-3)",
    border: "var(--border-w) solid var(--border-subtle)",
    borderRadius: "var(--radius-md)",
    background: "var(--raised)",
    boxShadow: "var(--elevation-bar)",
    color: "var(--text-2)",
    fontFamily: "var(--font-sans)",
    fontSize: "var(--fs-meta)",
    lineHeight: "var(--lh-body)",
    pointerEvents: "none",
  },
});

/** The editor's occurrences, asked of its service through `ask`. */
export function occurrences(ask: OccurrenceAsk) {
  const plugin = ViewPlugin.define((view) => new Asker(view, ask));
  return {
    extension: [shownOccurrences, plugin, theme],
    /** Hands the view an `occurrences` message, taken if it answers its query. */
    answer(view: EditorView, o: Answer) {
      view.plugin(plugin)?.answer(o);
    },
  };
}

/** Moves the cursor to the next (1) or previous (-1) occurrence painted in `view`, wrapping. */
export function stepOccurrence(view: EditorView, step: 1 | -1): boolean {
  const ranges = view.state.field(shownOccurrences, false)?.ranges ?? [];
  if (ranges.length === 0) return false;
  const head = view.state.selection.main.head;
  // Painted only while the cursor is in one of them (`shownOccurrences`).
  const at = ranges.findIndex((r) => r.from <= head && head <= r.to);
  const target = ranges[(at + step + ranges.length) % ranges.length] as CodeRange;
  view.dispatch({
    selection: EditorSelection.cursor(target.from),
    effects: EditorView.scrollIntoView(target.from, { y: "nearest" }),
  });
  return true;
}

/**
 * The keymap's "next-occurrence" / "previous-occurrence" (28.7): in the editor with the focus,
 * else the first one shown.
 */
export function goToOccurrence(step: 1 | -1): void {
  const view = shownEditor();
  if (view) stepOccurrence(view, step);
}

/** The editor a keymap command acts on: the one with the focus, else the first one shown. */
export function shownEditor(): EditorView | null {
  const focused = document.activeElement?.closest(".cm-editor");
  const dom = focused ?? document.querySelector(".code-view .cm-editor");
  return dom instanceof HTMLElement ? EditorView.findFromDOM(dom) : null;
}

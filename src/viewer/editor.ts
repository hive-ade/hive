import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { type LanguageDescription, syntaxHighlighting } from "@codemirror/language";
import { unifiedMergeView } from "@codemirror/merge";
import { search, searchKeymap } from "@codemirror/search";
import {
  type ChangeSet,
  Compartment,
  EditorSelection,
  EditorState,
  type Extension,
  Prec,
  type StateEffect,
  type Text,
} from "@codemirror/state";
import {
  Decoration,
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
  type Rect,
  tooltips,
} from "@codemirror/view";
import type { HunkBar } from "../hunks";
import type { CodeDiagnostic } from "../protocol";
import { type Lines, useHive } from "../store";
import { shownAppearance } from "../theme";
import { diagnostics, setDiagnostics } from "./diagnostics";
import { changeMarkers, TEXT_DIFF } from "./gutterMarkers";
import { type BarPlace, drawBars, focusBar, focusedBar, openHidden } from "./hunkBar";
import { codeHighlighter, languageFor } from "./languages";
import { createSearchPanel } from "./searchPanel";

/** What the viewer shows: `content`, and as a unified diff against `original` when given. */
export type Doc = { content: string; original: string | null };

/** The code's colours: `tok-*` classes, coloured by the theme in src/styles.css (30.5a). */
const codeColors = syntaxHighlighting(codeHighlighter);

/** What takes the ink of comments (`--syn-comment`): on a changed line, `diff.comment` (39.14). */
const QUIET = ".tok-comment, .tok-link";

/** The left edge of the lines that moved (37.16). */
const MOVED_EDGE =
  "linear-gradient(to right, var(--diff-moved) var(--space-1), transparent var(--space-1))";

/**
 * The prototype's look (screen 1g), every colour and size a token of the theme (30.5a): its
 * surfaces, cursor and diff colours.
 */
const theme = Prec.highest(
  EditorView.theme({
    // The text outside any highlighted token: One Dark's or One Light's plain (28.25).
    "&": {
      height: "100%",
      fontSize: "var(--fs-code)",
      // The inset pane's surface (35.1): a theme that sets `colors.pane` apart from `colors.bg`
      // gets one surface under the header and the text.
      backgroundColor: "var(--pane)",
      color: "var(--syn-plain)",
    },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": { fontFamily: "var(--font-code)", lineHeight: "var(--lh-code)" },
    ".cm-content": { padding: "var(--space-2) 0", caretColor: "var(--accent)" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)" },
    ".cm-gutters": { backgroundColor: "var(--pane)", color: "var(--text-4)", border: "none" },
    ".cm-lineNumbers .cm-gutterElement": {
      minWidth: "32px",
      padding: "0 var(--space-3) 0 var(--space-2)",
    },
    // The cursor's line (14.3): translucent, so the selection layer beneath still shows.
    ".cm-activeLine": { backgroundColor: "var(--active-line)" },
    ".cm-activeLineGutter": { backgroundColor: "var(--active-line)", color: "var(--text)" },
    // The selected text (15.1): the base theme's own selectors, so its colours never win.
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection":
      { backgroundColor: "var(--editor-selection)" },
    // The diff's colours (28.6): the `appearance.diff_colors` tokens in src/styles.css.
    "&.cm-merge-b .cm-changedLine": { backgroundColor: "var(--diff-added-line)" },
    "&.cm-merge-b .cm-changedText": { background: "var(--diff-added-text)" },
    ".cm-deletedChunk": { backgroundColor: "var(--diff-removed-line)" },
    ".cm-deletedChunk .cm-deletedText": { background: "var(--diff-removed-text)" },
    "&.cm-merge-b .cm-changedLineGutter": { background: "var(--diff-added)" },
    ".cm-deletedLineGutter": { background: "var(--diff-removed)" },
    // A comment on any of them, whose own ink their tints leave too quiet in Hive's themes (39.14).
    [`&.cm-merge-b .cm-changedLine :is(${QUIET}), .cm-deletedChunk :is(${QUIET})`]: {
      color: "var(--diff-comment)",
    },
    // The lines that moved (37.16): the grey of `diff.moved` in place of both colours, and an edge
    // of it, since a pale tint is near the other two; each block's label is a row as high as a line.
    "&.cm-merge-b .cm-changedLine.cm-movedLine, .cm-movedLabel": {
      background: `${MOVED_EDGE}, var(--diff-moved-line)`,
    },
    ".cm-deletedChunk .cm-movedLine, .cm-deletedChunk .cm-movedLabel": {
      // The chunk is padded itself, where a line is: its rows go out to the same edge.
      marginLeft: "calc(-1 * var(--space-3))",
      background: `${MOVED_EDGE}, linear-gradient(var(--diff-moved-line), var(--diff-moved-line)), var(--pane)`,
    },
    "&.cm-merge-b .cm-movedLine .cm-changedText, .cm-deletedChunk .cm-movedLine .cm-deletedText": {
      background: "none",
    },
    ".cm-movedLabel": { height: "1lh", paddingLeft: "var(--space-1)", overflow: "clip" },
    ".cm-deletedChunk .cm-movedLine": { paddingLeft: "var(--space-3)" },
    "&.cm-merge-b .cm-movedLink": {
      display: "flex",
      alignItems: "baseline",
      // Within the pane, past the gutter, however long the lines: what is over is cut inside.
      maxWidth: "min(calc(100cqw - 14ch), 100ch)",
      height: "1lh",
      padding: "0 var(--space-2)",
      border: "none",
      borderRadius: "var(--radius)",
      background: "transparent",
      color: "var(--diff-moved)",
      fontFamily: "var(--font-sans)",
      fontSize: "var(--fs-meta)",
      whiteSpace: "pre",
      cursor: "pointer",
      "&:hover": { textDecoration: "underline" },
      "&:focus-visible": {
        outline: "var(--focus-w) solid var(--focus)",
        outlineOffset: "calc(-1 * var(--focus-w))",
      },
    },
    "&.cm-merge-b .cm-scroller": { containerType: "inline-size" },
    ".cm-movedPath": { display: "flex", minWidth: "0", flex: "0 1 auto" },
    ".cm-movedAt": { flex: "none" },
    // The folders give way first, then the count, the file's name last.
    ".cm-movedFolder, .cm-movedName, .cm-movedRest": {
      minWidth: "0",
      overflow: "hidden",
      textOverflow: "ellipsis",
    },
    ".cm-movedFolder": { flex: "0 1000 auto" },
    ".cm-movedRest": { flex: "0 4 auto" },
    // Lines with a review comment (6.7): a bar on the left, over any diff color.
    ".cm-commented": { boxShadow: "inset 3px 0 0 var(--accent)" },
    // A stretch left out of the diff: a row that opens it, so it reacts to the pointer (35.1).
    ".cm-collapsedLines": {
      color: "var(--diff-hunk-text)",
      background: "var(--diff-hunk)",
      "&:hover": {
        background: "color-mix(in srgb, var(--diff-hunk-text) 14%, var(--pane))",
      },
      fontFamily: "var(--font-sans)",
      fontSize: "var(--fs-meta)",
      // The default "⦚" marks are not in IBM Plex.
      "&:before, &:after": { display: "none" },
    },
    // The find bar (18.38): a strip under the header on the pane's surface, as the file's other
    // lines (35.1), one hairline under it; matches in the modified colour.
    ".cm-panels": { backgroundColor: "var(--pane)", color: "var(--text)" },
    ".cm-panels.cm-panels-top": { borderBottom: "var(--border-w) solid var(--border-subtle)" },
    ".cm-search": { fontFamily: "var(--font-sans)", fontSize: "var(--fs-small)" },
    ".cm-textfield": {
      backgroundColor: "var(--pane)",
      color: "var(--text)",
      border: "var(--border-w) solid var(--border)",
      borderRadius: "var(--radius)",
      fontFamily: "inherit",
      fontSize: "var(--fs-small)",
      outline: "none",
      "&:focus": { borderColor: "var(--focus)" },
    },
    ".cm-button": {
      backgroundImage: "none",
      backgroundColor: "transparent",
      border: "none",
      borderRadius: "var(--radius)",
      color: "var(--text-2)",
      fontSize: "var(--fs-small)",
      "&:hover": { backgroundColor: "var(--hover)", color: "var(--text)" },
      "&:active": { backgroundColor: "var(--selected)", backgroundImage: "none" },
    },
    ".cm-searchMatch": {
      backgroundColor: "color-mix(in srgb, var(--git-modified) 25%, transparent)",
      outline: "none",
    },
    ".cm-searchMatch.cm-searchMatch-selected": {
      backgroundColor: "color-mix(in srgb, var(--git-modified) 50%, transparent)",
      outline: "var(--border-w) solid var(--git-modified)",
    },
  }),
);

/**
 * The lines the main selection covers, or null when it is empty. In a diff the document is the
 * new file (removed lines are widgets, not selectable text), so these are new-file lines. A
 * selection ending at the start of a line does not take that line.
 */
export function selectedLines(state: EditorState): Lines | null {
  const { from, to } = state.selection.main;
  if (from === to) return null;
  const first = state.doc.lineAt(from).number;
  const end = state.doc.lineAt(to);
  return { from: first, to: end.from === to ? end.number - 1 : end.number };
}

/**
 * The file name's language for `view`, loaded on demand, and the theme's dark flag (30.5: the
 * base theme's own light or dark details), following the theme shown: `extension()` is what to
 * put in a new state (no language until loaded), and a view still open gets each change. A
 * plugin's language (31.2b) follows the plugins' grammars too: one that comes, changes or goes.
 */
function highlighting(view: EditorView, path: string) {
  const language = new Compartment();
  const dark = new Compartment();
  const darkness = () => EditorView.darkTheme.of(shownAppearance(useHive.getState()) === "dark");
  let support: Extension = [];
  let destroyed = false;
  let found: LanguageDescription | null = null;
  const use = (description: LanguageDescription | null) => {
    found = description;
    if (!description) {
      support = [];
      view.dispatch({ effects: language.reconfigure([]) });
      return;
    }
    void description.load().then((loaded) => {
      if (found !== description) return;
      support = loaded;
      if (!destroyed) view.dispatch({ effects: language.reconfigure(loaded) });
    });
  };
  const resolve = () => languageFor(path, useHive.getState().plugins.grammars);
  found = resolve();
  if (found) use(found);
  const unsubscribe = useHive.subscribe((s, prev) => {
    if (shownAppearance(s) !== shownAppearance(prev)) {
      view.dispatch({ effects: dark.reconfigure(darkness()) });
    }
    if (s.plugins.grammars !== prev.plugins.grammars) {
      const now = resolve();
      if (now !== found) use(now);
    }
  });
  return {
    extension: () => [language.of(support), dark.of(darkness())],
    destroy() {
      destroyed = true;
      unsubscribe();
      view.destroy();
    },
  };
}

/**
 * Each view's scroll as it was last seen (15.4): the line at its top and how far into it, so it
 * survives a resize. Kept at every scroll event, because the scroller reads 0 once the view is
 * hidden or detached, which is when it is left; a view not scrolled since keeps what was put back.
 */
const scrolls = new WeakMap<EditorView, StateEffect<unknown>>();
/** The same, as the line at the view's top (21.3): its number, plus how far into it (0 to 1). */
const tops = new WeakMap<EditorView, number>();

/** The line at the top of `view` as it is now (see `tops`); 1 for an empty or detached view. */
export function topOf(view: EditorView): number {
  const top = view.scrollDOM.scrollTop;
  const block = view.lineBlockAtHeight(top);
  const into = block.height > 0 ? (top - block.top) / block.height : 0;
  return view.state.doc.lineAt(block.from).number + Math.min(1, Math.max(0, into));
}

/** Keeps `view`'s scroll at every scroll event, for `snapshot` and `replaceState`. */
function trackScroll(view: EditorView) {
  view.scrollDOM.addEventListener("scroll", () => {
    scrolls.set(view, view.scrollSnapshot());
    tops.set(view, topOf(view));
  });
}

const scrollOf = (view: EditorView) => scrolls.get(view) ?? view.scrollSnapshot();
const topLineOf = (view: EditorView) => tops.get(view) ?? topOf(view);

/**
 * Scrolls `view` to `scroll` once it has measured its text (clamped to it), and keeps it with
 * `top`, the line it puts at the top.
 */
function scrollTo(view: EditorView, scroll: StateEffect<unknown>, top: number) {
  scrolls.set(view, scroll);
  tops.set(view, top);
  view.dispatch({ effects: scroll });
}

/** Replaces the view's state, keeping its scroll position (the same line at its top). */
function replaceState(view: EditorView, state: EditorState) {
  const scroll = scrollOf(view);
  const top = topLineOf(view);
  view.setState(state);
  scrollTo(view, scroll, top);
}

/**
 * A view's selection and scroll, kept in a file's tab to show it again as it was left (8.21);
 * `top` is the scroll as a line (`tops`), for the rendered Markdown (21.3).
 */
export type ViewSnapshot = {
  selection: EditorSelection;
  scroll: StateEffect<unknown>;
  top: number;
};

export const snapshot = (view: EditorView): ViewSnapshot => ({
  selection: view.state.selection,
  scroll: scrollOf(view),
  top: topLineOf(view),
});

/**
 * Puts a snapshot back into `view`, its selection kept within the text; none does nothing.
 * With `line` (the rendered Markdown's place, 21.3), that line (clamped to the text) goes to the
 * top instead of the snapshot's scroll.
 */
export function restoreView(view: EditorView, saved: unknown, line?: number): void {
  const doc = view.state.doc;
  if (saved) {
    const { selection } = saved as ViewSnapshot;
    const clamp = (n: number) => Math.min(n, doc.length);
    const ranges = selection.ranges.map((r) =>
      EditorSelection.range(clamp(r.anchor), clamp(r.head)),
    );
    view.dispatch({ selection: EditorSelection.create(ranges, selection.mainIndex) });
  }
  if (line !== undefined) {
    const at = Math.max(1, Math.min(Math.floor(line), doc.lines));
    const scroll = EditorView.scrollIntoView(doc.line(at).from, { y: "start", yMargin: 0 });
    scrollTo(view, scroll, at);
  } else if (saved) {
    const { scroll, top } = saved as ViewSnapshot;
    scrollTo(view, scroll, top);
  }
}

const commented = Decoration.line({ class: "cm-commented" });

/** Marks every line of `ranges` that the document has (the text may have changed since). */
export function commentMarks(ranges: Lines[]): Extension {
  return EditorView.decorations.of(({ state: { doc } }) => {
    const lines = new Set<number>();
    for (const { from, to } of ranges) {
      for (let n = Math.max(1, from); n <= Math.min(to, doc.lines); n++) lines.add(n);
    }
    const sorted = [...lines].sort((a, b) => a - b);
    return Decoration.set(sorted.map((n) => commented.range(doc.line(n).from)));
  });
}

/**
 * What a screen reader calls the text of the file at `path`: its name (38.16). Last of a view's
 * extensions, so a name of `extra`'s wins.
 */
const named = (path: string): Extension =>
  EditorView.contentAttributes.of({ "aria-label": path.slice(path.lastIndexOf("/") + 1) });

/**
 * A read-only CodeMirror view for one open file; `show` replaces what it shows, `mark` the
 * lines marked as commented, `bars` the buttons of its hunks (37.15), which `show` takes away
 * (null: the text's hunks are not known yet).
 */
export type Viewer = {
  view: EditorView;
  show(doc: Doc): void;
  mark(lines: Lines[]): void;
  bars(bars: HunkBar[] | null): void;
  /** Draws `extension` over every text it shows, in place of the last one (37.16). */
  draw(extension: Extension): void;
  destroy(): void;
};

/**
 * Creates the view in `parent` for the file at `path`, highlighted by its name's language
 * (loaded on demand). CodeMirror lives outside React (#30): the component only calls `show`
 * with each new answer and `destroy` when the file closes. `show` keeps the scroll position.
 * `onSelect` hears the selected lines (null when none) whenever they may have changed; `extra`
 * goes into every state it shows (the line number menu, 27.5).
 */
export function createViewer(
  parent: HTMLElement,
  path: string,
  onSelect: (lines: Lines | null) => void = () => {},
  extra: Extension = [],
): Viewer {
  const view = new EditorView({ parent });
  trackScroll(view);
  const language = highlighting(view, path);
  const marks = new Compartment();
  let marked: Lines[] = [];
  const hunks = new Compartment();
  // The button that had the focus when its text went, to give it back to once the new text's are
  // known. Never a Discard, whose place another change may take, and not once the user moved.
  let left: BarPlace | null = null;
  const settle = (place: BarPlace, awaited: boolean) => {
    focusBar(view, place);
    left = awaited && place.action !== "discard" ? place : null;
  };
  const over = new Compartment();
  let drawn: Extension = [];
  return {
    view,
    show({ content, original }) {
      const focused = focusedBar(view);
      const diff =
        original === null
          ? []
          : unifiedMergeView({
              original,
              mergeControls: false,
              diffConfig: TEXT_DIFF,
              collapseUnchanged: { margin: 3, minSize: 6 },
              // A new or deleted file is one change: its lines' colour says it, and the words'
              // on top of it would mark nothing (35.1).
              highlightChanges: original !== "" && content !== "",
            });
      replaceState(
        view,
        EditorState.create({
          doc: content,
          extensions: [
            EditorState.readOnly.of(true),
            lineNumbers(),
            codeColors,
            theme,
            language.extension(),
            diff,
            marks.of(commentMarks(marked)),
            hunks.of([]),
            over.of(drawn),
            extra,
            named(path),
            EditorView.contentAttributes.of({ "aria-readonly": "true" }),
            EditorView.updateListener.of((u) => {
              if (!u.selectionSet) return;
              left = null;
              onSelect(selectedLines(u.state));
            }),
            EditorView.domEventHandlers({
              blur: () => {
                left = null;
              },
            }),
          ],
        }),
      );
      onSelect(null);
      if (focused !== null) settle(focused, true);
    },
    mark(lines) {
      marked = lines;
      view.dispatch({ effects: marks.reconfigure(commentMarks(lines)) });
    },
    bars(bars) {
      const place = focusedBar(view) ?? (view.hasFocus ? left : null);
      view.dispatch({ effects: hunks.reconfigure(drawBars(bars ?? [], view.state.doc)) });
      openHidden(view, bars ?? []);
      left = null;
      if (place !== null) settle(place, bars === null);
    },
    draw(extension) {
      drawn = extension;
      view.dispatch({ effects: over.reconfigure(extension) });
    },
    destroy: language.destroy,
  };
}

/** Selects line `line` (1-based, clamped to the text) and scrolls it to the middle. */
export function revealLine(view: EditorView, line: number): void {
  const doc = view.state.doc;
  const at = doc.line(Math.max(1, Math.min(line, doc.lines)));
  view.dispatch({
    selection: { anchor: at.from, head: at.to },
    effects: EditorView.scrollIntoView(at.from, { y: "center" }),
  });
}

/** Puts the cursor at the UTF-16 offset `at` (at most the text's end), in the middle (30.4c). */
export function revealAt(view: EditorView, at: number): void {
  const anchor = Math.min(at, view.state.doc.length);
  view.dispatch({
    selection: { anchor },
    effects: EditorView.scrollIntoView(anchor, { y: "center" }),
  });
}

/**
 * CodeMirror's search keys (18.38): Mod-f opens the panel (⌘F on macOS, Ctrl+F elsewhere), Enter
 * / F3 / Mod-g find the next match, Shift with them the previous one, Esc closes it. Mod-Shift-l
 * is left out: it is the app's "reference the selection" (#35).
 */
export const editorSearchKeymap = searchKeymap.filter((b) => b.key !== "Mod-Shift-l");

/**
 * Where an editor's tooltips go (32.18): its own box, within the window. They rise over its own
 * text only (23.11), so the panels beside it would hide whatever passed its edges; CodeMirror
 * moves them in instead (the completion list and its docs, the hovers, the diagnostics).
 */
export function editorSpace(view: EditorView): Rect {
  const box = view.dom.getBoundingClientRect();
  const page = view.dom.ownerDocument.documentElement;
  return {
    left: Math.max(box.left, 0),
    top: Math.max(box.top, 0),
    right: Math.min(box.right, page.clientWidth),
    bottom: Math.min(box.bottom, page.clientHeight),
  };
}

const editorTooltips = tooltips({ tooltipSpace: editorSpace });

/** What the editable view tells its owner. */
export type EditorEvents = {
  /** The user changed the text: `changes` from the text before (30.2a's sync). */
  change(doc: Text, changes: ChangeSet): void;
  /** Ctrl+S, only while the editor has the focus (never the terminal's key). */
  save(): void;
  /** The selected lines (null when none), for the terminal reference (3.4). */
  select(lines: Lines | null): void;
};

/** An editable CodeMirror view for the open file's buffer. */
export type Editor = {
  view: EditorView;
  /** Shows `doc` unless it already is the view's (a reload); keeps scroll and selection. */
  load(doc: Text): void;
  /** A read-only unified diff of the text against `original` (on disk), or null to edit. */
  compare(original: string | null): void;
  /** The text the change markers compare with (14.4), or null for none. */
  setBase(base: string | null): void;
  /** The file's diagnostics (30.4b), about the text as it is now. */
  showDiagnostics(items: readonly CodeDiagnostic[]): void;
  destroy(): void;
};

/**
 * Creates the editable view in `parent` for the file at `path`, holding `doc`. Lines split on
 * "\n" only, so a "\r" stays in the text and saves unchanged. Standard keys, undo, and Tab
 * indents (Esc, then Tab, leaves the editor).
 */
export function createEditor(
  parent: HTMLElement,
  path: string,
  doc: Text,
  on: EditorEvents,
  extra: Extension = [],
): Editor {
  const view = new EditorView({ parent });
  trackScroll(view);
  const language = highlighting(view, path);
  const comparing = new Compartment();
  // The change markers, hidden while comparing: that diff has its own colors.
  const markers = new Compartment();
  let base: string | null = null;
  let compared = false;
  const marked = () => changeMarkers(compared ? null : base);
  const create = (doc: Text, selection?: EditorSelection) =>
    EditorState.create({
      doc,
      selection,
      extensions: [
        EditorState.lineSeparator.of("\n"),
        history(),
        keymap.of([
          {
            key: "Mod-s",
            run: () => {
              on.save();
              return true;
            },
          },
          indentWithTab,
          ...defaultKeymap,
          ...historyKeymap,
          ...editorSearchKeymap,
        ]),
        search({ top: true, createPanel: createSearchPanel }),
        drawSelection(),
        markers.of(marked()),
        lineNumbers(),
        // Between the line numbers and the text (30.4b).
        diagnostics(),
        highlightActiveLine(),
        highlightActiveLineGutter(),
        codeColors,
        theme,
        editorTooltips,
        language.extension(),
        comparing.of([]),
        extra,
        named(path),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) on.change(u.state.doc, u.changes);
          if (u.selectionSet) on.select(selectedLines(u.state));
        }),
      ],
    });
  view.setState(create(doc));
  return {
    view,
    load(doc) {
      if (doc === view.state.doc) return;
      const { ranges, mainIndex } = view.state.selection;
      const clamp = (n: number) => Math.min(n, doc.length);
      const kept = ranges.map((r) => EditorSelection.range(clamp(r.anchor), clamp(r.head)));
      const state = create(doc, EditorSelection.create(kept, mainIndex));
      replaceState(view, state);
      on.select(selectedLines(state));
    },
    compare(original) {
      const diff =
        original === null
          ? []
          : [
              EditorState.readOnly.of(true),
              unifiedMergeView({ original, mergeControls: false, diffConfig: TEXT_DIFF }),
            ];
      compared = original !== null;
      view.dispatch({ effects: [comparing.reconfigure(diff), markers.reconfigure(marked())] });
    },
    setBase(text) {
      base = text;
      view.dispatch({ effects: markers.reconfigure(marked()) });
    },
    showDiagnostics(items) {
      view.dispatch({ effects: setDiagnostics.of(items) });
    },
    destroy: language.destroy,
  };
}

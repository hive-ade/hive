import {
  EditorSelection,
  type EditorState,
  type Extension,
  RangeSet,
  StateEffect,
  StateField,
  type Text,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  GutterMarker,
  gutter,
  hoverTooltip,
  showTooltip,
  type Tooltip,
} from "@codemirror/view";
import type { CodeDiagnostic, CodeSeverity } from "../protocol";

// An open file's diagnostics in the editor (30.4b): a mark in the gutter per line (its most
// serious), a wavy underline per range and the messages in a tooltip over it, or at the cursor
// when the keymap's "next-diagnostic" / "previous-diagnostic" moves it there (announced to a
// screen reader). Each message names its severity, never shown by colour alone. The service
// found them and turned them into this text's offsets (#37); this only draws them, and moves
// them with the text typed until the next ones come.

/** From the most serious down. */
const SEVERITIES: CodeSeverity[] = ["error", "warning", "info", "hint"];
const rank = (s: CodeSeverity) => SEVERITIES.indexOf(s);

/** Each severity's name, as a message starts with it and the header counts it. */
const NAMES: Record<CodeSeverity, [string, string]> = {
  error: ["Error", "errors"],
  warning: ["Warning", "warnings"],
  info: ["Note", "notes"],
  hint: ["Hint", "hints"],
};

/** Shows `items` (about the text as it is) instead of the diagnostics shown. */
export const setDiagnostics = StateEffect.define<readonly CodeDiagnostic[]>();

/** A diagnostic as its tooltip and its line's mark say it: its severity, message and code. */
export const said = (d: CodeDiagnostic) =>
  `${NAMES[d.severity][0]}: ${d.message}${d.code ? ` (${d.code})` : ""}`;

class LineMark extends GutterMarker {
  constructor(
    readonly severity: CodeSeverity,
    readonly messages: string,
  ) {
    super();
  }
  override eq(other: LineMark) {
    return other.severity === this.severity && other.messages === this.messages;
  }
  override toDOM() {
    const dot = document.createElement("span");
    dot.className = `cm-diagnostic-dot cm-diagnostic-${this.severity}`;
    dot.title = this.messages;
    return dot;
  }
}

type Shown = { marks: DecorationSet; lines: RangeSet<LineMark> };

/** `items` as marks in `doc`: each range within it, an empty one a character wide. */
export function draw(doc: Text, items: readonly CodeDiagnostic[]): Shown {
  const end = doc.length;
  const marks = [];
  const byLine = new Map<number, CodeDiagnostic[]>();
  for (const d of items) {
    let from = Math.min(d.from, end);
    let to = Math.min(Math.max(d.to, from), end);
    if (from === to) [from, to] = to < end ? [from, to + 1] : [Math.max(from - 1, 0), to];
    if (from < to) {
      const mark = Decoration.mark({ class: `cm-diagnostic cm-diagnostic-${d.severity}`, d });
      marks.push(mark.range(from, to));
    }
    const line = doc.lineAt(from).from;
    const same = byLine.get(line);
    if (same) same.push(d);
    else byLine.set(line, [d]);
  }
  const lines = [...byLine]
    .sort(([a], [b]) => a - b)
    .map(([at, ds]) => {
      const worst = ds.reduce((w, d) => (rank(d.severity) < rank(w.severity) ? d : w));
      return new LineMark(worst.severity, ds.map(said).join("\n")).range(at);
    });
  return { marks: Decoration.set(marks, true), lines: RangeSet.of(lines) };
}

const shown = StateField.define<Shown>({
  create: () => ({ marks: Decoration.none, lines: RangeSet.empty }),
  update(value, tr) {
    let next = { marks: value.marks.map(tr.changes), lines: value.lines.map(tr.changes) };
    for (const e of tr.effects) if (e.is(setDiagnostics)) next = draw(tr.state.doc, e.value);
    return next;
  },
  provide: (f) => EditorView.decorations.from(f, (v) => v.marks),
});

/**
 * The diagnostics shown at `pos`, the most serious first. At the cursor (`side` 0) from their
 * start to before their end, so one ending where another starts is not the other's; under the
 * pointer, the side of `pos` it is on decides at their edges (`@codemirror/lint`'s rule): their
 * end is theirs from before it (-1), their start from after it (1).
 */
export function diagnosticsAt(state: EditorState, pos: number, side = 0): CodeDiagnostic[] {
  const found: CodeDiagnostic[] = [];
  state.field(shown).marks.between(pos, pos, (from, to, mark) => {
    const starts = side === 0 ? from <= pos : pos > from || side > 0;
    const ends = side === 0 ? pos < to : pos < to || side < 0;
    if (starts && ends) found.push(mark.spec.d as CodeDiagnostic);
  });
  return found.sort((a, b) => rank(a.severity) - rank(b.severity));
}

/** The tooltip of the diagnostics at `pos` (on its `side`) in `state`, or null for none. */
function card(state: EditorState, pos: number, side = 0): Tooltip | null {
  const here = diagnosticsAt(state, pos, side);
  if (here.length === 0) return null;
  return {
    pos,
    above: true,
    create() {
      const dom = document.createElement("div");
      dom.className = "cm-diagnostic-tooltip";
      for (const d of here) {
        const row = dom.appendChild(document.createElement("div"));
        row.className = `cm-diagnostic-message cm-diagnostic-${d.severity}`;
        row.textContent = said(d);
      }
      return { dom };
    },
  };
}

/** The tooltip over `pos` (the pointer resting there), or null for none. */
export const tooltipAt = (view: EditorView, pos: number, side: -1 | 1) =>
  card(view.state, pos, side);

/** Shows the tooltip of the diagnostics at a position, until the cursor or the text moves. */
const pin = StateEffect.define<number>();

const pinned = StateField.define<Tooltip | null>({
  create: () => null,
  update(value, tr) {
    for (const e of tr.effects) if (e.is(pin)) return card(tr.state, e.value);
    return tr.docChanged || tr.selection ? null : value;
  },
  provide: (f) => showTooltip.from(f),
});

/**
 * Moves the cursor to the start of the next (1) or previous (-1) diagnostic in `view`, wrapping,
 * shows its tooltip there and has a screen reader read it; false when there is none.
 */
export function stepDiagnostic(view: EditorView, step: 1 | -1): boolean {
  const starts: number[] = [];
  view.state.field(shown).marks.between(0, view.state.doc.length, (from) => {
    if (starts.at(-1) !== from) starts.push(from);
  });
  if (starts.length === 0) return false;
  const head = view.state.selection.main.head;
  const after = starts.find((from) => from > head) ?? (starts[0] as number);
  const before = [...starts].reverse().find((from) => from < head) ?? (starts.at(-1) as number);
  const target = step === 1 ? after : before;
  const text = diagnosticsAt(view.state, target).map(said).join("\n");
  view.dispatch({
    selection: EditorSelection.cursor(target),
    effects: [
      EditorView.scrollIntoView(target, { y: "nearest" }),
      pin.of(target),
      EditorView.announce.of(text),
    ],
  });
  return true;
}

/**
 * The keymap's "next-diagnostic" / "previous-diagnostic" (28.7): in the editor with the focus,
 * else the first one shown.
 */
export function goToDiagnostic(step: 1 | -1): void {
  const focused = document.activeElement?.closest(".cm-editor");
  const dom = focused ?? document.querySelector(".code-view .cm-editor");
  const view = dom instanceof HTMLElement ? EditorView.findFromDOM(dom) : null;
  if (view) stepDiagnostic(view, step);
}

/** Each severity's colour, a theme token: never a state's, which mean agents (33.20). */
const COLORS: Record<CodeSeverity, string> = {
  error: "var(--git-deleted)",
  warning: "var(--warning)",
  info: "var(--git-renamed)",
  hint: "var(--text-3)",
};

const look = EditorView.theme({
  // The gutter's width, not its elements' (37.19): as the change markers' (gutterMarkers.ts).
  ".cm-diagnosticGutter": { width: "8px" },
  ".cm-diagnosticGutter .cm-gutterElement": { padding: "0 2px" },
  ".cm-diagnostic-dot": {
    display: "inline-block",
    width: "6px",
    height: "6px",
    borderRadius: "50%",
    verticalAlign: "middle",
  },
  ".cm-diagnostic": { textDecorationSkipInk: "none", textUnderlineOffset: "3px" },
  // The hover card's padding (35.1): the editor's popups are one family.
  ".cm-diagnostic-tooltip": {
    maxWidth: "min(560px, 80vw)",
    padding: "var(--space-3) var(--space-4)",
    fontFamily: "var(--font-sans)",
    fontSize: "var(--fs-small)",
    color: "var(--text)",
    whiteSpace: "pre-wrap",
    overflowWrap: "anywhere",
  },
  // At the cursor (the keymap's), a tooltip of its own: the theme's surface, as the hover's.
  ".cm-tooltip.cm-diagnostic-tooltip": {
    // Shorter than its text when the editor's box leaves less room (32.18): it scrolls.
    overflow: "auto",
    backgroundColor: "var(--raised)",
    border: "var(--border-w) solid var(--border)",
    borderRadius: "var(--radius-md)",
    boxShadow: "var(--elevation-popover)",
  },
  // Each message led by its severity's dot, as its line's mark in the gutter (35.1: a stripe
  // of CodeMirror's stock look before).
  ".cm-diagnostic-message": {
    display: "grid",
    gridTemplateColumns: "6px 1fr",
    columnGap: "var(--space-3)",
    alignItems: "baseline",
  },
  ".cm-diagnostic-message::before": {
    content: '""',
    width: "6px",
    height: "6px",
    borderRadius: "50%",
    transform: "translateY(-1px)",
  },
  ".cm-diagnostic-message + .cm-diagnostic-message": { marginTop: "var(--space-2)" },
  ...Object.fromEntries(
    SEVERITIES.flatMap((s) => [
      [`.cm-diagnostic-dot.cm-diagnostic-${s}`, { background: COLORS[s] }],
      [
        `.cm-diagnostic.cm-diagnostic-${s}`,
        { textDecoration: `underline ${s === "hint" ? "dotted" : "wavy"} ${COLORS[s]}` },
      ],
      [`.cm-diagnostic-message.cm-diagnostic-${s}::before`, { background: COLORS[s] }],
    ]),
  ),
});

/** The gutter of diagnostics, their underlines and tooltips, empty until `setDiagnostics`. */
export const diagnostics = (): Extension => [
  shown,
  pinned,
  gutter({ class: "cm-diagnosticGutter", markers: (v) => v.state.field(shown).lines }),
  hoverTooltip(tooltipAt),
  look,
];

/** The most serious severity of `items`, or null for none. */
export const worstOf = (items: readonly CodeDiagnostic[]): CodeSeverity | null =>
  SEVERITIES.find((s) => items.some((d) => d.severity === s)) ?? null;

/** What the file header says of `items`: "2 errors, 1 warning", or null for none. */
export function countText(items: readonly CodeDiagnostic[]): string | null {
  const parts = SEVERITIES.flatMap((s) => {
    const n = items.filter((d) => d.severity === s).length;
    const word = n === 1 ? NAMES[s][0].toLowerCase() : NAMES[s][1];
    return n === 0 ? [] : [`${n} ${word}`];
  });
  return parts.length === 0 ? null : parts.join(", ");
}

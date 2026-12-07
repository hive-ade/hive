import { type Extension, RangeSet, StateEffect, StateField, type Text } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  GutterMarker,
  gutter,
  hoverTooltip,
  type Tooltip,
} from "@codemirror/view";
import type { CodeDiagnostic, CodeSeverity } from "../protocol";

// An open file's diagnostics in the editor (30.4b): a mark in the gutter per line (its most
// serious), a wavy underline per range and the messages in a tooltip over it. The service
// found them and turned them into this text's offsets (#37); this only draws them, and moves
// them with the text typed until the next ones come.

/** From the most serious down. */
const SEVERITIES: CodeSeverity[] = ["error", "warning", "info", "hint"];
const rank = (s: CodeSeverity) => SEVERITIES.indexOf(s);

/** Shows `items` (about the text as it is) instead of the diagnostics shown. */
export const setDiagnostics = StateEffect.define<readonly CodeDiagnostic[]>();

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
    byLine.set(line, [...(byLine.get(line) ?? []), d]);
  }
  const lines = [...byLine]
    .sort(([a], [b]) => a - b)
    .map(([at, ds]) => {
      const worst = ds.reduce((w, d) => (rank(d.severity) < rank(w.severity) ? d : w));
      return new LineMark(worst.severity, ds.map(said).join("\n")).range(at);
    });
  return { marks: Decoration.set(marks, true), lines: RangeSet.of(lines) };
}

/** A diagnostic as the tooltip says it: its message and code. */
export const said = (d: CodeDiagnostic) => (d.code ? `${d.message} (${d.code})` : d.message);

const shown = StateField.define<Shown>({
  create: () => ({ marks: Decoration.none, lines: RangeSet.empty }),
  update(value, tr) {
    let next = { marks: value.marks.map(tr.changes), lines: value.lines.map(tr.changes) };
    for (const e of tr.effects) if (e.is(setDiagnostics)) next = draw(tr.state.doc, e.value);
    return next;
  },
  provide: (f) => EditorView.decorations.from(f, (v) => v.marks),
});

/** The diagnostics shown at `pos`, the most serious first. */
export function diagnosticsAt(view: EditorView, pos: number): CodeDiagnostic[] {
  const found: CodeDiagnostic[] = [];
  view.state.field(shown).marks.between(pos, pos, (_from, _to, mark) => {
    found.push(mark.spec.d as CodeDiagnostic);
  });
  return found.sort((a, b) => rank(a.severity) - rank(b.severity));
}

/** The tooltip over `pos`: the messages of the diagnostics there, or null for none. */
export function tooltipAt(view: EditorView, pos: number): Tooltip | null {
  const here = diagnosticsAt(view, pos);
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

/** Each severity's colour, a theme token (state colours, as the agents' states use). */
const COLORS: Record<CodeSeverity, string> = {
  error: "var(--state-error)",
  warning: "var(--state-permission)",
  info: "var(--state-working)",
  hint: "var(--text-3)",
};

const look = EditorView.theme({
  ".cm-diagnosticGutter .cm-gutterElement": { width: "8px", padding: "0 2px" },
  ".cm-diagnostic-dot": {
    display: "inline-block",
    width: "6px",
    height: "6px",
    borderRadius: "50%",
    verticalAlign: "middle",
  },
  ".cm-diagnostic": { textDecorationSkipInk: "none", textUnderlineOffset: "3px" },
  ".cm-tooltip.cm-tooltip-hover": {
    backgroundColor: "var(--panel)",
    border: "var(--border-w) solid var(--border)",
    borderRadius: "var(--radius)",
  },
  ".cm-diagnostic-tooltip": {
    maxWidth: "min(560px, 80vw)",
    padding: "var(--space-1) var(--space-2)",
    fontFamily: "var(--font-sans)",
    fontSize: "var(--fs-small)",
    color: "var(--text)",
    whiteSpace: "pre-wrap",
    overflowWrap: "anywhere",
  },
  ".cm-diagnostic-message": { borderLeft: "2px solid", paddingLeft: "var(--space-2)" },
  ".cm-diagnostic-message + .cm-diagnostic-message": { marginTop: "var(--space-1)" },
  ...Object.fromEntries(
    SEVERITIES.flatMap((s) => [
      [`.cm-diagnostic-dot.cm-diagnostic-${s}`, { background: COLORS[s] }],
      [
        `.cm-diagnostic.cm-diagnostic-${s}`,
        { textDecoration: `underline ${s === "hint" ? "dotted" : "wavy"} ${COLORS[s]}` },
      ],
      [`.cm-diagnostic-message.cm-diagnostic-${s}`, { borderLeftColor: COLORS[s] }],
    ]),
  ),
});

/** The gutter of diagnostics, their underlines and tooltip, empty until `setDiagnostics`. */
export const diagnostics = (): Extension => [
  shown,
  gutter({ class: "cm-diagnosticGutter", markers: (v) => v.state.field(shown).lines }),
  hoverTooltip(tooltipAt),
  look,
];

/** What the file header says of `items`: "2 errors, 1 warning", or null for none. */
export function countText(items: readonly CodeDiagnostic[]): string | null {
  const words: Record<CodeSeverity, [string, string]> = {
    error: ["error", "errors"],
    warning: ["warning", "warnings"],
    info: ["note", "notes"],
    hint: ["hint", "hints"],
  };
  const parts = SEVERITIES.flatMap((s) => {
    const n = items.filter((d) => d.severity === s).length;
    return n === 0 ? [] : [`${n} ${words[s][n === 1 ? 0 : 1]}`];
  });
  return parts.length === 0 ? null : parts.join(", ");
}

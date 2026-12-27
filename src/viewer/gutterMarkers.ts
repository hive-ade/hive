import { Change, Chunk, type DiffConfig, diff } from "@codemirror/merge";
import { type Extension, RangeSet, StateField, type Text } from "@codemirror/state";
import { EditorView, GutterMarker, gutter } from "@codemirror/view";
import { toText } from "./buffer";

// Change markers in the editor's gutter (14.4): the buffer's lines added, modified and deleted
// against the base text the service sent (`HEAD`, or the merge-base). Drawing a diff the
// service sent is presentation (#37); the chunks follow the buffer as it is typed.

export type MarkerKind = "added" | "modified" | "deleted";

/** The ids of distinct lines: UTF-16 code units below the surrogates, which `diff` keeps paired. */
const LINE_IDS = 0xd800;
/** Lines added and removed (a rewritten one is both) it compares exactly; past that, coarser. */
const LINE_SCAN_LIMIT = 2000;
/**
 * Characters added and removed in one stretch it compares exactly: the limit `@codemirror/merge`'s
 * own views use.
 */
const CHAR_SCAN_LIMIT = 500;

/** The library's changes, without those it leaves empty on both sides: a line not changed (37.21). */
const changesOf = (a: string, b: string, conf: DiffConfig) =>
  diff(a, b, conf).filter((c) => c.fromA < c.toA || c.fromB < c.toB);

/**
 * The differences of two texts, whole lines at a time (25.7): each distinct line becomes one
 * character, so the cost follows the changed lines. The markers only need lines, and a diff of
 * characters is quadratic in the changed characters: 5 s on the main thread, which stalled the
 * whole window, for 3 KB added to a 240 KB `TODO.md` of 5 KB lines. A text with more distinct
 * lines than there are ids falls back to the characters, limited.
 */
export function lineDiff(a: string, b: string): readonly Change[] {
  const ids = new Map<string, string>();
  const encode = (text: string) => {
    // Each line with its newline; what follows the last newline is a line only if it has text.
    const parts = text.split("\n");
    const tail = parts.pop() as string;
    const lines = parts.map((part) => `${part}\n`);
    if (tail) lines.push(tail);
    const starts = [0];
    const codes: string[] = [];
    let at = 0;
    for (const line of lines) {
      let id = ids.get(line);
      if (id === undefined) {
        id = String.fromCharCode(ids.size % LINE_IDS);
        ids.set(line, id);
      }
      codes.push(id);
      at += line.length;
      starts.push(at);
    }
    return { starts, codes: codes.join("") };
  };
  const [oldLines, newLines] = [encode(a), encode(b)];
  if (ids.size > LINE_IDS) return changesOf(a, b, { scanLimit: CHAR_SCAN_LIMIT });
  return changesOf(oldLines.codes, newLines.codes, { scanLimit: LINE_SCAN_LIMIT }).map(
    (c) =>
      new Change(
        oldLines.starts[c.fromA] as number,
        oldLines.starts[c.toA] as number,
        newLines.starts[c.fromB] as number,
        newLines.starts[c.toB] as number,
      ),
  );
}

/** How long the diff view may look for the characters changed within the changed lines. */
const TEXT_DIFF_MS = 100;

/**
 * `c` in a shape whose lines `Chunk` reads right (37.21). A change that starts at a line's end in
 * both texts is, for `Chunk`, one of the lines after it. Whole lines added or removed at a blank
 * line start there too, since such a line's start is its end, and their first line would show no
 * mark. Taking in the blank line after them makes the line it passes over the one both texts have.
 */
function wholeLines(a: string, b: string, c: Change): Change {
  const lineStart = (text: string, at: number) => at === 0 || text[at - 1] === "\n";
  const blank = (text: string, at: number) => lineStart(text, at) && text[at] === "\n";
  const lines = lineStart(a, c.toA) && lineStart(b, c.toB);
  const oneSided = c.fromA === c.toA || c.fromB === c.toB;
  return oneSided && lines && blank(a, c.fromA) && blank(b, c.fromB)
    ? new Change(c.fromA, c.toA + 1, c.fromB, c.toB + 1)
    : c;
}

/**
 * The differences of two texts as the diff view draws them (37.21): the changed lines, then the
 * characters within each. The library's own way, characters over the whole text, has no limit that
 * serves. Its default makes one change of any span over 16,000 characters, so of 15 small edits
 * across 1,500 lines. The least that tells those apart (2,000) takes 3.7 s on 100 rewritten
 * stretches, and one that does in 20,000 lines takes 8 s when all changed, even with its time
 * limit of 0.1 s. Lines first, each of these takes about 0.1 s or less. Past `ms`, the lines left
 * are one change each: marked all the same, with no words of their own.
 */
export function textDiff(a: string, b: string, ms = TEXT_DIFF_MS): readonly Change[] {
  const end = Date.now() + ms;
  const changes = lineDiff(a, b).flatMap((c) => {
    const timeout = end - Date.now();
    if (timeout <= 0) return [c];
    const [before, after] = [a.slice(c.fromA, c.toA), b.slice(c.fromB, c.toB)];
    return changesOf(before, after, { scanLimit: CHAR_SCAN_LIMIT, timeout }).map(
      (d) => new Change(c.fromA + d.fromA, c.fromA + d.toA, c.fromB + d.fromB, c.fromB + d.toB),
    );
  });
  return changes.map((c) => wholeLines(a, b, c));
}

/** How the diff view's chunks are diffed. */
export const TEXT_DIFF = { override: (a: string, b: string) => textDiff(a, b) };

/** How the markers' chunks are diffed: by lines, for `Chunk.build` and `Chunk.updateB`. */
export const MARKER_DIFF = {
  override: (a: string, b: string) => lineDiff(a, b).map((c) => wholeLines(a, b, c)),
};

/**
 * Each changed line of `doc` (1-based) and how it changed. A deletion marks the line the
 * removed lines sat before (the empty line after a final newline when they ended the file).
 */
export function markerLines(
  chunks: readonly Chunk[],
  doc: Text,
): { line: number; kind: MarkerKind }[] {
  const marks: { line: number; kind: MarkerKind }[] = [];
  for (const { fromA, toA, fromB, toB } of chunks) {
    const first = doc.lineAt(fromB).number;
    if (fromB === toB) {
      marks.push({ line: first, kind: "deleted" });
      continue;
    }
    const kind = fromA === toA ? "added" : "modified";
    // `toB` is one past the chunk's last line break (it may point past the end of the text).
    const last = doc.lineAt(toB - 1).number;
    for (let line = first; line <= last; line++) marks.push({ line, kind });
  }
  return marks;
}

class Marker extends GutterMarker {
  constructor(override readonly elementClass: string) {
    super();
  }
}

const MARKERS = {
  added: new Marker("cm-change-added"),
  modified: new Marker("cm-change-modified"),
  deleted: new Marker("cm-change-deleted"),
};

const draw = (chunks: readonly Chunk[], doc: Text) =>
  RangeSet.of(
    markerLines(chunks, doc).map(({ line, kind }) => MARKERS[kind].range(doc.line(line).from)),
  );

const look = EditorView.theme({
  // The width is the gutter's, not its elements' (37.19): CodeMirror draws one only for a line
  // with a mark or the cursor's, and with none on screen the text would move left. Both classes,
  // to outweigh the rule `@codemirror/merge` leaves on the page for its own gutter of this name.
  ".cm-gutter.cm-changeGutter": { width: "calc(var(--space-2) + 6px)", padding: "0" },
  // The whole width, so the cursor's line has no break; the bar is drawn in it, off the inset
  // pane's edge (35.1): on it, the bar met the pane's hairline and its round corner.
  ".cm-changeGutter .cm-gutterElement": { position: "relative" },
  ".cm-changeGutter [class*='cm-change-']::before": {
    content: '""',
    position: "absolute",
    top: "0",
    bottom: "0",
    left: "var(--space-2)",
    width: "3px",
  },
  // The diff's colours (28.6), as the diff view's.
  ".cm-changeGutter .cm-change-added::before": { background: "var(--diff-added)" },
  ".cm-changeGutter .cm-change-modified::before": { background: "var(--diff-modified)" },
  // Between the lines: a small wedge on the top edge of the line the removed ones sat before.
  ".cm-changeGutter .cm-change-deleted::before": {
    background:
      "linear-gradient(var(--diff-removed), var(--diff-removed)) top / 100% 6px no-repeat",
  },
});

/**
 * The gutter of change markers against `base`; none without a base (a new or untracked file,
 * no repository, binary). Put it before `lineNumbers()` so it sits left of them.
 */
export function changeMarkers(base: string | null): Extension {
  if (base === null) return [];
  const a = toText(base);
  // A new field per base, so a new base rebuilds the chunks when reconfigured.
  const chunks = StateField.define<readonly Chunk[]>({
    create: (state) => Chunk.build(a, state.doc, MARKER_DIFF),
    update: (value, tr) =>
      tr.docChanged ? Chunk.updateB(value, a, tr.newDoc, tr.changes, MARKER_DIFF) : value,
  });
  return [
    chunks,
    look,
    gutter({
      class: "cm-changeGutter",
      markers: (view) => draw(view.state.field(chunks), view.state.doc),
    }),
  ];
}

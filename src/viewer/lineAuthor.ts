import { getChunks, getOriginalDoc } from "@codemirror/merge";
import type { Extension } from "@codemirror/state";
import { type BlockInfo, BlockType, type EditorView, ViewPlugin } from "@codemirror/view";
import type { LineSide } from "../protocol";
import { type LineAsk, type OpenFile, useHive } from "../store";
import { labelledLines, MovedLabel } from "./moved";

// "Who wrote this line?" (27.5) in the editor: a right click on a line number opens Hive's
// small menu (the text keeps its native menu, #53), and the palette asks about the cursor's
// line. Only where a line is on screen is worked out here; the answer is the service's.

/** A line of the view's text or of its diff's old side (the removed lines' widgets). */
export type GutterLine = { line: number; side: LineSide };

/**
 * The line at `height` (from the document's top) in `view`, and where it ends (`bottom`, from
 * the same top): a text line counts on the worktree side; a line of a removed chunk (a unified
 * diff's widget) on the base side, only when `oldSide` (the diff's original is the base, not the
 * disk's text). Null for anything else.
 */
function placeAtHeight(
  view: EditorView,
  height: number,
  oldSide: boolean,
): { at: GutterLine; bottom: number } | null {
  const block = view.lineBlockAtHeight(height);
  const parts: readonly BlockInfo[] = Array.isArray(block.type) ? block.type : [block];
  const part = parts.find((b) => height >= b.top && height < b.bottom) ?? parts[parts.length - 1];
  // The label over a block that moved here (37.16) is its first line's.
  if (part.type === BlockType.Text || part.widget instanceof MovedLabel) {
    const line = view.state.doc.lineAt(part.from).number;
    const { bottom } = part.type === BlockType.Text ? part : block;
    return { at: { line, side: "worktree" }, bottom };
  }
  if (!oldSide || part.type !== BlockType.WidgetBefore) return null;
  const chunk = getChunks(view.state)?.chunks.find((c) => c.fromB === part.from && c.fromA < c.toA);
  if (!chunk) return null;
  const original = getOriginalDoc(view.state);
  const first = original.lineAt(chunk.fromA).number;
  const count = original.lineAt(Math.max(chunk.fromA, chunk.endA)).number - first + 1;
  // Each line is a row, and so is the label over a block that moved away (37.16), its first line's.
  const labelled = labelledLines(view.state);
  const rows: number[] = [];
  for (let n = first; n < first + count; n++) rows.push(...(labelled.has(n) ? [n, n] : [n]));
  const under = Math.floor(((height - part.top) / part.height) * rows.length);
  const line = rows[Math.min(Math.max(under, 0), rows.length - 1)] as number;
  return {
    at: { line, side: "base" },
    bottom: part.top + ((rows.lastIndexOf(line) + 1) / rows.length) * part.height,
  };
}

/** The line at `height` in `view` (see {@link placeAtHeight}). */
export function lineAtHeight(
  view: EditorView,
  height: number,
  oldSide: boolean,
): GutterLine | null {
  return placeAtHeight(view, height, oldSide)?.at ?? null;
}

/**
 * The line number menu for file `f`'s view: a right click in the gutter opens it at the
 * pointer, on the line there; anywhere else the native menu stays. On the view's wrapper:
 * CodeMirror's own handlers hear its text only, not the gutter. `oldSide` is asked at each click.
 */
export function lineMenu(f: OpenFile, oldSide: () => boolean): Extension {
  return ViewPlugin.define((view) => {
    const open = (event: MouseEvent) => {
      const target = event.target as Element;
      if (!target.closest(".cm-gutters")) return;
      const place = placeAtHeight(view, event.clientY - view.documentTop, oldSide());
      if (!place) return;
      event.preventDefault();
      // Under the line asked about (35.1): the answer opens there and never covers that line.
      const y = place.bottom + view.documentTop;
      const ask: LineAsk = { ...f, ...place.at, x: event.clientX, y };
      useHive.setState({ lineMenu: ask, provenance: null });
    };
    view.dom.addEventListener("contextmenu", open);
    return { destroy: () => view.dom.removeEventListener("contextmenu", open) };
  });
}

/** The open files' views, for the palette's "Who wrote this line?" (the cursor's line). */
const views = new Map<string, EditorView>();
const keyOf = (f: OpenFile) => `${f.worktree}\n${f.path}`;

/** Keeps `view` as file `f`'s until the returned function lets it go. */
export function trackView(f: OpenFile, view: EditorView): () => void {
  views.set(keyOf(f), view);
  return () => {
    if (views.get(keyOf(f)) === view) views.delete(keyOf(f));
  };
}

/**
 * The cursor's line of file `f`'s view as a question, placed under that line (or at the view's
 * corner when it is not laid out); null when the file has no view.
 */
export function cursorAsk(f: OpenFile): LineAsk | null {
  const view = views.get(keyOf(f));
  if (!view) return null;
  const head = view.state.selection.main.head;
  const line = view.state.doc.lineAt(head).number;
  const box = view.coordsAtPos(head);
  const corner = view.dom.getBoundingClientRect();
  return {
    ...f,
    line,
    side: "worktree",
    x: box?.left ?? corner.left,
    y: box?.bottom ?? corner.top,
  };
}

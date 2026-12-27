import { type Chunk, getChunks, getOriginalDoc } from "@codemirror/merge";
import { type EditorState, type Extension, Facet, type Range, StateField } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, WidgetType } from "@codemirror/view";
import { plainText } from "../plainText";
import type { LineSide, MovedBlock } from "../protocol";
import { revealLine } from "./editor";

// The blocks of a diff's lines that moved (37.16), drawn over CodeMirror's unified diff: a tint of
// their own in place of the added or removed one, and over each block a label that says where its
// other end is and goes there. The gutter's bars stay: a moved line is still added or removed.

/** The blocks of the file at `path`, and what a click on the label of one does. */
export type MovedLines = { path: string; blocks: MovedBlock[]; go: (block: MovedBlock) => void };

/** The blocks the diff is marked with, for who reads its heights ({@link labelledLines}). */
const marksOf = Facet.define<MovedBlock[], MovedBlock[]>({ combine: (all) => all.flat() });

const chunksOf = (state: EditorState): readonly Chunk[] => getChunks(state)?.chunks ?? [];

/** The first and last line of `chunk` on `side`, or null when it has none there. */
function linesOf(state: EditorState, chunk: Chunk, side: LineSide): [number, number] | null {
  const [doc, from, to, end] =
    side === "base"
      ? [getOriginalDoc(state), chunk.fromA, chunk.toA, chunk.endA]
      : [state.doc, chunk.fromB, chunk.toB, chunk.endB];
  return from < to ? [doc.lineAt(from).number, doc.lineAt(Math.max(from, end)).number] : null;
}

/** A marked line's block, whether it is the first marked of it, and how many of it are. */
type MovedLine = { block: MovedBlock; first: boolean; lines: number };

/**
 * The lines of `blocks` on `side` that the diff drawn has as changed there. The service's diff may
 * pair a line the app's does not. Each changed line is looked at once, however long the blocks say
 * they are: they may be a remote's (26.19).
 */
export function movedLines(
  state: EditorState,
  blocks: MovedBlock[],
  side: LineSide,
): Map<number, MovedLine> {
  // In order, as the chunks are.
  const changed = chunksOf(state).flatMap((chunk) => {
    const [from, to] = linesOf(state, chunk, side) ?? [1, 0];
    return Array.from({ length: to - from + 1 }, (_, i) => from + i);
  });
  const lines = new Map<number, MovedLine>();
  let at = 0;
  for (const block of blocks.filter((b) => b.side === side).sort((a, b) => a.line - b.line)) {
    while (at < changed.length && (changed[at] as number) < block.line) at++;
    const own: number[] = [];
    for (; at < changed.length && (changed[at] as number) < block.line + block.lines; at++) {
      own.push(changed[at] as number);
    }
    own.forEach((n, i) => {
      lines.set(n, { block, first: i === 0, lines: own.length });
    });
  }
  return lines;
}

/** The lines of the diff's old side that have a label over them: each is a row more there. */
export function labelledLines(state: EditorState): Set<number> {
  const lines = movedLines(state, state.facet(marksOf), "base");
  return new Set([...lines].flatMap(([n, { first }]) => (first ? [n] : [])));
}

/**
 * What the label of `block` says, in the file at `path`, over the `lines` marked of it: its other
 * end's path as `end`, as it may be shown.
 */
export function movedWords(block: MovedBlock, path: string, lines: number) {
  const { other } = block;
  const end = plainText(other.old_path ?? other.path);
  return {
    way: block.side === "base" ? "Moved to " : "Moved from ",
    end: other.path === path ? null : end,
    line: other.path === path ? `line ${other.line}` : `:${other.line}`,
    rest: `${lines === 1 ? "1 line" : `${lines} lines`}${block.changed ? ", spacing changed" : ""}`,
  };
}

const el = (tag: string, className: string, ...children: (Node | string)[]) => {
  const made = document.createElement(tag);
  made.className = className;
  made.append(...children);
  return made;
};

/**
 * The label over the `lines` marked of `block`: a row of its own, as high as a line, its button
 * going to the other end.
 */
function label(block: MovedBlock, lines: number, { path, go }: MovedLines): HTMLElement {
  const { way, end, line, rest } = movedWords(block, path, lines);
  const button = el("button", "cm-movedLink") as HTMLButtonElement;
  button.type = "button";
  // The Tab key goes through those in view alone (`oldSide`).
  button.tabIndex = -1;
  button.title = `${end ?? ""}${line}`;
  // Its words as they read, whatever is cut of them to fit.
  button.setAttribute("aria-label", `${way}${end ?? ""}${line} · ${rest}`);
  button.append(way);
  if (end !== null) {
    // The path gives way first, from its start; its file's name stays.
    const at = end.lastIndexOf("/") + 1;
    const name = [
      el("span", "cm-movedFolder", end.slice(0, at)),
      el("span", "cm-movedName", end.slice(at)),
    ];
    button.append(el("bdi", "cm-movedPath", ...name));
  }
  button.append(el("span", "cm-movedAt", line), el("span", "cm-movedRest", ` · ${rest}`));
  button.addEventListener("click", () => go(block));
  return el("div", "cm-movedLabel", button);
}

/** The label over a block that came here: a block widget before its first line. */
export class MovedLabel extends WidgetType {
  constructor(
    readonly block: MovedBlock,
    readonly lines: number,
    readonly moved: MovedLines,
  ) {
    super();
  }
  toDOM() {
    return label(this.block, this.lines, this.moved);
  }
}

const movedLine = Decoration.line({ class: "cm-movedLine" });

/** The new side: its moved lines and their labels, under the lines removed at the same place. */
const newSide = (moved: MovedLines) =>
  StateField.define({
    create(state) {
      const marks: Range<Decoration>[] = [];
      for (const [n, { block, first, lines }] of movedLines(state, moved.blocks, "worktree")) {
        const { from } = state.doc.line(n);
        const widget = new MovedLabel(block, lines, moved);
        if (first) marks.push(Decoration.widget({ widget, block: true, side: 0 }).range(from));
        marks.push(movedLine.range(from));
      }
      return Decoration.set(marks, true);
    },
    // The view is read-only: a new text is a new state.
    update: (marks) => marks,
    provide: (field) => EditorView.decorations.from(field),
  });

/** The chunk whose removed lines the widget `dom` (`.cm-deletedChunk`) shows, and those lines. */
function removedIn(view: EditorView, dom: Element) {
  const at = view.posAtDOM(dom);
  const chunk = chunksOf(view.state).find((c) => c.fromB === at && c.fromA < c.toA);
  const [from, to] = (chunk && linesOf(view.state, chunk, "base")) ?? [1, 0];
  return { chunk, from, to };
}

/**
 * The first row in view of a removed chunk scrolled past its start: what the reader looks at, to
 * be kept where it is when rows come in over it. CodeMirror keeps what is under a widget only.
 */
function topRow(view: EditorView, dom: Element, rows: ArrayLike<Element>): Element | undefined {
  const { top } = view.scrollDOM.getBoundingClientRect();
  if (dom.getBoundingClientRect().top >= top) return undefined;
  return Array.from(rows).find((row) => row.getBoundingClientRect().bottom > top);
}

/**
 * The old side: the removed lines are one widget of CodeMirror's per chunk (`.cm-deletedChunk`,
 * kept and shown again as the view scrolls), so its lines are marked in place, once it is drawn.
 */
const oldSide = (moved: MovedLines) =>
  ViewPlugin.define((view) => {
    const lines = movedLines(view.state, moved.blocks, "base");
    /** The widgets marked, by how many lines each showed then (a long one opens on a click). */
    const marked = new Map<Element, number>();
    const clear = (chunk: Element) => {
      for (const row of chunk.querySelectorAll(".cm-movedLabel")) row.remove();
      for (const row of chunk.querySelectorAll(".cm-movedLine"))
        row.classList.remove("cm-movedLine");
    };
    const mark = (dom: Element) => {
      const rows = dom.querySelectorAll(".cm-deletedLine");
      if (marked.get(dom) === rows.length) return;
      const { from, to } = removedIn(view, dom);
      const held = topRow(view, dom, rows);
      const was = held?.getBoundingClientRect().top ?? 0;
      clear(dom);
      marked.set(dom, rows.length);
      rows.forEach((row, i) => {
        // A long chunk shows its two ends, as many lines of each, until its middle is opened.
        const n = i < rows.length / 2 ? from + i : to - (rows.length - 1 - i);
        const line = lines.get(n);
        if (!line) return;
        row.classList.add("cm-movedLine");
        if (line.first) row.before(label(line.block, line.lines, moved));
      });
      if (held) view.scrollDOM.scrollTop += held.getBoundingClientRect().top - was;
    };
    // One asked for before these marks went must not draw them again.
    let gone = false;
    const draw = () => {
      view.requestMeasure({
        key: draw,
        read: () => {},
        write: () => {
          if (!gone) view.contentDOM.querySelectorAll(".cm-deletedChunk").forEach(mark);
        },
      });
    };
    draw();
    // The labels in view are stops of the Tab key: WebKit skips a button inside an editable text,
    // and all of a long diff's would be too many on the way out of it.
    const tab = (event: KeyboardEvent) => {
      if (event.key !== "Tab" || event.ctrlKey || event.altKey || event.metaKey) return;
      const box = view.scrollDOM.getBoundingClientRect();
      const active = document.activeElement;
      const all = view.contentDOM.querySelectorAll<HTMLElement>(".cm-movedLink");
      const links = [...all].filter((link) => {
        const { top, bottom } = link.getBoundingClientRect();
        return link === active || (top >= box.top && bottom <= box.bottom);
      });
      const at = links.indexOf(active as HTMLElement);
      const back = at > 0 ? links[at - 1] : at === 0 ? view.contentDOM : undefined;
      const next = event.shiftKey ? back : links[at + 1];
      if (!next) return;
      event.preventDefault();
      next.focus();
    };
    view.contentDOM.addEventListener("keydown", tab);
    view.contentDOM.addEventListener("click", draw);
    return {
      update: draw,
      destroy() {
        gone = true;
        view.contentDOM.removeEventListener("keydown", tab);
        view.contentDOM.removeEventListener("click", draw);
        for (const chunk of marked.keys()) clear(chunk);
      },
    };
  });

/** What marks `moved` in a diff; nothing without any. */
export const movedCode = (moved: MovedLines | null): Extension =>
  moved?.blocks.length ? [marksOf.of(moved.blocks), newSide(moved), oldSide(moved)] : [];

/** The most frames {@link centre} takes: the chunk is drawn, opened and labelled in two or three. */
const FRAMES = 10;

/**
 * Scrolls `view` to have `line`, one of the removed ones of `chunk`, in the middle: by its row,
 * once it is drawn, and again while rows over it still come in. The middle of a long chunk, which
 * CodeMirror leaves out, is opened when the line is in it.
 */
function centre(view: EditorView, chunk: Chunk, line: number, frames = FRAMES, still = 0): void {
  if (frames === 0 || still === 2) return;
  requestAnimationFrame(() => {
    // Another text shows, or none.
    if (!view.dom.isConnected || !chunksOf(view.state).includes(chunk)) return;
    const { scrollDOM } = view;
    const was = scrollDOM.scrollTop;
    const drawn = [...view.contentDOM.querySelectorAll(".cm-deletedChunk")];
    const dom = drawn.find((widget) => removedIn(view, widget).chunk === chunk);
    if (dom) {
      const { from, to } = removedIn(view, dom);
      const count = dom.querySelectorAll(".cm-deletedLine").length;
      if (line - from >= count / 2 && to - line >= count / 2) {
        dom.querySelector<HTMLElement>(".cm-collapsedLines")?.click();
      }
      const rows = dom.querySelectorAll(".cm-deletedLine");
      const row = rows[line - from < rows.length / 2 ? line - from : rows.length - 1 - (to - line)];
      const [at, box] = [row, scrollDOM].map((e) => (e as Element).getBoundingClientRect());
      if (at && box) scrollDOM.scrollTop += (at.top + at.bottom - box.top - box.bottom) / 2;
    }
    const same = !!dom && Math.abs(scrollDOM.scrollTop - was) < 1;
    centre(view, chunk, line, frames - 1, same ? still + 1 : 0);
  });
}

/**
 * Shows `line` of the diff's `side`, where a moved block's other end is, in the middle, and puts
 * the keyboard there. A removed line has no place of its own in the text: its chunk is a widget
 * over the line it ends at, which is shown first.
 */
export function revealMoved(view: EditorView, line: number, side: LineSide): void {
  view.focus();
  const { state } = view;
  const old = side === "base" && getChunks(state) ? getOriginalDoc(state) : null;
  if (!old) {
    revealLine(view, line);
    return;
  }
  const at = old.line(Math.max(1, Math.min(line, old.lines))).from;
  const before = chunksOf(state).filter((c) => c.fromA <= at);
  const chunk = before.at(-1);
  const rows = chunk && linesOf(state, chunk, "base");
  if (!chunk || !rows || at >= chunk.toA) {
    // Not removed in the diff drawn: the same line on the new side.
    const now = Math.min(at - (chunk?.toA ?? 0) + (chunk?.toB ?? 0), state.doc.length);
    revealLine(view, state.doc.lineAt(now).number);
    return;
  }
  view.dispatch({
    selection: { anchor: chunk.fromB },
    effects: EditorView.scrollIntoView(chunk.fromB, { y: "center" }),
  });
  centre(view, chunk, old.lineAt(at).number);
}

import type { Text } from "@codemirror/state";
import { type EditorView, hoverTooltip, type Tooltip } from "@codemirror/view";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { markdownPart } from "../parts";
import type { CodeRange } from "../protocol";
import type { Markdown as MarkdownView } from "../shell/Markdown";
import { transport } from "../transport";
import { nextQueryId } from "./codeSync";

// Hover (30.4a, spike §8): after CodeMirror's pause over a name, the file's language server's
// type and docs, which the service sends as Markdown (`hover_info`), in a tooltip rendered as the
// Markdown view renders a file (sanitised, no raw HTML). No tooltip without a server: the
// service then answers with nothing, and there is no text fallback.

/** A `hover_info`, with the remote host it came from (none: this Mac's service). */
export type HoverAnswer = {
  id: number;
  markdown: string;
  range: CodeRange | null;
  host?: string;
};

/** The one hover waiting for its answer, from the host `on`: a newer one ends it. */
let waiting: {
  id: number;
  on: string | null;
  done: (answer: HoverAnswer | null) => void;
} | null = null;

/**
 * A `hover_info` came: the hover waiting for it gets it; any other (stale, or from a host it was
 * not asked of) is dropped.
 */
export function hoverAnswered(answer: HoverAnswer): void {
  if (waiting?.id !== answer.id || (answer.host ?? null) !== waiting.on) return;
  const { done } = waiting;
  waiting = null;
  done(answer);
}

/** Asks the host `on` with a new id (`send`), the hover waiting before it ended with nothing. */
function ask(on: string | null, send: (id: number) => void): Promise<HoverAnswer | null> {
  waiting?.done(null);
  const id = nextQueryId();
  return new Promise((done) => {
    waiting = { id, on, done };
    send(id);
  });
}

/** `range` when it lies within `doc` (a remote's answer is untrusted), else `word`. */
function within(range: CodeRange | null, word: CodeRange, doc: Text): CodeRange {
  const fits = range && 0 <= range.from && range.from <= range.to && range.to <= doc.length;
  return fits ? range : word;
}

/** The tooltip's box: the Markdown drawn at once, so CodeMirror measures it whole. */
function tooltipView(markdown: string, Markdown: typeof MarkdownView) {
  const dom = document.createElement("div");
  dom.className = "hover-info";
  const root = createRoot(dom);
  flushSync(() => root.render(<Markdown text={markdown} document />));
  // Later: CodeMirror may drop it while React handles an event in it.
  return { dom, destroy: () => queueMicrotask(() => root.unmount()) };
}

/**
 * The file a hover asks about: on the host `on` it was opened on, at the buffer's `seq()` (its
 * edits waiting sent first).
 */
export type HoverFile = { worktree: string; path: string; on: string | null; seq: () => number };

/**
 * What a pause at `pos` shows: over a word only, the service's answer for it, on the server's
 * range or the word; nothing when it has no text or the buffer changed while it was asked.
 */
export function hoverSource({ worktree, path, on, seq }: HoverFile) {
  return async (view: EditorView, pos: number): Promise<Tooltip | null> => {
    const word = view.state.wordAt(pos);
    if (!word) return null;
    const doc = view.state.doc;
    const answer = await ask(on, (id) => void transport.hover(id, worktree, path, seq(), pos, on));
    if (!answer?.markdown) return null;
    const code = await markdownPart.load();
    if (!code || view.state.doc !== doc) return null;
    const { from, to } = within(answer.range, word, doc);
    return {
      pos: from,
      end: to,
      above: true,
      create: () => tooltipView(answer.markdown, code.Markdown),
    };
  };
}

/** The editor's hover tooltip for `file`. */
export const hoverInfo = (file: HoverFile) => hoverTooltip(hoverSource(file));

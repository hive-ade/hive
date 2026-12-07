import { type EditorView, hoverTooltip, type Tooltip } from "@codemirror/view";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import type { CodeRange } from "../protocol";
import { Markdown } from "../shell/Markdown";
import { transport } from "../transport";

// Hover (30.4a, spike §8): after CodeMirror's pause over a name, the file's language server's
// type and docs, which the service sends as Markdown (`hover_info`), in a tooltip rendered as the
// Markdown view renders a file (sanitised, no raw HTML). No tooltip without a server: the
// service then answers with nothing, and there is no text fallback.

/** A `hover_info`. */
export type HoverAnswer = { id: number; markdown: string; range: CodeRange | null };

let next = 0;
/** The one hover waiting for its answer: a newer one, or an answer of another id, ends it. */
let waiting: { id: number; done: (answer: HoverAnswer | null) => void } | null = null;

/** A `hover_info` came: the hover waiting for it gets it; any other (stale) one is dropped. */
export function hoverAnswered(answer: HoverAnswer): void {
  if (waiting?.id !== answer.id) return;
  const { done } = waiting;
  waiting = null;
  done(answer);
}

/** Asks with a new id (`send`), the hover waiting before it ended with nothing. */
function ask(send: (id: number) => void): Promise<HoverAnswer | null> {
  waiting?.done(null);
  next += 1;
  const id = next;
  return new Promise((done) => {
    waiting = { id, done };
    send(id);
  });
}

/** The tooltip's box: the Markdown drawn at once, so CodeMirror measures it whole. */
function tooltipView(markdown: string) {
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
    const answer = await ask((id) => void transport.hover(id, worktree, path, seq(), pos, on));
    if (!answer?.markdown || view.state.doc !== doc) return null;
    const { from, to } = answer.range ?? word;
    return { pos: from, end: to, above: true, create: () => tooltipView(answer.markdown) };
  };
}

/** The editor's hover tooltip for `file`. */
export const hoverInfo = (file: HoverFile) => hoverTooltip(hoverSource(file));

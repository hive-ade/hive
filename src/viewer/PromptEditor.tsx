import { EditorView } from "@codemirror/view";
import { useEffect, useRef } from "react";
import { promptTyped, sendNow } from "../prompts";
import type { PromptTab } from "../tabs";
import { createEditor } from "./editor";

/** The text of Claude's `prompt` (38.11) in the editor, which takes the keyboard. */
export function PromptEditor({ prompt }: { prompt: PromptTab }) {
  const parent = useRef<HTMLDivElement>(null);
  const latest = useRef(prompt);
  useEffect(() => {
    const p = latest.current;
    const on = {
      change: (doc: PromptTab["doc"]) => promptTyped(p, doc),
      save: () => sendNow(p),
      select: () => {},
    };
    const label = EditorView.contentAttributes.of({ "aria-label": "Prompt" });
    const extra = [EditorView.lineWrapping, label];
    const { view, destroy } = createEditor(parent.current as HTMLElement, "p.md", p.doc, on, extra);
    // At the end, where the text goes on.
    view.dispatch({ selection: { anchor: p.doc.length }, scrollIntoView: true });
    view.focus();
    return destroy;
  }, []);
  return <div ref={parent} className="code-view" />;
}

import { EditorView } from "@codemirror/view";
import { useEffect, useRef } from "react";
import { promptTyped, sendNow } from "../prompts";
import type { PromptTab } from "../tabs";
import { createEditor } from "./editor";
import { unfocused } from "./unfocused";

/**
 * The text of Claude's `prompt` (38.11) in the editor, which takes the keyboard; `late` (its code
 * came after the tab showed), only if the user took it nowhere else.
 */
export function PromptEditor({ prompt, late }: { prompt: PromptTab; late: boolean }) {
  const parent = useRef<HTMLDivElement>(null);
  const latest = useRef(prompt);
  useEffect(() => {
    const p = latest.current;
    const at = parent.current as HTMLElement;
    const on = {
      change: (doc: PromptTab["doc"]) => promptTyped(p, doc),
      save: () => sendNow(p),
      select: () => {},
    };
    const label = EditorView.contentAttributes.of({ "aria-label": "Prompt" });
    const extra = [EditorView.lineWrapping, label];
    const { view, destroy } = createEditor(at, "p.md", p.doc, on, extra);
    // At the end, where the text goes on.
    view.dispatch({ selection: { anchor: p.doc.length }, scrollIntoView: true });
    if (!late || unfocused(at)) view.focus();
    return destroy;
  }, [late]);
  return <div ref={parent} className="code-view" />;
}

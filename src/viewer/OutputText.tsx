import { defaultKeymap } from "@codemirror/commands";
import { search } from "@codemirror/search";
import type { Extension } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { useEffect, useRef } from "react";
import { createViewer, editorSearchKeymap } from "./editor";
import { createSearchPanel } from "./searchPanel";
import { unfocused } from "./unfocused";

/** The editor's keys and find bar over a text that is no file. */
const READING: Extension = [
  keymap.of([...editorSearchKeymap, ...defaultKeymap]),
  search({ top: true, createPanel: createSearchPanel }),
  EditorView.contentAttributes.of({
    "aria-label": "Output",
    "aria-readonly": "true",
    // Focusable as what scrolls it, by any browser's rule.
    tabindex: "0",
  }),
];

/**
 * `text` in Hive's editor, read-only, shown from its end, where a command says how it went. It
 * takes the keyboard; `late` (its code came after the dialog), only if nothing else has it.
 */
export function OutputText({ text, late }: { text: string; late: boolean }) {
  const parent = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const at = parent.current as HTMLElement;
    const viewer = createViewer(at, "", undefined, READING);
    viewer.show({ content: text, original: null });
    const { view } = viewer;
    view.dispatch({
      selection: { anchor: text.length },
      effects: EditorView.scrollIntoView(text.length, { y: "end" }),
    });
    if (!late || unfocused(at)) view.focus();
    return () => viewer.destroy();
  }, [text, late]);
  return <div className="code-view" ref={parent} />;
}

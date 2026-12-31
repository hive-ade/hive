import type { EditorView } from "@codemirror/view";
import { forgetLine, noteLine } from "../presence";
import type { OpenFile } from "../store";
import { topOf } from "./editor";

/** Tells `f`'s first line in `view` now and at every scroll (29.15); returns the unsubscribe. */
export function trackLine(view: EditorView, f: OpenFile): () => void {
  const note = () => noteLine(f, topOf(view));
  note();
  view.scrollDOM.addEventListener("scroll", note);
  return () => {
    view.scrollDOM.removeEventListener("scroll", note);
    forgetLine(f);
  };
}

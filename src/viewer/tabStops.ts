import { ViewPlugin } from "@codemirror/view";

// The buttons drawn in a diff's text as stops of the Tab key: the labels of moved blocks (37.16)
// and a change's Stage, Unstage and Discard (37.15).

const STOPS = ".cm-movedLink, .hunk-actions button";

/**
 * Tab goes from the text through the buttons in view, in their order, then out; Shift goes back.
 * WebKit skips a button inside an editable text, and all of a long diff's would be too many on the
 * way out of it: each has `tabIndex` -1, and only those in view are stops.
 */
export const tabStops = ViewPlugin.define((view) => {
  const tab = (event: KeyboardEvent) => {
    if (event.key !== "Tab" || event.ctrlKey || event.altKey || event.metaKey) return;
    const box = view.scrollDOM.getBoundingClientRect();
    const active = document.activeElement;
    const all = view.contentDOM.querySelectorAll<HTMLElement>(STOPS);
    const stops = [...all].filter((stop) => {
      const { top, bottom } = stop.getBoundingClientRect();
      return stop === active || (top >= box.top && bottom <= box.bottom);
    });
    const at = stops.indexOf(active as HTMLElement);
    const back = at > 0 ? stops[at - 1] : at === 0 ? view.contentDOM : undefined;
    const next = event.shiftKey ? back : stops[at + 1];
    if (!next) return;
    event.preventDefault();
    next.focus();
  };
  view.contentDOM.addEventListener("keydown", tab);
  return { destroy: () => view.contentDOM.removeEventListener("keydown", tab) };
});

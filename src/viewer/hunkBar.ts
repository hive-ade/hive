import { uncollapseUnchanged } from "@codemirror/merge";
import type { EditorState, Extension, Text } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import type { HunkBar } from "../hunks";

// The buttons of a diff's hunks (37.15): one bar over the first line of each, at the right end of
// the view, drawn from the service's hunks and never from the editor's own diff, which may split
// the changes in another way.

class BarWidget extends WidgetType {
  constructor(readonly bar: HunkBar) {
    super();
  }
  eq(other: BarWidget) {
    return this.bar.key === other.bar.key && this.bar.line === other.bar.line;
  }
  /** It takes no height: it lies over the line under it. */
  get estimatedHeight() {
    return 0;
  }
  toDOM() {
    const row = document.createElement("div");
    row.className = "hunk-bar";
    const group = document.createElement("div");
    group.className = "hunk-actions";
    group.setAttribute("role", "group");
    group.setAttribute("aria-label", this.bar.name);
    for (const { label, name, busy, run } of this.bar.buttons) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "ghost text";
      button.dataset.line = String(this.bar.line);
      button.textContent = label;
      button.title = name;
      button.setAttribute("aria-label", name);
      // Not `disabled`: it would lose the focus while the service answers.
      button.setAttribute("aria-disabled", String(busy));
      button.addEventListener("click", run);
      group.append(button);
    }
    row.append(group);
    return row;
  }
}

/** Where the bar of `line` goes: before that line, or after the text when it is past its end. */
function placeOf(doc: Text, line: number): { at: number; side: number } {
  if (line > doc.lines) return { at: doc.length, side: 1 };
  // Before the removed lines the diff draws there.
  return { at: doc.line(Math.max(1, line)).from, side: -2 };
}

/** The bars `bars` over `doc`. */
export function drawBars(bars: HunkBar[], doc: Text): Extension {
  const widgets = bars.map((bar) => {
    const { at, side } = placeOf(doc, bar.line);
    return Decoration.widget({ widget: new BarWidget(bar), block: true, side }).range(at);
  });
  return EditorView.decorations.of(Decoration.set(widgets, true));
}

/**
 * Opens the stretches of unchanged lines that hide a bar of `bars`: a change staged and then taken
 * back on disk is in no line of the diff.
 */
export function openHidden(view: EditorView, bars: HunkBar[]): void {
  const effects = bars.flatMap(({ line }) => {
    const { at } = placeOf(view.state.doc, line);
    return hiding(view.state, at).map((from) => uncollapseUnchanged.of(from));
  });
  if (effects.length > 0) view.dispatch({ effects });
}

/** The starts of the stretches left out of the diff that hold `at`. */
function hiding(state: EditorState, at: number): number[] {
  const found: number[] = [];
  for (const set of state.facet(EditorView.decorations)) {
    if (typeof set === "function") continue;
    set.between(at, at, (from, to, { spec }) => {
      if (to > from && spec.block) found.push(from);
    });
  }
  return found;
}

/** The line of the bar the focus is in, in `view`, or null. */
export function focusedBar(view: EditorView): number | null {
  const active = view.dom.ownerDocument.activeElement;
  const line = view.dom.contains(active) ? (active as HTMLElement).dataset.line : undefined;
  return line === undefined ? null : Number(line);
}

/** Puts the focus in the bar at `line`, else in the next one down, else in the text. */
export function focusBar(view: EditorView, line: number): void {
  const buttons = [...view.dom.querySelectorAll<HTMLElement>(".hunk-actions button")];
  const next = buttons.find((b) => Number(b.dataset.line) >= line);
  if (next) next.focus({ preventScroll: true });
  else view.focus();
}

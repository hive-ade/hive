import { afterEach, expect, spyOn, test } from "bun:test";
import { EditorView } from "@codemirror/view";
import type { MovedBlock } from "../protocol";
import { createViewer, type Viewer } from "./editor";
import { movedCode } from "./moved";
import { tabStops } from "./tabStops";

let viewer: Viewer;
afterEach(() => {
  viewer.destroy();
  document.body.innerHTML = "";
});

const tab = (init: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", {
    ...{ key: "Tab", bubbles: true, cancelable: true },
    ...init,
  });
  (document.activeElement as Element).dispatchEvent(event);
  const at = document.activeElement;
  return [event.defaultPrevented, at?.classList.contains("cm-content") ? "text" : at?.textContent];
};

test("Tab goes through a change's buttons and the moved labels as they stand, then out", async () => {
  viewer = createViewer(document.body, "a.unknown");
  viewer.show({ content: "a\nk\nz\n", original: "k\ny\n" });
  const other = { path: "b.ts", line: 9 };
  const block: MovedBlock = { side: "worktree", line: 1, lines: 1, other, changed: false };
  viewer.draw(movedCode({ path: "a.unknown", blocks: [block], go: () => {} }));
  const button = (action: "stage" | "discard") => ({
    ...{ action, why: null, label: action, name: action },
    ...{ busy: true, run: () => {} },
  });
  const buttons = [button("stage"), button("discard")];
  viewer.bars([{ line: 1, key: "1", name: "Change at line 1", buttons }]);
  const { contentDOM } = viewer.view;
  // The browser's own order has none of them: WebKit would skip them, others stop at each.
  expect([...contentDOM.querySelectorAll("button")].map((b) => b.tabIndex)).toEqual([-1, -1, -1]);
  contentDOM.focus();
  expect(tab()).toEqual([true, "stage"]);
  expect(tab()).toEqual([true, "discard"]);
  const label = "Moved from b.ts:9 · 1 line";
  expect(tab()).toEqual([true, label]);
  expect(tab()).toEqual([false, label]);
  expect(tab({ shiftKey: true })).toEqual([true, "discard"]);
  expect(tab({ shiftKey: true })).toEqual([true, "stage"]);
  expect(tab({ shiftKey: true })).toEqual([true, "text"]);
});

test("a view that has gone listens no more", () => {
  viewer = createViewer(document.body, "a.unknown");
  const view = new EditorView({ parent: document.body, extensions: [tabStops] });
  const removed = spyOn(view.contentDOM, "removeEventListener");
  view.destroy();
  expect(removed.mock.calls.filter(([kind]) => kind === "keydown").length).toBeGreaterThan(0);
});

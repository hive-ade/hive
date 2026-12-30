import { afterEach, expect, mock, test } from "bun:test";
import type { HunkBar } from "../hunks";
import { createViewer, type Viewer } from "./editor";

let viewer: Viewer;
afterEach(() => {
  viewer.destroy();
  document.body.innerHTML = "";
});

const TEXT = Array.from({ length: 40 }, (_, i) => `line ${i + 1}\n`).join("");
/** The diff of a file whose first of 40 lines changed. */
const show = () => {
  viewer = createViewer(document.body, "a.unknown");
  viewer.show({ content: TEXT, original: TEXT.replace("line 1\n", "one\n") });
};
const bar = (line: number, more: Partial<HunkBar> = {}): HunkBar => ({
  line,
  key: `${line}`,
  name: `Change at line ${line}`,
  buttons: [
    {
      action: "stage",
      why: null,
      label: "Stage",
      name: `Stage ${line}`,
      busy: false,
      run: () => {},
    },
  ],
  ...more,
});
const bars = () => [...viewer.view.dom.querySelectorAll<HTMLElement>(".hunk-bar")];
/** The text of the line after each bar, the removed lines between them skipped. */
const under = () =>
  bars().map((b) => {
    let next = b.nextElementSibling;
    while (next && !next.classList.contains("cm-line")) next = next.nextElementSibling;
    return next?.textContent ?? null;
  });
const folded = () => viewer.view.dom.querySelectorAll(".cm-collapsedLines").length;

test("a bar goes over its line, before the removed ones, or after the text's end", () => {
  show();
  viewer.bars([bar(1), bar(3), bar(41)]);
  // The empty line after the last newline is line 41 of the view.
  expect(under()).toEqual(["line 1", "line 3", ""]);
  expect(bars()[0]?.nextElementSibling?.className).toContain("cm-deletedChunk");
  viewer.bars([bar(0), bar(99)]);
  expect(under()).toEqual(["line 1", null]);
  viewer.bars([]);
  expect(bars()).toEqual([]);
});

test("a bar inside a folded stretch opens it", () => {
  show();
  expect(folded()).toBe(1);
  viewer.bars([bar(1)]);
  expect(folded()).toBe(1);
  viewer.bars([bar(20)]);
  expect(folded()).toBe(0);
  expect(under()).toEqual(["line 20"]);
});

test("a bar is made again only when what it asks for changes", () => {
  const run = mock(() => {});
  show();
  viewer.bars([bar(1)]);
  const before = bars()[0];
  viewer.bars([bar(1)]);
  expect(bars()[0]).toBe(before as HTMLElement);
  viewer.bars([
    bar(1, {
      key: "busy",
      buttons: [{ action: "stage", why: null, label: "S", name: "N", busy: true, run }],
    }),
  ]);
  expect(bars()[0]).not.toBe(before as HTMLElement);
  const button = bars()[0]?.querySelector("button");
  expect([button?.textContent, button?.title, button?.getAttribute("aria-label")]).toEqual([
    "S",
    "N",
    "N",
  ]);
  button?.click();
  expect(run).toHaveBeenCalledTimes(1);
  // The same keys at another line are another bar.
  viewer.bars([bar(2, { key: "1" })]);
  expect(under()).toEqual(["line 2"]);
});

test("the focus goes back to the button that had it, else down, and from a Discard to the text", () => {
  show();
  const { view } = viewer;
  const both = (line: number) => {
    const button = (action: "stage" | "discard") => ({
      ...{ action, why: null, label: action, name: `${action} ${line}` },
      ...{ busy: false, run: () => {} },
    });
    return bar(line, { buttons: [button("stage"), button("discard")] });
  };
  const at = () => document.activeElement?.getAttribute("aria-label") ?? null;
  const after = (from: string, next: HunkBar[]) => {
    viewer.bars([]);
    viewer.bars([both(1), both(3), both(30)]);
    view.dom.querySelector<HTMLElement>(`[aria-label="${from}"]`)?.focus();
    expect(at()).toBe(from);
    viewer.bars(next);
    return at();
  };
  expect(after("discard 3", [both(1), both(3)])).toBe("discard 3");
  expect(after("stage 3", [both(1), both(3)])).toBe("stage 3");
  // Its change is gone.
  expect(after("stage 3", [both(1), both(30)])).toBe("stage 30");
  expect(after("discard 3", [both(1), both(30)])).toBe("a.unknown");
  expect(document.activeElement).toBe(view.contentDOM);
  expect(view.state.doc.lineAt(view.state.selection.main.head).number).toBe(3);
  // Neither a Stage at the very line, nor a line past the text's end.
  expect(after("discard 3", [bar(3, { key: "stage" })])).toBe("a.unknown");
  viewer.bars([bar(3), both(99)]);
  view.dom.querySelector<HTMLElement>('[aria-label="discard 99"]')?.focus();
  viewer.bars([bar(3, { key: "stage" })]);
  expect(view.state.doc.lineAt(view.state.selection.main.head).number).toBe(41);
});

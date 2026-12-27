import { afterEach, expect, spyOn, test } from "bun:test";
import type { StateEffect } from "@codemirror/state";
import type { LineSide, MovedBlock } from "../protocol";
import { createViewer, type Viewer } from "./editor";
import { labelledLines, movedCode, movedLines, movedWords, revealMoved } from "./moved";

let viewer: Viewer | null = null;
afterEach(() => {
  viewer?.destroy();
  viewer = null;
  document.body.innerHTML = "";
});

const block = (side: LineSide, line: number, lines: number, path = "b.ts", there = 1) =>
  ({ side, line, lines, other: { path, line: there }, changed: false }) satisfies MovedBlock;

/** `a.ts`'s diff from `original` to `content`, both without their last line break. */
function diff(original: string | null, content: string) {
  viewer = createViewer(document.body, "a.ts");
  viewer.show({ content, original });
  return viewer;
}
const drawn = () =>
  new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
/** The rows of the diff: a label in brackets, a removed line after "-", a moved one with "~". */
const rows = (view: Viewer["view"]) =>
  [...view.contentDOM.querySelectorAll(".cm-line, .cm-deletedLine, .cm-movedLabel")].map((row) => {
    if (row.classList.contains("cm-movedLabel")) return `[${row.textContent}]`;
    const old = row.classList.contains("cm-deletedLine") ? "-" : "";
    return `${old}${row.classList.contains("cm-movedLine") ? "~" : ""}${row.textContent}`;
  });

test("the words of a label: the way, the other end as it was there, how many and whether changed", () => {
  const words = (b: MovedBlock) => {
    const { way, end, line, rest } = movedWords(b, "a.ts");
    return `${way}${end ?? ""}${line} · ${rest}`;
  };
  expect(words(block("base", 1, 3, "b.ts", 7))).toBe("Moved to b.ts:7 · 3 lines");
  const from = block("worktree", 1, 1, "new.ts", 120);
  expect(words(from)).toBe("Moved from new.ts:120 · 1 line");
  const renamed = { ...from, other: { path: "new.ts", old_path: "old.ts", line: 120 } };
  expect(words({ ...renamed, changed: true })).toBe(
    "Moved from old.ts:120 · 1 line, changed on the way",
  );
  // In the same file its path says nothing; the file's own old name neither.
  expect(words(block("worktree", 1, 2, "a.ts", 9))).toBe("Moved from line 9 · 2 lines");
  const own = { path: "a.ts", old_path: "was.ts", line: 9 };
  expect(words({ ...block("worktree", 1, 2), other: own })).toBe("Moved from line 9 · 2 lines");
});

test("only the lines the diff has as changed are marked, on their own side", () => {
  const middle = "the line in the middle stays;";
  const { view } = diff(`k\na\nb\n${middle}\nc\nz`, `k\n${middle}\nx\ny\nz`);
  const lines = (blocks: MovedBlock[], side: LineSide) =>
    [...movedLines(view.state, blocks, side)].map(([n, { first }]) => `${n}${first ? "!" : ""}`);
  const blocks = [block("base", 2, 4), block("worktree", 3, 2), block("worktree", 90, 2)];
  // Line 4 is not removed: the block goes on after it, under the one label.
  expect(lines(blocks, "base")).toEqual(["2!", "3", "5"]);
  expect(lines(blocks, "worktree")).toEqual(["3!", "4"]);
  // One the diff has nothing of has no first line either.
  expect(lines([block("base", 4, 1), block("base", 6, 9)], "base")).toEqual([]);
});

test("a block has a label over its first line and its lines a mark, on both sides", async () => {
  const { view, draw } = diff("k\na\nb\nz", "k\nx\ny\nw\nz");
  const went: MovedBlock[] = [];
  const blocks = [block("base", 2, 1, "dir/b.ts", 4), block("worktree", 3, 2, "a.ts", 9)];
  draw(movedCode({ path: "a.ts", blocks, go: (b) => went.push(b) }));
  expect([...labelledLines(view.state)]).toEqual([2]);
  await drawn();
  const marked = [
    "k",
    "[Moved to dir/b.ts:4 · 1 line]",
    "-~a",
    "-b",
    "x",
    "[Moved from line 9 · 2 lines]",
    "~y",
    "~w",
    "z",
  ];
  expect(rows(view)).toEqual(marked);
  // Drawn again (a click, a scroll), nothing is said twice.
  view.contentDOM.click();
  view.dispatch({ selection: { anchor: 1 } });
  await drawn();
  expect(rows(view)).toEqual(marked);
  const buttons = [...view.contentDOM.querySelectorAll<HTMLButtonElement>("button")];
  expect(buttons.map((b) => [b.type, b.title, b.getAttribute("aria-label")])).toEqual([
    ["button", "dir/b.ts:4", "Moved to dir/b.ts:4 · 1 line"],
    ["button", "line 9", "Moved from line 9 · 2 lines"],
  ]);
  for (const button of buttons) button.click();
  expect(went).toEqual(blocks);
  // Gone with their answer, from the kept widget too.
  draw(movedCode(null));
  await drawn();
  expect(rows(view)).toEqual(["k", "-a", "-b", "x", "y", "w", "z"]);
  expect(labelledLines(view.state).size).toBe(0);
  expect(movedCode({ path: "a.ts", blocks: [], go: () => {} })).toEqual([]);
});

test("what is drawn stays on the next text, and a plain text has none", async () => {
  const { view, draw, show } = diff("a\nz", "z");
  draw(movedCode({ path: "a.ts", blocks: [block("base", 1, 1)], go: () => {} }));
  show({ original: "a\nb\nz", content: "z" });
  await drawn();
  expect(rows(view)).toEqual(["[Moved to b.ts:1 · 1 line]", "-~a", "-b", "z"]);
  show({ original: null, content: "a" });
  await drawn();
  expect(rows(view)).toEqual(["a"]);
});

test("a long removed chunk shows its two ends, and its middle once opened", async () => {
  const old = Array.from({ length: 2503 }, (_, i) => `l${i + 1}`).join("\n");
  const { view, draw } = diff(`${old}\nz`, "z");
  const blocks = [block("base", 2, 2), block("base", 1100, 1), block("base", 2503, 1)];
  draw(movedCode({ path: "a.ts", blocks, go: () => {} }));
  await drawn();
  const told = () => rows(view).filter((row) => /[[~]/.test(row));
  const label = "[Moved to b.ts:1 · 1 line]";
  const ends = ["[Moved to b.ts:1 · 2 lines]", "-~l2", "-~l3", label, "-~l2503"];
  expect(told()).toEqual(ends);
  view.contentDOM.querySelector<HTMLElement>(".cm-deletedChunk .cm-collapsedLines")?.click();
  await drawn();
  expect(told()).toEqual([...ends.slice(0, 3), label, "-~l1100", ...ends.slice(3)]);
});

test("Tab goes from the text through the labels, Shift with it back, and out at the ends", async () => {
  const { view, draw } = diff("a\nk\nb\nz", "k\nz");
  const blocks = [block("base", 1, 1), block("base", 3, 1)];
  draw(movedCode({ path: "a.ts", blocks, go: () => {} }));
  await drawn();
  const links = [...view.contentDOM.querySelectorAll("button")];
  view.contentDOM.focus();
  /** Whether Tab was taken, and where the focus is then: a label's place, or the text's. */
  const tab = (init: KeyboardEventInit = {}) => {
    const event = new KeyboardEvent("keydown", {
      key: "Tab",
      bubbles: true,
      cancelable: true,
      ...init,
    });
    (document.activeElement ?? view.contentDOM).dispatchEvent(event);
    const at = links.indexOf(document.activeElement as HTMLButtonElement);
    const text = document.activeElement === view.contentDOM;
    return [event.defaultPrevented, text ? "text" : at];
  };
  expect(tab({ shiftKey: true })).toEqual([false, "text"]);
  expect(tab({ key: "a" })).toEqual([false, "text"]);
  for (const key of ["ctrlKey", "altKey", "metaKey"]) {
    expect(tab({ [key]: true })).toEqual([false, "text"]);
  }
  expect(tab()).toEqual([true, 0]);
  expect(tab()).toEqual([true, 1]);
  expect(tab()).toEqual([false, 1]);
  expect(tab({ shiftKey: true })).toEqual([true, 0]);
  expect(tab({ shiftKey: true })).toEqual([true, "text"]);
  // From the text, the first one in view: not one scrolled past.
  const rect = spyOn(links[0] as Element, "getBoundingClientRect");
  rect.mockReturnValue(new DOMRect(0, -40, 10, 10));
  expect(tab()).toEqual([true, 1]);
});

/** Where `revealMoved` puts the cursor, by its line, and how far under the top. */
function revealed(view: Viewer["view"], line: number, side: LineSide) {
  // happy-dom tells of the selection at once, while CodeMirror sets it.
  const focus = spyOn(view, "focus").mockImplementation(() => {});
  const dispatch = spyOn(view, "dispatch");
  revealMoved(view, line, side);
  const [{ effects }] = dispatch.mock.calls[0] as unknown as [{ effects: StateEffect<unknown> }];
  dispatch.mockRestore();
  expect(focus).toHaveBeenCalledTimes(1);
  focus.mockRestore();
  const { yMargin, y } = effects.value as { yMargin: number; y: string };
  const { head, empty } = view.state.selection.main;
  const at = view.state.doc.lineAt(head).number;
  return { at, whole: !empty, y, rows: Math.round(yMargin / view.defaultLineHeight) };
}

test("a moved block's other end shows in the middle, a removed line by the rows under it", () => {
  // Lines 2 to 4 were removed, and lines 7 and 8.
  const [kept, stays] = ["const kept = 1;", "return kept;\n}"];
  const { view } = diff(`${kept}\na\nb\nc\n${stays}\np\nq\nz`, `${kept}\n${stays}\nz`);
  expect(revealed(view, 2, "worktree")).toMatchObject({ at: 2, whole: true, y: "center" });
  expect(revealed(view, 2, "base")).toEqual({ at: 2, whole: false, y: "start", rows: 3 });
  expect(revealed(view, 4, "base")).toEqual({ at: 2, whole: false, y: "start", rows: 1 });
  // One that is still there: its line now, before any change and after one.
  expect(revealed(view, 1, "base")).toMatchObject({ at: 1, whole: true, y: "center" });
  expect(revealed(view, 5, "base")).toMatchObject({ at: 2, whole: true, y: "center" });
  // Past the text's ends, the nearest.
  expect(revealed(view, 0, "base")).toMatchObject({ at: 1, whole: true });
  expect(revealed(view, 8, "base")).toEqual({ at: 4, whole: false, y: "start", rows: 1 });
  expect(revealed(view, 99, "base")).toMatchObject({ at: 4, whole: true });
});

test("a moved block's end in a text that is no diff is its line", () => {
  const { view } = diff(null, "a\nb");
  expect(revealed(view, 2, "base")).toMatchObject({ at: 2, whole: true, y: "center" });
});

test("a line only added above does not shift one that stayed past the text's end", () => {
  const { view } = diff("a\nb", "n\na\nb");
  expect(revealed(view, 2, "base")).toMatchObject({ at: 3, whole: true });
});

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
    const { way, end, line, rest } = movedWords(b, "a.ts", b.lines);
    return `${way}${end ?? ""}${line} · ${rest}`;
  };
  expect(words(block("base", 1, 3, "b.ts", 7))).toBe("Moved to b.ts:7 · 3 lines");
  const from = block("worktree", 1, 1, "new.ts", 120);
  expect(words(from)).toBe("Moved from new.ts:120 · 1 line");
  const renamed = { ...from, other: { path: "new.ts", old_path: "old.ts", line: 120 } };
  expect(words({ ...renamed, changed: true })).toBe(
    "Moved from old.ts:120 · 1 line, spacing changed",
  );
  // In the same file its path says nothing; the file's own old name neither.
  expect(words(block("worktree", 1, 2, "a.ts", 9))).toBe("Moved from line 9 · 2 lines");
  // A name is told without what would let it read as another.
  const odd = { ...from, other: { path: "src/\u202e\u0007gnp.ts", line: 1 } };
  expect(words(odd)).toBe("Moved from src/gnp.ts:1 · 1 line");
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
  // Each label counts the lines marked under it.
  const counts = (b: MovedBlock) => [...movedLines(view.state, [b], b.side).values()][0]?.lines;
  expect(blocks.slice(0, 2).map(counts)).toEqual([3, 2]);
  // One the diff has nothing of has no first line either.
  expect(lines([block("base", 4, 1), block("base", 6, 9)], "base")).toEqual([]);
});

test("blocks that say they are endless, or over one another, cost the diff's own lines", () => {
  const n = 2000;
  const text = Array.from({ length: n }, (_, i) => `l${i}`).join("\n");
  const { view } = diff("z", `${text}\nz`);
  const endless = Array.from({ length: 50_000 }, (_, i) => block("worktree", i % 7, 2 ** 32 - 1));
  const started = performance.now();
  const lines = movedLines(view.state, endless, "worktree");
  expect(performance.now() - started).toBeLessThan(1000);
  expect(lines.size).toBe(n);
  // A line is in one block: the first of them.
  expect(new Set([...lines.values()].map((l) => l.block)).size).toBe(1);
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
  // Those in view alone: not one scrolled past, nor one further down.
  spyOn(view.scrollDOM, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 100, 100));
  const put = (i: number, y: number) =>
    spyOn(links[i] as Element, "getBoundingClientRect").mockReturnValue(new DOMRect(0, y, 10, 10));
  put(0, -1);
  put(1, 90);
  expect(tab()).toEqual([true, 1]);
  expect(tab({ shiftKey: true })).toEqual([true, "text"]);
  put(0, 0);
  put(1, 91);
  expect(tab()).toEqual([true, 0]);
  expect(tab()).toEqual([false, 0]);
  // The one with the focus is one of them, wherever it was scrolled to.
  put(0, -50);
  expect(tab({ shiftKey: true })).toEqual([true, "text"]);
  put(1, 200);
  expect(tab()).toEqual([false, "text"]);
});

/** The rows of a removed chunk laid out by hand: happy-dom has no layout. */
function laidOut(view: Viewer["view"], top: number) {
  const ROW = 10;
  const { scrollDOM } = view;
  spyOn(scrollDOM, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 100, 100));
  const rect = spyOn(Element.prototype, "getBoundingClientRect");
  rect.mockImplementation(function (this: Element) {
    const chunk = this.closest(".cm-deletedChunk");
    const rows = [...(chunk?.querySelectorAll(".cm-deletedLine, .cm-movedLabel") ?? [])];
    const i = Math.max(0, rows.indexOf(this));
    const height = this === chunk ? rows.length * ROW : ROW;
    return new DOMRect(0, top + i * ROW - scrollDOM.scrollTop, 100, height);
  });
  return () => rect.mockRestore();
}
const frames = async () => {
  for (let i = 0; i < 14; i++) await new Promise((done) => requestAnimationFrame(() => done(null)));
};
const rowOf = (view: Viewer["view"], text: string) => {
  const rows = [...view.contentDOM.querySelectorAll(".cm-deletedLine")];
  const row = rows.find((r) => r.textContent === text) as Element;
  return row.getBoundingClientRect();
};

test("a removed line is put in the middle by its row, the labels over it counted", async () => {
  const old = Array.from({ length: 120 }, (_, i) => `l${i + 1}`).join("\n");
  const { view, draw } = diff(`${old}\nz`, "z");
  spyOn(view, "focus").mockImplementation(() => {});
  const restore = laidOut(view, 30);
  // Thirty blocks of three lines, every fourth line none's.
  const blocks = Array.from({ length: 30 }, (_, i) => block("base", 4 * i + 1, 3));
  revealMoved(view, 101, "base");
  await frames();
  expect(rowOf(view, "l101").top).toBe(45);
  // Their labels drawn after it (the answer comes later), 26 of them over it, it stays in view.
  draw(movedCode({ path: "a.ts", blocks, go: () => {} }));
  await frames();
  expect(rows(view).filter((r) => r.startsWith("["))).toHaveLength(30);
  const { top } = rowOf(view, "l101");
  expect(top).toBeGreaterThanOrEqual(45);
  expect(top).toBeLessThanOrEqual(65);
  // And with them there, exactly.
  revealMoved(view, 61, "base");
  await frames();
  expect(rowOf(view, "l61").top).toBe(45);
  restore();
});

test("labels that come in where the chunk's start is in view leave the scroll alone", async () => {
  const { view, draw } = diff("a\nb\nz", "z");
  const restore = laidOut(view, 0);
  draw(movedCode({ path: "a.ts", blocks: [block("base", 1, 2)], go: () => {} }));
  await frames();
  expect(rows(view)[0]).toBe("[Moved to b.ts:1 · 2 lines]");
  expect(view.scrollDOM.scrollTop).toBe(0);
  restore();
});

test("a line in the middle that a long chunk leaves out opens it, one at its ends does not", async () => {
  const old = Array.from({ length: 2503 }, (_, i) => `l${i + 1}`).join("\n");
  const { view } = diff(`${old}\nz`, "z");
  spyOn(view, "focus").mockImplementation(() => {});
  const restore = laidOut(view, 0);
  const closed = () => !!view.contentDOM.querySelector(".cm-deletedChunk .cm-collapsedLines");
  const shown = rows(view).length - 1;
  for (const line of [1, 1000, 1505, 2503]) {
    revealMoved(view, line, "base");
    await frames();
    expect(rowOf(view, `l${line}`).top).toBe(45);
    expect([line, closed()]).toEqual([line, true]);
  }
  expect(shown).toBeLessThan(2503);
  revealMoved(view, 1250, "base");
  await frames();
  expect(closed()).toBe(false);
  expect(rowOf(view, "l1250").top).toBe(45);
  restore();
});

test("the line is looked for no more once another text shows, or none", async () => {
  const { view, show } = diff("a\nb\nz", "z");
  spyOn(view, "focus").mockImplementation(() => {});
  const restore = laidOut(view, 200);
  revealMoved(view, 1, "base");
  show({ original: "c\nd\nz", content: "z" });
  await frames();
  expect(view.scrollDOM.scrollTop).toBe(0);
  revealMoved(view, 1, "base");
  viewer?.destroy();
  viewer = null;
  await frames();
  expect(view.scrollDOM.scrollTop).toBe(0);
  restore();
});

/** Where `revealMoved` puts the cursor first, by its line: a removed one, under its chunk. */
function revealed(view: Viewer["view"], line: number, side: LineSide) {
  // happy-dom tells of the selection at once, while CodeMirror sets it.
  const focus = spyOn(view, "focus").mockImplementation(() => {});
  const dispatch = spyOn(view, "dispatch");
  revealMoved(view, line, side);
  const [{ effects }] = dispatch.mock.calls[0] as unknown as [{ effects: StateEffect<unknown> }];
  dispatch.mockRestore();
  expect(focus).toHaveBeenCalledTimes(1);
  focus.mockRestore();
  const { y } = effects.value as { y: string };
  const { head, empty } = view.state.selection.main;
  const at = view.state.doc.lineAt(head).number;
  return { at, whole: !empty, y };
}

test("a moved block's other end shows in the middle, a removed line by the rows under it", () => {
  // Lines 2 to 4 were removed, and lines 7 and 8.
  const [kept, stays] = ["const kept = 1;", "return kept;\n}"];
  const { view } = diff(`${kept}\na\nb\nc\n${stays}\np\nq\nz`, `${kept}\n${stays}\nz`);
  expect(revealed(view, 2, "worktree")).toMatchObject({ at: 2, whole: true, y: "center" });
  expect(revealed(view, 2, "base")).toEqual({ at: 2, whole: false, y: "center" });
  expect(revealed(view, 4, "base")).toEqual({ at: 2, whole: false, y: "center" });
  // One that is still there: its line now, before any change and after one.
  expect(revealed(view, 1, "base")).toMatchObject({ at: 1, whole: true, y: "center" });
  expect(revealed(view, 5, "base")).toMatchObject({ at: 2, whole: true, y: "center" });
  // Past the text's ends, the nearest.
  expect(revealed(view, 0, "base")).toMatchObject({ at: 1, whole: true });
  expect(revealed(view, 8, "base")).toEqual({ at: 4, whole: false, y: "center" });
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

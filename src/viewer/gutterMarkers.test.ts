import { afterEach, expect, spyOn, test } from "bun:test";
import { undo } from "@codemirror/commands";
import { Chunk } from "@codemirror/merge";
import { toText } from "./buffer";
import { createEditor, type Editor } from "./editor";
import { lineDiff, MARKER_DIFF, markerLines, TEXT_DIFF, textDiff } from "./gutterMarkers";

const marks = (base: string, text: string) =>
  markerLines(Chunk.build(toText(base), toText(text), MARKER_DIFF), toText(text));

test("chunks become added, modified and deleted lines at the start, middle and end", () => {
  const base = "a\nb\nc\n";
  expect(marks(base, base)).toEqual([]);
  expect(marks(base, "x\na\nb\nc\n")).toEqual([{ line: 1, kind: "added" }]);
  expect(marks(base, "a\nx\ny\nb\nc\n")).toEqual([
    { line: 2, kind: "added" },
    { line: 3, kind: "added" },
  ]);
  expect(marks(base, "a\nb\nc\nx\n")).toEqual([{ line: 4, kind: "added" }]);
  expect(marks(base, "X\nb\nc\n")).toEqual([{ line: 1, kind: "modified" }]);
  expect(marks(base, "a\nX\nY\nc\n")).toEqual([
    { line: 2, kind: "modified" },
    { line: 3, kind: "modified" },
  ]);
  expect(marks(base, "a\nb\nX\n")).toEqual([{ line: 3, kind: "modified" }]);
  // A deletion marks the line the removed ones sat before.
  expect(marks(base, "b\nc\n")).toEqual([{ line: 1, kind: "deleted" }]);
  expect(marks(base, "a\nc\n")).toEqual([{ line: 2, kind: "deleted" }]);
  expect(marks(base, "a\nb\n")).toEqual([{ line: 3, kind: "deleted" }]);
  // A last line without a final newline, changed or extended, is modified (as in git).
  expect(marks("a\nb", "a\nb\nc")).toEqual([
    { line: 2, kind: "modified" },
    { line: 3, kind: "modified" },
  ]);
});

const editors: Editor[] = [];
afterEach(() => {
  for (const editor of editors.splice(0)) editor.destroy();
  document.body.innerHTML = "";
});

function editing(content: string) {
  const ignore = () => {};
  const editor = createEditor(document.body, "notes.txt", toText(content), {
    change: ignore,
    save: ignore,
    select: ignore,
  });
  editors.push(editor);
  return editor;
}

/** The kind of each marker the view draws, top to bottom. */
const shown = ({ view }: Editor) =>
  [...view.dom.querySelectorAll(".cm-changeGutter [class*='cm-change-']")].map(
    (e) => e.className.match(/cm-change-(\w+)/)?.[1],
  );

test("the markers follow the buffer as it is typed and undone", () => {
  const editor = editing("a\nb\n");
  expect(shown(editor)).toEqual([]);
  editor.setBase("a\nb\n");
  expect(shown(editor)).toEqual([]);
  // Their gutter sits left of the line numbers.
  const gutters = [...editor.view.dom.querySelectorAll(".cm-gutter")].map((g) => g.className);
  expect(gutters[0]).toContain("cm-changeGutter");
  expect(gutters[1]).toContain("cm-lineNumbers");

  editor.view.dispatch({ changes: { from: 2, insert: "new\n" } });
  expect(shown(editor)).toEqual(["added"]);
  undo(editor.view);
  expect(shown(editor)).toEqual([]);

  editor.view.dispatch({ changes: { from: 0, to: 2 } });
  expect(shown(editor)).toEqual(["deleted"]);
  // A reload (new text from disk) keeps them.
  editor.load(toText("A\nb\n"));
  expect(shown(editor)).toEqual(["modified"]);
});

test("a new base redraws the markers, and none hides them", () => {
  const editor = editing("a\nb\n");
  editor.setBase("a\n");
  expect(shown(editor)).toEqual(["added"]);
  // A commit moved the base to the file's text.
  editor.setBase("a\nb\n");
  expect(shown(editor)).toEqual([]);
  editor.setBase("x\nb\n");
  expect(shown(editor)).toEqual(["modified"]);
  // A new or untracked file has no base.
  editor.setBase(null);
  expect(shown(editor)).toEqual([]);
});

test("comparing with the disk hides the markers until it ends", () => {
  const editor = editing("a\nb\n");
  editor.setBase("a\n");
  editor.compare("a\nc\n");
  expect(shown(editor)).toEqual([]);
  // A new base meanwhile shows once the diff closes.
  editor.setBase("x\nb\n");
  expect(shown(editor)).toEqual([]);
  editor.compare(null);
  expect(shown(editor)).toEqual(["modified"]);
});

// 25.7: the markers diff whole lines, so a large file of long lines opens at once.

const changes = (a: string, b: string) =>
  lineDiff(a, b).map((c) => [c.fromA, c.toA, c.fromB, c.toB]);

test("lineDiff gives the changed whole lines as offsets into the texts", () => {
  expect(changes("", "")).toEqual([]);
  expect(changes("a\nb\n", "a\nb\n")).toEqual([]);
  expect(changes("", "a\n")).toEqual([[0, 0, 0, 2]]);
  expect(changes("a\n", "")).toEqual([[0, 2, 0, 0]]);
  // A line changed by one character is the whole line, on both sides.
  expect(changes("one\ntwo\nthree\n", "one\ntwO\nthree\n")).toEqual([[4, 8, 4, 8]]);
  // Two far apart, at their own offsets: the second moved by the first's growth.
  expect(changes("a\nb\nc\nd\n", "a\nBBB\nc\nD\n")).toEqual([
    [2, 4, 2, 6],
    [6, 8, 8, 10],
  ]);
  // A last line without a newline differs from the same text with one.
  expect(changes("a\nb", "a\nb\n")).toEqual([[2, 3, 2, 4]]);
});

/** `lines` long lines of `size` characters, each different from the others throughout. */
const longLines = (lines: number, size: number, tag: string) =>
  Array.from({ length: lines }, (_, i) => {
    const words = Array.from({ length: Math.ceil(size / 4) }, (_, w) => `${tag}${i}w${w}`);
    return words.join(" ").slice(0, size);
  });

test("a 250 KB file of 5 KB lines gets its exact markers, without a diff of its characters", () => {
  const before = longLines(50, 5000, "x");
  const after = [...before];
  // A task ticked, four rewritten and two new: the characters' diff takes 2-4 s on these (25.7).
  after[10] = (after[10] as string).replace("x10w5", "x10w5!");
  for (const i of [15, 25, 35, 45]) after[i] = longLines(1, 5000, `n${i}`)[0] as string;
  after.splice(30, 0, ...longLines(2, 5000, "new"));
  const [base, text] = [`${before.join("\n")}\n`, `${after.join("\n")}\n`];
  expect(base.length).toBeGreaterThan(250_000);

  const started = performance.now();
  expect(marks(base, text)).toEqual([
    { line: 11, kind: "modified" },
    { line: 16, kind: "modified" },
    { line: 26, kind: "modified" },
    { line: 31, kind: "added" },
    { line: 32, kind: "added" },
    { line: 38, kind: "modified" },
    { line: 48, kind: "modified" },
  ]);
  // Only a backstop, near the characters' 2-4 s; the line diff takes a few ms, so load cannot reach
  // it. The next test is what tells the two apart.
  expect(performance.now() - started).toBeLessThan(2000);
});

test("the markers' chunks hold whole lines, not the changed characters", () => {
  const [chunk] = Chunk.build(
    toText("one\ntwo\nthree\n"),
    toText("one\ntwO\nthree\n"),
    MARKER_DIFF,
  );
  expect(chunk?.changes.map((c) => [c.fromA, c.toA, c.fromB, c.toB])).toEqual([[0, 4, 0, 4]]);
});

test("the editor's markers diff by lines, when built and when typed", () => {
  const build = spyOn(Chunk, "build");
  const update = spyOn(Chunk, "updateB");
  const editor = editing("a\nb\n");
  editor.setBase("a\n");
  expect(build.mock.lastCall?.[2]).toBe(MARKER_DIFF);
  editor.view.dispatch({ changes: { from: 0, insert: "x" } });
  expect(update.mock.lastCall?.[4]).toBe(MARKER_DIFF);
  expect(shown(editor)).toEqual(["modified", "modified"]);
  build.mockRestore();
  update.mockRestore();
});

test("every line changed marks them all", () => {
  const count = 3000;
  const base = `${longLines(count, 20, "a").join("\n")}\n`;
  const text = `${longLines(count, 20, "b").join("\n")}\n`;
  const all = marks(base, text);
  expect(all).toHaveLength(count);
  expect(all.every((m) => m.kind === "modified")).toBe(true);
});

test("more distinct lines than ids fall back to the characters, and stay right", () => {
  const lines = Array.from({ length: 0xd800 + 10 }, (_, i) => `line ${i}`);
  const base = `${lines.join("\n")}\n`;
  const changed = [...lines];
  changed[20] = "line twenty";
  expect(marks(base, `${changed.join("\n")}\n`)).toEqual([{ line: 21, kind: "modified" }]);
  // Line 4 becomes a line sharing its id: only the characters tell them apart.
  const collision = [...lines];
  collision[3] = lines[3 + 0xd800] as string;
  expect(marks(base, `${collision.join("\n")}\n`)).toEqual([{ line: 4, kind: "modified" }]);
  // Exactly as many as there are ids, the new line among them, still goes by lines (whole-line
  // offsets).
  const fit = `${lines.slice(0, 0xd800 - 1).join("\n")}\n`;
  const at = fit.indexOf("line 20\n");
  expect(changes(fit, fit.replace("line 20\n", "line 2O\n"))).toEqual([[at, at + 8, at, at + 8]]);
});

test("the line diff is exact up to its limit, and one change past it", () => {
  /** `count` lines with every other one rewritten: `count / 2` changes when exact. */
  const alternate = (count: number) => {
    const lines = Array.from({ length: count }, (_, i) => `line ${i}`);
    const text = lines.map((line, i) => (i % 2 ? line : `${line} new`));
    return [`${lines.join("\n")}\n`, `${text.join("\n")}\n`] as const;
  };
  expect(lineDiff(...alternate(2000))).toHaveLength(1000);
  expect(lineDiff(...alternate(2500))).toHaveLength(1);
});

test("the fallback to the characters is limited too: far-apart rewrites become one change", () => {
  const lines = Array.from({ length: 0xd800 + 10 }, (_, i) => `line ${i}`);
  const text = lines.map((line, i) => (i >= 1000 && i % 10000 === 1000 ? "Z".repeat(300) : line));
  expect(lineDiff(`${lines.join("\n")}\n`, `${text.join("\n")}\n`)).toHaveLength(1);
});

/** `a` with `changes` made to it. */
const changed = (a: string, b: string, changes: ReturnType<typeof textDiff>) => {
  let [text, at] = ["", 0];
  for (const c of changes) {
    text += a.slice(at, c.fromA) + b.slice(c.fromB, c.toB);
    at = c.toA;
  }
  return text + a.slice(at);
};

test("the diff view's changes are the characters within each changed line (37.21)", () => {
  const a = "one\ntwo\nthree\nfour\n";
  const b = "one\ntwo!\nthree\nadded\nfur\n";
  const ranges = (changes: ReturnType<typeof textDiff>) =>
    changes.map((c) => [c.fromA, c.toA, c.fromB, c.toB]);
  const exact = textDiff(a, b);
  expect(ranges(exact)[0]).toEqual([7, 7, 7, 8]);
  expect(changed(a, b, exact)).toBe(b);
  // Out of time, a changed line is one change: it is still marked, with no words in it.
  const coarse = textDiff(a, b, 0);
  expect(ranges(coarse)).toEqual([
    [4, 8, 4, 9],
    [14, 19, 15, 25],
  ]);
  expect(changed(a, b, coarse)).toBe(b);
  expect(textDiff(a, a)).toEqual([]);
});

/** What the diff view draws of `a` and `b`: each chunk's lines of both. */
const drawn = (a: string, b: string, conf = TEXT_DIFF) =>
  Chunk.build(toText(a), toText(b), conf).map((c) => [
    `${a}\n`.slice(c.fromA, c.toA),
    `${b}\n`.slice(c.fromB, c.toB),
  ]);
/** `a` with the lines of each chunk put in place of its own. */
const applied = (a: string, b: string, conf = TEXT_DIFF) => {
  let [text, at] = ["", 0];
  // A chunk's end is past the last line's break, there or not.
  for (const c of Chunk.build(toText(a), toText(b), conf)) {
    text += `${a}\n`.slice(at, c.fromA) + `${b}\n`.slice(c.fromB, c.toB);
    at = c.toA;
  }
  return text + `${a}\n`.slice(at);
};
const COARSE = { override: (a: string, b: string) => textDiff(a, b, 0) };

test("lines added or removed at a blank line are all marked, the blank ones too (37.21)", () => {
  const a = "import a\n\nfn one\n}\n\nfn two\n}\n";
  const b = "import b\n\nfn one\n}\n\nfn new\n}\n\nfn two\n}\n";
  expect(applied(a, b)).toBe(`${b}\n`);
  expect(applied(b, a)).toBe(`${a}\n`);
  // One blank line more, or less, is not nothing.
  for (const conf of [TEXT_DIFF, COARSE]) {
    expect(drawn("a\n\nb\n", "a\n\n\nb\n", conf)).toEqual([["", "\n"]]);
    expect(drawn("a\n\n\nb\n", "a\n\nb\n", conf)).toEqual([["\n", ""]]);
    expect(drawn("\nb\n", "\n\nb\n", conf)).toEqual([["", "\n"]]);
  }
});

test("a blank line added or removed at another is marked in the editor's gutter (37.21)", () => {
  expect(marks("\na\n", "\n\na\n")).toEqual([{ line: 2, kind: "added" }]);
  expect(marks("\na\n", "\n\n\na\n")).toEqual([
    { line: 2, kind: "added" },
    { line: 3, kind: "added" },
  ]);
  // Its chunk took out nothing, though the mark was drawn.
  expect(marks("\n\na\n", "\na\n")).toEqual([{ line: 2, kind: "deleted" }]);
  expect(drawn("\n\na\n", "\na\n", MARKER_DIFF)).toEqual([["\n", ""]]);
  // So as it is typed.
  const editor = editing("\na\n");
  editor.setBase("\na\n");
  editor.view.dispatch({ changes: { from: 0, insert: "\n" } });
  expect(shown(editor)).toEqual(["added"]);
});

test("a line that did not change is never marked, though the library names it (37.21)", () => {
  // Its changes hold one that is empty on both sides here, at the blank line that ends the text.
  const [a, b] = ["\na\nb\nc\n", "b\nc\n\n"];
  for (const conf of [TEXT_DIFF, COARSE, MARKER_DIFF]) {
    expect(drawn(a, b, conf)).toEqual([
      ["\na\n", ""],
      ["", "\n"],
    ]);
  }
});

test("the lines the diff view and the gutter mark turn one text into the other, whatever was edited (37.21)", () => {
  let seed = 1;
  /** A number below `n` (mulberry32), the same ones on every run. */
  const random = (n: number) => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) % n;
  };
  const LINES = ["", "", "", "}", "a", "ab c", "  foo(bar);", "  foo(baz);", "fn x"];
  const some = (n: number) =>
    Array.from({ length: random(n) }, () => LINES[random(LINES.length)] as string);
  for (let i = 0; i < 400; i++) {
    const before = some(14);
    const after = [...before];
    for (let edits = random(4); edits >= 0; edits--) {
      after.splice(random(after.length + 1), random(3), ...some(4));
    }
    const [a, b] = [before.join("\n"), after.join("\n")];
    expect([a, applied(a, b)]).toEqual([a, `${b}\n`]);
    expect([a, applied(a, b, COARSE)]).toEqual([a, `${b}\n`]);
    expect([a, applied(a, b, MARKER_DIFF)]).toEqual([a, `${b}\n`]);
    // No chunk says a change where there is none.
    for (const conf of [TEXT_DIFF, COARSE, MARKER_DIFF]) {
      expect(drawn(a, b, conf).filter(([old, now]) => old === now)).toEqual([]);
    }
  }
});

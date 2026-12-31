import { afterEach, expect, test } from "bun:test";
import { EditorSelection } from "@codemirror/state";
import type { CodeDiagnostic } from "../protocol";
import { toText } from "./buffer";
import {
  diagnosticsAt,
  draw,
  goToDiagnostic,
  said,
  stepDiagnostic,
  tooltipAt,
} from "./diagnostics";
import { createEditor, type Editor } from "./editor";
import { countText, worstOf } from "./severity";

const item = (
  from: number,
  to: number,
  severity: CodeDiagnostic["severity"] = "error",
  message = "bad",
  code: string | null = null,
): CodeDiagnostic => ({ from, to, severity, message, code });

const editors: Editor[] = [];
afterEach(() => {
  for (const editor of editors.splice(0)) editor.destroy();
  document.body.innerHTML = "";
});

function editing(content: string) {
  const ignore = () => {};
  const editor = createEditor(document.body, "a.ts", toText(content), {
    change: ignore,
    save: ignore,
    select: ignore,
  });
  editors.push(editor);
  return editor;
}

/** The underlined ranges drawn, as [from, to, severity]. */
function marks(doc: string, items: CodeDiagnostic[]) {
  const out: [number, number, string][] = [];
  draw(toText(doc), items).marks.between(0, doc.length, (from, to, mark) => {
    out.push([from, to, (mark.spec.d as CodeDiagnostic).severity]);
  });
  return out;
}

test("each range is drawn within the text, an empty one a character wide", () => {
  expect(marks("abc\ndef", [item(1, 2), item(4, 7, "warning")])).toEqual([
    [1, 2, "error"],
    [4, 7, "warning"],
  ]);
  // Empty: the character after it, or before it at the end; past the text: its end.
  expect(marks("abc", [item(1, 1), item(3, 3), item(9, 12)])).toEqual([
    [1, 2, "error"],
    [2, 3, "error"],
    [2, 3, "error"],
  ]);
  // Ending before it starts: empty at its start.
  expect(marks("abc", [item(2, 0)])).toEqual([[2, 3, "error"]]);
  // An empty text has nothing to underline; its line still gets the mark.
  expect(marks("", [item(0, 0)])).toEqual([]);
  expect(draw(toText(""), [item(0, 0)]).lines.size).toBe(1);
});

test("a line's mark is its most serious diagnostic, every message its title", () => {
  const { lines } = draw(toText("ab\ncd"), [
    item(3, 4, "hint", "h"),
    item(0, 1, "warning", "w"),
    item(1, 2, "error", "e", "E1"),
    item(4, 5, "info", "i"),
  ]);
  const got: [number, string, string][] = [];
  lines.between(0, 5, (from, _to, mark) => {
    got.push([from, mark.severity, mark.messages]);
  });
  expect(got).toEqual([
    [0, "error", "Warning: w\nError: e (E1)"],
    [3, "info", "Hint: h\nNote: i"],
  ]);
  // Each names its severity in words, never by colour alone.
  expect(said(item(0, 1, "error", "m", "7"))).toBe("Error: m (7)");
  expect(said(item(0, 1, "info", "m"))).toBe("Note: m");
});

test("many diagnostics on one line are gathered in a time that grows with their number", () => {
  // On one line of an empty text (nothing to underline), 50,000 against 5,000, timed alike
  // (best of three, interleaved): linear is ten times as long, a copy of the line's list per
  // diagnostic (which took seconds) a hundred. This thread's CPU time per gathering, so neither
  // other processes' load nor this process's collector and JIT threads add to it; the 5,000 are
  // gathered ten times a run, which takes about as long as the 50,000 once (a few ms each).
  const gather = (n: number, times: number) => {
    const many = Array.from({ length: n }, () => item(0, 0, "hint"));
    const drawn: ReturnType<typeof draw>[] = [];
    const start = process.threadCpuUsage();
    for (let i = 0; i < times; i++) drawn.push(draw(toText(""), many));
    const { user, system } = process.threadCpuUsage(start);
    for (const { lines, marks } of drawn) expect([lines.size, marks.size]).toEqual([1, 0]);
    return (user + system) / 1000 / times;
  };
  // Warmed up once, so the JIT's tier-ups happen before any timing, not inside one run.
  gather(50_000, 1);
  const [few, lots] = [[] as number[], [] as number[]];
  for (let i = 0; i < 3; i++) {
    // The garbage of the run before collected first, not in the middle of this one.
    Bun.gc(true);
    few.push(gather(5_000, 10));
    lots.push(gather(50_000, 1));
  }
  expect(Math.min(...lots)).toBeLessThan(Math.min(...few) * 40);
});

test("the header counts them by severity, nothing for none", () => {
  expect(countText([])).toBeNull();
  expect(countText([item(0, 1)])).toBe("1 error");
  const many = [item(0, 1), item(0, 1), item(0, 1, "warning"), item(0, 1, "info")];
  expect(countText([...many, item(0, 1, "hint"), item(0, 1, "hint")])).toBe(
    "2 errors, 1 warning, 1 note, 2 hints",
  );
  expect(countText([item(0, 1, "info"), item(0, 1, "info"), item(0, 1, "warning")])).toBe(
    "1 warning, 2 notes",
  );
  // The most serious, for the count's colour.
  expect(worstOf([])).toBeNull();
  expect(worstOf([item(0, 1, "hint"), item(0, 1, "info")])).toBe("info");
  expect(worstOf([item(0, 1, "warning"), item(0, 1, "error")])).toBe("error");
});

test("a diagnostic ending where another starts is not the other's", () => {
  const editor = editing("abcdefghij");
  const { view } = editor;
  editor.showDiagnostics([item(4, 7, "warning", "a"), item(7, 9, "error", "b")]);
  expect(diagnosticsAt(view.state, 6).map((d) => d.message)).toEqual(["a"]);
  expect(diagnosticsAt(view.state, 7).map((d) => d.message)).toEqual(["b"]);
  expect(diagnosticsAt(view.state, 9)).toEqual([]);
  // Stepped to the second: its tooltip says it alone.
  view.dispatch({ selection: EditorSelection.cursor(5) });
  stepDiagnostic(view, 1);
  expect(view.state.selection.main.head).toBe(7);
  const tip = document.querySelector(".cm-tooltip.cm-diagnostic-tooltip")?.textContent;
  expect(tip).toBe("Error: b");
});

test("under the pointer, the side of a position decides at a diagnostic's edges", () => {
  const editor = editing("abcdefghij");
  const { view } = editor;
  editor.showDiagnostics([item(4, 7, "warning", "a"), item(7, 9, "error", "b")]);
  const said = (pos: number, side: -1 | 1) =>
    tooltipAt(view, pos, side)?.create(view).dom.textContent?.trim() ?? null;
  // The right half of the last character: still its own.
  expect(said(9, -1)).toBe("Error: b");
  expect(said(9, 1)).toBeNull();
  // Where one ends and the other starts: the left one before, the right one after.
  expect(said(7, -1)).toBe("Warning: a");
  expect(said(7, 1)).toBe("Error: b");
  // Before the first's start: not it.
  expect(said(4, -1)).toBeNull();
  expect(said(4, 1)).toBe("Warning: a");
  // An empty one, drawn a character wide, is shown over its whole character.
  editor.showDiagnostics([item(2, 2, "hint", "h")]);
  expect([said(2, 1), said(3, -1)]).toEqual(["Hint: h", "Hint: h"]);
});

test("the keyboard steps through them, wrapping, the tooltip shown and read at the cursor", () => {
  // Shown as the file view shows it, for the keymap to find without the focus.
  document.body.classList.add("code-view");
  const editor = editing("one two\nthree four\n");
  const { view } = editor;
  const head = () => view.state.selection.main.head;
  const tip = () => document.querySelector(".cm-tooltip.cm-diagnostic-tooltip")?.textContent;
  // None: nothing moves.
  expect(stepDiagnostic(view, 1)).toBe(false);
  goToDiagnostic(1);
  expect(head()).toBe(0);
  editor.showDiagnostics([
    item(4, 7, "warning", "w"),
    item(14, 18, "error", "e", "E2"),
    item(14, 15, "hint", "h"),
  ]);
  expect(stepDiagnostic(view, 1)).toBe(true);
  expect(head()).toBe(4);
  expect(tip()).toBe("Warning: w");
  goToDiagnostic(1);
  expect(head()).toBe(14);
  expect(tip()).toBe("Error: e (E2)Hint: h");
  // Past the last: the first again; back from the first: the last.
  goToDiagnostic(1);
  expect(head()).toBe(4);
  goToDiagnostic(-1);
  expect(head()).toBe(14);
  goToDiagnostic(-1);
  expect(head()).toBe(4);
  // The cursor or the text moving takes the tooltip away.
  view.dispatch({ selection: EditorSelection.cursor(0) });
  expect(tip()).toBeUndefined();
  stepDiagnostic(view, -1);
  expect(tip()).toBe("Error: e (E2)Hint: h");
  view.dispatch({ effects: [] });
  expect(tip()).toBe("Error: e (E2)Hint: h");
  view.dispatch({ changes: { from: 0, insert: "x" } });
  expect(tip()).toBeUndefined();
  // In the focused editor first.
  view.focus();
  document.body.classList.remove("code-view");
  goToDiagnostic(1);
  expect(head()).toBe(5);
});

test("the editor shows them in its gutter and underlines, moved with the text typed", () => {
  const editor = editing("let a = 1;\nlet b;\n");
  const { view } = editor;
  const dots = () =>
    [...view.dom.querySelectorAll(".cm-diagnosticGutter .cm-diagnostic-dot")].map(
      (e) => (e as HTMLElement).title,
    );
  expect(dots()).toEqual([]);
  editor.showDiagnostics([item(4, 5, "warning", "unused", "6133"), item(11, 14, "error", "no")]);
  expect(dots()).toEqual(["Warning: unused (6133)", "Error: no"]);
  expect(view.contentDOM.querySelector(".cm-diagnostic-warning")?.textContent).toBe("a");
  expect(view.contentDOM.querySelector(".cm-diagnostic-error")?.textContent).toBe("let");
  // Their gutter sits right of the line numbers.
  const gutters = [...view.dom.querySelectorAll(".cm-gutter")].map((g) => g.className);
  expect(gutters.at(-1)).toContain("cm-diagnosticGutter");
  // Typed before them: they move with the text.
  view.dispatch({ changes: { from: 0, insert: "// x\n" } });
  expect(diagnosticsAt(view.state, 9).map((d) => d.message)).toEqual(["unused"]);
  expect(diagnosticsAt(view.state, 4)).toEqual([]);
  // At one place, the most serious first.
  editor.showDiagnostics([item(0, 4, "hint", "h"), item(2, 3, "error", "e")]);
  expect(diagnosticsAt(view.state, 2).map((d) => d.message)).toEqual(["e", "h"]);
  // Over them, a tooltip with each message, its severity a class; elsewhere none.
  const tip = tooltipAt(view, 2, 1);
  const dom = tip?.create(view).dom as HTMLElement;
  const rows = [...dom.querySelectorAll(".cm-diagnostic-message")];
  expect(rows.map((r) => [r.className, r.textContent])).toEqual([
    ["cm-diagnostic-message cm-diagnostic-error", "Error: e"],
    ["cm-diagnostic-message cm-diagnostic-hint", "Hint: h"],
  ]);
  expect(tip?.pos).toBe(2);
  expect(tooltipAt(view, 9, 1)).toBeNull();
  editor.showDiagnostics([]);
  expect(dots()).toEqual([]);
});

import { afterEach, expect, test } from "bun:test";
import type { CodeDiagnostic } from "../protocol";
import { toText } from "./buffer";
import { countText, diagnosticsAt, draw, said, tooltipAt } from "./diagnostics";
import { createEditor, type Editor } from "./editor";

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
    [0, "error", "w\ne (E1)"],
    [3, "info", "h\ni"],
  ]);
  expect(said(item(0, 1, "error", "m", "7"))).toBe("m (7)");
  expect(said(item(0, 1, "error", "m"))).toBe("m");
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
  expect(dots()).toEqual(["unused (6133)", "no"]);
  expect(view.contentDOM.querySelector(".cm-diagnostic-warning")?.textContent).toBe("a");
  expect(view.contentDOM.querySelector(".cm-diagnostic-error")?.textContent).toBe("let");
  // Their gutter sits right of the line numbers.
  const gutters = [...view.dom.querySelectorAll(".cm-gutter")].map((g) => g.className);
  expect(gutters.at(-1)).toContain("cm-diagnosticGutter");
  // Typed before them: they move with the text.
  view.dispatch({ changes: { from: 0, insert: "// x\n" } });
  expect(diagnosticsAt(view, 9).map((d) => d.message)).toEqual(["unused"]);
  expect(diagnosticsAt(view, 4)).toEqual([]);
  // At one place, the most serious first.
  editor.showDiagnostics([item(0, 4, "hint", "h"), item(2, 3, "error", "e")]);
  expect(diagnosticsAt(view, 2).map((d) => d.message)).toEqual(["e", "h"]);
  // Over them, a tooltip with each message, its severity a class; elsewhere none.
  const tip = tooltipAt(view, 2);
  const dom = tip?.create(view).dom as HTMLElement;
  const rows = [...dom.querySelectorAll(".cm-diagnostic-message")];
  expect(rows.map((r) => [r.className, r.textContent])).toEqual([
    ["cm-diagnostic-message cm-diagnostic-error", "e"],
    ["cm-diagnostic-message cm-diagnostic-hint", "h"],
  ]);
  expect(tip?.pos).toBe(2);
  expect(tooltipAt(view, 9)).toBeNull();
  editor.showDiagnostics([]);
  expect(dots()).toEqual([]);
});

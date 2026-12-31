import { afterEach, expect, spyOn, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { syntaxTree } from "@codemirror/language";
import { getChunks, getOriginalDoc } from "@codemirror/merge";
import { SearchQuery, setSearchQuery } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { apply } from "../reduce";
import { DEFAULT_SETTINGS, initialState, useHive } from "../store";
import { MOCK_GRAMMARS } from "../transport/mock";
import { mockThemes, ONE_DARK, ONE_LIGHT } from "../transport/mockThemes";
import { toText } from "./buffer";
import {
  createEditor,
  createViewer,
  type Editor,
  editorSearchKeymap,
  editorSpace,
  restoreView,
  revealAt,
  revealLine,
  selectedLines,
  snapshot,
  type Viewer,
} from "./editor";

let viewer: Viewer | null = null;
afterEach(() => {
  viewer?.destroy();
  viewer = null;
  document.body.innerHTML = "";
  // CodeMirror selects in the document: a selection left behind makes a later file's click
  // read as the end of a text selection.
  window.getSelection()?.removeAllRanges();
});

/** Scrolls `view` to `top` as the user does; the scroll it then keeps. */
const scroll = (view: Viewer["view"], top: number) => {
  view.scrollDOM.scrollTop = top;
  view.scrollDOM.dispatchEvent(new Event("scroll"));
  return snapshot(view).scroll;
};

const until = async (check: () => boolean) => {
  for (let i = 0; i < 200 && !check(); i++) await new Promise((r) => setTimeout(r, 5));
  expect(check()).toBe(true);
};

test("shows a file read-only, as a diff only when it has an original", () => {
  viewer = createViewer(document.body, "notes.unknown-extension");
  const { view } = viewer;
  expect(document.body.contains(view.dom)).toBe(true);

  viewer.show({ content: "a\nb\n", original: null });
  expect(view.state.doc.toString()).toBe("a\nb\n");
  expect(view.state.facet(EditorState.readOnly)).toBe(true);
  expect(view.dom.classList.contains("cm-merge-b")).toBe(false);

  const kept = scroll(view, 40);
  const sent = spyOn(view, "dispatch");
  viewer.show({ content: "a\nB\n", original: "a\nb\n" });
  expect(view.state.doc.toString()).toBe("a\nB\n");
  expect(getOriginalDoc(view.state).toString()).toBe("a\nb\n");
  // The same line goes back on top once the new text is measured.
  expect(sent).toHaveBeenCalledWith({ effects: kept });
  expect(snapshot(view).scroll).toBe(kept);
});

test("the text is named after its file, and a Viewer's said read-only (38.16)", () => {
  viewer = createViewer(document.body, "src/auth/session.rs");
  viewer.show({ content: "a\n", original: null });
  const said = (view: EditorView) =>
    ["aria-label", "aria-readonly"].map((name) => view.contentDOM.getAttribute(name));
  expect(said(viewer.view)).toEqual(["session.rs", "true"]);
  // A name given with the view wins (a command's output).
  viewer.destroy();
  viewer.view.destroy();
  const output = EditorView.contentAttributes.of({ "aria-label": "Output" });
  viewer = createViewer(document.body, "", undefined, output);
  viewer.show({ content: "a\n", original: null });
  expect(said(viewer.view)).toEqual(["Output", "true"]);

  const editor = createEditor(document.body, "README.md", toText("a\n"), {
    save() {},
    change() {},
    select() {},
  });
  expect(said(editor.view)).toEqual(["README.md", null]);
  editor.destroy();
  editor.view.destroy();
});

test("the editor is dark or light as the theme shown is, live (30.5)", () => {
  const light = { ...DEFAULT_SETTINGS.appearance, theme: "one-light" };
  viewer = createViewer(document.body, "notes.unknown-extension");
  viewer.show({ content: "a\n", original: null });
  const dark = () => viewer?.view.state.facet(EditorView.darkTheme);
  // Dark until the service sends a theme.
  expect(dark()).toBe(true);
  apply(mockThemes().theme(light));
  expect(dark()).toBe(false);
  // A new text keeps it.
  viewer.show({ content: "b\n", original: null });
  expect(dark()).toBe(false);
  // Another theme of the same appearance changes nothing.
  const sent = spyOn(viewer.view, "dispatch");
  apply(structuredClone(mockThemes().theme(light)));
  expect(sent).not.toHaveBeenCalled();
  apply(mockThemes().theme(DEFAULT_SETTINGS.appearance));
  expect(dark()).toBe(true);
  // Closed, it follows no more.
  viewer.destroy();
  viewer = null;
  apply(mockThemes().theme(light));
  useHive.setState(initialState, true);
});

test("highlights by the file name's language once it is loaded", async () => {
  viewer = createViewer(document.body, "src/auth/session.ts");
  const { view } = viewer;
  viewer.show({ content: "const a = 1;\n", original: null });
  await until(() => syntaxTree(view.state).length > 0);
  // A later answer keeps the language.
  viewer.show({ content: "let b = 2;\n", original: "const a = 1;\n" });
  expect(syntaxTree(view.state).topNode.name).toBe("Script");
});

test("a viewer closed before its language loads is left alone", async () => {
  const closed = createViewer(document.body, "a.rs");
  closed.show({ content: "fn main() {}\n", original: null });
  closed.destroy();
  viewer = createViewer(document.body, "b.rs");
  viewer.show({ content: "fn main() {}\n", original: null });
  const { view } = viewer;
  await until(() => syntaxTree(view.state).length > 0);
  expect(syntaxTree(closed.view.state).length).toBe(0);
});

test("a plugin's language follows the plugins' grammars: one that comes, changes or goes (31.2b)", async () => {
  const [dusk] = MOCK_GRAMMARS;
  if (!dusk) throw new Error("no mock grammar");
  const language = (view: EditorView) => view.state.languageDataAt("commentTokens", 0);
  viewer = createViewer(document.body, "schema.dusk");
  const { view } = viewer;
  viewer.show({ content: "let a = 1\n", original: null });
  expect(language(view)).toEqual([]);
  // Sent after the file opened: its language then.
  apply({ type: "plugin_grammars", grammars: [dusk] });
  await until(() => view.contentDOM.querySelector(".tok-keyword") !== null);
  expect(language(view)).toEqual([dusk.comment]);
  // Sent again unchanged: the same language, nothing loaded again.
  const sent = spyOn(view, "dispatch");
  apply({ type: "plugin_grammars", grammars: [{ ...dusk }] });
  expect(sent).not.toHaveBeenCalled();
  sent.mockRestore();
  // Changed twice before the first loads: the last one wins.
  const first = { ...dusk, comment: { line: "--" } };
  const last = { ...dusk, comment: { line: ";" } };
  apply({ type: "plugin_grammars", grammars: [first] });
  apply({ type: "plugin_grammars", grammars: [last] });
  await until(() => JSON.stringify(language(view)) === JSON.stringify([last.comment]));
  await new Promise((r) => setTimeout(r, 20));
  expect(language(view)).toEqual([last.comment]);
  // Gone (the plugin switched off): plain text.
  apply({ type: "plugin_grammars", grammars: [] });
  expect(language(view)).toEqual([]);
  // Another state, after: the language as it is now.
  viewer.show({ content: "let b\n", original: null });
  expect(language(view)).toEqual([]);
});

test("the selected lines: none when empty, a line ending the range only when entered", () => {
  const seen: unknown[] = [];
  viewer = createViewer(document.body, "a.txt", (lines) => seen.push(lines));
  const { view } = viewer;
  viewer.show({ content: "one\ntwo\nthree\n", original: "one\n" });
  expect(seen).toEqual([null]);
  // From inside line 1 to the start of line 3: lines 1-2.
  view.dispatch({ selection: { anchor: 1, head: 8 } });
  view.dispatch({ selection: { anchor: 9, head: 10 } });
  view.dispatch({ selection: { anchor: 5 } });
  expect(seen).toEqual([null, { from: 1, to: 2 }, { from: 3, to: 3 }, null]);
  expect(selectedLines(view.state)).toBeNull();
});

test("commented lines are marked, only those the text has, and kept across shows", () => {
  viewer = createViewer(document.body, "a.txt");
  const { view } = viewer;
  const marked = () =>
    [...view.contentDOM.querySelectorAll(".cm-line")].map((l) =>
      l.classList.contains("cm-commented") ? l.textContent : null,
    );
  // Marked before the first show: taken by it.
  viewer.mark([{ from: 2, to: 2 }]);
  viewer.show({ content: "one\ntwo\nthree\nfour", original: null });
  expect(marked()).toEqual([null, "two", null, null]);
  // Overlapping and out-of-range ranges: each line once, lines past the end ignored.
  viewer.mark([
    { from: 3, to: 9 },
    { from: 0, to: 1 },
    { from: 1, to: 1 },
  ]);
  expect(marked()).toEqual(["one", null, "three", "four"]);
  viewer.show({ content: "one\ntwo", original: null });
  expect(marked()).toEqual(["one", null]);
  viewer.mark([]);
  expect(marked()).toEqual([null, null]);
});

/** An editor on `content` that records what it tells its owner. */
function editing(content: string, path = "a.txt") {
  const heard = { changes: [] as string[], saves: 0, selections: [] as unknown[] };
  const editor = createEditor(document.body, path, toText(content), {
    change: (doc) => heard.changes.push(doc.toString()),
    save: () => heard.saves++,
    select: (lines) => heard.selections.push(lines),
  });
  editors.push(editor);
  return { editor, view: editor.view, heard };
}
const editors: Editor[] = [];
afterEach(() => {
  for (const editor of editors.splice(0)) editor.destroy();
});

test("the editor is editable text that reports edits, selections and Ctrl+S", () => {
  const { view, heard } = editing("one\r\ntwo\n");
  expect(view.state.facet(EditorState.readOnly)).toBe(false);
  // Split on "\n" only: the "\r" stays in the line.
  expect(view.state.doc.lines).toBe(3);
  view.dispatch({ changes: { from: 0, insert: "x" } });
  expect(heard.changes).toEqual(["xone\r\ntwo\n"]);
  view.dispatch({ selection: { anchor: 0, head: 8 } });
  expect(heard.selections).toEqual([{ from: 1, to: 2 }]);
  const key = new KeyboardEvent("keydown", { key: "s", ctrlKey: true });
  expect(runScopeHandlers(view, key, "editor")).toBe(true);
  expect(heard.saves).toBe(1);
  // Undo is there.
  const undo = new KeyboardEvent("keydown", { key: "z", ctrlKey: true });
  runScopeHandlers(view, undo, "editor");
  expect(view.state.doc.toString()).toBe("one\r\ntwo\n");
});

test("the editor's tooltips go within its own box, the part of it in the window (32.18)", () => {
  const { view } = editing("x");
  const page = document.documentElement;
  Object.defineProperty(page, "clientWidth", { value: 1000, configurable: true });
  Object.defineProperty(page, "clientHeight", { value: 700, configurable: true });
  view.dom.getBoundingClientRect = () =>
    DOMRect.fromRect({ x: 200, y: 40, width: 500, height: 600 });
  expect(editorSpace(view)).toEqual({ left: 200, top: 40, right: 700, bottom: 640 });
  // Past the window's edges: the window's.
  view.dom.getBoundingClientRect = () =>
    DOMRect.fromRect({ x: -10, y: -20, width: 1200, height: 900 });
  expect(editorSpace(view)).toEqual({ left: 0, top: 0, right: 1000, bottom: 700 });
  // The window's own sizes back.
  Reflect.deleteProperty(page, "clientWidth");
  Reflect.deleteProperty(page, "clientHeight");
});

test("Mod-f opens the search panel on top; next and previous select the matches (18.38)", () => {
  const { view } = editing("foo\nbar foo\nfoo\n");
  const press = (init: KeyboardEventInit, scope = "editor") =>
    runScopeHandlers(view, new KeyboardEvent("keydown", init), scope);
  expect(press({ key: "f", ctrlKey: true })).toBe(true);
  const panel = view.dom.querySelector(".cm-panels-top .cm-search");
  expect(panel).not.toBeNull();
  view.dispatch({ effects: setSearchQuery.of(new SearchQuery({ search: "foo" })) });
  // From the cursor at the start: the first "foo", then the next, then back.
  expect(press({ key: "g", ctrlKey: true })).toBe(true);
  expect(view.state.selection.main).toMatchObject({ from: 0, to: 3 });
  expect(press({ key: "F3" })).toBe(true);
  expect(view.state.selection.main).toMatchObject({ from: 8, to: 11 });
  expect(press({ key: "F3", shiftKey: true })).toBe(true);
  expect(view.state.selection.main).toMatchObject({ from: 0, to: 3 });
  // Esc in the panel's field closes it.
  expect(press({ key: "Escape" }, "search-panel")).toBe(true);
  expect(view.dom.querySelector(".cm-search")).toBeNull();
});

test("the editor's search keys leave Mod-Shift-l to the app's reference command (#35)", () => {
  expect(editorSearchKeymap.map((b) => b.key)).toContain("Mod-f");
  expect(editorSearchKeymap.map((b) => b.key)).not.toContain("Mod-Shift-l");
  const { view } = editing("foo foo\n");
  view.dispatch({ selection: { anchor: 0, head: 3 } });
  const key = new KeyboardEvent("keydown", { key: "L", ctrlKey: true, shiftKey: true });
  expect(runScopeHandlers(view, key, "editor")).toBe(false);
  expect(view.state.selection.ranges).toHaveLength(1);
});

test("the cursor's line and its number are highlighted, focused or not", () => {
  const { view } = editing("one\ntwo\nthree\n");
  const active = () =>
    [...view.dom.querySelectorAll(".cm-activeLine")].map((line) => line.textContent);
  const numbers = () =>
    [...view.dom.querySelectorAll(".cm-lineNumbers .cm-activeLineGutter")].map(
      (n) => n.textContent,
    );
  expect(view.hasFocus).toBe(false);
  expect(active()).toEqual(["one"]);
  expect(numbers()).toEqual(["1"]);
  view.dispatch({ selection: { anchor: 5 } });
  expect(active()).toEqual(["two"]);
  expect(numbers()).toEqual(["2"]);
  // A selection: the line its head (the cursor) is on.
  view.dispatch({ selection: { anchor: 1, head: 9 } });
  expect(active()).toEqual(["three"]);
  expect(numbers()).toEqual(["3"]);
});

test("a reload swaps the text, keeping scroll and a clamped selection", () => {
  const { editor, view, heard } = editing("0123456789\n");
  const doc = view.state.doc;
  editor.load(doc);
  expect(view.state.doc).toBe(doc); // Its own text: nothing to do.
  view.dispatch({ selection: { anchor: 2, head: 9 } });
  const kept = scroll(view, 30);
  const sent = spyOn(view, "dispatch");
  heard.selections.length = 0;
  editor.load(toText("abcde"));
  expect(view.state.doc.toString()).toBe("abcde");
  expect([view.state.selection.main.anchor, view.state.selection.main.head]).toEqual([2, 5]);
  // Fewer lines: CodeMirror keeps the nearest position it has.
  expect(sent).toHaveBeenCalledWith({ effects: kept });
  sent.mockRestore();
  expect(heard.selections).toEqual([{ from: 1, to: 1 }]);
  expect(heard.changes).toEqual([]); // A reload is not an edit.
  // Still editable, with its keys.
  view.dispatch({ changes: { from: 0, insert: "!" } });
  expect(heard.changes).toEqual(["!abcde"]);
});

test("compare shows the text against the disk's, read-only, until editing again", () => {
  const { editor, view } = editing("mine\n");
  editor.compare("disk\n");
  expect(view.state.facet(EditorState.readOnly)).toBe(true);
  expect(getOriginalDoc(view.state).toString()).toBe("disk\n");
  expect(view.dom.classList.contains("cm-merge-b")).toBe(true);
  editor.compare(null);
  expect(view.state.facet(EditorState.readOnly)).toBe(false);
  expect(view.dom.classList.contains("cm-merge-b")).toBe(false);
});

test("each small change of a long file is a change of its own, in the diff and against the disk (37.21)", () => {
  const changes = (view: Viewer["view"]) => getChunks(view.state)?.chunks.map((c) => c.changes);
  for (const [lines, edits] of [
    [1500, 15],
    [20_000, 100],
  ] as const) {
    const before = Array.from({ length: lines }, (_, i) => `const value${i} = compute(${i});`);
    const after = before.map((line, i) =>
      i % (lines / edits) === 7 ? line.replace("compute", "computed") : line,
    );
    const [original, content] = [`${before.join("\n")}\n`, `${after.join("\n")}\n`];
    viewer = createViewer(document.body, "notes.txt");
    viewer.show({ content, original });
    expect(changes(viewer.view)).toHaveLength(edits);
    viewer.destroy();
    viewer = null;

    const { editor } = editing(content);
    editor.compare(original);
    expect(changes(editor.view)).toHaveLength(edits);
  }
});

test("the editor highlights by the file name's language", async () => {
  const { view } = editing("const a = 1;\n", "src/a.ts");
  await until(() => syntaxTree(view.state).length > 0);
  expect(syntaxTree(view.state).topNode.name).toBe("Script");
});

test("a line is revealed selected, clamped to the text", () => {
  viewer = createViewer(document.body, "a.txt");
  viewer.show({ content: "one\ntwo\nthree", original: null });
  const { view } = viewer;
  const selected = () =>
    view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to);
  revealLine(view, 2);
  expect(selected()).toBe("two");
  revealLine(view, 99);
  expect(selected()).toBe("three");
  revealLine(view, 0);
  expect(selected()).toBe("one");
});

test("an offset is revealed as the cursor there, clamped to the text (30.4c)", () => {
  viewer = createViewer(document.body, "a.txt");
  viewer.show({ content: "one\ntwo", original: null });
  const { view } = viewer;
  revealAt(view, 5);
  expect(view.state.selection.main.head).toBe(5);
  expect(view.state.selection.main.empty).toBe(true);
  revealAt(view, 99);
  expect(view.state.selection.main.head).toBe(7);
});

test("a view's scroll is the line at its top at its last scroll, kept when hidden or put back", () => {
  const long = Array.from({ length: 300 }, (_, i) => `line ${i + 1}`).join("\n");
  const { view } = editing(long);
  const kept = scroll(view, 3000);
  const top = (kept.value as { range: { head: number } }).range.head;
  expect(view.state.doc.lineAt(top).number).toBeGreaterThan(1);
  // Hidden or detached, the scroller reads 0 without a scroll event: the last one stays.
  view.scrollDOM.scrollTop = 0;
  expect(snapshot(view).scroll).toBe(kept);
  // Put back into a new view: sent to CodeMirror, and kept until the user scrolls it.
  const other = editing(long).view;
  const sent = spyOn(other, "dispatch");
  restoreView(other, snapshot(view));
  expect(sent).toHaveBeenCalledWith({ effects: kept });
  expect(snapshot(other).scroll).toBe(kept);
  expect(scroll(other, 0)).not.toBe(kept);
});

/** The CSS rules in the document that style `view` and mention `selector`, in order. */
function rulesFor(view: { dom: HTMLElement }, selector: string) {
  const sheets = [...document.adoptedStyleSheets, ...document.styleSheets];
  const scopes = [...view.dom.classList].map((c) => `.${c}`);
  return sheets
    .flatMap((sheet) => [...sheet.cssRules].map((rule) => rule.cssText))
    .filter((rule) => rule.includes(selector) && scopes.some((s) => rule.includes(s)));
}

test("the selection is painted with the theme's token, in the editor and the viewer (15.1)", () => {
  const { view } = editing("one\ntwo\n");
  viewer = createViewer(document.body, "a.txt");
  viewer.show({ content: "one\n", original: null });
  for (const v of [view, viewer.view]) {
    const rules = rulesFor(v, "cm-selectionBackground");
    const fixed = rules.findIndex((r) => /background(-color)?: ?#/.test(r));
    const ours = rules.findIndex((r) => r.includes("var(--editor-selection)"));
    // CodeMirror's base theme's fixed colour stays loaded; ours, on its selectors, comes after it.
    expect(fixed).toBeGreaterThanOrEqual(0);
    expect(ours).toBeGreaterThan(fixed);
    expect(rules[ours]).toContain("::selection");
  }
});

test("a new or a deleted file's lines carry one colour, a changed file's words their own (35.1)", () => {
  viewer = createViewer(document.body, "a.txt");
  const marks = () => [
    viewer?.view.dom.querySelectorAll(".cm-changedLine, .cm-deletedLine").length,
    viewer?.view.dom.querySelectorAll(".cm-changedText, .cm-deletedText").length,
  ];
  viewer.show({ content: "one\ntwo\n", original: "" });
  expect(marks()).toEqual([expect.any(Number), 0]);
  expect(marks()[0]).toBeGreaterThanOrEqual(2);
  viewer.show({ content: "", original: "one\ntwo\n" });
  expect(marks()[0]).toBeGreaterThanOrEqual(2);
  expect(marks()[1]).toBe(0);
  viewer.show({ content: "one three\n", original: "one two\n" });
  expect(marks()).toEqual([2, 2]);
});

test("the editor's theme has no fixed colour or size: every one is a theme token (30.5a)", () => {
  const { view } = editing("one\n");
  const ours = rulesFor(view, "var(--").filter((r) => r.includes("var(--syn-plain)"));
  expect(ours.length).toBe(1);
  // Every rule of the theme (the one that starts with its scope class), cursor and diff included.
  const scope = /^\.(\S+) /.exec(ours[0] ?? "")?.[1] ?? "none";
  const theme = rulesFor(view, `.${scope}`).filter((r) => r.startsWith(`.${scope}`));
  const css = theme.join("\n");
  expect(css).not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(/i);
  expect(css).not.toMatch(/(?<![\w-])(?!0px|3px|32px)\d+px/);
  for (const token of [
    "--fs-code",
    "--lh-code",
    "--space-2",
    "--diff-hunk",
    "--diff-hunk-text",
    "--diff-added-line",
    "--diff-removed",
  ]) {
    expect(css).toContain(`var(${token})`);
  }
  expect(theme.find((r) => r.includes(".cm-cursor"))).toContain("var(--accent)");
});

test("a comment on an added, removed or moved line takes the diff's own ink, elsewhere the theme's (39.14)", async () => {
  viewer = createViewer(document.body, "src/a.ts");
  const { view } = viewer;
  // Its language loaded, as the lines removed are coloured with it when they are drawn.
  viewer.show({ content: "// one\n", original: null });
  await until(() => view.contentDOM.querySelector(".tok-comment") !== null);
  viewer.show({ content: "a(); // new\nb(); // same\n", original: "a(); // old\nb(); // same\n" });
  const rule = rulesFor(view, "var(--diff-comment)");
  expect(rule).toHaveLength(1);
  const selector = rule[0]?.split(" {")[0] ?? "";
  const inked = [...document.querySelectorAll(selector)].map((el) => el.textContent);
  expect(inked.join("")).toBe("// old// new");
});

test("the editor and the viewer paint code with `tok-*` classes and the theme's plain text (30.5a)", async () => {
  const { view } = editing("const a = 1;\n", "src/a.ts");
  viewer = createViewer(document.body, "src/b.ts");
  viewer.show({ content: "const b = 2;\n", original: null });
  for (const v of [view, viewer.view]) {
    await until(() => v.contentDOM.querySelector(".tok-keyword") !== null);
    expect(v.contentDOM.querySelector(".tok-keyword")?.textContent).toBe("const");
    expect(v.contentDOM.querySelector(".tok-type")?.textContent).toMatch(/[12]/);
    // No fixed text colour (oneDark's #abb2bf is gone): the theme's plain.
    const rules = rulesFor(v, "color");
    expect(rules.some((r) => /^\.\S+ \{ color: #/i.test(r))).toBe(false);
    expect(rules.some((r) => /^\.\S+ \{ height: 100%;.* color: var\(--syn-plain\);/.test(r))).toBe(
      true,
    );
  }
});

/** The classes of the span of `view` reading `text`, if any. */
const classesOf = (view: { contentDOM: HTMLElement }, text: string) =>
  [...view.contentDOM.querySelectorAll("span")].find((s) => s.textContent === text)?.className ??
  null;

test("YAML's plain values are painted as strings, in a YAML file and a Markdown fence (30.1)", async () => {
  const { view } = editing("runs-on: ubuntu-latest\n", ".github/workflows/ci.yml");
  await until(() => classesOf(view, "ubuntu-latest") !== null);
  expect(classesOf(view, "ubuntu-latest")).toBe("tok-string");
  viewer = createViewer(document.body, "README.md");
  viewer.show({ content: "# Notes\n\nplain prose\n\n```yaml\nmode: fast\n```\n", original: null });
  const shown = viewer.view;
  await until(() => classesOf(shown, "fast") !== null);
  expect(classesOf(shown, "fast")).toBe("tok-string");
  // Markdown's prose is `content` too, but not YAML's: it stays plain.
  expect(classesOf(shown, "plain prose")).toBeNull();
});

// The tokens in both themes: One Dark's editor colours, and Atom One Light's darkened to pass AA
// on Hive's background (30.5b, Q10), as the service resolves the built-ins.
test("the built-ins give the code's tokens One Dark's and One Light's colours (28.25, 30.5)", () => {
  const css = readFileSync(join(import.meta.dir, "..", "styles.css"), "utf8");
  const expected = {
    "--syn-keyword": ["#c678dd", "#a626a4"],
    "--syn-name": ["#e06c75", "#cf2d1f"],
    "--syn-function": ["#61afef", "#2162f0"],
    "--syn-constant": ["#d19a66", "#a05a00"],
    "--syn-type": ["#e5c07b", "#856800"],
    "--syn-operator": ["#56b6c2", "#0174a5"],
    "--syn-string": ["#98c379", "#3c7a3c"],
    "--syn-plain": ["#abb2bf", "#383a42"],
    // The editor's comments are the Markdown preview's now: Zed's, italic (30.5a, Q6).
    "--syn-comment": ["#7f848e", "#6c6d75"],
    "--syn-comment-style": ["italic", "italic"],
    "--syn-keyword-style": ["normal", "normal"],
    "--syn-keyword-weight": ["normal", "normal"],
    "--syn-invalid": ["#ffffff", "#383a42"],
  };
  for (const [token, [dark, light]] of Object.entries(expected)) {
    const found = { token, dark: ONE_DARK.vars[token], light: ONE_LIGHT.vars[token] };
    expect(found).toEqual({ token, dark, light });
  }
  // Each group's class takes its style and weight, then (after them, so markup's bold and italic
  // win over a group's "normal") its colour, the colours in One Dark's rule order.
  const at = (text: string) => css.indexOf(text);
  for (const group of ["keyword", "comment", "string", "invalid"]) {
    const shape = `.tok-${group} {\n  font-style: var(--syn-${group}-style);\n  font-weight: var(--syn-${group}-weight);`;
    const color = `.tok-${group} {\n  color: var(--syn-${group});`;
    expect(at(shape)).toBeGreaterThan(0);
    expect(at(color)).toBeGreaterThan(at(shape));
    expect(at(color)).toBeGreaterThan(at(".tok-invalid {\n  font-style"));
  }
  // A heading's mark is a string too: the string's colour wins, the heading's bold stays.
  expect(at(".tok-string {\n  color")).toBeGreaterThan(at(".tok-heading {"));
});

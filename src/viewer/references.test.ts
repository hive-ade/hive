import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { onMessage } from "../connect";
import type { References } from "../protocol";
import { hostView, initialState, switchedHost, useHive } from "../store";
import { transport } from "../transport";
import { isMac } from "../window";
import { startEdit, toText } from "./buffer";
import { openAt } from "./openAt";
import { ask, atCursor, type CodeFile, definitionClick, navigation } from "./references";

let view: EditorView | null = null;
beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  mock.restore();
  view?.destroy();
  view = null;
  document.body.innerHTML = "";
  useHive.setState(initialState, true);
});

const file: CodeFile = { worktree: "/w", path: "a.ts", on: null, seq: () => 3 };

/** An editor of `doc` asking about `file` (`on` its host), inside a shown file view. */
function editor(doc: string, on: string | null = null) {
  const parent = document.createElement("div");
  parent.className = "code-view";
  document.body.appendChild(parent);
  const extensions = [navigation({ ...file, on })];
  view = new EditorView({ parent, state: EditorState.create({ doc, extensions }) });
  return view;
}

/** Every query asked of the service (the answers are the test's to send). */
function asking() {
  const refs = spyOn(transport, "findReferences").mockImplementation(async () => {});
  const defs = spyOn(transport, "findDefinition").mockImplementation(async () => {});
  const cancels = spyOn(transport, "cancelQuery").mockImplementation(async () => {});
  return { refs: refs.mock.calls, defs: defs.mock.calls, cancels: cancels.mock.calls };
}

const idOf = (calls: unknown[][]) => calls.at(-1)?.[0] as number;

const answer = (id: number, more: Partial<References> = {}) =>
  onMessage({
    type: "references",
    id,
    symbol: "total",
    files: [{ path: "b.ts", matches: [{ line: 4, character: 2, length: 5, text: "  total" }] }],
    source: "server",
    truncated: false,
    error: null,
    ...more,
  });

const defined = (id: number, locations: unknown[], host?: string) =>
  onMessage({ type: "definition", id, locations, ...(host ? { host } : {}) } as never);

test("references: the word asked about, the view searching, then the server's files", () => {
  const v = editor("let total = total + 1;");
  const { refs } = asking();
  expect(ask(v, 5, "references")).toBe(true);
  expect(refs).toEqual([[idOf(refs), "/w", "a.ts", 3, 5, "total", null]]);
  const s = useHive.getState();
  expect([s.panelView, s.rightPanel]).toEqual(["references", "files"]);
  const searching = { worktree: "/w", symbol: "total", kind: "references" as const };
  expect(s.references).toEqual({ ...searching, truncated: false, files: null, error: null });
  answer(idOf(refs));
  expect(useHive.getState().references?.files?.[0]?.path).toBe("b.ts");
  // Without a server: the worktree's text matches, said so.
  ask(v, 0, "references");
  expect(refs.at(-1)?.[5]).toBe("let");
  answer(idOf(refs), { source: "text", symbol: "let", files: [], truncated: true });
  expect(useHive.getState().references).toMatchObject({ kind: "text", truncated: true });
});

const show = (host: string | null) =>
  useHive.setState((s) => ({
    links: { "gpu-box": { state: "connected", since: 0 } },
    ...switchedHost(s, host),
  }));

test("only the answer waited for is taken: its id, kind and host", () => {
  const v = editor("let total = 1;", "gpu-box");
  const { refs, cancels } = asking();
  show("gpu-box");
  ask(v, 5, "references");
  const first = idOf(refs);
  // A newer one cancels it, on its host.
  ask(v, 5, "references");
  expect(cancels).toEqual([[first, "gpu-box"]]);
  const id = idOf(refs);
  for (const stale of [first, id + 100]) answer(stale, { host: "gpu-box" } as never);
  answer(id);
  defined(id, [{ path: "x.ts", line: 0, character: 0, external: false }], "gpu-box");
  expect(useHive.getState().references?.files).toBeNull();
  answer(id, { host: "gpu-box" } as never);
  expect(useHive.getState().references?.files).toHaveLength(1);
});

test("an answer while another host shows is there when its host shows again", () => {
  const v = editor("let total = 1;", "gpu-box");
  const { refs } = asking();
  show("gpu-box");
  ask(v, 5, "references");
  show(null);
  expect(useHive.getState().references).toBeNull();
  answer(idOf(refs), { host: "gpu-box" } as never);
  expect(useHive.getState().references).toBeNull();
  show("gpu-box");
  expect(useHive.getState().references?.files).toHaveLength(1);
});

test("a definition never cancels the search; a search replaced leaves its view as it was", () => {
  const v = editor("let total = 1;");
  const { refs, defs, cancels } = asking();
  useHive.setState({ links: { "gpu-box": { state: "connected", since: 0 } } });
  // Whatever an earlier test left waiting goes first.
  ask(v, 5, "references");
  answer(idOf(refs));
  ask(v, 5, "definition");
  defined(idOf(defs), []);
  const start = cancels.length;
  ask(v, 5, "references");
  ask(v, 5, "definition");
  expect(cancels.length - start).toBe(0);
  answer(idOf(refs));
  expect(useHive.getState().references?.files).toHaveLength(1);
  // Replaced from another host's file: this host's view goes back to its last list, never left
  // searching.
  ask(v, 5, "references");
  expect(useHive.getState().references?.files).toBeNull();
  const there = editor("let total = 1;", "gpu-box");
  ask(there, 5, "references");
  expect(cancels.slice(start)).toEqual([[idOf(refs) - 1, null]]);
  expect(useHive.getState().references?.files).toHaveLength(1);
  expect(hostView(useHive.getState(), "gpu-box").references?.files).toBeNull();
  // A first search replaced leaves no view at all, as before it.
  useHive.setState({ references: null });
  ask(v, 5, "references");
  ask(there, 5, "references");
  expect(useHive.getState().references).toBeNull();
});

test("a definition opens at its line: in the worktree as text to edit, outside it read-only", () => {
  const v = editor("total();");
  const { defs } = asking();
  ask(v, 2, "definition");
  expect(defs).toEqual([[idOf(defs), "/w", "a.ts", 3, 2, null]]);
  defined(idOf(defs), [{ path: "src/b.ts", line: 9, character: 4, external: false }]);
  let s = useHive.getState();
  expect([s.openFile, s.editing]).toEqual([{ worktree: "/w", path: "src/b.ts" }, true]);
  expect(s.gotoLine).toEqual({ worktree: "/w", path: "src/b.ts", line: 10 });
  // Several: the first opens, all are listed by file, the first too (to go back to it).
  ask(v, 2, "definition");
  const lib = "/usr/lib/lib.d.ts";
  const place = (line: number, character: number) => ({ line, character, length: 0, text: "" });
  defined(idOf(defs), [
    { path: lib, line: 2, character: 3, external: true },
    { path: "src/c.ts", line: 0, character: 1, external: false },
    { path: lib, line: 7, character: 0, external: true },
    { path: lib, line: 2, character: 3, external: true },
  ]);
  s = useHive.getState();
  expect([s.openFile?.path, s.editing]).toEqual([lib, false]);
  expect(s.references).toEqual({
    worktree: "/w",
    symbol: "total",
    kind: "definitions",
    files: [
      { path: lib, external: true, matches: [place(2, 3), place(7, 0)] },
      { path: "src/c.ts", external: false, matches: [place(0, 1)] },
    ],
    truncated: false,
    error: null,
  });
  expect(s.panelView).toBe("references");
  // None: why, as the file's server stands.
  const none = (state: string | null) => {
    const codeFiles = { "/w\na.ts": "typescript" };
    const status = { language: "typescript", state } as never;
    useHive.setState({ codeFiles, codeStatus: state ? { "/w\ntypescript": status } : {} });
    ask(v, 2, "definition");
    defined(idOf(defs), []);
    return useHive.getState().notices.at(-1)?.text;
  };
  expect(none("ready")).toBe("No definition found for “total”");
  expect(none("indexing")).toBe("The language server is starting: no definition of “total” yet");
  expect(none("starting")).toBe("The language server is starting: no definition of “total” yet");
  expect(none("not_trusted")).toBe("No language server to find the definition of “total”");
  expect(none(null)).toBe("No language server to find the definition of “total”");
  // On a host no longer shown: nothing opens.
  ask(v, 2, "definition");
  useHive.setState({ host: "gpu-box" });
  defined(idOf(defs), [{ path: "src/d.ts", line: 0, character: 0, external: false }]);
  expect(useHive.getState().openFile?.path).toBe(lib);
});

test("a file outside the worktree never gets an edit buffer (Q5)", () => {
  const text = { worktree: "/w", path: "/lib/a.d.ts", content: "x", base: null, version: null };
  const read = { ...text, binary: false, too_large: false, error: null };
  expect(startEdit({ ...read, external: true })).toBeNull();
  expect(startEdit(read)).not.toBeNull();
});

test("a buffer with unsaved edits keeps its mode when a result opens", () => {
  const read = { worktree: "/w", path: "a.ts", content: "x", base: null, version: "v" };
  const edit = startEdit({ ...read, binary: false, too_large: false, error: null });
  const dirty = edit && { ...edit, doc: toText("changed") };
  useHive.setState({ openFile: { worktree: "/w", path: "a.ts" }, editing: true, edit: dirty });
  spyOn(transport, "openFile").mockImplementation(async () => {});
  openAt("/w", "a.ts", 0, true);
  expect(useHive.getState().editing).toBe(true);
});

test("nothing is asked without a word, of an editor that is not a file's, or by a teammate", () => {
  const v = editor("  ");
  const { refs, defs } = asking();
  expect(ask(v, 1, "references")).toBe(false);
  const bare = new EditorView({ state: EditorState.create({ doc: "word" }) });
  expect(ask(bare, 1, "definition")).toBe(false);
  bare.destroy();
  const host = "alice@gpu";
  const you = { name: "bob", display: "Bob", role: "collaborator" } as const;
  useHive.setState({
    host,
    links: { [host]: { state: "connected", since: 0, owner: "alice", you } },
  });
  const theirs = editor("word", host);
  expect(ask(theirs, 1, "definition")).toBe(true);
  expect([refs, defs]).toEqual([[], []]);
  expect(useHive.getState().notices.at(-1)?.text).toBe(
    "References and definitions come from the owner's language servers",
  );
  // Their ⌘-click stays CodeMirror's own, with no toast; an editor not a file's too.
  useHive.setState({ notices: [] });
  spyOn(theirs, "posAtCoords").mockReturnValue(1);
  const held = isMac() ? { metaKey: true } : { ctrlKey: true };
  const click = new MouseEvent("mousedown", { cancelable: true, button: 0, ...held });
  expect([definitionClick(click, theirs), click.defaultPrevented]).toEqual([false, false]);
  expect(definitionClick(click, new EditorView({ state: EditorState.create({ doc: "w" }) }))).toBe(
    false,
  );
  expect([useHive.getState().notices, defs]).toEqual([[], []]);
});

test("a query that cannot go says why: in the view, or for a definition as a toast", async () => {
  const v = editor("word");
  spyOn(transport, "findReferences").mockImplementation(async () => {
    throw "the hive link is down";
  });
  spyOn(transport, "findDefinition").mockImplementation(async () => {
    throw "the hive link is down";
  });
  ask(v, 1, "references");
  await Promise.resolve();
  await Promise.resolve();
  expect(useHive.getState().references).toMatchObject({
    files: [],
    error: "Cannot ask for the references: the hive link is down",
  });
  ask(v, 1, "definition");
  await Promise.resolve();
  await Promise.resolve();
  expect(useHive.getState().notices.at(-1)).toMatchObject({
    kind: "error",
    text: "Cannot ask for the definition: the hive link is down",
  });
});

test("⌘-click (Ctrl+click off macOS) on a word goes to its definition instead of a cursor", () => {
  const v = editor("call (arg)");
  const { defs } = asking();
  const at = spyOn(v, "posAtCoords").mockReturnValue(7);
  const click = (more: MouseEventInit) => {
    const event = new MouseEvent("mousedown", { cancelable: true, ...more });
    return [definitionClick(event, v), event.defaultPrevented];
  };
  const held = isMac() ? { metaKey: true } : { ctrlKey: true };
  const other = isMac() ? { ctrlKey: true } : { metaKey: true };
  for (const plain of [{}, other, { ...held, shiftKey: true }, { ...held, altKey: true }])
    expect(click({ button: 0, ...plain })).toEqual([false, false]);
  expect(click({ button: 2, ...held })).toEqual([false, false]);
  expect(defs).toEqual([]);
  expect(click({ button: 0, ...held })).toEqual([true, true]);
  expect(defs).toEqual([[idOf(defs), "/w", "a.ts", 3, 7, null]]);
  // Off the text, or on no word: CodeMirror's own click.
  at.mockReturnValue(null as never);
  expect(click({ button: 0, ...held })).toEqual([false, false]);
  at.mockReturnValue(5);
  expect(click({ button: 0, ...held })).toEqual([false, false]);
  // The editor runs it on a mouse down.
  at.mockReturnValue(7);
  v.contentDOM.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0, ...held }));
  expect(defs).toHaveLength(2);
});

test("the keymap's commands ask at the shown editor's cursor", () => {
  const v = editor("one two");
  const { refs, defs } = asking();
  v.dispatch({ selection: { anchor: 5 } });
  atCursor("references");
  atCursor("definition");
  expect([refs.at(-1)?.[4], refs.at(-1)?.[5], defs.at(-1)?.[4]]).toEqual([5, "two", 5]);
  document.body.innerHTML = "";
  view?.destroy();
  view = null;
  atCursor("definition");
  expect(defs).toHaveLength(1);
});

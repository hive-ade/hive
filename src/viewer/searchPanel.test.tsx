import { afterEach, expect, spyOn, test } from "bun:test";
import {
  getSearchQuery,
  openSearchPanel,
  SearchQuery,
  search,
  searchPanelOpen,
} from "@codemirror/search";
import { Compartment, EditorState, type Extension } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { act, fireEvent, screen } from "@testing-library/react";
import { asMac } from "../../test/mac";
import { editorSearchKeymap } from "./editor";
import { COUNT_LIMIT, createSearchPanel, findMatches, findStatus } from "./searchPanel";

let view: EditorView | null = null;
afterEach(async () => {
  // The panel's React root unmounts on a microtask.
  await act(async () => {
    view?.destroy();
    await Promise.resolve();
  });
  view = null;
  document.body.innerHTML = "";
});

/** A view of `doc` with the find bar open (as ⌘F opens it), the cursor at the start. */
function opened(doc: string, readOnly = false, extra: Extension = []) {
  view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc,
      extensions: [
        keymap.of(editorSearchKeymap),
        search({ top: true, createPanel: createSearchPanel }),
        EditorState.readOnly.of(readOnly),
        extra,
      ],
    }),
  });
  act(() => {
    openSearchPanel(view as EditorView);
  });
  return view;
}

const field = (name: string) => screen.getByRole("textbox", { name }) as HTMLInputElement;
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
const type = (name: string, text: string) =>
  act(() => fireEvent.change(field(name), { target: { value: text } }));
const click = (name: string) => act(() => fireEvent.click(button(name)));
const key = (name: string, init: KeyboardEventInit) =>
  act(() => fireEvent.keyDown(field(name), init));
const selected = (v: EditorView) => {
  const { from, to } = v.state.selection.main;
  return [from, to];
};

test("the bar: a find field with its toggles, arrows, close, and a replace row", () => {
  const v = opened("foo\n");
  const bar = screen.getByRole("search", { name: "Find in the file" });
  // CodeMirror's panel class (the editor's own styles and its focus lookup) and ours.
  expect([...bar.classList]).toEqual(["cm-search", "find-bar", "cm-panel"]);
  expect(bar.parentElement?.classList.contains("cm-panels-top")).toBe(true);
  // The find field has the keyboard, marked as the panel's main field.
  expect(document.activeElement).toBe(field("Find"));
  expect(field("Find").getAttribute("main-field")).toBe("true");
  const labels = [...bar.querySelectorAll("input, button")].map(
    (e) => e.getAttribute("aria-label") ?? e.textContent,
  );
  expect(labels).toEqual([
    "Find",
    "Match case",
    "Use regular expression",
    "Match whole word",
    "Previous match",
    "Next match",
    "Close search",
    "Replace",
    "Replace",
    "Replace all",
  ]);
  expect([...bar.querySelectorAll(".find-toggle")].map((b) => b.textContent)).toEqual([
    "Aa",
    ".*",
    "ab",
  ]);
  // Tooltips name each control and its key; every icon is decoration only.
  expect(button("Previous match").title).toBe("Previous match (Shift+Enter)");
  expect(button("Next match").title).toBe("Next match (Enter)");
  expect(button("Close search").title).toBe("Close (Esc)");
  expect(button("Match case").title).toBe("Match case");
  expect(button("Replace").title).toBe("Replace the current match (Enter)");
  expect(button("Replace all").title).toBe("Replace every match");
  for (const svg of bar.querySelectorAll("svg"))
    expect(svg.getAttribute("aria-hidden")).toBe("true");
  // Plain buttons, not submit buttons: each one reachable by Tab.
  for (const b of bar.querySelectorAll("button")) expect(b.type).toBe("button");
  expect(searchPanelOpen(v.state)).toBe(true);
});

test("the tooltips use the Mac's key glyphs on macOS", () => {
  asMac();
  opened("foo\n");
  expect(button("Previous match").title).toBe("Previous match (⇧↩)");
  expect(button("Next match").title).toBe("Next match (↩)");
  expect(button("Close search").title).toBe("Close (esc)");
});

test("typing sets the query; the toggles set its options, pressed while on", () => {
  const v = opened("foo\n");
  type("Find", "fo+");
  expect(getSearchQuery(v.state).search).toBe("fo+");
  for (const [name, option] of [
    ["Match case", "caseSensitive"],
    ["Use regular expression", "regexp"],
    ["Match whole word", "wholeWord"],
  ] as const) {
    expect(button(name).getAttribute("aria-pressed")).toBe("false");
    click(name);
    expect(getSearchQuery(v.state)[option]).toBe(true);
    expect(button(name).getAttribute("aria-pressed")).toBe("true");
  }
  // Each toggle kept the others and the text.
  expect(getSearchQuery(v.state)).toMatchObject({
    search: "fo+",
    caseSensitive: true,
    regexp: true,
    wholeWord: true,
  });
  click("Match case");
  expect(getSearchQuery(v.state).caseSensitive).toBe(false);
  expect(button("Match case").getAttribute("aria-pressed")).toBe("false");
});

test("a regexp that does not compile marks the field and says so (24.12)", () => {
  opened("foo\n");
  const status = () => document.querySelector(".find-status")?.textContent ?? null;
  type("Find", "fo(");
  // Plain text: "(" is only a character, matched nowhere.
  expect([field("Find").getAttribute("aria-invalid"), status()]).toEqual(["false", "No results"]);
  click("Use regular expression");
  expect(field("Find").getAttribute("aria-invalid")).toBe("true");
  expect(status()).toBe("Invalid regular expression");
  type("Find", "fo+");
  expect([field("Find").getAttribute("aria-invalid"), status()]).toEqual(["false", "1 match"]);
});

test("a query set elsewhere shows in the bar", () => {
  const v = opened("foo bar\n");
  // ⌘F again with "bar" selected takes it as the query, as CodeMirror's panel does.
  act(() => v.dispatch({ selection: { anchor: 4, head: 7 } }));
  act(() => {
    field("Find").blur();
    openSearchPanel(v);
  });
  expect(field("Find").value).toBe("bar");
  expect(document.activeElement).toBe(field("Find"));
});

test("next and previous run CodeMirror's commands, by button and by key", () => {
  const v = opened("foo\nbar foo\nfoo\n");
  type("Find", "foo");
  click("Next match");
  expect(selected(v)).toEqual([0, 3]);
  click("Next match");
  expect(selected(v)).toEqual([8, 11]);
  click("Previous match");
  expect(selected(v)).toEqual([0, 3]);
  key("Find", { key: "Enter" });
  expect(selected(v)).toEqual([8, 11]);
  key("Find", { key: "Enter", shiftKey: true });
  expect(selected(v)).toEqual([0, 3]);
  // The editor's search keys still work in the bar: ⌘G (Ctrl+G) and F3.
  key("Find", { key: "g", ctrlKey: true });
  expect(selected(v)).toEqual([8, 11]);
  // Enter while composing (an IME) is the composition's.
  key("Find", { key: "Enter", isComposing: true });
  expect(selected(v)).toEqual([8, 11]);
  // Another key in the field is just typing.
  key("Find", { key: "a" });
  expect(selected(v)).toEqual([8, 11]);
});

test("the bar counts the matches and says which one is selected (35.1)", () => {
  const v = opened("foo\nbar foo\nfoo\n");
  const status = () => document.querySelector(".find-status")?.textContent ?? null;
  expect(status()).toBeNull();
  type("Find", "foo");
  expect(status()).toBe("3 matches");
  click("Next match");
  expect(status()).toBe("1 of 3");
  click("Next match");
  expect(status()).toBe("2 of 3");
  // The text changed: the count follows it.
  act(() => v.dispatch({ changes: { from: 0, insert: "foo " } }));
  expect(status()).toBe("3 of 4");
  type("Find", "nothing like it");
  expect(status()).toBe("No results");
});

test("the count: one match, a cap, nothing for an empty or invalid query", () => {
  const state = (doc: string) => EditorState.create({ doc });
  const q = (search: string, regexp = false) => new SearchQuery({ search, regexp });
  expect(findStatus(state("a b"), q("a"))).toBe("1 match");
  expect(findStatus(state("a b"), q(""))).toBeUndefined();
  expect(findStatus(state("a b"), q("(", true))).toBeUndefined();
  expect(findStatus(state("x".repeat(COUNT_LIMIT)), q("x"))).toBe("1000 matches");
  expect(findStatus(state("x".repeat(COUNT_LIMIT + 5)), q("x"))).toBe("1000+ matches");
  const at = EditorState.create({
    doc: "x".repeat(COUNT_LIMIT + 5),
    selection: { anchor: 2, head: 3 },
  });
  expect(findStatus(at, q("x"))).toBe("3 of 1000+");
});

test("the matches are searched again only for another text or query (35.1)", () => {
  const state = EditorState.create({ doc: "a b a" });
  const query = new SearchQuery({ search: "a" });
  const found = findMatches(state, query);
  expect(found.ranges).toEqual([
    { from: 0, to: 1 },
    { from: 4, to: 5 },
  ]);
  // The cursor moved, or an equal query: the same answer, not a new search.
  const moved = state.update({ selection: { anchor: 3 } }).state;
  expect(findMatches(moved, new SearchQuery({ search: "a" }), found)).toBe(found);
  expect(findMatches(state, new SearchQuery({ search: "b" }), found).ranges).toHaveLength(1);
  const typed = state.update({ changes: { from: 0, insert: "a" } }).state;
  expect(findMatches(typed, query, found).ranges).toHaveLength(3);
});

test("the search for the count stops one match past the cap (35.1)", () => {
  const state = EditorState.create({ doc: "x".repeat(COUNT_LIMIT * 3) });
  const query = new SearchQuery({ search: "x" });
  const cursor = query.getCursor(state);
  let steps = 0;
  spyOn(query, "getCursor").mockReturnValue({
    next: () => {
      steps += 1;
      return cursor.next();
    },
  } as unknown as typeof cursor);
  expect(findMatches(state, query).ranges).toHaveLength(COUNT_LIMIT + 1);
  expect(steps).toBe(COUNT_LIMIT + 1);
});

test("the count is read aloud after a search, not as the cursor moves (35.1)", () => {
  const v = opened("foo\nbar foo\n");
  const live = () => document.querySelector(".find-count")?.getAttribute("aria-live");
  type("Find", "foo");
  expect(live()).toBe("polite");
  click("Next match");
  expect([document.querySelector(".find-status")?.textContent, live()]).toEqual([
    "1 of 2",
    "polite",
  ]);
  act(() => v.dispatch({ selection: { anchor: 5 } }));
  expect([document.querySelector(".find-status")?.textContent, live()]).toEqual([
    "2 matches",
    "off",
  ]);
  click("Next match");
  expect(live()).toBe("polite");
});

test("another language is searched again: its word characters may differ", () => {
  const words = new Compartment();
  const v = opened("$foo foo\n", false, words.of([]));
  type("Find", "foo");
  click("Match whole word");
  const status = () => document.querySelector(".find-status")?.textContent;
  expect(status()).toBe("2 matches");
  const dollar = EditorState.languageData.of(() => [{ wordChars: "$" }]);
  act(() => v.dispatch({ effects: words.reconfigure(dollar) }));
  expect(status()).toBe("1 match");
});

test("replace replaces the current match, by button or Enter in its field; replace all, every one", () => {
  const v = opened("foo foo foo\n");
  type("Find", "foo");
  type("Replace", "x");
  expect(getSearchQuery(v.state).replace).toBe("x");
  click("Next match");
  click("Replace");
  expect(v.state.doc.toString()).toBe("x foo foo\n");
  key("Replace", { key: "Enter" });
  expect(v.state.doc.toString()).toBe("x x foo\n");
  // Not while composing, nor another key.
  key("Replace", { key: "Enter", isComposing: true });
  key("Replace", { key: "a" });
  expect(v.state.doc.toString()).toBe("x x foo\n");
  click("Replace all");
  expect(v.state.doc.toString()).toBe("x x x\n");
});

test("a read-only text has no replace row", () => {
  opened("foo\n", true);
  expect(screen.queryByRole("textbox", { name: "Replace" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Replace all" })).toBeNull();
});

test("Esc in the bar and its close button close it", async () => {
  const v = opened("foo\n");
  key("Find", { key: "Escape" });
  expect(searchPanelOpen(v.state)).toBe(false);
  expect(document.querySelector(".find-bar")).toBeNull();
  act(() => {
    openSearchPanel(v);
  });
  click("Close search");
  expect(searchPanelOpen(v.state)).toBe(false);
  expect(document.querySelector(".find-bar")).toBeNull();
  // Its React root is gone after the click.
  await act(() => Promise.resolve());
});

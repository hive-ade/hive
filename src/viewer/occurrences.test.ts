import { afterEach, expect, test } from "bun:test";
import {
  autocompletion,
  closeCompletion,
  completionStatus,
  startCompletion,
} from "@codemirror/autocomplete";
import { search } from "@codemirror/search";
import { EditorSelection, EditorState, StateEffect } from "@codemirror/state";
import { Decoration, EditorView } from "@codemirror/view";
import type { CodeRange } from "../protocol";
import {
  countText,
  goToOccurrence,
  MOST_OCCURRENCES,
  OCCURRENCE_DELAY_MS,
  type OccurrenceAsk,
  occurrences,
  shownOccurrences,
  stepOccurrence,
  textMatches,
} from "./occurrences";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

let views: EditorView[] = [];
afterEach(() => {
  for (const v of views) v.destroy();
  views = [];
  document.body.innerHTML = "";
});

/**
 * A view of `doc` with the cursor put at `at` (unless not `moved`), its questions to the host
 * `on` recorded: the `n`th query's id is `id(n)` (from 1).
 */
function editor(doc: string, at = 0, moved = true, on: string | null = null) {
  const asked: { id: number; at: number }[] = [];
  const cancelled: number[] = [];
  const ask: OccurrenceAsk = {
    on,
    find: (id, offset) => {
      asked.push({ id, at: offset });
    },
    cancel: (id) => cancelled.push(id),
  };
  const found = occurrences(ask);
  const parent = document.createElement("div");
  parent.className = "code-view";
  document.body.appendChild(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc,
      selection: EditorSelection.cursor(at),
      extensions: [found.extension, search({ top: true })],
    }),
  });
  views.push(view);
  if (moved) view.dispatch({ selection: EditorSelection.cursor(at) });
  /** The `n`th query's id; one never asked when there is none. */
  const id = (n: number) => asked[n - 1]?.id ?? -1;
  /** Answers the `n`th query. */
  const answer = (n: number, ranges: CodeRange[], source: "server" | "text" = "server") =>
    found.answer(view, { id: id(n), ranges, source, host: on });
  const painted = () => view.state.field(shownOccurrences)?.ranges.map((r) => [r.from, r.to]);
  const count = () => view.dom.querySelector<HTMLElement>(".cm-occurrence-count");
  const move = (pos: number) => view.dispatch({ selection: EditorSelection.cursor(pos) });
  const at_ = (list: { at: number }[]) => list.map((a) => a.at);
  return { view, asked, cancelled, answer, painted, count, move, id, found, at: at_ };
}

test("opening a file asks nothing until the cursor moves", async () => {
  const e = editor("word word", 0, false);
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(e.asked).toEqual([]);
  e.move(1);
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(e.at(e.asked)).toEqual([1]);
});

test("an answer is taken only from the host the query was asked of", async () => {
  const e = editor("ab ab", 0, true, "gpu-box");
  await wait(OCCURRENCE_DELAY_MS + 50);
  const ranges = [{ from: 0, to: 2 }];
  // This Mac's, or another host's, with the same id: dropped.
  e.found.answer(e.view, { id: e.id(1), ranges, source: "server" });
  e.found.answer(e.view, { id: e.id(1), ranges, source: "server", host: "other" });
  expect(e.painted()).toBeUndefined();
  e.answer(1, ranges);
  expect(e.painted()).toEqual([[0, 2]]);
});

test("an answer given while asking is taken", async () => {
  const parent = document.createElement("div");
  document.body.appendChild(parent);
  const found = occurrences({
    on: null,
    find: (id) => found.answer(view, { id, ranges: [], source: "text" }),
    cancel: () => {},
  });
  const view = new EditorView({
    parent,
    state: EditorState.create({ doc: "ab ab", extensions: found.extension }),
  });
  views.push(view);
  view.dispatch({ selection: EditorSelection.cursor(0) });
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(view.state.field(shownOccurrences)?.ranges.length).toBe(2);
});

test("an occurrence is painted inside a token's span, which keeps its colour", async () => {
  let asked = -1;
  const found = occurrences({ on: null, find: (id) => (asked = id), cancel: () => {} });
  const token = Decoration.set([Decoration.mark({ class: "tok-keyword" }).range(0, 2)]);
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc: "ab ab",
      extensions: [EditorView.decorations.of(token), found.extension],
    }),
  });
  views.push(view);
  view.dispatch({ selection: EditorSelection.cursor(1) });
  await wait(OCCURRENCE_DELAY_MS + 50);
  found.answer(view, { id: asked, ranges: [{ from: 0, to: 2 }], source: "server" });
  expect(view.contentDOM.querySelector(".tok-keyword > .cm-occurrence")).not.toBeNull();
});

test("the count says occurrences or text matches, singular or plural", () => {
  expect(countText(null)).toBe("");
  expect(countText({ ranges: [], source: "server" })).toBe("");
  const one = [{ from: 0, to: 1 }];
  const three = [...one, ...one, ...one];
  expect(countText({ ranges: one, source: "server" })).toBe("1 occurrence");
  expect(countText({ ranges: three, source: "server" })).toBe("3 occurrences");
  expect(countText({ ranges: one, source: "text" })).toBe("1 text match");
  expect(countText({ ranges: three, source: "text" })).toBe("3 text matches");
});

test("text matches are whole words, case-sensitive and literal, at most a thousand", () => {
  const state = EditorState.create({ doc: "foo food Foo foo.bar a.b a.b" });
  expect(textMatches(state, { from: 0, to: 3 })).toEqual([
    { from: 0, to: 3 },
    { from: 13, to: 16 },
  ]);
  // A regular expression's characters are only text.
  expect(textMatches(state, { from: 21, to: 24 }).length).toBe(2);
  const many = EditorState.create({ doc: "x ".repeat(MOST_OCCURRENCES + 5) });
  expect(textMatches(many, { from: 0, to: 1 }).length).toBe(MOST_OCCURRENCES);
});

test("once the cursor rests on a word, the server is asked and its answer painted and counted", async () => {
  const e = editor("let a = b + a;\na", 4);
  expect(e.asked).toEqual([]);
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(e.at(e.asked)).toEqual([4]);
  // Another query's answer, or one past the text, is not taken.
  e.answer(9, [{ from: 4, to: 5 }]);
  e.found.answer(e.view, { id: e.id(1) + 1, ranges: [{ from: 4, to: 5 }], source: "server" });
  expect(e.painted()).toBeUndefined();
  e.answer(1, [
    { from: 12, to: 13 },
    { from: 4, to: 5 },
    { from: 15, to: 16 },
    { from: 15, to: 99 },
    { from: 5, to: 4 },
  ]);
  expect(e.painted()).toEqual([
    [4, 5],
    [12, 13],
    [15, 16],
  ]);
  expect(e.view.dom.querySelectorAll(".cm-occurrence").length).toBe(3);
  await wait(20);
  expect(e.count()?.textContent).toBe("3 occurrences");
  expect(e.count()?.hidden).toBe(false);
  // Taken once only.
  e.answer(1, []);
  expect(e.painted()?.length).toBe(3);
});

test("without a server the whole-word matches are painted as text matches", async () => {
  const e = editor("item items item", 1);
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.answer(1, [], "text");
  expect(e.painted()).toEqual([
    [0, 4],
    [11, 15],
  ]);
  await wait(20);
  expect(e.count()?.textContent).toBe("2 text matches");
});

test("a server's answer not under the cursor paints nothing", async () => {
  const e = editor("if x", 1);
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.answer(1, [{ from: 3, to: 4 }]);
  expect(e.painted()).toBeUndefined();
});

test("moving on cancels the query and clears what the cursor left; typing clears it", async () => {
  const e = editor("ab cd ab", 0);
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.answer(1, [
    { from: 0, to: 2 },
    { from: 6, to: 8 },
  ]);
  // Within an occurrence: kept while the next answer comes.
  e.move(7);
  expect(e.painted()?.length).toBe(2);
  e.move(4);
  expect(e.painted()).toBeUndefined();
  await wait(20);
  expect(e.count()?.hidden).toBe(true);
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(e.at(e.asked)).toEqual([0, 4]);
  e.move(0);
  expect(e.cancelled).toEqual([e.id(2)]);
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.answer(3, [{ from: 0, to: 2 }]);
  expect(e.painted()?.length).toBe(1);
  e.view.dispatch({ changes: { from: 8, insert: "!" } });
  expect(e.painted()).toBeUndefined();
  // Off any word, or with a selection: nothing is asked.
  e.move(2);
  e.view.dispatch({ selection: EditorSelection.range(0, 2) });
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(e.asked.length).toBe(3);
  // The view gone: its waiting query is cancelled.
  e.move(0);
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.view.destroy();
  expect(e.cancelled.at(-1)).toBe(e.id(4));
  expect(e.count()).toBeNull();
});

test("while the completion's list is open nothing is marked; closed, it is asked again (35.1)", async () => {
  const e = editor("ab cd ab", 0);
  const list = autocompletion({
    override: [() => ({ from: 0, options: [{ label: "abc" }, { label: "abd" }] })],
  });
  e.view.dispatch({ effects: StateEffect.appendConfig.of(list) });
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.answer(1, [{ from: 0, to: 2 }]);
  expect(e.painted()?.length).toBe(1);
  e.move(2);
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(startCompletion(e.view)).toBe(true);
  await wait(100);
  expect(completionStatus(e.view.state)).toBe("active");
  expect(e.painted()).toBeUndefined();
  expect(e.count()?.hidden).toBe(true);
  // The answer that comes while it is open marks nothing either.
  e.answer(2, [{ from: 0, to: 2 }]);
  expect(e.painted()).toBeUndefined();
  expect(e.asked.length).toBe(2);
  expect(closeCompletion(e.view)).toBe(true);
  await wait(OCCURRENCE_DELAY_MS + 50);
  expect(e.asked.length).toBe(3);
  e.answer(3, [{ from: 0, to: 2 }]);
  expect(e.painted()?.length).toBe(1);
});

test("next and previous go round the occurrences", async () => {
  const e = editor("a x a x a", 0);
  expect(stepOccurrence(e.view, 1)).toBe(false);
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.answer(1, [
    { from: 0, to: 1 },
    { from: 4, to: 5 },
    { from: 8, to: 9 },
  ]);
  const head = () => e.view.state.selection.main.head;
  expect(stepOccurrence(e.view, 1)).toBe(true);
  expect(head()).toBe(4);
  // Still painted where it went.
  expect(e.painted()?.length).toBe(3);
  stepOccurrence(e.view, 1);
  stepOccurrence(e.view, 1);
  expect(head()).toBe(0);
  stepOccurrence(e.view, -1);
  expect(head()).toBe(8);
  stepOccurrence(e.view, -1);
  expect(head()).toBe(4);
});

test("the keymap's commands step in the focused editor, else the one shown", async () => {
  const e = editor("b b", 1);
  // Nothing painted yet: nothing moves.
  goToOccurrence(1);
  expect(e.view.state.selection.main.head).toBe(1);
  await wait(OCCURRENCE_DELAY_MS + 50);
  e.answer(1, [
    { from: 0, to: 1 },
    { from: 2, to: 3 },
  ]);
  goToOccurrence(1);
  expect(e.view.state.selection.main.head).toBe(2);
  goToOccurrence(-1);
  expect(e.view.state.selection.main.head).toBe(0);
  // Another editor shown first, with nothing painted: nothing moves.
  const other = editor("c", 0);
  document.body.prepend(other.view.dom.parentElement as HTMLElement);
  goToOccurrence(1);
  expect(e.view.state.selection.main.head).toBe(0);
  // No editor shown: nothing moves.
  document.body.innerHTML = "";
  goToOccurrence(1);
  expect(e.view.state.selection.main.head).toBe(0);
});

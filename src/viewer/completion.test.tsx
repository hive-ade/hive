import { afterEach, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import {
  acceptCompletion,
  type Completion,
  CompletionContext,
  type CompletionResult,
  closeCompletion,
  completionStatus,
  currentCompletions,
  moveCompletionSelection,
  selectedCompletion,
} from "@codemirror/autocomplete";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, type Rect } from "@codemirror/view";
import { act } from "@testing-library/react";
import { onMessage } from "../connect";
import type { CompletionItem } from "../protocol";
import {
  type CompletionAsk,
  completeHere,
  completion,
  completionAnswered,
  completionSource,
  docsPlace,
  onlyLabel,
  placeDocs,
} from "./completion";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

let views: EditorView[] = [];
afterEach(() => {
  for (const v of views) v.destroy();
  views = [];
  document.body.innerHTML = "";
});

/** What the editor asked the service, and an `ask` recording it (on the host `on`). */
function recorder(on: string | null = null, allowed = true) {
  const asked: { id: number; at: number; explicit: boolean }[] = [];
  const resolved: { id: number; of: number; index: number }[] = [];
  const cancelled: number[] = [];
  const failing = { complete: false, resolve: false };
  const ask: CompletionAsk = {
    on,
    allowed: () => allowed,
    complete: async (id, at, explicit) => {
      if (failing.complete) throw new Error("down");
      asked.push({ id, at, explicit });
    },
    resolve: async (id, of, index) => {
      if (failing.resolve) throw new Error("down");
      resolved.push({ id, of, index });
    },
    cancel: (id) => cancelled.push(id),
  };
  return { ask, asked, resolved, cancelled, failing };
}

/** A view of `doc`, the cursor at `at`, with completion asked through `ask`. */
function editor(doc: string, at: number, ask: CompletionAsk) {
  const parent = document.createElement("div");
  parent.className = "code-view";
  document.body.appendChild(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc,
      selection: EditorSelection.cursor(at),
      extensions: [completion(ask)],
    }),
  });
  views.push(view);
  return view;
}

const item = (label: string, from: number, to: number, text = label): CompletionItem => ({
  label,
  detail: null,
  edit: { from, to, text },
  edits: [],
});

/** Asks `source` at the view's cursor; the context, to abort it, and the result's promise. */
function asking(view: EditorView, ask: CompletionAsk, explicit = false) {
  const context = new CompletionContext(view.state, view.state.selection.main.head, explicit, view);
  const result = completionSource(ask)(context) as Promise<CompletionResult | null>;
  return { context, result };
}

test("the popup's items are the service's, matched by label in its order (31.5)", async () => {
  const { ask, asked } = recorder("gpu-box");
  const view = editor("x cons", 6, ask);
  const { result } = asking(view, ask, true);
  expect(asked).toEqual([{ id: asked[0]?.id as number, at: 6, explicit: true }]);
  const id = asked[0]?.id as number;
  const items = [
    { ...item("const", 2, 6), detail: null },
    { ...item("console", 2, 6), detail: "var console: Console" },
  ];
  // From another host, or for another query: not this one's.
  completionAnswered({ id, from: 2, items: [], incomplete: false });
  completionAnswered({ id: id + 1, from: 2, items, incomplete: false, host: "gpu-box" });
  completionAnswered({ id, from: 2, items, incomplete: false, host: "gpu-box" });
  const got = (await result) as CompletionResult;
  expect(got.from).toBe(2);
  expect(got.options.map((o) => [o.label, o.detail, o.sortText])).toEqual([
    ["const", undefined, "0000"],
    ["console", "var console: Console", "0001"],
  ]);
  // Typing on filters these while it stays a longer form of the word the service matched
  // (`cons`); a shorter one (Backspace) may match items it left out, and is asked again; an
  // incomplete list is asked again at every keystroke.
  const valid = got.validFor as (text: string) => boolean;
  expect(valid("cons")).toBe(true);
  expect(valid("consé_$1")).toBe(true);
  expect(valid("con")).toBe(false);
  expect(valid("cons.")).toBe(false);
  expect(valid("xcons")).toBe(false);
  const again = asking(view, ask);
  completionAnswered({
    id: asked[1]?.id as number,
    from: 2,
    items,
    incomplete: true,
    host: "gpu-box",
  });
  expect(((await again.result) as CompletionResult).validFor).toBeUndefined();
});

test("an item whose edit is not around the cursor is left out, and none is no popup", async () => {
  const { ask, asked } = recorder();
  const view = editor("ab cd", 4, ask);
  const { result } = asking(view, ask);
  const items = [
    item("before", 0, 2),
    item("after", 5, 5),
    item("past", 4, 9),
    item("negative", -1, 4),
    item("kept", 3, 4),
  ];
  // A start past the cursor is the cursor.
  completionAnswered({ id: asked[0]?.id as number, from: 5, items, incomplete: false });
  const got = (await result) as CompletionResult;
  expect([got.from, got.options.map((o) => o.label)]).toEqual([4, ["kept"]]);
  const none = asking(view, ask);
  completionAnswered({ id: asked[1]?.id as number, from: 3, items: [], incomplete: false });
  expect(await none.result).toBeNull();
  const negative = asking(view, ask);
  completionAnswered({
    id: asked[2]?.id as number,
    from: -1,
    items: [item("k", 4, 4)],
    incomplete: false,
  });
  expect(((await negative.result) as CompletionResult).from).toBe(4);
});

test("typing on cancels the query, a refused one or a teammate's shows nothing", async () => {
  const { ask, asked, cancelled, failing } = recorder();
  const view = editor("co", 2, ask);
  const { context, result } = asking(view, ask);
  const id = asked[0]?.id as number;
  // CodeMirror aborts it on a change of the text: its listeners, as it calls them.
  const listeners = (context as unknown as { abortListeners: (() => void)[] }).abortListeners;
  for (const abort of listeners) abort();
  expect(await result).toBeNull();
  expect(cancelled).toEqual([id]);
  // Its late answer is nobody's.
  completionAnswered({ id, from: 0, items: [item("co", 0, 2)], incomplete: false });
  failing.complete = true;
  expect(await asking(view, ask).result).toBeNull();
  // Aborted after it failed: nothing more to cancel.
  expect(cancelled).toEqual([id]);
  const teammate = recorder(null, false);
  const context2 = new CompletionContext(view.state, 2, true, view);
  expect(completionSource(teammate.ask)(context2)).toBeNull();
  expect(teammate.asked).toEqual([]);
});

/** The options of a result answered with `items` (from `from`) for a view of `doc` at `at`. */
async function options(doc: string, at: number, items: CompletionItem[], from: number) {
  const recorded = recorder();
  const view = editor(doc, at, recorded.ask);
  const { result } = asking(view, recorded.ask);
  const id = recorded.asked[0]?.id as number;
  completionAnswered({ id, from, items, incomplete: false });
  const got = (await result) as CompletionResult;
  return {
    ...recorded,
    view,
    id,
    got,
    option: (label: string) => got.options.find((o) => o.label === label) as Completion,
  };
}

/** Applies `option` as CodeMirror does once the text from `from` to the cursor was typed. */
function apply(view: EditorView, option: Completion, from: number) {
  const head = view.state.selection.main.head;
  (option.apply as (v: EditorView, c: Completion, f: number, t: number) => void)(
    view,
    option,
    from,
    head,
  );
}

test("accepting applies the item's edit, moved by what was typed since, its imports first", async () => {
  const doc = "let x;\nfoo.co(1)";
  const edited = {
    ...item("count", 11, 13, "count"),
    edits: [{ from: 0, to: 0, text: "import c;\n" }],
  };
  const replacing = item("cost", 11, 16, "cost()");
  const { view, option } = await options(doc, 13, [edited, replacing], 11);
  // "u" typed after the answer: the popup still offers it.
  view.dispatch({ changes: { from: 13, insert: "u" }, selection: { anchor: 14 } });
  apply(view, option("count"), 11);
  expect(view.state.doc.toString()).toBe("import c;\nlet x;\nfoo.count(1)");
  expect(view.state.selection.main.head).toBe("import c;\nlet x;\nfoo.count".length);
  view.dispatch({
    changes: { from: 0, to: view.state.doc.length, insert: doc },
    selection: { anchor: 13 },
  });
  // An edit past the cursor takes what follows it too ("(1)" here).
  apply(view, option("cost"), 11);
  expect(view.state.doc.toString()).toBe("let x;\nfoo.cost()");
  expect(view.state.selection.main.head).toBe(view.state.doc.length);
});

test("imports that overlap, reach past the word or leave the text are not applied", async () => {
  const doc = "ab cd";
  const bad = [
    [{ from: 0, to: 4, text: "x" }],
    [
      { from: 0, to: 2, text: "x" },
      { from: 1, to: 2, text: "y" },
    ],
    [{ from: 2, to: 1, text: "x" }],
    [{ from: -1, to: 0, text: "x" }],
  ];
  for (const edits of bad) {
    const { view, option } = await options(doc, 5, [{ ...item("cdx", 3, 5), edits }], 3);
    apply(view, option("cdx"), 3);
    expect(view.state.doc.toString()).toBe("ab cdx");
  }
  // Two apart, given out of order: both.
  const edits = [
    { from: 2, to: 2, text: "2" },
    { from: 0, to: 0, text: "1" },
  ];
  const { view, option } = await options(doc, 5, [{ ...item("cdx", 3, 5), edits }], 3);
  apply(view, option("cdx"), 3);
  expect(view.state.doc.toString()).toBe("1ab2 cdx");
});

/** The info `option` shows: its DOM's text, or null. */
async function info(option: Completion): Promise<HTMLElement | null> {
  let shown: { dom: Node; destroy?: () => void } | null = null;
  await act(async () => {
    shown = (await (option.info as (c: Completion) => Promise<typeof shown>)(option)) ?? null;
  });
  const got = shown as { dom: Node; destroy?: () => void } | null;
  if (!got) return null;
  // As it showed, before it is taken down.
  const dom = got.dom.cloneNode(true) as HTMLElement;
  await act(async () => {
    got.destroy?.();
    await Promise.resolve();
  });
  return dom;
}

test("the selected item's docs are asked once, sanitised, and its import comes with them", async () => {
  const { view, option, resolved, cancelled, id } = await options(
    "x co",
    4,
    [item("const", 2, 4), item("console", 2, 4)],
    2,
  );
  const docs = info(option("console"));
  expect(resolved).toEqual([{ id: resolved[0]?.id as number, of: id, index: 1 }]);
  const markdown = "**console**\n\n<img src=x onerror=alert(1)><script>bad()</script>";
  const imports = [{ from: 0, to: 0, text: "import { console } from 'c';\n" }];
  completionAnswered({ id: resolved[0]?.id as number, markdown, edits: imports });
  const dom = (await docs) as HTMLElement;
  expect(dom.className).toBe("completion-doc");
  expect(dom.querySelector("strong")?.textContent).toBe("console");
  expect(dom.querySelector("script, img, [onerror]")).toBeNull();
  // Asked again: the same answer, not asked again.
  expect(((await info(option("console"))) as HTMLElement).textContent).toContain("console");
  expect([resolved.length, cancelled]).toEqual([1, []]);
  // The resolved import is the one applied.
  apply(view, option("console"), 2);
  expect(view.state.doc.toString()).toBe("import { console } from 'c';\nx console");
  // An empty answer: no docs.
  const other = await options("x co", 4, [item("const", 2, 4)], 2);
  const none = info(other.option("const"));
  completionAnswered({ id: other.resolved[0]?.id as number, markdown: "", edits: [] });
  expect(await none).toBeNull();
});

test("docs that only repeat the item's label: no box; docs that add anything: shown (32.18)", async () => {
  const { option, resolved } = await options(
    "x co",
    4,
    [item("const", 2, 4), item("console", 2, 4)],
    2,
  );
  // `const`'s, as TypeScript's server sends them: its detail (the label) as a code block.
  const label = info(option("const"));
  const repeated = "```typescript\nconst\n```";
  completionAnswered({ id: resolved[0]?.id as number, markdown: repeated, edits: [] });
  expect(await label).toBeNull();
  const more = info(option("console"));
  const docs = "```typescript\nvar console: Console\n```\n\nThe console.";
  completionAnswered({ id: resolved[1]?.id as number, markdown: docs, edits: [] });
  expect(((await more) as HTMLElement).textContent).toContain("The console.");
});

test("what only repeats a label: the label alone, or alone in one code block", () => {
  for (const markdown of [
    "```typescript\nconst\n```",
    "\n```ts\n  const \n```\n\n",
    "~~~\nconst\n~~~",
    "````\nconst\n````",
    "const",
    " const\n",
  ])
    expect([markdown, onlyLabel(markdown, "const")]).toEqual([markdown, true]);
  for (const markdown of [
    "```typescript\nconst x\n```",
    "```typescript\nconst\n```\n\nDeclares a constant.",
    "```\nconst\n```\n```\nconst\n```",
    "```\nconst\n~~~",
    "**const**",
    "`const`",
    "constant",
    "",
  ])
    expect([markdown, onlyLabel(markdown, "const")]).toEqual([markdown, false]);
});

test("the list as wide as its labels, each detail clipped by an ellipsis (32.18, after Zed)", () => {
  const css = readFileSync(join(import.meta.dir, "..", "styles.css"), "utf8");
  /** The declarations of the rule whose selector ends with `selector`. */
  const rule = (selector: string) => {
    const at = css.indexOf(`${selector} {\n`);
    expect(at).toBeGreaterThan(-1);
    return css
      .slice(at + selector.length + 3, css.indexOf("}", at))
      .split(";")
      .map((d) => d.trim())
      .filter(Boolean);
  };
  // A row: its label and detail side by side.
  expect(rule(".completion-popup > ul > li")).toContain("display: flex");
  // The label gives the row its width; clipped only past the list's 560 px.
  const label = rule(".completion-popup .cm-completionLabel");
  expect(label).toEqual(
    expect.arrayContaining(["flex: 0 1 auto", "overflow: hidden", "text-overflow: ellipsis"]),
  );
  // The detail adds nothing to it: it takes what the labels leave, clipped.
  const detail = rule(".completion-popup .cm-completionDetail");
  expect(detail).toEqual(
    expect.arrayContaining([
      "flex: 1 1 0",
      "width: 0",
      "min-width: 0",
      "overflow: hidden",
      "text-overflow: ellipsis",
    ]),
  );
});

test("a docs request that cannot go, or is passed over, is asked again later", async () => {
  const recorded = await options("x co", 4, [item("const", 2, 4), item("console", 2, 4)], 2);
  recorded.failing.resolve = true;
  expect(await info(recorded.option("const"))).toBeNull();
  recorded.failing.resolve = false;
  const docsOf = (label: string) => {
    const option = recorded.option(label);
    return (option.info as (c: Completion) => Promise<unknown>)(option);
  };
  const again = docsOf("const");
  expect(recorded.resolved).toHaveLength(1);
  // Passed over for another before its answer: cancelled, and asked anew when selected again.
  const other = docsOf("console");
  expect(recorded.cancelled).toEqual([recorded.resolved[0]?.id as number]);
  expect(await again).toBeNull();
  completionAnswered({ id: recorded.resolved[1]?.id as number, markdown: "", edits: [] });
  expect(await other).toBeNull();
  const third = info(recorded.option("const"));
  expect(recorded.resolved).toHaveLength(3);
  completionAnswered({ id: recorded.resolved[2]?.id as number, markdown: "k", edits: [] });
  expect(((await third) as HTMLElement).textContent).toContain("k");
});

test("an import known only once resolved is added after, if nothing changed meanwhile", async () => {
  const late = await options("x co", 4, [item("const", 2, 4)], 2);
  apply(late.view, late.option("const"), 2);
  expect(late.view.state.doc.toString()).toBe("x const");
  // Accepting asked for it.
  expect(late.resolved).toHaveLength(1);
  completionAnswered({
    id: late.resolved[0]?.id as number,
    markdown: "",
    edits: [{ from: 0, to: 0, text: "i;\n" }],
  });
  await wait(0);
  expect(late.view.state.doc.toString()).toBe("i;\nx const");
  // Typed meanwhile: not added.
  const typed = await options("x co", 4, [item("const", 2, 4)], 2);
  apply(typed.view, typed.option("const"), 2);
  typed.view.dispatch({ changes: { from: 7, insert: ";" } });
  completionAnswered({
    id: typed.resolved[0]?.id as number,
    markdown: "",
    edits: [{ from: 0, to: 0, text: "i;\n" }],
  });
  await wait(0);
  expect(typed.view.state.doc.toString()).toBe("x const;");
  // None came: nothing more. The list's own import: not asked again.
  const empty = await options("x co", 4, [item("const", 2, 4)], 2);
  apply(empty.view, empty.option("const"), 2);
  completionAnswered({ id: empty.resolved[0]?.id as number, markdown: "", edits: [] });
  await wait(0);
  expect(empty.view.state.doc.toString()).toBe("x const");
  const own = await options(
    "x co",
    4,
    [{ ...item("const", 2, 4), edits: [{ from: 0, to: 0, text: "o;\n" }] }],
    2,
  );
  apply(own.view, own.option("const"), 2);
  expect([own.view.state.doc.toString(), own.resolved.length]).toEqual(["o;\nx const", 0]);
});

const rect = (left: number, right: number, top: number, bottom: number): Rect => ({
  left,
  right,
  top,
  bottom,
});

/** The CSS's sizes: a 4 px gap, a 240 px list at least, one 18 px line, 6 px padding, 1 px border. */
const sizes = { gap: 4, narrowest: 240, least: 32 };

test("the docs beside the list on the line's side: to its right when there is room", () => {
  const space = rect(0, 1000, 0, 800);
  // The list below the line, room on its right: its top edge with the list's, as tall as the
  // window below the list's top allows, as wide as the room on the right.
  expect(placeDocs(false, rect(100, 400, 300, 500), rect(0, 300, 0, 80), space, sizes)).toEqual({
    style:
      "top: calc(-1 * var(--border-w)); left: calc(100% + var(--border-w) + var(--space-2)); --docs-width: 596px; --docs-height: 500px",
    class: "right",
  });
  // The list above it: its bottom edge with the list's, as tall as the window above allows.
  expect(placeDocs(true, rect(100, 400, 100, 300), rect(0, 300, 0, 80), space, sizes)).toEqual({
    style:
      "bottom: calc(-1 * var(--border-w)); left: calc(100% + var(--border-w) + var(--space-2)); --docs-width: 596px; --docs-height: 300px",
    class: "right",
  });
  // Wider than the room, the room still the list's least width (240px): beside it, narrower.
  const wide = placeDocs(false, rect(100, 756, 300, 500), rect(0, 560, 0, 80), space, sizes);
  expect(wide.class).toBe("right");
  // Narrower than that, the docs fitting whole: beside it.
  const whole = placeDocs(false, rect(100, 836, 300, 500), rect(0, 160, 0, 80), space, sizes);
  expect(whole.class).toBe("right");
});

test("no room on the list's right: the docs on its far edge, away from the line", () => {
  const space = rect(0, 1000, 0, 800);
  // The list below the line: below the list, from its left edge to the window's right, as
  // tall as the window below it allows, at least as wide as the list.
  expect(placeDocs(false, rect(400, 800, 300, 500), rect(0, 300, 0, 80), space, sizes)).toEqual({
    style:
      "top: calc(100% + var(--border-w) + var(--space-2)); left: calc(-1 * var(--border-w)); min-width: 400px; --docs-width: 600px; --docs-height: 296px",
    class: "below",
  });
  // The list above the line: above the list.
  expect(placeDocs(true, rect(400, 800, 200, 400), rect(0, 300, 0, 80), space, sizes)).toEqual({
    style:
      "bottom: calc(100% + var(--border-w) + var(--space-2)); left: calc(-1 * var(--border-w)); min-width: 400px; --docs-width: 600px; --docs-height: 196px",
    class: "above",
  });
  // One pixel short of the room the docs need, and of the least width: on the far edge.
  const short = placeDocs(false, rect(100, 757, 300, 500), rect(0, 240, 0, 80), space, sizes);
  expect(short.class).toBe("below");
});

test("a place lower than one line of code: the other one, else no docs box at all", () => {
  const space = rect(0, 1000, 0, 800);
  const info = rect(0, 300, 0, 80);
  const hidden = { style: "top: -1e6px", class: "hidden" };
  const place = (above: boolean, list: Rect) => placeDocs(above, list, info, space, sizes);
  // No room beside the list: the far edge at exactly one line, never below it.
  expect(place(false, rect(400, 800, 300, 764)).class).toBe("below");
  expect(place(false, rect(400, 800, 300, 765))).toEqual(hidden);
  expect(place(true, rect(400, 800, 36, 300)).class).toBe("above");
  expect(place(true, rect(400, 800, 35, 300))).toEqual(hidden);
  // Room beside the list but one line lower than its own line: the far edge, lower still, is no
  // better; at exactly one line, beside it.
  expect(place(false, rect(100, 400, 768, 790)).class).toBe("right");
  expect(place(false, rect(100, 400, 769, 790))).toEqual(hidden);
  expect(place(true, rect(100, 400, 10, 32)).class).toBe("right");
  expect(place(true, rect(100, 400, 10, 31))).toEqual(hidden);
});

test("the docs' placement: the popup's side of the line, in the editor, the CSS's sizes", () => {
  const view = editor("", 0, recorder().ask);
  const list = rect(100, 400, 300, 500);
  const info = rect(0, 300, 0, 80);
  const space = rect(0, 1000, 0, 800);
  const popup = document.createElement("div");
  popup.className = "cm-tooltip completion-popup cm-tooltip-below";
  popup.style.setProperty("--space-2", "4px");
  popup.style.setProperty("--lh-code", "18px");
  const ul = document.createElement("ul");
  ul.style.minWidth = "240px";
  const box = document.createElement("div");
  box.className = "cm-tooltip cm-completionInfo";
  box.style.padding = "6px 8px";
  box.style.borderTop = "1px solid red";
  box.style.borderBottom = "1px solid red";
  popup.append(ul, box);
  view.dom.appendChild(popup);
  // The room is the tooltips' space: the editor's own box (`editorSpace`, 32.18).
  expect(docsPlace(view, list, list, info, space, popup)).toEqual(
    placeDocs(false, list, info, space, sizes),
  );
  // An editor narrower than the room the docs need beside the list: on its far edge.
  const narrow = rect(0, 600, 0, 800);
  expect(docsPlace(view, list, list, info, narrow, popup).class).toBe("below");
  popup.classList.replace("cm-tooltip-below", "cm-tooltip-above");
  expect(docsPlace(view, list, list, info, narrow, popup).class).toBe("above");
  // One line of code is the least: 5 px above the list are too few for it.
  const low = rect(400, 500, 5, 300);
  expect(docsPlace(view, low, list, info, narrow, popup).class).toBe("hidden");
  // A line height the CSS does not give counts for nothing: with no padding or border, 1 px is
  // enough.
  popup.style.removeProperty("--lh-code");
  box.style.padding = "0";
  box.style.borderTopWidth = "0";
  box.style.borderBottomWidth = "0";
  expect(docsPlace(view, low, list, info, narrow, popup).class).toBe("above");
});

test("typing a word opens the popup; Ctrl+Space's command, the keys, accept and Esc", async () => {
  const { ask, asked } = recorder();
  const view = editor("", 0, ask);
  view.dispatch({
    changes: { from: 0, insert: "co" },
    selection: { anchor: 2 },
    userEvent: "input.type",
  });
  await wait(150);
  expect(asked.map((a) => [a.at, a.explicit])).toEqual([[2, false]]);
  const items = [item("const", 0, 2), item("console", 0, 2)];
  completionAnswered({ id: asked[0]?.id as number, from: 0, items, incomplete: false });
  await wait(150);
  expect(completionStatus(view.state)).toBe("active");
  expect(currentCompletions(view.state).map((c) => c.label)).toEqual(["const", "console"]);
  expect(view.dom.querySelector(".completion-popup")).not.toBeNull();
  // CodeMirror takes no key in the popup's first 75 ms.
  await wait(100);
  expect(moveCompletionSelection(true)(view)).toBe(true);
  expect(selectedCompletion(view.state)?.label).toBe("console");
  expect(acceptCompletion(view)).toBe(true);
  expect(view.state.doc.toString()).toBe("console");
  // The keymap's "complete" in the editor shown: asked, explicitly, at the cursor.
  completeHere();
  await wait(100);
  expect(asked.at(-1)).toMatchObject({ at: 7, explicit: true });
  completionAnswered({
    id: asked.at(-1)?.id as number,
    from: 0,
    items: [item("console", 0, 7)],
    incomplete: false,
  });
  await wait(250);
  expect(completionStatus(view.state)).toBe("active");
  expect(closeCompletion(view)).toBe(true);
  expect(completionStatus(view.state)).toBeNull();
  // The keys of the popup are its own only while it is open.
  const keys = ["ArrowDown", "ArrowUp", "PageDown", "PageUp", "Enter", "Tab", "Escape"];
  for (const key of keys) {
    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
    view.contentDOM.dispatchEvent(event);
    expect([key, event.defaultPrevented]).toEqual([key, false]);
  }
});

test("a completion answer from the service reaches the query waiting for it", async () => {
  const { ask, asked } = recorder();
  const view = editor("co", 2, ask);
  const { result } = asking(view, ask);
  onMessage({
    type: "completions",
    id: asked[0]?.id as number,
    from: 0,
    items: [item("co", 0, 2)],
    incomplete: false,
  });
  expect(((await result) as CompletionResult).options).toHaveLength(1);
  const docs = await options("co", 2, [item("co", 0, 2)], 0);
  const shown = info(docs.option("co"));
  onMessage({
    type: "completion_doc",
    id: docs.resolved[0]?.id as number,
    markdown: "d",
    edits: [],
  });
  expect(((await shown) as HTMLElement).textContent).toContain("d");
});

test("Backspace past the word asked about asks again (the code review)", async () => {
  const { ask, asked } = recorder();
  const view = editor("", 0, ask);
  const type = (text: string) =>
    view.dispatch({
      changes: { from: view.state.doc.length, insert: text },
      selection: { anchor: view.state.doc.length + text.length },
      userEvent: "input.type",
    });
  type("cons");
  await wait(150);
  expect(asked.map((a) => a.at)).toEqual([4]);
  const items = [item("const", 0, 4), item("console", 0, 4)];
  completionAnswered({ id: asked[0]?.id as number, from: 0, items, incomplete: false });
  await wait(150);
  expect(completionStatus(view.state)).toBe("active");
  // Typed on: filtered here, not asked again.
  type("o");
  await wait(150);
  expect(asked).toHaveLength(1);
  // Back to `cons`, then to `con`: the service's list was for `cons`, so `con` asks again.
  const back = () =>
    view.dispatch({
      changes: { from: view.state.doc.length - 1, to: view.state.doc.length },
      userEvent: "delete.backward",
    });
  back();
  await wait(150);
  expect(asked).toHaveLength(1);
  back();
  await wait(150);
  expect(asked.map((a) => a.at)).toEqual([4, 3]);
});

test("docs asked are forgotten once the text changes or the popup closes (the code review)", async () => {
  const recorded = await options("x co", 4, [item("const", 2, 4), item("console", 2, 4)], 2);
  const { got, resolved, cancelled } = recorded;
  const pending = (recorded.option("const").info as (c: Completion) => Promise<unknown>)(
    recorded.option("const"),
  );
  // Typed while it was asked: cancelled; asked again when shown again.
  (got.map as (r: CompletionResult, c: unknown) => CompletionResult)(got, null);
  expect(await pending).toBeNull();
  expect(cancelled).toEqual([resolved[0]?.id as number]);
  const again = info(recorded.option("const"));
  expect(resolved).toHaveLength(2);
  completionAnswered({ id: resolved[1]?.id as number, markdown: "k", edits: [] });
  expect(((await again) as HTMLElement).textContent).toContain("k");
  // An answer already in stays shown after the text changed, not asked again.
  (got.map as (r: CompletionResult, c: unknown) => CompletionResult)(got, null);
  expect(((await info(recorded.option("const"))) as HTMLElement).textContent).toContain("k");
  expect(resolved).toHaveLength(2);
  // The popup closed: what it asked and nobody waits for is cancelled.
  const { ask, asked, resolved: shown, cancelled: dropped } = recorder();
  const view = editor("", 0, ask);
  view.dispatch({
    changes: { from: 0, insert: "co" },
    selection: { anchor: 2 },
    userEvent: "input.type",
  });
  await wait(150);
  const items = [item("const", 0, 2)];
  completionAnswered({ id: asked[0]?.id as number, from: 0, items, incomplete: false });
  await wait(250);
  expect(shown).toHaveLength(1);
  closeCompletion(view);
  expect(dropped).toEqual([shown[0]?.id as number]);
  // Its late answer is nobody's.
  completionAnswered({ id: shown[0]?.id as number, markdown: "late", edits: [] });
});

test("accepting with docs about an older text, or still asked, asks again and never waits for ever", async () => {
  // Answered, then the text changed (typed on): its empty imports may be a text gone's, so the
  // list's are taken, and with none it is asked again about the text accepting left.
  const older = await options("x co", 4, [item("const", 2, 4)], 2);
  const first = info(older.option("const"));
  completionAnswered({ id: older.resolved[0]?.id as number, markdown: "d", edits: [] });
  await first;
  (older.got.map as (r: CompletionResult, c: unknown) => CompletionResult)(older.got, null);
  apply(older.view, older.option("const"), 2);
  expect(older.view.state.doc.toString()).toBe("x const");
  expect(older.resolved).toHaveLength(2);
  const imports = [{ from: 0, to: 0, text: "i;\n" }];
  completionAnswered({ id: older.resolved[1]?.id as number, markdown: "d", edits: imports });
  await wait(0);
  expect(older.view.state.doc.toString()).toBe("i;\nx const");
  // Still asked when accepted: that one is cancelled, asked again, and the import comes.
  const asking = await options("x co", 4, [item("const", 2, 4)], 2);
  const shown = (asking.option("const").info as (c: Completion) => Promise<unknown>)(
    asking.option("const"),
  );
  apply(asking.view, asking.option("const"), 2);
  expect(await shown).toBeNull();
  expect(asking.cancelled).toEqual([asking.resolved[0]?.id as number]);
  expect(asking.resolved).toHaveLength(2);
  completionAnswered({ id: asking.resolved[1]?.id as number, markdown: "", edits: imports });
  await wait(0);
  expect(asking.view.state.doc.toString()).toBe("i;\nx const");
  // Answered about this text with no imports: taken as it is, not asked again.
  const current = await options("x co", 4, [item("const", 2, 4)], 2);
  const known = info(current.option("const"));
  completionAnswered({ id: current.resolved[0]?.id as number, markdown: "d", edits: [] });
  await known;
  apply(current.view, current.option("const"), 2);
  expect([current.view.state.doc.toString(), current.resolved.length]).toEqual(["x const", 1]);
  // A resolve that cannot go ends the wait at once.
  const down = await options("x co", 4, [item("const", 2, 4)], 2);
  down.failing.resolve = true;
  apply(down.view, down.option("const"), 2);
  await wait(0);
  expect(down.view.state.doc.toString()).toBe("x const");
});

test("no editor shown: the command does nothing", () => {
  expect(() => completeHere()).not.toThrow();
});

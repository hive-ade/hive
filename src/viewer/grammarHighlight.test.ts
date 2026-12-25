import { afterEach, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { getIndentUnit, LanguageDescription } from "@codemirror/language";
import { EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import type { GrammarRule, PluginGrammar } from "../protocol";
import { apply } from "../reduce";
import { initialState, stopGrammar, useHive } from "../store";
import { MOCK_GRAMMARS } from "../transport/mock";
import {
  describedCount,
  grammarHighlight,
  grammarLanguage,
  matches,
  pluginLanguage,
  RANGE_CHARS,
  RANGE_LINES,
  replaced,
  TICK_MS,
  WATCHDOG_MS,
  workers,
} from "./grammarHighlight";
import { type GrammarReply, type GrammarRequest, serve } from "./grammarWorker";
import { languageFor } from "./languages";

// 31.2b: a plugin's language in the editor: the worker's tokens painted, the watchdog, the stop
// shown and shared, and the language found by a file's name after the built-in ones.

const dusk = MOCK_GRAMMARS[0] as PluginGrammar;
const realStart = workers.start;
const views: EditorView[] = [];

afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  workers.start = realStart;
  useHive.setState(initialState, true);
  document.body.innerHTML = "";
});

const until = async (check: () => boolean, ms = 2000) => {
  const end = Date.now() + ms;
  while (!check() && Date.now() < end) await new Promise((r) => setTimeout(r, 5));
  expect(check()).toBe(true);
};

/** A view of `doc` with `extension`. */
function open(doc: string, extension: Extension): EditorView {
  const parent = document.createElement("div");
  document.body.append(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({ doc, extensions: extension }),
  });
  views.push(view);
  return view;
}

/** Each coloured part of `view`, as `[text, token]`. */
const painted = (view: EditorView) =>
  [...view.contentDOM.querySelectorAll("[class^='tok-']")].map((span) => [
    span.textContent,
    span.className.replace("tok-", ""),
  ]);

const note = (view: EditorView) => view.dom.querySelector(".grammar-stopped")?.textContent ?? null;

/** A grammar of the one state `start` holding `rules`. */
const of = (name: string, rules: GrammarRule[]): PluginGrammar => ({
  plugin: "p",
  file: `grammars/${name.toLowerCase()}.json`,
  name,
  files: [`*.${name.toLowerCase()}`],
  comment: {},
  states: { start: rules },
});

/**
 * A worker run in this thread: each request answered a moment later, unless held (`hold` for the
 * ranges, `holdGrammar` for the grammar too, as a worker still loading), then kept until
 * `release`.
 */
class FakeWorker {
  onmessage: ((event: MessageEvent<GrammarReply>) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  requests: GrammarRequest[] = [];
  held: GrammarRequest[] = [];
  hold = false;
  holdGrammar = false;
  terminated = false;
  private handle = serve((reply) => this.deliver(reply));

  deliver(reply: GrammarReply) {
    queueMicrotask(() => this.onmessage?.({ data: reply } as MessageEvent<GrammarReply>));
  }
  postMessage(request: GrammarRequest) {
    this.requests.push(request);
    const holding = request.type === "lines" ? this.hold : this.holdGrammar;
    if (holding) this.held.push(request);
    else this.handle(request);
  }
  release() {
    this.hold = false;
    this.holdGrammar = false;
    for (const request of this.held.splice(0)) this.handle(request);
  }
  terminate() {
    this.terminated = true;
  }
  /** How many lines each range asked for. */
  ranges() {
    return this.requests.flatMap((r) => (r.type === "lines" ? [r.lines.length] : []));
  }
}

/** Every worker started from now, fake. */
function fakeWorkers(): FakeWorker[] {
  const started: FakeWorker[] = [];
  workers.start = () => {
    const worker = new FakeWorker();
    started.push(worker);
    return worker as unknown as Worker;
  };
  return started;
}

/**
 * Rules that together take seconds on a line of a's, far past the watchdog: the engine itself gives
 * up on one backtracking pattern after a fixed amount of work (about 250 ms here, as long as the
 * watchdog waits: a fast run answered the line as plain before it fired), so there are twenty,
 * each ending in a letter of its own and so given up on by itself.
 */
const slowRules = (pattern: (end: string) => string): GrammarRule[] =>
  [..."ABCDEFGHIJKLMNOPQRST"].map((end) => ({ match: pattern(end), token: "string" }));

const settle = () => new Promise((r) => setTimeout(r, 10));

test("the worker's tokens of the fixture are painted as the theme's classes", async () => {
  const text = readFileSync(join(import.meta.dir, "fixtures", "sample.dusk"), "utf8");
  const view = open(text, grammarLanguage(dusk));
  await until(() => painted(view).length > 0);
  expect(painted(view)).toEqual([
    ["# A sample in Dusk, the mock plugin's language", "comment"],
    ["/* a block comment", "comment"],
    ["   over two lines */", "comment"],
    ["let", "keyword"],
    ["Total", "type"],
    ["=", "operator"],
    ["42", "constant"],
    ["fn", "keyword"],
    ["greet", "function"],
    ["name", "name"],
    ["return", "keyword"],
    ['"hi, \\""', "string"],
    ["+", "operator"],
    ["name", "name"],
    ["let", "keyword"],
    ["ok", "name"],
    ["=", "operator"],
    ["true", "constant"],
    ["!=", "operator"],
    ["nil", "constant"],
  ]);
  // The language: its comment markers for the toggle, no colours of its own.
  expect(view.state.languageDataAt("commentTokens", 0)).toEqual([dusk.comment]);
  expect(getIndentUnit(view.state)).toBe(2);
  expect(note(view)).toBeNull();
});

test("a slow pattern is terminated at 250 ms: the file is plain, and says why", async () => {
  // `(a+)+A` backtracks exponentially on a's without an A (the service refuses it; the
  // watchdog is the guarantee for what its checks miss).
  const slow = of("Slow", [{ match: "x", token: "keyword" }, ...slowRules((end) => `(a+)+${end}`)]);
  const started = Date.now();
  const view = open(`x\n${"a".repeat(40)}c\nx`, grammarHighlight(slow));
  const message = "Slow highlighting stopped: too slow on line 2";
  await until(() => note(view) !== null, 5000);
  const took = Date.now() - started;
  expect(took).toBeGreaterThanOrEqual(WATCHDOG_MS);
  expect(took).toBeLessThan(WATCHDOG_MS + 1500);
  expect(note(view)).toBe(message);
  expect(painted(view)).toEqual([]);
  expect(useHive.getState().grammarStops.map((s) => s.message)).toEqual([message]);
});

test("ranges are at most RANGE_LINES lines and RANGE_CHARS characters", async () => {
  const started = fakeWorkers();
  const grammar = of("Word", [{ match: "w", token: "keyword" }]);
  open(
    Array(RANGE_LINES * 3)
      .fill("w")
      .join("\n"),
    grammarHighlight(grammar),
  );
  await settle();
  const worker = started[0] as FakeWorker;
  expect(worker.requests[0]).toEqual({ type: "grammar", grammar });
  expect(worker.ranges()[0]).toBe(RANGE_LINES);
  // Each range goes on from the state the last one ended in.
  const second = worker.requests[2];
  expect(second?.type === "lines" && second.stack).toEqual(["start"]);
  const long = "w".repeat(RANGE_CHARS * 0.6);
  open([long, long, long].join("\n"), grammarHighlight(grammar));
  await settle();
  // The first line of a range always; then only lines that fit.
  expect((started[1] as FakeWorker).ranges()).toEqual([1, 1, 1]);
});

test("an edit drops its lines and reads again from the first one it changed", async () => {
  const started = fakeWorkers();
  const grammar = of("Word", [{ match: "w+", token: "keyword" }]);
  const view = open("w\nw\nw", grammarHighlight(grammar));
  await until(() => painted(view).length === 3);
  const worker = started[0] as FakeWorker;
  // While a range is read, the text changes: its answer is dropped, then read again.
  worker.hold = true;
  view.dispatch({ changes: { from: 2, insert: "ww " } });
  await settle();
  expect(worker.held).toHaveLength(1);
  // Line 2's parts are gone with its text; line 3 keeps its own.
  expect(painted(view)).toEqual([
    ["w", "keyword"],
    ["w", "keyword"],
  ]);
  view.dispatch({ changes: { from: 0, to: 1, insert: "-" } });
  expect(painted(view)).toEqual([["w", "keyword"]]);
  worker.release();
  await until(() => worker.ranges().length === 3);
  const last = worker.requests.at(-1);
  expect(last?.type === "lines" && last.lines).toEqual(["-", "ww w", "w"]);
  await until(() => painted(view).length === 3);
  expect(painted(view)).toEqual([
    ["ww", "keyword"],
    ["w", "keyword"],
    ["w", "keyword"],
  ]);
  // A line added, then lines removed: the lines after them keep their parts.
  view.dispatch({ changes: { from: 1, insert: "\nw" } });
  expect(painted(view)).toHaveLength(3);
  await until(() => painted(view).length === 4);
  view.dispatch({ changes: { from: 0, to: 3 } });
  expect(view.state.doc.toString()).toBe("\nww w\nw");
  expect(painted(view)).toEqual([
    ["ww", "keyword"],
    ["w", "keyword"],
    ["w", "keyword"],
  ]);
});

test("a stop of one view is every view's, and one stopped before opens plain", async () => {
  const started = fakeWorkers();
  const grammar = of("Word", [{ match: "w", token: "keyword" }]);
  const first = open("w", grammarHighlight(grammar));
  const second = open("w", grammarHighlight(grammar));
  await until(() => painted(first).length === 1 && painted(second).length === 1);
  stopGrammar(grammar, "Word highlighting stopped: too slow on line 9");
  for (const view of [first, second]) {
    expect(note(view)).toBe("Word highlighting stopped: too slow on line 9");
    view.dispatch({ changes: { from: 0, insert: "w" } });
    expect(painted(view)).toEqual([]);
  }
  expect(started.every((w) => w.terminated)).toBe(true);
  // Still stopped: a new view starts no worker.
  const third = open("w", grammarHighlight(grammar));
  expect(started).toHaveLength(2);
  expect(note(third)).toBe("Word highlighting stopped: too slow on line 9");
  // The grammar changed: on again.
  apply({ type: "plugin_grammars", grammars: [{ ...grammar, name: "Word 2" }] });
  const fourth = open("w", grammarHighlight({ ...grammar, name: "Word 2" }));
  await until(() => painted(fourth).length === 1);
  expect(note(fourth)).toBeNull();
});

test("a grammar the worker can't run, or a worker that can't start, stops it", async () => {
  const bad = of("Bad", [{ match: "(", token: "keyword" }]);
  const view = open("(", grammarHighlight(bad));
  await until(() => note(view) !== null);
  expect(note(view)).toMatch(/^Bad highlighting stopped: the pattern "\(" is refused: SyntaxError/);
  const started = fakeWorkers();
  const broken = of("Broken", [{ match: "w", token: "keyword" }]);
  const other = open("w", grammarHighlight(broken));
  (started[0] as FakeWorker).onerror?.(new Event("error"));
  expect(note(other)).toBe("Broken highlighting stopped: its reader could not start");
});

test("an answer for no range, or after the end, changes nothing", async () => {
  const started = fakeWorkers();
  const grammar = of("Word", [{ match: "w", token: "keyword" }]);
  const view = open("w", grammarHighlight(grammar));
  await until(() => painted(view).length === 1);
  const worker = started[0] as FakeWorker;
  const reply: GrammarReply = { type: "line", id: 999_999, index: 0, tokens: [], stack: [] };
  worker.deliver(reply);
  await settle();
  expect(painted(view)).toHaveLength(1);
  // Closed: the worker ends (once no new state of the view took it), and what it still sends
  // is dropped.
  view.destroy();
  await settle();
  expect(worker.terminated).toBe(true);
  worker.deliver({ type: "error", message: "late" });
  await settle();
  expect(useHive.getState().grammarStops).toEqual([]);
  // Nor does a later stop reach it.
  stopGrammar(grammar, "stopped");
  expect(note(view)).toBeNull();
});

test("a file name's plugin language comes after every built-in", () => {
  expect(matches("*.dusk", "a.dusk")).toBe(true);
  expect(matches("*.dusk", ".dusk")).toBe(false);
  expect(matches("*.dusk", "a.dusky")).toBe(false);
  expect(matches("Duskfile", "Duskfile")).toBe(true);
  expect(matches("Duskfile", "duskfile")).toBe(false);
  const other: PluginGrammar = { ...dusk, plugin: "z", name: "Other", files: ["*.dusk", "*.ts"] };
  const found = pluginLanguage([dusk, other], "a.dusk");
  expect(found).toBeInstanceOf(LanguageDescription);
  expect(found?.name).toBe("Dusk");
  // The same grammar, sent again unchanged, keeps its description (and so its view's language).
  expect(pluginLanguage([{ ...dusk }], "a.dusk")).toBe(found);
  expect(pluginLanguage([dusk], "a.txt")).toBeNull();
  // Through the editor's lookup: a built-in wins, a plugin's is next, none without grammars.
  expect(languageFor("src/a.ts", [other])?.name).toBe("TypeScript");
  expect(languageFor("src/a.dusk", [dusk])?.name).toBe("Dusk");
  expect(languageFor("src/a.dusk")).toBeNull();
});

test("a slow alternation the service's simplified form would hide is stopped too", async () => {
  // `(a|a)+A?$`: `regex-syntax` reads it as `a+A?$`; JavaScript tries both branches at each a.
  const slow = of(
    "Twice",
    slowRules((end) => `(a|a)+${end}?$`),
  );
  const view = open(`${"a".repeat(40)}c`, grammarHighlight(slow));
  await until(() => note(view) !== null, 5000);
  expect(note(view)).toBe("Twice highlighting stopped: too slow on line 1");
});

test("the watchdog waits for the grammar to compile, and never counts a busy window", async () => {
  const started = fakeWorkers();
  const grammar = of("Word", [{ match: "w", token: "keyword" }]);
  // A worker still loading or compiling for longer than the watchdog's time: no range is timed.
  workers.start = () => {
    const worker = new FakeWorker();
    worker.holdGrammar = true;
    started.push(worker);
    return worker as unknown as Worker;
  };
  const view = open("w", grammarHighlight(grammar));
  await new Promise((r) => setTimeout(r, WATCHDOG_MS + 150));
  const worker = started[0] as FakeWorker;
  expect(worker.ranges()).toEqual([]);
  worker.release();
  await until(() => painted(view).length === 1);
  expect(note(view)).toBeNull();
  // A range out, then the window busy for longer than the watchdog's time: the worker's
  // answers (released only after the late look) still count.
  worker.hold = true;
  view.dispatch({ changes: { from: 0, insert: "w" } });
  await until(() => worker.held.length === 1);
  const busy = performance.now() + WATCHDOG_MS + 150;
  while (performance.now() < busy) {}
  await new Promise((r) => setTimeout(r, TICK_MS * 2));
  expect(note(view)).toBeNull();
  worker.release();
  await until(() => painted(view).length === 1 && painted(view)[0]?.[0] === "ww");
  expect(useHive.getState().grammarStops).toEqual([]);
});

test("a view keeps its worker, and its tokens for the same text, from one state to the next", async () => {
  const started = fakeWorkers();
  const grammar = of("Word", [{ match: "w+", token: "keyword" }]);
  const view = open("w\nw", grammarHighlight(grammar));
  await until(() => painted(view).length === 2);
  const state = (doc: string, g = grammar) =>
    EditorState.create({ doc, extensions: grammarHighlight(g) });
  // The same text (the viewer's `show` of an unchanged file): painted at once, no new worker.
  view.setState(state("w\nw"));
  expect(painted(view)).toHaveLength(2);
  // Another text: the same worker reads it.
  view.setState(state("ww"));
  await until(() => painted(view).length === 1);
  expect(started).toHaveLength(1);
  expect((started[0] as FakeWorker).terminated).toBe(false);
  // Another grammar: the old worker ends, a new one starts.
  const other = of("Other", [{ match: "w", token: "string" }]);
  view.setState(state("w", other));
  expect((started[0] as FakeWorker).terminated).toBe(true);
  await until(() => painted(view).length === 1 && painted(view)[0]?.[1] === "string");
  expect(started).toHaveLength(2);
  // A stopped grammar takes none: the parked worker ends.
  view.setState(state("w", other));
  stopGrammar(other, "stopped");
  view.setState(state("w", other));
  expect((started[1] as FakeWorker).terminated).toBe(true);
});

test("an edit's lines are replaced without spreading them, however many", () => {
  expect(replaced(["a", "b", "c", "d"], 1, 2, 3)).toEqual([
    "a",
    undefined,
    undefined,
    undefined,
    "d",
  ]);
  expect(replaced(["a", "b", "c"], 0, 1, 0)).toEqual([undefined, "c"]);
  // A paste of a million lines: more than a call can take arguments.
  const pasted = replaced(["a", "b"], 1, 1, 1_000_000);
  expect(pasted).toHaveLength(1_000_001);
  expect(pasted[0]).toBe("a");
  expect(pasted[1_000_000]).toBeUndefined();
});

test("only the grammars sent last keep a language description", () => {
  const first = of("First", [{ match: "f", token: "keyword" }]);
  const second = of("Second", [{ match: "s", token: "keyword" }]);
  apply({ type: "plugin_grammars", grammars: [first, second] });
  pluginLanguage([first, second], "a.first");
  pluginLanguage([first, second], "a.second");
  expect(describedCount()).toBeGreaterThanOrEqual(2);
  apply({ type: "plugin_grammars", grammars: [second] });
  const kept = describedCount();
  apply({ type: "plugin_grammars", grammars: [] });
  expect(describedCount()).toBe(0);
  expect(kept).toBe(1);
});

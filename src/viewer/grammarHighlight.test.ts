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
  grammarHighlight,
  grammarLanguage,
  matches,
  pluginLanguage,
  RANGE_CHARS,
  RANGE_LINES,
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
 * A worker run in this thread: each request answered a moment later, unless `held`, then kept
 * until `release`.
 */
class FakeWorker {
  onmessage: ((event: MessageEvent<GrammarReply>) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  requests: GrammarRequest[] = [];
  held: GrammarRequest[] = [];
  hold = false;
  terminated = false;
  private handle = serve((reply) => this.deliver(reply));

  deliver(reply: GrammarReply) {
    queueMicrotask(() => this.onmessage?.({ data: reply } as MessageEvent<GrammarReply>));
  }
  postMessage(request: GrammarRequest) {
    this.requests.push(request);
    if (this.hold && request.type === "lines") this.held.push(request);
    else this.handle(request);
  }
  release() {
    this.hold = false;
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
  // `(a+)+b` backtracks exponentially on a's without a b (the service refuses it; the
  // watchdog is the guarantee for what its checks miss).
  const slow = of("Slow", [
    { match: "x", token: "keyword" },
    { match: "(a+)+b", token: "string" },
  ]);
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
  // Closed: the worker ends, and what it still sends is dropped.
  view.destroy();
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

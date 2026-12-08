import { LanguageDescription, LanguageSupport, StreamLanguage } from "@codemirror/language";
import { type Extension, RangeSetBuilder, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  type EditorView,
  type PluginValue,
  showPanel,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import type { GrammarToken, PluginGrammar } from "../protocol";
import { stopGrammar, stopKey, useHive } from "../store";
import type { Stack, Token } from "./grammarTokens";
import type { GrammarReply, GrammarRequest } from "./grammarWorker";

/**
 * A plugin's language in the editor (31.2b, spike §5.1): its grammar, checked by the service, is
 * read in a Web Worker (`grammarWorker.ts`), a range of lines at a time from the top to a little
 * past what is shown, and a `ViewPlugin` paints the tokens it answers as the theme's `tok-*`
 * classes. A range that takes more than 250 ms terminates the worker: the grammar is stopped
 * (`stopGrammar`), its files show plain text with a note saying why, until it changes. Built-in
 * languages keep CodeMirror's own parsing.
 */

/** How long a range of lines may take before the worker is terminated. */
export const WATCHDOG_MS = 250;
/** The most lines, and characters, of one range. */
export const RANGE_LINES = 100;
export const RANGE_CHARS = 20_000;
/** How many lines past the last one shown are read ahead. */
export const AHEAD = 100;

/**
 * Starts Hive's worker for a grammar (Vite bundles it from this exact form); tests may put a
 * worker of their own.
 */
export const workers = {
  start: (): Worker =>
    new Worker(new URL("./grammarWorker.ts", import.meta.url), { type: "module" }),
};

/** One mark per token, shared by every view. */
const MARKS = Object.fromEntries(
  (
    ["keyword", "name", "function", "constant", "type", "operator", "comment", "string"] as const
  ).map((token) => [token, Decoration.mark({ class: `tok-${token}` })]),
) as Record<Exclude<GrammarToken, "plain">, Decoration>;

/** The stop of the grammar `key`, if it was stopped. */
const stopOf = (key: string) => useHive.getState().grammarStops.find((s) => s.key === key) ?? null;

/** Sets the note under a stopped grammar's file. */
const setNote = StateEffect.define<string>();
/** Asks the highlighter's decorations to be built again (new tokens came). */
const refresh = StateEffect.define<null>();

/** The note shown when the grammar `key` is stopped: why, as the stop says. */
function note(key: string) {
  return StateField.define<string | null>({
    create: () => stopOf(key)?.message ?? null,
    update(value, tr) {
      for (const effect of tr.effects) if (effect.is(setNote)) value = effect.value;
      return value;
    },
    provide: (field) =>
      showPanel.from(field, (message) =>
        message === null
          ? null
          : () => {
              const dom = document.createElement("div");
              dom.className = "grammar-stopped";
              dom.setAttribute("role", "status");
              dom.textContent = message;
              return { dom, top: true };
            },
      ),
  });
}

/** A range the worker is reading. */
type Reading = {
  id: number;
  /** Its first line (0-based) and how many. */
  from: number;
  count: number;
  /** How many lines it answered so far. */
  got: number;
  /** The text's edits when asked: an answer about an older text is dropped. */
  edits: number;
  /** The watchdog. */
  timer?: ReturnType<typeof setTimeout>;
};

let lastId = 0;

/** Paints a view's text with `grammar`'s tokens, read by a worker of its own. */
class Highlighter implements PluginValue {
  decorations: DecorationSet = Decoration.none;
  /** Each line's tokens (0-based), and the state it ends in. */
  private tokens: (Token[] | undefined)[] = [];
  private ends: (Stack | undefined)[] = [];
  /** Lines `[0, frontier)` are read from their true state. */
  private frontier = 0;
  private edits = 0;
  private reading: Reading | null = null;
  private worker: Worker | null = null;
  private stopped = false;
  private readonly unsubscribe: () => void;

  constructor(
    private readonly view: EditorView,
    private readonly grammar: PluginGrammar,
    key: string,
  ) {
    // Stopped by any view: off in every one.
    this.unsubscribe = useHive.subscribe((s) => {
      const stop = s.grammarStops.find((stop) => stop.key === key);
      if (stop) this.stop(stop.message);
    });
    if (stopOf(key)) {
      this.stopped = true;
      return;
    }
    const worker = workers.start();
    this.worker = worker;
    worker.onmessage = (event: MessageEvent<GrammarReply>) => this.answer(event.data);
    worker.onerror = () =>
      stopGrammar(grammar, `${grammar.name} highlighting stopped: its reader could not start`);
    this.post({ type: "grammar", grammar });
    this.read();
  }

  private post(request: GrammarRequest) {
    this.worker?.postMessage(request);
  }

  update(u: ViewUpdate) {
    if (u.docChanged) this.edited(u);
    const refreshed = u.transactions.some((tr) => tr.effects.some((e) => e.is(refresh)));
    if (u.docChanged || u.viewportChanged || refreshed) this.decorations = this.build();
    this.read();
  }

  /** Drops what an edit changed: its lines' tokens, and the state from its first line on. */
  private edited(u: ViewUpdate) {
    let first = Number.POSITIVE_INFINITY;
    let oldLast = 0;
    let newLast = 0;
    u.changes.iterChangedRanges((fromA, toA, _fromB, toB) => {
      first = Math.min(first, u.startState.doc.lineAt(fromA).number - 1);
      oldLast = u.startState.doc.lineAt(toA).number - 1;
      newLast = u.state.doc.lineAt(toB).number - 1;
    });
    const fresh = Array<undefined>(newLast - first + 1).fill(undefined);
    this.tokens.splice(first, oldLast - first + 1, ...fresh);
    this.ends.splice(first, oldLast - first + 1, ...fresh);
    this.frontier = Math.min(this.frontier, first);
    this.edits++;
  }

  /** The marks of the lines shown that have tokens (an edited line's are gone until read). */
  private build(): DecorationSet {
    const builder = new RangeSetBuilder<Decoration>();
    const doc = this.view.state.doc;
    for (const { from, to } of this.view.visibleRanges) {
      for (let n = doc.lineAt(from).number; n <= doc.lineAt(to).number; n++) {
        const line = doc.line(n);
        for (const [start, end, token] of this.tokens[n - 1] ?? []) {
          builder.add(line.from + start, line.from + end, MARKS[token]);
        }
      }
    }
    return builder.finish();
  }

  /** Asks for the next range to read, when none is being read and lines up to a little past
   * the view are not read yet. */
  private read() {
    if (this.stopped || this.reading) return;
    const doc = this.view.state.doc;
    const target = Math.min(doc.lines, doc.lineAt(this.view.viewport.to).number + AHEAD);
    if (this.frontier >= target) return;
    const lines: string[] = [];
    let chars = 0;
    for (let n = this.frontier; n < target && lines.length < RANGE_LINES; n++) {
      const text = doc.line(n + 1).text;
      if (lines.length > 0 && chars + text.length > RANGE_CHARS) break;
      lines.push(text);
      chars += text.length;
    }
    const id = ++lastId;
    const stack = this.ends[this.frontier - 1] ?? ["start"];
    const count = lines.length;
    const reading: Reading = { id, from: this.frontier, count, got: 0, edits: this.edits };
    reading.timer = setTimeout(() => this.tooSlow(reading), WATCHDOG_MS);
    this.reading = reading;
    this.post({ type: "lines", id, lines, stack });
  }

  private answer(reply: GrammarReply) {
    // A message already on its way when the worker was ended.
    if (!this.worker) return;
    if (reply.type === "error") {
      stopGrammar(this.grammar, `${this.grammar.name} highlighting stopped: ${reply.message}`);
      return;
    }
    const reading = this.reading;
    if (!reading || reply.id !== reading.id) return;
    reading.got = reply.index + 1;
    const line = reading.from + reply.index;
    if (reading.edits === this.edits && line === this.frontier) {
      this.tokens[line] = reply.tokens;
      this.ends[line] = reply.stack;
      this.frontier = line + 1;
    }
    if (reading.got < reading.count) return;
    clearTimeout(reading.timer);
    this.reading = null;
    this.view.dispatch({ effects: refresh.of(null) });
  }

  /** The watchdog: the line the worker was on (`reading`'s first unanswered) took too long. */
  private tooSlow(reading: Reading) {
    const line = reading.from + reading.got + 1;
    stopGrammar(
      this.grammar,
      `${this.grammar.name} highlighting stopped: too slow on line ${line}`,
    );
  }

  /** Stops reading: the worker ends, the text is plain, the note says why. */
  private stop(message: string) {
    if (this.stopped) return;
    this.stopped = true;
    this.end();
    this.tokens = [];
    this.ends = [];
    this.decorations = Decoration.none;
    this.view.dispatch({ effects: setNote.of(message) });
  }

  private end() {
    if (this.reading) clearTimeout(this.reading.timer);
    this.reading = null;
    this.worker?.terminate();
    this.worker = null;
  }

  destroy() {
    this.unsubscribe();
    this.end();
  }
}

/** The highlighting of `grammar`: its worker's tokens, and the note once stopped. */
export function grammarHighlight(grammar: PluginGrammar): Extension {
  const key = stopKey(grammar);
  const plugin = ViewPlugin.define((view) => new Highlighter(view, grammar, key), {
    decorations: (h) => h.decorations,
  });
  return [plugin, note(key)];
}

/**
 * `grammar` as the editor's language: its comment markers, and text the worker colours (the
 * language itself reads every line as plain).
 */
export function grammarLanguage(grammar: PluginGrammar): LanguageSupport {
  const language = StreamLanguage.define<null>({
    name: grammar.name,
    token(stream) {
      stream.skipToEnd();
      return null;
    },
    languageData: { commentTokens: grammar.comment },
  });
  return new LanguageSupport(language, grammarHighlight(grammar));
}

/** Each grammar's description, by the grammar as sent: one unchanged keeps its language. */
const descriptions = new Map<string, LanguageDescription>();

/** `grammar`'s language description, loaded as `grammarLanguage`. */
function descriptionOf(grammar: PluginGrammar): LanguageDescription {
  const key = stopKey(grammar);
  let found = descriptions.get(key);
  if (!found) {
    found = LanguageDescription.of({
      name: grammar.name,
      load: async () => grammarLanguage(grammar),
    });
    descriptions.set(key, found);
  }
  return found;
}

/** Whether the file name `name` matches `pattern`: `*.ext` its ending, else the whole name. */
export function matches(pattern: string, name: string): boolean {
  if (!pattern.startsWith("*")) return pattern === name;
  const ending = pattern.slice(1);
  return name.length > ending.length && name.endsWith(ending);
}

/** The language of the plugin grammar (the first, by plugin) for the file name `name`, if any. */
export function pluginLanguage(
  grammars: readonly PluginGrammar[],
  name: string,
): LanguageDescription | null {
  const grammar = grammars.find((g) => g.files.some((pattern) => matches(pattern, name)));
  return grammar ? descriptionOf(grammar) : null;
}

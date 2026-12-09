import { LanguageDescription, LanguageSupport, StreamLanguage } from "@codemirror/language";
import {
  type Extension,
  RangeSetBuilder,
  StateEffect,
  StateField,
  type Text,
} from "@codemirror/state";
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
 * (`stopGrammar`), its files show plain text with a note saying why, until it changes. The time
 * counts only once the worker has compiled the grammar, and only while the window is free to
 * read its answers. A view keeps its worker (and, for the same text, its tokens) from one state
 * to the next. Built-in languages keep CodeMirror's own parsing.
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
  /** How long the worker has had it while the window was free to read its answers. */
  waited: number;
  /** When the watchdog last looked (`performance.now()`), and its next look. */
  last: number;
  timer?: ReturnType<typeof setTimeout>;
};

/**
 * `lines` with `[first, oldLast]` replaced by `[first, newLast]` of nothing read yet: rebuilt,
 * never spliced with a spread, which a paste of many lines would make too many arguments.
 */
export function replaced<T>(lines: T[], first: number, oldLast: number, newLast: number) {
  const fresh = new Array<T | undefined>(newLast - first + 1);
  return (lines.slice(0, first) as (T | undefined)[]).concat(fresh, lines.slice(oldLast + 1));
}

/** How often the watchdog looks. */
export const TICK_MS = 50;

let lastId = 0;

/**
 * What a view's highlighter leaves when it ends: its worker, and what it read of `doc`. A new
 * state of the same view (each `show` of the viewer) takes it within the same turn, for the same
 * grammar; otherwise the worker ends.
 */
type Parked = {
  key: string;
  worker: Worker;
  ready: boolean;
  doc: Text;
  tokens: (Token[] | undefined)[];
  ends: (Stack | undefined)[];
  frontier: number;
};
const parked = new Map<EditorView, Parked>();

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
  /** Whether the worker compiled the grammar: no range is timed before. */
  private ready = false;
  private stopped = false;
  private doc: Text;
  private readonly unsubscribe: () => void;

  constructor(
    private readonly view: EditorView,
    private readonly grammar: PluginGrammar,
    private readonly key: string,
  ) {
    this.doc = view.state.doc;
    // Stopped by any view: off in every one.
    this.unsubscribe = useHive.subscribe((s) => {
      const stop = s.grammarStops.find((stop) => stop.key === key);
      if (stop) this.stop(stop.message);
    });
    const kept = parked.get(view);
    parked.delete(view);
    const usable = kept?.key === key && !stopOf(key) ? kept : undefined;
    if (kept !== usable) kept?.worker.terminate();
    if (stopOf(key)) {
      this.stopped = true;
      return;
    }
    if (usable) {
      this.adopt(usable);
    } else {
      this.worker = workers.start();
      this.post({ type: "grammar", grammar });
    }
    const worker = this.worker as Worker;
    worker.onmessage = (event: MessageEvent<GrammarReply>) => this.answer(event.data);
    worker.onerror = () =>
      stopGrammar(grammar, `${grammar.name} highlighting stopped: its reader could not start`);
    this.read();
  }

  /** Takes the worker of the view's last state, and what it read when the text is the same. */
  private adopt(kept: Parked) {
    this.worker = kept.worker;
    this.ready = kept.ready;
    if (!kept.doc.eq(this.doc)) return;
    this.tokens = kept.tokens;
    this.ends = kept.ends;
    this.frontier = kept.frontier;
    this.decorations = this.build();
  }

  private post(request: GrammarRequest) {
    this.worker?.postMessage(request);
  }

  update(u: ViewUpdate) {
    this.doc = u.state.doc;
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
    this.tokens = replaced(this.tokens, first, oldLast, newLast);
    this.ends = replaced(this.ends, first, oldLast, newLast);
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

  /** Asks for the next range to read, when the worker is ready, none is being read and lines up
   * to a little past the view are not read yet. */
  private read() {
    if (this.stopped || !this.ready || this.reading) return;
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
    const last = performance.now();
    const reading: Reading = {
      id,
      from: this.frontier,
      count,
      got: 0,
      edits: this.edits,
      waited: 0,
      last,
    };
    this.reading = reading;
    this.post({ type: "lines", id, lines, stack });
    reading.timer = setTimeout(() => this.tick(reading), TICK_MS);
  }

  /**
   * The watchdog's look: the time since the last one counts, at most one tick of it, so a window
   * busy elsewhere (which reads none of the worker's answers meanwhile) never adds up to a stop.
   */
  private tick(reading: Reading) {
    const now = performance.now();
    reading.waited += Math.min(now - reading.last, TICK_MS);
    reading.last = now;
    if (reading.waited >= WATCHDOG_MS) this.tooSlow(reading);
    else reading.timer = setTimeout(() => this.tick(reading), TICK_MS);
  }

  private answer(reply: GrammarReply) {
    // A message already on its way when the worker was ended.
    if (!this.worker) return;
    if (reply.type === "error") {
      stopGrammar(this.grammar, `${this.grammar.name} highlighting stopped: ${reply.message}`);
      return;
    }
    if (reply.type === "ready") {
      this.ready = true;
      this.read();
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
    this.worker?.terminate();
    this.worker = null;
    this.tokens = [];
    this.ends = [];
    this.decorations = Decoration.none;
    this.view.dispatch({ effects: setNote.of(message) });
  }

  /** No range read any more. */
  private end() {
    if (this.reading) clearTimeout(this.reading.timer);
    this.reading = null;
  }

  destroy() {
    this.unsubscribe();
    this.end();
    const worker = this.worker;
    this.worker = null;
    if (!worker) return;
    // Left for the view's next state (a range still read is dropped: its answers name it);
    // nobody takes it this turn, it ends.
    const kept: Parked = {
      key: this.key,
      worker,
      ready: this.ready,
      doc: this.doc,
      tokens: this.tokens,
      ends: this.ends,
      frontier: this.frontier,
    };
    parked.set(this.view, kept);
    setTimeout(() => {
      if (parked.get(this.view) !== kept) return;
      parked.delete(this.view);
      worker.terminate();
    });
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

// Only the grammars sent last keep a description: a changed or removed one's goes.
useHive.subscribe((s, prev) => {
  if (s.plugins.grammars === prev.plugins.grammars) return;
  const keys = new Set(s.plugins.grammars.map(stopKey));
  for (const key of descriptions.keys()) if (!keys.has(key)) descriptions.delete(key);
});

/** How many grammar descriptions are kept (for the tests). */
export const describedCount = () => descriptions.size;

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

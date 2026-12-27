import type { ILink, ILinkProvider, ITerminalAddon, Terminal } from "@xterm/xterm";
import type { TerminalPaths } from "./protocol";
import { transport } from "./transport";
import { nextQueryId } from "./viewer/codeSync";
import { openAt } from "./viewer/references";
import { commandKey } from "./window";

// 36.19: ⌘-click (Ctrl+click off macOS) on a file's path a terminal printed (`src/a.ts:42:7`)
// opens it at that line. Here only the words that look like one are found, on the line under the
// mouse; the service says which name a file of the terminal's worktree. It is asked on hover,
// never on output, one question at a time.

/** The longest word looked at (UTF-16 units), and the most of a line asked about at once. */
const LONGEST = 1024;
/** Mirrors `hive_protocol::PATHS_LIMIT`. */
const MOST = 32;
/** How long an unanswered question holds back the next (ms): a dropped link never answers. */
const LOST = 5000;
/** How long an answer serves the same words again (ms): a row drawn anew under the mouse. */
const KEPT = 2000;

/** A word of a line that may name a file: `line.slice(start, end)`. */
export type Word = { text: string; start: number; end: number };

/** What ends a word: spaces, quotes, commas, `<>|` and the lines of a table. */
const WORDS = /[^\s"'`“”‘’«»<>|,;\u2500-\u257f]+/g;
/** A path, with the `:line` or `:line:col` after it: what follows (`:const x`) is not its. */
const PATH = /^[^:]+(?::\d{1,9}(?::\d{1,9})?(?=:|$))?/;
const PAIRS = ["()", "[]", "{}"];

const count = (text: string, char: string) => text.split(char).length - 1;

/** `word` without the punctuation around it: `(src/a.ts:42).` is `src/a.ts:42`. */
function trim({ text, start, end }: Word): Word {
  const last = text.at(-1) ?? "";
  if (/[.:!?]/.test(last)) return trim({ text: text.slice(0, -1), start, end: end - 1 });
  for (const [open, close] of PAIRS) {
    const more = count(text, open) - count(text, close);
    // A bracket of the name itself has its pair: `app/(group)/[id]/page.tsx`.
    if (last === close && more < 0) return trim({ text: text.slice(0, -1), start, end: end - 1 });
    if (text[0] === open && (more > 0 || last === close))
      return trim({ text: text.slice(1), start: start + 1, end });
  }
  return { text, start, end };
}

/** The words of `line` that look like a file's path: with a `/`, a `.` inside or a `:line`. */
export function pathsIn(line: string): Word[] {
  const found: Word[] = [];
  for (const { 0: whole, index } of line.matchAll(WORDS)) {
    if (whole.length > LONGEST) continue;
    const word = trim({ text: whole, start: index, end: index + whole.length });
    const text = PATH.exec(word.text)?.[0] ?? "";
    // Not a URL's scheme, a number, a date or a time.
    if (!/[/.:]/.test(text) || !/[^\d./:-]/.test(text)) continue;
    found.push({ text, start: word.start, end: word.start + text.length });
  }
  return found;
}

/** The cell of a character: its column and row in the buffer (0-based), and its width. */
type Cell = { x: number; y: number; width: number };

/** The rows wrapped into one line with row `y` (0-based), as one text, and each unit's cell. */
function lineAt(term: Terminal, y: number): { text: string; cells: Cell[] } {
  const buffer = term.buffer.active;
  // Past these, a word that reaches row `y` is over `LONGEST` anyway.
  const most = Math.ceil(LONGEST / term.cols);
  let from = y;
  while (from > 0 && y - from < most && buffer.getLine(from)?.isWrapped) from--;
  let text = "";
  const cells: Cell[] = [];
  for (let row = from; row <= y + most; row++) {
    const line = buffer.getLine(row);
    if (!line || (row > from && !line.isWrapped)) break;
    const wraps = buffer.getLine(row + 1)?.isWrapped;
    for (let x = 0; x < term.cols; x++) {
      const cell = line.getCell(x);
      const chars = cell?.getChars() ?? "";
      const width = cell?.getWidth() ?? 1;
      // The second half of a wide character, or the cell one left when it wrapped whole.
      if (width === 0 || (!chars && wraps && x === term.cols - 1)) continue;
      for (const unit of (chars || " ").split("")) {
        text += unit;
        cells.push({ x, y: row, width });
      }
    }
  }
  return { text, cells };
}

/** Where the word is on screen, as xterm counts: 1-based, both ends in it. */
function rangeOf(word: Word, cells: Cell[]): ILink["range"] {
  const [first, last] = [cells[word.start], cells[word.end - 1]] as [Cell, Cell];
  return {
    start: { x: first.x + 1, y: first.y + 1 },
    end: { x: last.x + last.width, y: last.y + 1 },
  };
}

/** A word as it is on screen. */
type Placed = { text: string; range: ILink["range"] };

/** The words of row `y` (1-based) that look like a path, each with its place. */
function wordsOn(term: Terminal, y: number): Placed[] {
  const { text, cells } = lineAt(term, y - 1);
  return pathsIn(text)
    .map((word) => ({ text: word.text, range: rangeOf(word, cells) }))
    .filter(({ range }) => range.start.y <= y && y <= range.end.y)
    .slice(0, MOST);
}

/** Whether ⌘ (Ctrl off macOS) alone is held: what turns a click into opening the file. */
const opens = (event: MouseEvent | KeyboardEvent) =>
  commandKey(event) && !event.altKey && !event.shiftKey;

/** A row's words asked about, and xterm's callback for its links. */
type Ask = { y: number; words: Placed[]; callback: (links: ILink[] | undefined) => void };

/** What of `ask` the service answers: the same texts have the same answer. */
const textsOf = (ask: Ask) => ask.words.map((word) => word.text);

const all = new Map<number, PathLinks>();

/** `find_paths`' answer (36.19), for the terminal that asked. */
export const pathsAnswered = (message: TerminalPaths) =>
  all.get(message.channel)?.answered(message);

/** What tells whether the command key is held. */
const EVENTS = ["keydown", "keyup", "mousemove"] as const;

/**
 * Terminal `id`'s links to the files it printed. OSC 8 links come before them: xterm's own
 * provider is the first, and its links win where both are.
 */
export class PathLinks implements ITerminalAddon, ILinkProvider {
  private term: Terminal | null = null;
  private provider: { dispose(): void } | null = null;
  /** The question on its way; one at a time. */
  private flight: { query: number; at: number; texts: string[] } | null = null;
  /** The row under the mouse, until its links are given: no other row's are. */
  private latest: Ask | null = null;
  /** The last answer, for a row xterm asks about again as it is drawn anew. */
  private last: { texts: string[]; at: number; answer: TerminalPaths } | null = null;
  private hovered: { link: ILink; there: () => boolean } | null = null;
  private held = false;

  constructor(private readonly id: number) {}

  activate(term: Terminal): void {
    this.term = term;
    this.provider = term.registerLinkProvider(this);
    all.set(this.id, this);
    // Kept while no link is hovered too: one drawn anew shows as the last did. Before the
    // terminal's own listeners, which may hover a link or stop the event.
    for (const type of EVENTS) window.addEventListener(type, this.keys, true);
    window.addEventListener("blur", this.release);
  }

  dispose(): void {
    this.provider?.dispose();
    for (const type of EVENTS) window.removeEventListener(type, this.keys, true);
    window.removeEventListener("blur", this.release);
    this.hovered = null;
    this.latest = null;
    this.term = null;
    all.delete(this.id);
  }

  provideLinks(y: number, callback: Ask["callback"]): void {
    const words = this.term ? wordsOn(this.term, y) : [];
    this.latest = { y, words, callback };
    this.next();
  }

  /** The row under the mouse: its links, from the last answer when it is that one's, or a question. */
  private next(): void {
    const ask = this.latest;
    if (!ask) return;
    const { last, flight } = this;
    const now = performance.now();
    const texts = textsOf(ask);
    if (texts.length === 0) this.give(ask, []);
    else if (last && now - last.at < KEPT && String(last.texts) === String(texts))
      this.give(ask, this.linksOf(ask, last.answer));
    else if (!flight || now - flight.at > LOST) this.ask(texts);
  }

  private give(ask: Ask, links: ILink[]): void {
    this.latest = null;
    ask.callback(links.length > 0 ? links : undefined);
  }

  private ask(texts: string[]): void {
    const query = nextQueryId();
    this.flight = { query, at: performance.now(), texts };
    // Refused (its host's link is down): no links, as when nothing is there.
    const none = { channel: this.id, query, worktree: null, paths: [] };
    transport.findPaths(this.id, query, texts).catch(() => this.answered(none));
  }

  answered(answer: TerminalPaths): void {
    if (this.flight?.query !== answer.query) return;
    this.last = { texts: this.flight.texts, at: performance.now(), answer };
    this.flight = null;
    // Of another row than the one under the mouse now: that one is asked about.
    this.next();
  }

  private linksOf(ask: Ask, { worktree, paths }: TerminalPaths): ILink[] {
    if (worktree === null || !this.term) return [];
    const now = new Set(wordsOn(this.term, ask.y).map((word) => JSON.stringify(word)));
    return ask.words.flatMap((word, i) => {
      const file = paths[i];
      // Printed over since it was asked: it is not there any more.
      if (!file || !now.has(JSON.stringify(word))) return [];
      const line = file.line === null ? null : file.line - 1;
      return [this.link(ask.y, word, () => openAt(worktree, file.path, line))];
    });
  }

  /** Whether row `y` still has `word` where it was: xterm keeps a row's links once it changes. */
  private there(y: number, word: Placed): boolean {
    const now = this.term ? wordsOn(this.term, y) : [];
    return now.some((other) => JSON.stringify(other) === JSON.stringify(word));
  }

  private link(y: number, word: Placed, open: () => void): ILink {
    const there = () => this.there(y, word);
    const link: ILink = {
      ...word,
      decorations: { underline: false, pointerCursor: false },
      // Any other click keeps its meaning; so does a drag, which selected text.
      activate: (event) => {
        const click = event.button === 0 && opens(event) && !this.term?.hasSelection();
        // Once xterm told a program that takes the mouse of the release: the file covers the
        // terminal, which has no place for the mouse from then on.
        if (click && there()) setTimeout(open);
      },
      hover: () => {
        this.hovered = { link, there };
        // xterm puts its own `decorations`, which draw, right after this.
        queueMicrotask(this.decorate);
      },
      leave: () => {
        this.hovered = null;
      },
    };
    return link;
  }

  private readonly keys = (event: MouseEvent | KeyboardEvent) => {
    this.held = opens(event);
    this.decorate();
  };
  /** Another window took the focus, and the key's release with it. */
  private readonly release = () => {
    this.held = false;
    this.decorate();
  };

  /** The link under the mouse is underlined, with a pointer, only while a click would open it. */
  private readonly decorate = () => {
    if (!this.hovered) return;
    const { link, there } = this.hovered;
    const on = this.held && there();
    if (!link.decorations || link.decorations.underline === on) return;
    link.decorations.underline = on;
    link.decorations.pointerCursor = on;
  };
}

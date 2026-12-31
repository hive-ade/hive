import type { Terminal } from "@xterm/xterm";
import {
  before,
  lastText,
  outputEnd,
  type Place,
  Places,
  placeOf,
  type Spot,
  textBetween,
} from "./bufferText";
import { visibleText } from "./plainText";

// Prompt marks (17.25): where a shell's prompts are in a terminal's scrollback, from its
// OSC 133 marks (fish 4 emits them; iTerm2's and Ghostty's shell integrations too). Pure view:
// a line's place exists only in xterm's buffer, so xterm keeps them, for ⌘↑ / ⌘↓ and a bar
// showing how each command ended. What the service acts on (long commands, notifications,
// progress) it reads itself (`crates/hive/src/osc.rs`). What a command printed (38.12) is between
// its start and its end, so it is read from that buffer too.

/** An OSC 133 payload longer than this is ignored: terminal output is untrusted. */
export const MAX_MARK = 256;
/** A terminal keeps at most this many prompts, dropping the oldest. */
export const MAX_PROMPTS = 1000;

/** A command line longer than this, as its shell encodes it, is not told (38.12). */
export const MAX_COMMAND = 4096;

/** What an OSC 133 payload (after `133;`) marks: a prompt, a command's start or its end. */
export type Mark =
  | { kind: "prompt" }
  | { kind: "start"; command?: string }
  | { kind: "end"; exit: number | null }
  | null;

/** The command line fish 4 gives with its mark (`C;cmdline_url=<percent-encoded>`), on one line. */
function commandLine(data: string): string | undefined {
  const [, url] = /;cmdline_url=([^;]*)/.exec(data.slice(0, MAX_COMMAND + MAX_MARK)) ?? [];
  if (!url || url.length > MAX_COMMAND) return undefined;
  try {
    return visibleText(decodeURIComponent(url).replace(/\s+/g, " ")).trim() || undefined;
  } catch {
    return undefined;
  }
}

/** `A` starts a prompt, `C` a command, `D[;<exit>]` ends it; anything else marks nothing. */
export function parseMark(data: string): Mark {
  // However long: with its command line in it, a long command would start nothing (38.12), and
  // the one before it would pass for the last.
  if (data === "C" || data.startsWith("C;")) return { kind: "start", command: commandLine(data) };
  if (data.length > MAX_MARK) return null;
  const [kind, exit] = data.split(";");
  if (kind === "A") return { kind: "prompt" };
  if (kind !== "D") return null;
  return {
    kind: "end",
    exit: exit !== undefined && /^-?\d{1,9}$/.test(exit) ? Number(exit) : null,
  };
}

/** How a command ended, as its prompt's bar shows it; null: the shell gave no status. */
export type Status = "ok" | "failed" | null;

/**
 * Draws a prompt's bar (`.shell-mark`), coloured by its command's `status`: a button for the mouse
 * that opens what can be done with the output (38.12, `TerminalHost`). The keyboard's way there is
 * the palette: Tab in a terminal is the shell's.
 */
export function renderMark(el: HTMLElement, status: Status): void {
  el.classList.add("shell-mark");
  if (status) el.dataset.status = status;
  else delete el.dataset.status;
  el.setAttribute("role", "button");
  el.setAttribute("aria-haspopup", "menu");
  const how = status === "ok" ? ": succeeded" : status === "failed" ? ": failed" : "";
  el.setAttribute("aria-label", `Command output${how}`);
  el.title = `Command output${how}`;
}

/**
 * What is not in an output (38.12): its beginning, gone from the scrollback (`dropped`), wiped by
 * the command itself when it cleared the screen (`cleared`), or over the limit (`long`).
 */
export type Missing = "dropped" | "cleared" | "long";

/** What a finished command printed. */
export type Output = {
  /** Its command line, when the shell tells it (fish 4), untrusted, on one line. */
  command: string | null;
  exit: number | null;
  text: string;
  missing: Missing | null;
};

/** Why there is no output to give. */
export type NoOutput = "unmarked" | "none" | "running" | "gone" | "empty";

/**
 * Where an output starts: at a spot; on the buffer's first row since the command cleared the screen
 * (`top`) or the scrollback dropped its start (`dropped`); null when that cannot be told.
 */
type Start = Spot | "top" | "dropped" | null;

/** A prompt and the command run at it. */
export type Block = {
  /** Its prompt; null for a command whose prompt was erased or never marked. */
  prompt: Spot | null;
  /** How its command ended; undefined until it did. */
  status?: Status;
  exit: number | null;
  command: string | null;
  /** A command was run at it. */
  ran: boolean;
  start: Start;
  end: Spot | null;
  /** The command cleared the screen after it had printed something. */
  cleared: boolean;
  /** Its prompt has its bar. */
  barred: boolean;
};

const block = (prompt: Spot | null): Block => ({
  prompt,
  exit: null,
  command: null,
  ran: false,
  start: null,
  end: null,
  cleared: false,
  barred: false,
});

const isSpot = (start: Start | undefined): start is Spot => typeof start === "object" && !!start;
/** The spots of what `b`'s command printed. */
const printed = (b: Block): Spot[] => [b.start, b.end].filter(isSpot);
/** After every place. */
const END: Place = { row: Number.POSITIVE_INFINITY, col: 0 };

/**
 * A terminal's prompts, in order, the jumps between them, and what their commands printed.
 *
 * Anything on the screen can send these marks, move the cursor over older text and move that text
 * (38.12). So a command's output only starts past the `floor`: the furthest place the text of the
 * commands before it can be, kept even for the ones forgotten. When where that is cannot be told,
 * there is no output to give, rather than another command's.
 */
export class Marks {
  /** The prompts and their commands, oldest first; at most `MAX_PROMPTS`. */
  private blocks: Block[] = [];
  /** The one whose command started and has not ended. */
  private running: Block | null = null;
  /** The shell itself ended: nothing ends what still runs. */
  private closed = false;
  /** The blocks by their bars. */
  private readonly bars = new WeakMap<Element, Block>();
  private readonly places: Places;
  private floor: Spot | null = null;
  /** Rows at the floor moved and it did not: until the next mark, it is the screen's end. */
  private moved = false;
  /** The rows of the screen that scroll (`CSI r`), when they are not all of it. */
  private region: { top: number } | null = null;

  constructor(private readonly term: Terminal) {
    term.parser.registerOscHandler(133, (data) => {
      this.safely(() => this.mark(parseMark(data)));
      return true;
    });
    // Each before xterm's own, which still runs (false). What moves or erases rows, first told to
    // the places on them: xterm drops the markers of the rows it erases, and moves rows without
    // their markers where only a part of the screen scrolls, or `ESC M` scrolls it down.
    const hook = (id: { prefix?: string; intermediates?: string; final: string }) => ({
      csi: (act: (params: (number | number[])[]) => void) =>
        term.parser.registerCsiHandler(id, (params) => {
          this.safely(() => act(params));
          return false;
        }),
      esc: (act: () => void) =>
        term.parser.registerEscHandler(id, () => {
          this.safely(act);
          return false;
        }),
    });
    hook({ final: "J" }).csi(([what]) => this.erasing(what));
    hook({ prefix: "?", final: "J" }).csi(() => this.shifting(0));
    hook({ final: "S" }).csi(([rows]) => this.scrolling(Number(rows) || 1));
    hook({ final: "T" }).csi(() => this.shifting(0));
    hook({ final: "L" }).csi(() => this.shifting(this.term.buffer.active.cursorY));
    hook({ final: "M" }).csi(() => this.shifting(this.term.buffer.active.cursorY));
    hook({ final: "M" }).esc(() => {
      if (this.term.buffer.active.cursorY === 0 || this.region) this.shifting(0);
    });
    // What moves cells along rows: all of xterm's own that do.
    hook({ final: "@" }).csi(() => this.sliding(true));
    hook({ final: "P" }).csi(() => this.sliding(false));
    hook({ intermediates: " ", final: "A" }).csi(() => this.sliding(true, true));
    hook({ intermediates: " ", final: "@" }).csi(() => this.sliding(false, true));
    hook({ intermediates: "'", final: "}" }).csi(() => this.sliding(true, true));
    hook({ intermediates: "'", final: "~" }).csi(() => this.sliding(false, true));
    hook({ final: "h" }).csi((modes) => modes.includes(4) && this.sliding(true, true));
    hook({ final: "r" }).csi(([top, bottom]) => this.regioned(Number(top), Number(bottom)));
    hook({ intermediates: "!", final: "p" }).csi(() => this.regioned(1, 0));
    hook({ final: "c" }).esc(() => this.reset());
    // Insert mode is of both screens: set in a full-screen program's, it holds in this one again.
    term.buffer.onBufferChange(({ type }) => {
      if (type === "normal" && term.modes.insertMode) this.safely(() => this.sliding(true, true));
    });
    term.onResize(() => {
      this.region = null;
    });
    this.places = new Places(term, () => [
      ...this.blocks.flatMap(printed),
      ...(this.floor ? [this.floor] : []),
    ]);
  }

  /**
   * Runs `act`, called from xterm's parser, where an error would stop the terminal for good: with
   * one, no output so far is to be told, and the floor is the screen's end.
   */
  private safely(act: () => void): void {
    try {
      act();
    } catch {
      for (const b of this.blocks) this.forget(b);
      this.moved = true;
    }
  }

  /** Where `spot` is, when it still is somewhere and that can be told. */
  private where(spot: Spot | null): Place | null {
    const at = spot && placeOf(this.term.buffer.normal, spot);
    return at === "dropped" ? null : at;
  }

  /** The line of `b`'s prompt; null once it is gone, or for one that never was. */
  private promptLine(b: Block): number | null {
    return this.where(b.prompt)?.row ?? null;
  }

  /**
   * The line of each prompt still in the buffer, and its command's status (undefined until it
   * ended).
   */
  list(): { line: number; status?: Status }[] {
    return this.blocks.flatMap((b) => {
      const line = this.promptLine(b);
      return line === null ? [] : [{ line, status: b.status }];
    });
  }

  private mark(mark: Mark): void {
    const at = this.cursor();
    const last = this.blocks.at(-1);
    if (mark?.kind === "prompt") {
      // A shell that does not mark the end: its next prompt is it, with no status.
      if (this.running) this.ended(this.running);
      // The same prompt drawn again is no other one.
      else if (at && last && !last.ran && this.isAt(last.prompt, at)) return;
      this.running = null;
      if (at) this.overwritten(at);
      // In a full-screen program's screen, which keeps nothing, there is none.
      this.add(block(at && this.places.keep(at)));
    } else if (mark?.kind === "start") {
      if (this.running) this.forget(this.running);
      const run = last && !last.ran ? last : this.add(block(null));
      run.ran = true;
      run.command = mark.command ?? null;
      run.start = at && this.startAt(at);
      this.running = run;
    } else if (mark?.kind === "end") {
      // One with nothing to end, before any new prompt: a program marked its own end, and the
      // shell's comes now. What is between them is its output too.
      const run = this.running ?? (last?.ran ? last : null);
      if (!run) return;
      if (run === this.running) this.ended(run);
      else this.extended(run);
      this.running = null;
      run.exit = mark.exit;
      run.status = mark.exit === null ? null : mark.exit === 0 ? "ok" : "failed";
      this.bar(run);
    }
  }

  private isAt(spot: Spot | null, place: Place): boolean {
    const at = this.where(spot);
    return at !== null && at.row === place.row && at.col === place.col;
  }

  /** Draws the bar of `run` at its prompt, once. */
  private bar(run: Block): void {
    if (run.barred || !run.prompt || this.promptLine(run) === null) return;
    run.barred = true;
    const { marker } = run.prompt.row;
    // xterm calls this for every bar it ever drew, each frame, in view or not: only what changed is
    // written, or a thousand prompts take a part of each frame (38.16).
    let drawn: Status | undefined;
    this.term.registerDecoration({ marker, width: 1 })?.onRender((el) => {
      const status = run.status ?? null;
      if (drawn === status) return;
      drawn = status;
      renderMark(el, status);
      this.bars.set(el, run);
    });
  }

  /** Adds `b` as the last one, forgetting the oldest over the limit; the floor stays past it. */
  private add(b: Block): Block {
    this.blocks.push(b);
    const old = this.blocks.length > MAX_PROMPTS && this.blocks.shift();
    if (old) {
      this.forget(old);
      if (old.prompt) this.places.drop(old.prompt);
    }
    return b;
  }

  /** What `b`'s command printed is not to be told any more. */
  private forget(b: Block): void {
    for (const spot of printed(b)) this.places.drop(spot);
    b.start = null;
    b.end = null;
  }

  /** The cursor's place; null in a full-screen program's screen, which keeps nothing. */
  private cursor(): Place | null {
    const { active } = this.term.buffer;
    if (active.type !== "normal") return null;
    return { row: active.baseY + active.cursorY, col: active.cursorX };
  }

  /** The screen's first row; after a full-screen program too, whose rows are not this buffer's. */
  private get screen(): number {
    return this.term.buffer.normal.baseY;
  }

  private setFloor(floor: Spot | null): void {
    if (this.floor) this.places.drop(this.floor);
    this.floor = floor;
  }

  /** The floor as a mark finds it; null when none of the text before is left. */
  private bound(): Place | null {
    if (!this.moved && !this.region?.top) {
      const floor = this.floor && placeOf(this.term.buffer.normal, this.floor);
      if (floor === "dropped" || !this.floor) return null;
      if (floor) return floor;
    }
    const last = { row: this.screen + this.term.rows - 1, col: this.term.cols };
    this.setFloor(this.places.keep(last));
    this.moved = false;
    return last;
  }

  /** The text of what ran so far goes up to `at`, or already further. */
  private raise(at: Place): void {
    const now = this.bound();
    if (!now || before(now, at)) this.setFloor(this.places.keep(at));
  }

  /** The start of a command marked at `at`; null over older text, whoever wrote it. */
  private startAt(at: Place): Start {
    const end = this.endAt(at, true);
    if (before(at, end)) this.raise(end);
    const bound = this.bound();
    if (bound && before(at, bound)) {
      this.overwritten(at);
      return null;
    }
    this.raise(at);
    return this.pushed(at) ? null : this.places.keep(at);
  }

  /** In insert mode, what is before `at` on its row goes past it with each character written. */
  private pushed(at: Place): boolean {
    return at.col > 0 && this.term.modes.insertMode;
  }

  /** What comes next is written from `at` on: over the outputs that end after it. */
  private overwritten(at: Place): void {
    this.wiped(at, END);
  }

  /** The outputs with text between `from` and `to` are not whole any more. */
  private wiped(from: Place, to: Place): void {
    for (let i = this.blocks.length - 1; i >= 0; i--) {
      const b = this.blocks[i] as Block;
      if (!b.end || b.end.lost) continue;
      const end = this.where(b.end);
      // They are in order: the ones before end before too.
      if (end && !before(from, end)) return;
      const start = this.startOf(b);
      // One whose own end is gone, with lines deleted, tells nothing of the ones before.
      if (!end || !start || before(start, to)) this.forget(b);
    }
  }

  /** Keeps where `run`'s output starts and ends, both found now: the cursor is at its end. */
  private ended(run: Block): void {
    const at = this.cursor();
    const from = at && this.startOf(run);
    const old = printed(run);
    run.start = null;
    // In a region that scrolls, its rows would move under what is kept of them.
    if (at && from && !before(at, from) && !this.region?.top) {
      run.start = from.missing === "dropped" ? "dropped" : this.places.keep(from);
      run.cleared = from.missing === "cleared";
      run.end = this.places.keep(this.endAt(at));
    }
    for (const spot of old) this.places.drop(spot);
    if (at) this.raise(this.endAt(at, true));
  }

  /** `run`, whose end was marked before, ends at the cursor; or it is not known where. */
  private extended(run: Block): void {
    const at = this.cursor();
    const end = this.where(run.end);
    if (!at || !end || before(at, end) || this.region?.top) this.forget(run);
    else {
      const old = run.end as Spot;
      run.end = this.places.keep(this.endAt(at));
      this.places.drop(old);
    }
    if (at) this.raise(this.endAt(at, true));
  }

  /**
   * The end of the text of a command that ended with the cursor at `at`: there, or further down
   * when it had moved up; `whole` with the mark zsh leaves after it.
   */
  private endAt(at: Place, whole = false): Place {
    const buffer = this.term.buffer.normal;
    const row = lastText(buffer, at.row);
    if (row > at.row || buffer.getLine(row)?.translateToString(true, at.col).trim())
      return { row, col: this.term.cols };
    return whole ? at : outputEnd(buffer, at);
  }

  /** Where `b`'s output starts now, and whether its beginning is missing; null when not known. */
  private startOf(b: Block): (Place & { missing: Missing | null }) | null {
    const { start } = b;
    if (!start) return null;
    const cleared = b.cleared ? "cleared" : null;
    if (isSpot(start)) {
      const at = placeOf(this.term.buffer.normal, start);
      if (!at) return null;
      if (at !== "dropped") return { ...at, missing: cleared };
    }
    // On the first row since it cleared the screen, unless the scrollback filled up after that.
    const full =
      this.term.buffer.normal.length >= this.term.rows + (this.term.options.scrollback ?? 0);
    const missing = cleared && b === this.running && !full ? cleared : "dropped";
    return { row: 0, col: 0, missing };
  }

  /** The screen is about to be erased (`CSI J`): below the cursor, above it, or all of it. */
  private erasing(what: number | number[] | undefined): void {
    const at = this.cursor();
    if (!at) return;
    if (!what) this.erase(at, END, at);
    else if (what === 1) this.erase({ row: this.screen, col: 0 }, { ...at, col: at.col + 1 }, at);
    else if (what === 2) this.erase({ row: this.screen, col: 0 }, END, "top");
  }

  /**
   * What is between `from` and `to` goes, with its markers. A running command that erases its own
   * start starts anew at `then`, or on the screen's first row, and so does the floor.
   */
  private erase(from: Place, to: Place, then: Place | "top"): void {
    const inside = (place: Place | null) => !!place && !before(place, from) && before(place, to);
    this.wiped(from, to);
    const run = this.running;
    const start = run && this.startOf(run);
    const anew = then === "top" || (start && before(then, start)) || to !== END;
    const old = run && isSpot(run.start) ? run.start : null;
    if (run && inside(start) && anew) {
      if (then !== "top" && this.pushed(then)) this.forget(run);
      else {
        run.start = then === "top" ? this.top() : this.places.keep(then);
        run.cleared = true;
        if (old) this.places.drop(old);
      }
    }
    // With nothing left after it, what had moved there is gone too.
    const all = this.moved && to === END;
    if (!all && !inside(this.where(this.floor))) return;
    this.moved = this.moved && !all;
    const top = then === "top" ? this.top() : this.places.keep(then);
    this.setFloor(top === "top" ? null : top);
  }

  /**
   * The cells of the cursor's row, or of the whole `screen`, are about to move along it, `right` or
   * left: past where an output starts in the middle of a row, after a command line or older text,
   * or to its left past where one ends. Those are not to be told any more.
   */
  private sliding(right: boolean, screen = false): void {
    const at = this.cursor();
    if (!at) return;
    const from = { row: screen ? this.screen : at.row, col: 0 };
    const to = { row: screen ? this.screen + this.term.rows : at.row + 1, col: 0 };
    const inside = (spot: Start) => {
      const place = isSpot(spot) ? this.where(spot) : null;
      return !!place?.col && !before(place, from) && before(place, to);
    };
    if (this.running && inside(this.running.start)) this.forget(this.running);
    for (let i = this.blocks.length - 1; i >= 0; i--) {
      const b = this.blocks[i] as Block;
      if (!b.end) continue;
      const end = this.where(b.end);
      // They are in order: the ones before end above these rows too.
      if (end && !before(from, end)) return;
      if (!end || inside(b.start) || (!right && inside(b.end))) this.forget(b);
    }
  }

  /** The screen's first row as it stays when its rows go: after the scrollback's last one. */
  private top(): Spot | "top" {
    return this.screen > 0 ? this.places.keep({ row: this.screen - 1, col: 0 }, true) : "top";
  }

  /** The screen is about to scroll up by `rows` (`CSI S`): they go, and not to the scrollback. */
  private scrolling(rows: number): void {
    if (!this.cursor()) return;
    const from = { row: this.screen, col: 0 };
    if (this.region) this.shifting(0);
    else this.erase(from, { row: this.screen + Math.min(rows, this.term.rows), col: 0 }, "top");
  }

  /** The screen's rows from `row` on are about to move, or go, without all their markers. */
  private shifting(row: number): void {
    if (!this.cursor() || !this.floor) return;
    const from = { row: this.screen + row, col: 0 };
    // Moved before, the floor may be anywhere on the screen.
    const floor = this.moved ? null : placeOf(this.term.buffer.normal, this.floor);
    // All that is there is the running command's own.
    if (floor === "dropped" || (floor && before(floor, from))) return;
    if (this.running) this.forget(this.running);
    this.wiped(from, END);
    this.moved = true;
  }

  /** The rows that scroll are about to be `top` to `bottom`; 0 or none is the screen's end. */
  private regioned(top: number, bottom: number): void {
    if (!this.cursor()) return;
    const { rows } = this.term;
    const first = top || 1;
    const last = !bottom || bottom > rows ? rows : bottom;
    if (last <= first) return;
    this.region = first === 1 && last === rows ? null : { top: first - 1 };
    // xterm does not say when such a region scrolls.
    if (first > 1) this.shifting(0);
  }

  /** The terminal is about to be reset (`ESC c`): xterm starts a new buffer, with none of this. */
  private reset(): void {
    for (const b of this.blocks) {
      this.forget(b);
      if (b.prompt) this.places.drop(b.prompt);
      b.prompt = null;
    }
    this.setFloor(null);
    this.moved = false;
    this.region = null;
    if (!this.running) return;
    this.running.start = "top";
    this.running.cleared = true;
  }

  /** The terminal's program ended: a command left open ends with what is there. */
  exited(): void {
    this.closed = true;
  }

  /** What is written next is Hive's (39.14): a command left open ends before it. */
  sealed(): void {
    if (this.running) this.safely(() => this.ended(this.running as Block));
    this.running = null;
  }

  /** The block whose bar `target` is, or null. */
  at(target: Element): Block | null {
    return this.bars.get(target) ?? null;
  }

  /**
   * The command the user is at (38.12): the last one run, or, scrolled up, the one at the view's
   * top line (⌘↑ brings a prompt there); null without one.
   */
  inView(): Block | null {
    const buffer = this.term.buffer.active;
    if (buffer.viewportY === buffer.baseY) return this.blocks.filter((b) => b.ran).at(-1) ?? null;
    const line = (b: Block) => {
      const prompt = this.promptLine(b);
      const there = b === this.running || this.where(b.end);
      return prompt ?? (there ? (this.startOf(b)?.row ?? null) : null);
    };
    const placed = this.blocks.flatMap((b) => {
      const at = line(b);
      return at === null ? [] : [{ b, at }];
    });
    const found = placed.filter(({ at }) => at <= buffer.viewportY).at(-1) ?? placed[0];
    return found?.b.ran ? found.b : null;
  }

  /** What `b`'s command printed, or why it cannot be given. */
  output(b: Block | null): Output | NoOutput {
    if (!b) return this.blocks.length === 0 ? "unmarked" : "none";
    const open = b === this.running;
    if (open && !this.closed) return "running";
    const buffer = this.term.buffer.normal;
    const from = this.startOf(b);
    const to = open ? this.cursor() : this.where(b.end);
    // A terminal made shorter drops the rows below its cursor.
    if (!from || !to || before(to, from) || to.row >= buffer.length) return "gone";
    const { text, cut } = textBetween(buffer, from, to);
    // No end of line at its end, as in a shell's `$(…)`: pasted into one, it would run it. Nor the
    // rows a cleared screen left blank above it.
    let end = text.length;
    while (text[end - 1] === "\n") end--;
    const lines = text.slice(0, end);
    const shown = from.missing === "cleared" ? lines.replace(/^\n+/, "") : lines;
    const { command, exit } = b;
    const missing = cut ? "long" : from.missing;
    if (!shown) return missing === "dropped" ? "gone" : "empty";
    return { command, exit, text: shown, missing };
  }

  /**
   * ⌘K and the menu's Clear (21.1): the scrollback and the screen go, and the prompt the cursor
   * is at moves to the top whole, from its mark (fish's prompt of two lines keeps both), as
   * Terminal.app and Ghostty keep it. Nothing reaches the shell. Without a mark above the cursor
   * on the screen (no shell integration, a command running), xterm's own clear keeps the
   * cursor's line.
   */
  clear(): void {
    const buffer = this.term.buffer.active;
    const line = this.running ? undefined : this.list().at(-1)?.line;
    const row = line === undefined ? -1 : line - buffer.baseY;
    if (buffer.type !== "normal" || row < 0 || row > buffer.cursorY) {
      // The cursor's line stays, with no marker: older text, when a program went up to it.
      const start = this.running && this.startOf(this.running);
      if (this.running && start?.col && start.row === this.cursor()?.row) this.forget(this.running);
      this.shifting(buffer.cursorY + 1);
      this.term.clear();
    }
    // Scrolled up by its row (the lines above it are dropped, not kept), the cursor with it.
    else this.term.write(`${row ? `\x1b[${row}S\x1b[${row}A` : ""}\x1b[3J`);
  }

  /**
   * Brings the previous (-1) or next (1) prompt to the top of the view: the nearest above or
   * below its top line. A next prompt the view cannot bring that far up (it is on the last
   * screen), or none, scrolls to the end. False when there is nowhere to go.
   */
  jump(direction: -1 | 1): boolean {
    const buffer = this.term.buffer.active;
    const from = buffer.viewportY;
    const lines = this.list().map((p) => p.line);
    const target =
      direction < 0 ? lines.filter((l) => l < from).pop() : lines.find((l) => l > from);
    if (target === undefined && direction < 0) return false;
    if (target === undefined || target >= buffer.baseY) {
      if (from === buffer.baseY) return false;
      this.term.scrollToBottom();
      return true;
    }
    this.term.scrollToLine(target);
    return true;
  }
}

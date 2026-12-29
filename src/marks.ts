import type { IDecoration, Terminal } from "@xterm/xterm";
import { lastRow, outputEnd, type Place, Spot, textBetween, wholeResizes } from "./bufferText";
import { plainText } from "./plainText";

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
    return plainText(decodeURIComponent(url).replace(/\s+/g, " ")).trim() || undefined;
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

/** Where an output starts: at `spot`, or on the line after it (`below`); or on the first row. */
type Start = { spot: Spot; below: boolean } | "top";

/** A prompt and the command run at it. */
export type Block = {
  /** Its prompt; null for a command whose prompt was erased or never marked. */
  prompt: Spot | null;
  decoration?: IDecoration;
  /** How its command ended; undefined until it did. */
  status?: Status;
  exit: number | null;
  command: string | null;
  /** A command was run at it. */
  ran: boolean;
  start: Start | null;
  end: Spot | null;
  /** The command cleared the screen after it had printed something. */
  cleared: boolean;
};

const block = (prompt: Spot | null): Block => ({
  prompt,
  exit: null,
  command: null,
  ran: false,
  start: null,
  end: null,
  cleared: false,
});

/** The line of `b`'s prompt; null once it is gone, or for one that never was. */
const promptLine = (b: Block) => b.prompt?.line ?? null;
/** Whether anything of `b` is still in the buffer. */
const alive = (b: Block) => promptLine(b) !== null || b.end?.place() != null;
/** The places `b` keeps. */
const spots = (b: Block): Spot[] =>
  [b.prompt, b.start === "top" ? null : b.start?.spot, b.end].filter((s) => s instanceof Spot);

/** A terminal's prompts, in order, the jumps between them, and what their commands printed. */
export class Marks {
  /** The prompts and their commands, oldest first; at most `MAX_PROMPTS`. */
  private blocks: Block[] = [];
  /** The one whose command started and has not ended. */
  private running: Block | null = null;
  /** The blocks by their bars. */
  private readonly bars = new WeakMap<Element, Block>();

  constructor(private readonly term: Terminal) {
    term.parser.registerOscHandler(133, (data) => {
      this.mark(parseMark(data));
      return true;
    });
    // Both before xterm's own, which still runs (false).
    term.parser.registerCsiHandler({ final: "J" }, ([what]) => {
      this.erasing(what);
      return false;
    });
    term.parser.registerEscHandler({ final: "c" }, () => {
      this.reset();
      return false;
    });
    wholeResizes(term);
  }

  /** The prompts still in the buffer. */
  private get prompts(): { line: number; status?: Status }[] {
    return this.blocks.flatMap((b) => {
      const line = promptLine(b);
      return line === null ? [] : [{ line, status: b.status }];
    });
  }

  /** Each prompt's line and its command's status (undefined until it ended). */
  list(): { line: number; status?: Status }[] {
    return this.prompts;
  }

  private mark(mark: Mark): void {
    if (mark?.kind === "prompt") {
      // A shell that does not mark the end: its next prompt is it, with no status.
      if (this.running) this.ended(this.running);
      this.running = null;
      // In a full-screen program's screen, which keeps nothing, there is none.
      const at = this.cursor();
      this.add(block(at && new Spot(this.term, at)));
    } else if (mark?.kind === "start") {
      const last = this.blocks.at(-1);
      const run = last && !last.ran ? last : this.add(block(null));
      run.ran = true;
      run.command = mark.command ?? null;
      const at = this.cursor();
      run.start = at && { spot: new Spot(this.term, at), below: false };
      this.running = run;
    } else if (mark?.kind === "end" && this.running) {
      const run = this.running;
      this.running = null;
      run.exit = mark.exit;
      this.ended(run);
      const status: Status = mark.exit === null ? null : mark.exit === 0 ? "ok" : "failed";
      run.status = status;
      if (run.prompt && promptLine(run) !== null) this.decorate(run, run.prompt);
    }
  }

  /** Draws the bar of `run` at its prompt. */
  private decorate(run: Block, prompt: Spot): void {
    const decoration = this.term.registerDecoration({ marker: prompt.marker, width: 1 });
    decoration?.onRender((el) => {
      renderMark(el, run.status ?? null);
      this.bars.set(el, run);
    });
    run.decoration = decoration;
  }

  /**
   * Adds `b` as the last one, forgetting the oldest over the limit, and the prompts that are gone
   * but for the ones a command was run at: its output outlives them and is never taken for
   * another's.
   */
  private add(b: Block): Block {
    this.blocks = [...this.blocks.filter((old) => old.ran || promptLine(old) !== null), b];
    if (this.blocks.length > MAX_PROMPTS) {
      const [old] = this.blocks.splice(0, 1) as [Block];
      for (const spot of spots(old)) spot.dispose();
    }
    return b;
  }

  /** The cursor's place; null in a full-screen program's screen, which keeps nothing. */
  private cursor(): Place | null {
    const { active } = this.term.buffer;
    if (active.type !== "normal") return null;
    return { row: active.baseY + active.cursorY, col: active.cursorX };
  }

  /** Keeps where `run`'s output starts and ends, both found now: the cursor is at its end. */
  private ended(run: Block): void {
    const at = this.cursor();
    const from = at && this.startOf(run);
    run.start = null;
    if (!at || !from) return;
    run.start = { spot: new Spot(this.term, from), below: false };
    run.cleared = from.missing === "cleared";
    // Its first row is what is left of it, from here on too.
    if (from.missing === "dropped") run.start.spot.dispose();
    run.end = new Spot(this.term, outputEnd(this.term.buffer.normal, at));
  }

  /**
   * Where `run`'s output starts now, and whether its beginning is missing; null when that cannot
   * be told: its start was erased, not dropped by the scrollback, which drops the oldest first.
   */
  private startOf(run: Block): (Place & { missing: Missing | null }) | null {
    const { start } = run;
    if (!start) return null;
    const buffer = this.term.buffer.normal;
    const at = start === "top" ? null : start.spot.place();
    const cleared = run.cleared ? "cleared" : null;
    if (at && start !== "top" && start.below)
      return { row: lastRow(buffer, at.row) + 1, col: 0, missing: cleared };
    if (at) return { ...at, missing: cleared };
    if (this.blocks.slice(0, this.blocks.indexOf(run)).some(alive)) return null;
    if (promptLine(run) !== null) return null;
    // On the first row since it cleared the screen, unless the scrollback filled up after that.
    const full = buffer.length >= this.term.rows + (this.term.options.scrollback ?? 0);
    const missing = cleared && !run.end && !full ? cleared : "dropped";
    return { row: 0, col: 0, missing };
  }

  /**
   * The screen is about to be erased (`CSI J`): xterm drops the markers there. A running command
   * that erases what it printed starts anew: at the cursor, or with the whole screen (2) on the
   * screen's first row, after the last one of the scrollback.
   */
  private erasing(what: number | number[] | undefined): void {
    const { running } = this;
    const cursor = this.cursor();
    const from = running && this.startOf(running);
    const top = this.term.buffer.normal.baseY;
    // What is above the screen stays.
    if (!cursor || !from || from.row < top) return;
    if (what === 2) {
      const above = top > 0 && { row: top - 1, col: 0 };
      running.start = above ? { spot: new Spot(this.term, above), below: true } : "top";
      running.cleared = true;
    } else if (
      !what &&
      (cursor.row < from.row || (cursor.row === from.row && cursor.col < from.col))
    ) {
      running.start = { spot: new Spot(this.term, cursor), below: false };
      running.cleared = true;
    }
  }

  /** The terminal is about to be reset (`ESC c`): xterm starts a new buffer, with none of this. */
  private reset(): void {
    const { running } = this;
    for (const spot of this.blocks.flatMap(spots)) spot.dispose();
    if (!running) return;
    running.start = "top";
    running.cleared = true;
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
    const line = (b: Block) => promptLine(b) ?? (b.end?.place() ? this.startOf(b)?.row : null);
    const placed = this.blocks.filter((b) => line(b) != null);
    const above = placed.filter((b) => (line(b) as number) <= buffer.viewportY);
    const found = above.at(-1) ?? placed[0];
    return found?.ran ? found : null;
  }

  /** What `b`'s command printed, or why it cannot be given. */
  output(b: Block | null): Output | NoOutput {
    if (!b) return this.blocks.length === 0 ? "unmarked" : "none";
    if (b === this.running) return "running";
    const from = this.startOf(b);
    const to = b.end?.place();
    if (!from || !to) return "gone";
    const { text, cut } = textBetween(this.term.buffer.normal, from, to);
    // The end of the last line is not part of it, as in a shell's `$(…)`; nor are the rows a
    // cleared screen left blank above it.
    const lines = text.replace(/\n$/, "");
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
    const line = this.running ? undefined : this.prompts.at(-1)?.line;
    const row = line === undefined ? -1 : line - buffer.baseY;
    if (buffer.type !== "normal" || row < 0 || row > buffer.cursorY) this.term.clear();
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
    const lines = this.prompts.map((p) => p.line);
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

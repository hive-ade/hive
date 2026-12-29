import type { IBuffer, IBufferLine, IMarker, Terminal } from "@xterm/xterm";

// Text between two places of a terminal's buffer (38.12), as the program wrote it: rows xterm
// wrapped are one line again, colours are gone, and blanks are kept where the buffer has them.

/** Most of a text taken from a terminal, in UTF-16 units: its end, which says how it went. */
export const TEXT_LIMIT = 2 << 20;

/** A cell of the buffer: its row, from the oldest one kept, and its column. */
export type Place = { row: number; col: number };

const rowAt = (buffer: IBuffer, row: number) => buffer.getLine(row) as IBufferLine;
const wrapped = (buffer: IBuffer, row: number) => buffer.getLine(row)?.isWrapped ?? false;

/** The first row of the line that `row` is part of. */
function firstRow(buffer: IBuffer, row: number): number {
  let first = row;
  while (first > 0 && wrapped(buffer, first)) first--;
  return first;
}

/** The last row of the line that `row` is part of. */
export function lastRow(buffer: IBuffer, row: number): number {
  let last = row;
  while (wrapped(buffer, last + 1)) last++;
  return last;
}

/**
 * How many cells of `row`, which the next one continues, hold its line: all of them, but the last
 * when a wide character did not fit there and went to the next row.
 */
function used(buffer: IBuffer, row: number): number {
  const line = rowAt(buffer, row);
  const last = line.getCell(line.length - 1);
  const left = last?.getChars() === "" && last.getWidth() === 1;
  return left &&
    rowAt(buffer, row + 1)
      .getCell(0)
      ?.getWidth() === 2
    ? line.length - 1
    : line.length;
}

/**
 * Makes `term` resize without losing its place: xterm 6, when the scrollback overflows as a narrower
 * terminal wraps its lines, writes the rows that do not fit over the last ones, and leaves its
 * markers beside other lines. So its scrollback is given the room first, then trimmed to its limit,
 * from the oldest row, which xterm does right.
 */
export function wholeResizes(term: Terminal): void {
  const resize = term.resize.bind(term);
  term.resize = (cols, rows) => {
    const { scrollback } = term.options;
    const narrower = cols < term.cols && scrollback;
    // A row takes at most this many, one more for the wide characters that do not fit at an end.
    const most = Math.ceil(term.cols / Math.max(1, cols - 1));
    if (narrower) term.options.scrollback = (term.buffer.normal.length + 1) * most;
    try {
      resize(cols, rows);
    } finally {
      if (narrower) term.options.scrollback = scrollback;
    }
  };
}

/**
 * A place that stays at its text while the terminal scrolls and is resized. xterm moves a marker
 * with its row, but drops the ones of the rows a wider terminal joins, so a place is kept from the
 * first row of its line; and by its own row too, for a line whose first rows the scrollback has
 * dropped.
 */
export class Spot {
  private readonly head: IMarker;
  private readonly own: IMarker;
  private readonly cols: number;
  /** Its cell, counted from the start of its line. */
  private readonly offset: number;

  constructor(
    private readonly term: Terminal,
    private readonly at: Place,
  ) {
    const buffer = term.buffer.normal;
    const first = firstRow(buffer, at.row);
    this.head = this.mark(first);
    this.own = first === at.row ? this.head : this.mark(at.row);
    this.cols = term.cols;
    let offset = at.col;
    for (let row = first; row < at.row; row++) offset += used(buffer, row);
    this.offset = offset;
  }

  private mark(row: number): IMarker {
    const { baseY, cursorY } = this.term.buffer.normal;
    return this.term.registerMarker(row - baseY - cursorY);
  }

  /** The marker of its line's first row, for a decoration. */
  get marker(): IMarker {
    return this.head;
  }

  /** The first row of its line; null once that row is gone. */
  get line(): number | null {
    return this.head.isDisposed ? null : this.head.line;
  }

  /** Where it is now; null once its row is gone (dropped, erased). */
  place(): Place | null {
    if (this.head.isDisposed) {
      if (this.own.isDisposed || this.term.cols !== this.cols) return null;
      return { row: this.own.line, col: this.at.col };
    }
    const buffer = this.term.buffer.normal;
    let row = this.head.line;
    let col = this.offset;
    while (wrapped(buffer, row + 1) && col > used(buffer, row)) col -= used(buffer, row++);
    return { row, col };
  }

  dispose(): void {
    this.head.dispose();
    this.own.dispose();
  }
}

/** The last `limit` UTF-16 units of `text`, never from the middle of a character. */
export function endOf(text: string, limit: number): { text: string; cut: boolean } {
  if (text.length <= limit) return { text, cut: false };
  return { text: text.slice(-limit).replace(/^[\udc00-\udfff]/, ""), cut: true };
}

/** The text from `from` to `to` in `buffer`, and whether only its end is given (`TEXT_LIMIT`). */
export function textBetween(
  buffer: IBuffer,
  from: Place,
  to: Place,
  limit = TEXT_LIMIT,
): { text: string; cut: boolean } {
  const rows: string[] = [];
  let size = 0;
  // From its end, so what is over the limit is never read.
  for (let row = to.row; row >= from.row && size <= limit; row--) {
    const line = rowAt(buffer, row);
    const start = row === from.row ? from.col : 0;
    let text: string;
    if (row === to.row) text = line.translateToString(true, start, to.col);
    else if (wrapped(buffer, row + 1))
      text = line.translateToString(false, start, used(buffer, row));
    else text = `${line.translateToString(true, start)}\n`;
    rows.push(text);
    size += text.length;
  }
  return endOf(rows.reverse().join(""), limit);
}

/**
 * Where a command's output ends when its shell marks the end with the cursor at `at`: there, but
 * before the mark zsh prints after an output with no end of line (a `%` in reverse video, `#` for
 * root, then blanks up to the next row), which is no output.
 */
export function outputEnd(buffer: IBuffer, at: Place): Place {
  if (at.col > 0 || !wrapped(buffer, at.row)) return at;
  const row = at.row - 1;
  const line = rowAt(buffer, row);
  for (let c = line.length - 1; c >= 0; c--) {
    const cell = line.getCell(c);
    if (!cell?.getChars().trim()) continue;
    return cell.isInverse() && /^[%#]$/.test(cell.getChars()) ? { row, col: c } : at;
  }
  return at;
}

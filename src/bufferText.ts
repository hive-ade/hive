import type { IBuffer, IBufferCell, IBufferLine, IMarker, Terminal } from "@xterm/xterm";
import { visibleText } from "./plainText";

// Text between two places of a terminal's buffer (38.12), as the program wrote it: rows xterm
// wrapped are one line again, colours are gone, and blanks are kept where the buffer has them.

/** Most of a text taken from a terminal, in UTF-16 units: its end, which says how it went. */
export const TEXT_LIMIT = 2 << 20;

/** A cell of the buffer: its row, from the oldest one kept, and its column. */
export type Place = { row: number; col: number };

const rowAt = (buffer: IBuffer, row: number) => buffer.getLine(row) as IBufferLine;
// Past its end a buffer gives rows it had before.
const wrapped = (buffer: IBuffer, row: number) =>
  row < buffer.length && rowAt(buffer, row).isWrapped;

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

/** How many cells of `line` are written, up to its last one. */
function filled(line: IBufferLine): number {
  let least = 0;
  let most = line.length;
  // Something is written from `least - 1` on, nothing from `most` on: halved until they meet.
  while (least < most) {
    const middle = (least + most) >> 1;
    if (line.translateToString(true, middle)) least = middle + 1;
    else most = middle;
  }
  return least;
}

/** How many rows the line in rows `first` to `last` takes at `cols` columns, fewer than now. */
function rowsAt(buffer: IBuffer, first: number, last: number, cols: number): number {
  let rows = 0;
  // Where the next of them starts, from the first cell of `row`.
  let at = 0;
  for (let row = first; row <= last; row++) {
    const cells = row === last ? filled(rowAt(buffer, row)) : used(buffer, row);
    while (at < cells) {
      rows++;
      const end = at + cols - 1;
      if (row === last && end >= cells) return rows;
      const line = end < cells ? rowAt(buffer, row) : rowAt(buffer, row + 1);
      // A wide character that does not fit at the end goes to the next row whole.
      const wide = line.getCell(end < cells ? end : end - cells)?.getWidth() === 2;
      at += wide ? cols - 1 : cols;
    }
    at -= cells;
  }
  return rows;
}

/**
 * How many of the oldest rows go when `term` becomes `cols` wide and its buffer keeps `room` rows.
 * The cursor's line is left as it is by xterm.
 */
function overflow(term: Terminal, cols: number, room: number): number {
  const buffer = term.buffer.normal;
  const cursor = buffer.baseY + buffer.cursorY;
  let left = room;
  let last = buffer.length - 1;
  while (last >= 0) {
    const line = rowAt(buffer, last);
    // Most lines fit, and are read once.
    if (left > 0 && !line.isWrapped && !line.translateToString(true, cols)) {
      left--;
      last--;
      continue;
    }
    const first = firstRow(buffer, last);
    const same = cursor >= first && cursor <= last;
    const rows = same ? last - first + 1 : rowsAt(buffer, first, last, cols);
    // Of the line that does not fit whole, the last rows that surely do.
    if (rows > left) return last + 1 - Math.floor((left * (cols - 1)) / term.cols);
    left -= rows;
    last = first - 1;
  }
  return 0;
}

/** The marker of a row, and how many places are on it: one is enough for all of them. */
type Row = { marker: IMarker; places: number };

/** A place kept while the terminal scrolls and is resized (`Places`). */
export type Spot = {
  row: Row;
  col: number;
  /** It is the start of the line after its row's: for a place whose own row is about to go. */
  below: boolean;
  /** Its text may be somewhere, but where is not known. */
  lost: boolean;
};

/** Where a spot is; "dropped" once the scrollback dropped its row, null when it cannot be told. */
export function placeOf(buffer: IBuffer, spot: Spot): Place | "dropped" | null {
  if (spot.lost) return null;
  if (spot.row.marker.isDisposed) return "dropped";
  const row = spot.row.marker.line;
  return spot.below ? { row: lastRow(buffer, row) + 1, col: 0 } : { row, col: spot.col };
}

/** `a` comes before `b`. */
export const before = (a: Place, b: Place) => a.row < b.row || (a.row === b.row && a.col < b.col);

/** A spot whose line a new width wraps elsewhere: that line's first row, and its cell from there. */
type Moved = { spot: Spot; head: Row | null; offset: number };

/**
 * The places kept in a terminal's buffer. Each has the marker of its row, so keeping one reads
 * nothing of the text; its line is read only when the terminal's width changes, which moves the
 * rest of a wrapped line to other rows.
 */
export class Places {
  /** The last rows a marker was made for: the next place is often on one of them. */
  private recent: Row[] = [];

  /** `kept` gives the places to move with their text when the width changes, in order. */
  constructor(
    private readonly term: Terminal,
    kept: () => Spot[],
  ) {
    const resize = term.resize.bind(term);
    term.resize = (cols, rows) => {
      if (cols === term.cols) resize(cols, rows);
      else this.resized(cols, rows, resize, kept);
    };
  }

  /** The normal screen is the one shown: xterm marks the rows of that one only. */
  private get normal(): boolean {
    return this.term.buffer.active.type === "normal";
  }

  private row(row: number): Row {
    let found = this.recent.find((r) => !r.marker.isDisposed && r.marker.line === row);
    if (!found) {
      const { baseY, cursorY } = this.term.buffer.normal;
      found = { marker: this.term.registerMarker(row - baseY - cursorY), places: 0 };
      this.recent = [found, ...this.recent.slice(0, 2)];
    }
    found.places++;
    return found;
  }

  /** Keeps `at`; only while the normal screen is the one shown. */
  keep(at: Place, below = false): Spot {
    return { row: this.row(at.row), col: at.col, below, lost: false };
  }

  /** `spot` is of no use any more. */
  drop(spot: Spot): void {
    this.leave(spot.row);
  }

  private leave(row: Row): void {
    if (--row.places === 0) row.marker.dispose();
  }

  /**
   * Resizes without losing the end of the buffer: xterm 6, when the scrollback overflows as a
   * narrower terminal wraps its lines, writes the rows that do not fit over the last ones, and
   * leaves its markers beside other lines. So the rows that will not fit are dropped first, which
   * it does right.
   */
  private resized(
    cols: number,
    rows: number,
    resize: Terminal["resize"],
    kept: () => Spot[],
  ): void {
    const { term } = this;
    const { scrollback = 0 } = term.options;
    const { length } = term.buffer.normal;
    const narrow = Math.max(2, cols);
    const room = Math.min(rows, term.rows) + scrollback;
    const over = cols < term.cols ? overflow(term, narrow, room) : 0;
    const first = Math.min(over, length - term.rows);
    if (first > 0) {
      term.options.scrollback = length - term.rows - first;
      term.options.scrollback = scrollback;
    }
    // The screen itself is not dropped before: what is over then has room, and goes after.
    const roomy = over > first;
    if (roomy)
      term.options.scrollback = (length + 1) * Math.ceil(term.cols / Math.max(1, narrow - 1));
    const moved = this.lines(kept());
    resize(cols, rows);
    this.follow(moved);
    if (roomy) term.options.scrollback = scrollback;
  }

  /** The spots that a new width moves, each line read once. */
  private lines(spots: Spot[]): Moved[] {
    const buffer = this.term.buffer.normal;
    const cursor = firstRow(buffer, buffer.baseY + buffer.cursorY);
    const moved: Moved[] = [];
    // The last spot's row, its line's first one and the cells between them.
    let known = { row: -1, first: -1, cells: 0 };
    for (const spot of spots) {
      const { marker } = spot.row;
      // A terminal made shorter drops the rows below its cursor, not their markers.
      if (marker.line >= buffer.length) spot.lost = true;
      if (spot.lost || marker.isDisposed || (!spot.col && !wrapped(buffer, marker.line))) continue;
      const { line } = marker;
      let row = line;
      let cells = 0;
      while (row > 0 && row !== known.row && wrapped(buffer, row)) cells += used(buffer, --row);
      known =
        row === known.row
          ? { row: line, first: known.first, cells: known.cells + cells }
          : { row: line, first: row, cells };
      // xterm leaves the cursor's line as it is.
      if (known.first === cursor) continue;
      let head: Row | null = null;
      if (known.first === line) {
        head = spot.row;
        head.places++;
      } else if (this.normal) head = this.row(known.first);
      moved.push({ spot, head, offset: known.cells + spot.col });
    }
    return moved;
  }

  /** Puts the spots back on their text, which the new width moved. */
  private follow(moved: Moved[]): void {
    const buffer = this.term.buffer.normal;
    // Where the last spot was found: the next one of its line is after it.
    let last = { first: -1, row: 0, cells: 0 };
    for (const { spot, head, offset } of moved) {
      const at = head?.marker.line ?? -1;
      const first = at < buffer.length ? at : -1;
      let { row, cells } =
        last.first === first && last.cells <= offset ? last : { row: first, cells: 0 };
      while (first >= 0 && wrapped(buffer, row + 1) && offset - cells > used(buffer, row))
        cells += used(buffer, row++);
      last = { first, row, cells };
      if (first < 0 || (row !== spot.row.marker.line && !this.normal)) spot.lost = true;
      else {
        const old = spot.row;
        spot.row = this.on(old, row);
        spot.col = offset - cells;
        this.leave(old);
      }
    }
    for (const { head } of moved) if (head) this.leave(head);
  }

  /** `old`'s own marker when it is at `row`, else that row's. */
  private on(old: Row, row: number): Row {
    if (old.marker.line !== row) return this.row(row);
    old.places++;
    return old;
  }
}

/** The last `limit` UTF-16 units of `text`, never from the middle of a character. */
export function endOf(text: string, limit: number): { text: string; cut: boolean } {
  if (text.length <= limit) return { text, cut: false };
  return { text: text.slice(-limit).replace(/^[\udc00-\udfff]/, ""), cut: true };
}

/**
 * The cells of `line` from `start` to `end` (its last written one when none is given), as they are
 * shown: concealed ones (`SGR 8`) blank, and no character nobody sees.
 */
function shown(line: IBufferLine, cell: IBufferCell, start: number, end?: number): string {
  const text = line.translateToString(end === undefined, start, end);
  // A character takes two cells at most.
  const to = Math.min(end ?? line.length, line.length, start + 2 * text.length);
  let hidden = false;
  for (let c = start; c < to && !hidden; c++) hidden = !!line.getCell(c, cell)?.isInvisible();
  if (!hidden) return visibleText(text);
  let all = "";
  for (let c = start; c < Math.min(end ?? filled(line), line.length); c++) {
    line.getCell(c, cell);
    const blank = " ".repeat(cell.getWidth());
    all += cell.isInvisible() ? blank : cell.getChars() || blank;
  }
  return visibleText(all);
}

/** The text from `from` to `to` in `buffer`, and whether only its end is given (`TEXT_LIMIT`). */
export function textBetween(
  buffer: IBuffer,
  from: Place,
  to: Place,
  limit = TEXT_LIMIT,
): { text: string; cut: boolean } {
  const cell = buffer.getNullCell();
  const rows: string[] = [];
  let size = 0;
  // From its end, so what is over the limit is never read.
  for (let row = to.row; row >= from.row && size <= limit; row--) {
    const line = rowAt(buffer, row);
    const start = row === from.row ? from.col : 0;
    let text: string;
    if (row === to.row) text = shown(line, cell, start, Math.min(to.col, filled(line)));
    else if (wrapped(buffer, row + 1)) text = shown(line, cell, start, used(buffer, row));
    else text = `${shown(line, cell, start)}\n`;
    rows.push(text);
    size += text.length;
  }
  return endOf(rows.reverse().join(""), limit);
}

/** The last row of `buffer` with any text on it, or `row` when there is none after that one. */
export function lastText(buffer: IBuffer, row: number): number {
  let last = buffer.length - 1;
  while (last > row && !rowAt(buffer, last).translateToString(true).trim()) last--;
  return Math.max(last, row);
}

/**
 * Where a command's output ends when its shell marks the end with the cursor at `at`: there, but
 * before the mark zsh prints after an output with no end of line (a `%` in reverse video, `#` for
 * root, then blanks up to the next row), which is no output.
 */
export function outputEnd(buffer: IBuffer, at: Place): Place {
  // The first row may be a wrapped one, whose line began on rows that are gone.
  if (at.col > 0 || at.row === 0 || !wrapped(buffer, at.row)) return at;
  const row = at.row - 1;
  const line = rowAt(buffer, row);
  for (let c = line.length - 1; c >= 0; c--) {
    const cell = line.getCell(c);
    if (!cell?.getChars().trim()) continue;
    return cell.isInverse() && /^[%#]$/.test(cell.getChars()) ? { row, col: c } : at;
  }
  return at;
}

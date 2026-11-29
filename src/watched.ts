// A terminal of a shared Hive this app watches without driving (29.14a, spike §5.2, D29.7): the
// PTY has the driver's size, so the screen is drawn at `cols × rows` and scaled down to fit the
// pane, never above 100 %, with "120×40 · Alice" in the corner (`src/terminals.ts`). Read-only:
// input is the terminal's to block.

/** A width and a height, in CSS pixels. */
export type Size = { width: number; height: number };

/** The longest display name the label shows (the service's 40-character limit, spike §8). */
export const NAME_LIMIT = 40;

/** The columns and rows a watched screen is kept within, as `src-tauri/src/limits.rs` (2: xterm's least). */
export const COLS = { least: 2, most: 1000 };
export const ROWS = { least: 1, most: 500 };

/**
 * `cols × rows` kept within {@link COLS} and {@link ROWS}: a huge size (or none) from a shared
 * service would bring the page down.
 */
export function watchSize(cols: number, rows: number): [number, number] {
  const within = (n: number, { least, most }: { least: number; most: number }) =>
    Number.isFinite(n) ? Math.min(Math.max(Math.trunc(n), least), most) : least;
  return [within(cols, COLS), within(rows, ROWS)];
}

/**
 * The scale that fits `screen` in `pane`: at most 1 (a watcher's pane larger than the driver's
 * screen shows it at its own size), smaller when the pane is smaller in either direction.
 * Nothing to fit yet (an empty screen) is 1.
 */
export function watchScale(pane: Size, screen: Size): number {
  const fit = Math.min(pane.width / screen.width, pane.height / screen.height);
  // 0 / 0 is NaN, which `Math.min` would keep.
  return Number.isNaN(fit) ? 1 : Math.min(fit, 1);
}

/** "120×40 · alice": the driver's size and who drives, their name cut to {@link NAME_LIMIT}. */
export function watchLabel(cols: number, rows: number, driver: string): string {
  const name = Array.from(driver);
  const shown = name.length > NAME_LIMIT ? `${name.slice(0, NAME_LIMIT - 1).join("")}…` : driver;
  return `${cols}×${rows} · ${shown}`;
}

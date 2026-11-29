import type { ReactNode } from "react";

// A terminal of a shared Hive this app watches without driving (29.14, spike §5.2, D29.7): the
// PTY has the driver's size, so the screen is drawn at `cols × rows` and scaled down to fit the
// pane, never above 100 %, with "120×40 · alice" in the corner. Read-only: input is the
// terminal's to block; this frame only shows it.

/** A width and a height, in CSS pixels. */
export type Size = { width: number; height: number };

/** The longest display name the label shows (the service's 40-character limit, spike §8). */
export const NAME_LIMIT = 40;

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

type Props = {
  /** The PTY's size, the driver's. */
  cols: number;
  rows: number;
  /** The driver's display name. */
  driver: string;
  /** One character cell of the watcher's xterm, in CSS pixels. */
  cell: Size;
  /** The room the pane gives the terminal. */
  pane: Size;
  /** The watcher's xterm, opened at `cols × rows`. */
  children: ReactNode;
};

/** The frame of a watched terminal: its screen at the driver's size, scaled to fit, and the label. */
export function WatchedTerminal({ cols, rows, driver, cell, pane, children }: Props) {
  const screen = { width: cols * cell.width, height: rows * cell.height };
  const scale = watchScale(pane, screen);
  const label = watchLabel(cols, rows, driver);
  return (
    <section className="watched-terminal" aria-label={`${driver}'s terminal, read-only`}>
      <div
        className="watched-screen"
        style={{ width: screen.width, height: screen.height, transform: `scale(${scale})` }}
      >
        {children}
      </div>
      <span
        className="watched-label"
        title={`${cols} columns, ${rows} rows · ${driver} is driving`}
      >
        {label}
      </span>
    </section>
  );
}

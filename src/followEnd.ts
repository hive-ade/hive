import type { Terminal } from "@xterm/xterm";

/**
 * Keeps `term` at its end through a resize that began there. xterm 6 may take the resize of a
 * terminal it is not drawing (a pane squeezed to nothing) for the user scrolling up, and then
 * follows no output, the pane given its room back or not. So once the new size is drawn, and
 * xterm's own scrollbar after it, the terminal is scrolled to its end again.
 */
export function followEnd(term: Terminal): void {
  /** A resize began at the end, and is not drawn yet. */
  let resized = false;
  /** It scrolled up since. */
  let astray = false;
  const resize = term.resize.bind(term);
  const up = () => term.buffer.active.viewportY < term.buffer.active.baseY;
  term.resize = (cols, rows) => {
    const end = resized || !up();
    // Before the resize: what it scrolls is to be noticed.
    resized = end;
    resize(cols, rows);
  };
  term.onScroll(() => {
    if (resized && up()) astray = true;
  });
  term.onRender(() => {
    if (!resized) return;
    requestAnimationFrame(() => {
      if (astray) {
        // At its end already, xterm may still think it is not: up and down again tells it.
        if (!up()) term.scrollLines(-1);
        term.scrollToBottom();
      }
      resized = false;
      astray = false;
    });
  });
}

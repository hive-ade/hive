import { afterAll, beforeEach, expect, spyOn, test } from "bun:test";
import { Terminal } from "@xterm/xterm";
import { followEnd } from "./followEnd";

// The parts a browser alone has: what is drawn, and what comes a frame later (the whole of it:
// `e2e/command-output.e2e.ts`).
let frames: (() => void)[] = [];
const frame = spyOn(globalThis, "requestAnimationFrame").mockImplementation((next) => {
  frames.push(() => next(0));
  return frames.length;
});
afterAll(() => frame.mockRestore());
beforeEach(() => {
  frames = [];
});

/** A terminal with 50 rows over its screen, and what draws it. */
async function open() {
  const term = new Terminal({ rows: 10, cols: 20, allowProposedApi: true });
  let draw = () => {};
  const drawn = spyOn(term, "onRender", "get").mockReturnValue((act) => {
    draw = () => act({ start: 0, end: 9 });
    return { dispose: () => {} };
  });
  followEnd(term);
  drawn.mockRestore();
  await new Promise<void>((done) => term.write("\r\n".repeat(60), done));
  const next = () => {
    draw();
    for (const run of frames.splice(0)) run();
  };
  const up = () => term.buffer.active.baseY - term.buffer.active.viewportY;
  const print = () => new Promise<void>((done) => term.write("a\r\nb\r\n", done));
  return { term, next, up, print };
}

test("a terminal that scrolled up as it was resized is back at its end once drawn", async () => {
  const { term, next, up, print } = await open();
  term.resize(20, 8);
  // xterm's scrollbar, in a pane not drawn, moves it; the pane is resized again before it is.
  term.scrollLines(-4);
  term.resize(20, 9);
  await print();
  expect(up()).toBeGreaterThan(0);
  next();
  expect(up()).toBe(0);
  await print();
  expect(up()).toBe(0);
  // Drawn, it is the user's to scroll.
  term.scrollLines(-4);
  next();
  expect(up()).toBe(4);
  term.dispose();
});

test("one at its end that xterm takes for scrolled up follows its output again", async () => {
  const { term, next, up, print } = await open();
  term.resize(20, 8);
  term.scrollLines(-1);
  const lines = spyOn(term, "scrollLines");
  // As a wider terminal's shorter buffer does: its end comes to where it is.
  const { active } = term.buffer;
  const base = spyOn(active, "baseY", "get").mockReturnValue(active.viewportY);
  spyOn(term.buffer, "active", "get").mockReturnValue(active);
  next();
  expect(lines).toHaveBeenCalledWith(-1);
  base.mockRestore();
  await print();
  expect(up()).toBe(0);
  term.dispose();
});

test("one the user scrolled up stays there through a resize", async () => {
  const { term, next, up } = await open();
  term.scrollLines(-4);
  term.resize(20, 8);
  term.scrollLines(-1);
  next();
  expect(up()).toBeGreaterThan(4);
  term.dispose();
});

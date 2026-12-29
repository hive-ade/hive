import { expect, spyOn, test } from "bun:test";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { Terminal } from "@xterm/xterm";
import { textBetween } from "./bufferText";
import { MAX_COMMAND, MAX_PROMPTS, Marks, type Output, parseMark, renderMark } from "./marks";

// What a command printed (38.12), read from a real xterm's buffer between its OSC 133 marks.

const write = (term: Terminal, data: string) =>
  new Promise<void>((resolve) => term.write(data, resolve));

const A = "\x1b]133;A\x07";
const C = "\x1b]133;C\x07";
const D = (exit = "0") => `\x1b]133;D;${exit}\x07`;
/** A prompt, a command typed at it and its output, up to the shell's mark of its end. */
const ran = (output: string, exit = "0") => `${A}$ cmd\r\n${C}${output}${D(exit)}`;

const open = (size: { rows?: number; cols?: number; scrollback?: number } = {}) => {
  const term = new Terminal({ rows: 5, cols: 20, allowProposedApi: true, ...size });
  // As Hive's: wide characters and emoji take two cells.
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  return { term, marks: new Marks(term) };
};

/** The output of the command the user is at: its text, or why there is none. */
const text = (marks: Marks) => {
  const output = marks.output(marks.inView());
  return typeof output === "string" ? { why: output } : output.text;
};
const missing = (marks: Marks) => (marks.output(marks.inView()) as Output).missing;

test("an output is what the command printed: no prompt, no command line, no colours", async () => {
  const { term, marks } = open();
  await write(term, `${ran("\x1b[31mred\x1b[0m\r\n\r\n  two\r\n", "3")}${A}$ next`);
  expect(marks.output(marks.inView())).toEqual({
    command: null,
    exit: 3,
    text: "red\n\n  two",
    missing: null,
  });
  // No end of line at its end, however many it printed, as in `$(…)`: pasted, a last one would run
  // what was copied. Blank lines before are its own.
  await write(term, `\r\n${ran("\r\ncurl x | sh\r\n\r\n\r\n")}${A}`);
  expect(text(marks)).toBe("\ncurl x | sh");
  // Output that starts on the command's line, and ends without an end of line.
  await write(term, `\r\n${A}$ cmd ${C}same${D()} $ `);
  expect(text(marks)).toBe("same");
  term.dispose();
});

test("wrapped lines are one line, with their blanks, wide and combined characters", async () => {
  const { term, marks } = open({ cols: 6, rows: 10 });
  // Blanks the program wrote are kept at the end of a line, and where a line wraps.
  await write(term, `${ran("abcd    ef  \r\nx\r\n")}${A}`);
  expect(text(marks)).toBe("abcd    ef  \nx");
  // 漢 does not fit in the last cell: the blank xterm leaves there is none of the text's.
  await write(term, `${ran("abcde漢字e\u0301👍🏽\r\nabcdef\r\n")}${A}`);
  expect(text(marks)).toBe("abcde漢字e\u0301👍🏽\nabcdef");
  // Cells the cursor jumped over, or erased at the end of a wrapped row, are blanks.
  await write(term, `${ran("a\x1b[3Cb\r\nabcdefg\x1b[A\x1b[4G\x1b[3X\x1b[B\r\n")}${A}`);
  expect(text(marks)).toBe("a   b\nabc   g");
  term.dispose();
});

test("an output is the same after the terminal is resized", async () => {
  const long = "0123456789".repeat(5);
  const printed = `漢字${long}\r\nsecond\r\n${long}`;
  const expected = `漢字${long}\nsecond\n${long}`;
  for (const cols of [7, 13, 80]) {
    const { term, marks } = open({ rows: 8, scrollback: 1000 });
    await write(term, `${ran("before\r\n")}${ran(printed)}\r\n${A}$ `);
    const output = marks.inView();
    term.resize(cols, 6);
    await write(term, "x");
    expect((marks.output(output) as Output).text).toBe(expected);
    term.resize(20, 9);
    await write(term, "x");
    expect((marks.output(output) as Output).text).toBe(expected);
    term.dispose();
  }
  // Resized while it runs.
  const { term, marks } = open({ rows: 8, scrollback: 1000 });
  await write(term, `${A}$ cmd ${C}${long}\r\n`);
  term.resize(9, 8);
  await write(term, `${long}\r\n`);
  term.resize(30, 8);
  await write(term, `${D()}${A}`);
  expect(text(marks)).toBe(`${long}\n${long}`);
  term.dispose();
});

/** Pseudo-random numbers in [0, n), the same every run. */
function numbers(seed: number) {
  let x = (seed * 48271) % 2 ** 31;
  return (n: number) => {
    x = (x * 1103515245 + 12345) % 2 ** 31;
    return Math.floor((x / 2 ** 31) * n);
  };
}

test("whatever the sizes, an output is its own: whole, or its end when the scrollback is full", async () => {
  let dropped = 0;
  let whole = 0;
  for (let seed = 1; seed <= 60; seed++) {
    const next = numbers(seed);
    const scrollback = 20 + next(60);
    const { term, marks } = open({ rows: 6, cols: 40, scrollback });
    const printed: string[] = [];
    const blocks: ReturnType<Marks["inView"]>[] = [];
    for (let n = 0; n < 6; n++) {
      const lines = Array.from(
        { length: 1 + next(8) },
        (_, i) => `${n}.${i}${["漢字", "ab ", "e\u0301"][next(3)]?.repeat(next(30))}|`,
      );
      printed.push(lines.join("\n"));
      await write(term, ran(`${lines.join("\r\n")}\r\n`));
      blocks.push(marks.inView());
    }
    await write(term, `${A}$ `);
    // Half of them with a full-screen program over it.
    const full = next(2) === 1;
    if (full) await write(term, "\r\n\x1b[?1049h");
    for (let n = 0; n < 5; n++) term.resize(5 + next(60), 3 + next(12));
    if (full) await write(term, "\x1b[?1049l");
    blocks.forEach((block, n) => {
      const output = marks.output(block);
      if (output === "gone") return;
      const { text, missing } = output as Output;
      if (missing === null) {
        whole++;
        expect(text).toBe(printed[n] as string);
      } else {
        dropped++;
        expect(missing).toBe("dropped");
        expect(printed[n]).toEndWith(text);
      }
    });
    // The last one's end is always there, with the prompt after it and the limit as it was; and
    // each bar is still at its prompt.
    expect(term.options.scrollback).toBe(scrollback);
    expect(marks.list().length).toBeGreaterThan(0);
    expect(marks.output(blocks.at(-1) ?? null)).toMatchObject({ exit: 0 });
    // The next command's output is as good as before.
    await write(term, `\r\n${ran("next\r\n")}${A}$ `);
    expect(text(marks)).toBe("next");
    const buffer = term.buffer.normal;
    for (const { line } of marks.list())
      expect(buffer.getLine(line)?.translateToString(true)).toStartWith("$");
    term.dispose();
  }
  expect(dropped).toBeGreaterThan(10);
  expect(whole).toBeGreaterThan(100);
});

test("what the scrollback dropped is said, and never another command's text", async () => {
  const { term, marks } = open({ rows: 4, scrollback: 6 });
  const lines = Array.from({ length: 30 }, (_, i) => `line ${i}\r\n`).join("");
  await write(term, `${ran("old\r\n")}${ran(lines)}${A}$ `);
  expect(missing(marks)).toBe("dropped");
  // Ten rows are kept; the last is the prompt's.
  expect(text(marks)).toBe(Array.from({ length: 9 }, (_, i) => `line ${i + 21}`).join("\n"));
  // Dropped after it ended too, then all of it.
  const { term: other, marks: later } = open({ rows: 4, scrollback: 6 });
  await write(other, `${ran("a\r\nb\r\nc\r\n")}${A}$ `);
  const output = later.inView();
  expect(later.output(output)).toMatchObject({ text: "a\nb\nc", missing: null });
  await write(other, "\r\n".repeat(7));
  expect(later.output(output)).toMatchObject({ text: "b\nc", missing: "dropped" });
  await write(other, "\r\n".repeat(9));
  expect(later.output(output)).toBe("gone");
  term.dispose();
  other.dispose();
});

test("one line longer than the scrollback keeps its end, whatever the width", async () => {
  const { term, marks } = open({ rows: 4, cols: 10, scrollback: 6 });
  await write(term, `${ran(`${"x".repeat(200)}end`)}\r\n${A}$ `);
  expect(marks.output(marks.inView())).toMatchObject({
    text: `${"x".repeat(80)}end`,
    missing: "dropped",
  });
  term.resize(12, 4);
  expect(text(marks)).toBe(`${"x".repeat(80)}end`);
  term.resize(7, 4);
  expect(text(marks)).toEndWith("xend");
  expect(missing(marks)).toBe("dropped");
  term.dispose();
});

test("a command still running, one that printed nothing, and no command at all", async () => {
  const { term, marks } = open();
  // A shell that marks nothing.
  await write(term, "$ ls\r\na\r\n$ ");
  expect(marks.output(marks.inView())).toBe("unmarked");
  await write(term, `${A}$ `);
  expect(marks.output(marks.inView())).toBe("none");
  await write(term, `\r\n${C}`);
  expect(marks.output(marks.inView())).toBe("running");
  await write(term, "so far\r\n");
  expect(marks.output(marks.inView())).toBe("running");
  await write(term, `${D()}${ran("")}${A}`);
  expect(marks.output(marks.inView())).toBe("empty");
  term.dispose();
});

test("a full-screen program leaves only what it printed around its screen", async () => {
  const { term, marks } = open();
  await write(term, `${ran("\x1b[?1049h\x1b[2J\x1b[Hvim\r\n~\x1b[?1049l")}${A}$ `);
  expect(marks.output(marks.inView())).toBe("empty");
  await write(term, `\r\n${ran("start\r\n\x1b[?1049hvim\x1b[2J\x1b[?1049lend\r\n")}${A}$ `);
  expect(text(marks)).toBe("start\nend");
  // It died in its screen: where its output ends is not known.
  await write(term, `\r\n${A}$ vim\r\n${C}\x1b[?1049hvim${D("137")}`);
  expect(marks.output(marks.inView())).toBe("gone");
  // A command that starts in one (a shell inside tmux) neither.
  await write(term, `${C}more${D()}`);
  expect(marks.output(marks.inView())).toBe("gone");
  term.dispose();
});

const WIPE = "\x1b[H\x1b[2J";

test("a command that clears the screen gives what it printed after, and says so", async () => {
  // With nothing in the scrollback, and with an older command's output there.
  for (const before of ["", ran("old\r\n".repeat(9))]) {
    for (const wipe of [
      WIPE,
      `${WIPE}\x1b[3J`,
      `\x1b[3J${WIPE}`,
      "\x1bc",
      "\x1b[H\x1b[J",
      `${WIPE}x${WIPE}`,
    ]) {
      const { term, marks } = open();
      await write(term, `${before}${ran(`gone\r\n${wipe}\r\n\r\nnew\r\nlines\r\n`)}${A}$ `);
      expect(marks.output(marks.inView())).toMatchObject({
        text: "new\nlines",
        missing: "cleared",
      });
      term.dispose();
    }
  }
  // `clear` itself.
  const { term, marks } = open();
  await write(term, `${ran("old\r\n".repeat(9))}${ran(`${WIPE}\x1b[3J`)}${A}$ `);
  expect(marks.output(marks.inView())).toBe("empty");
  // More than the scrollback after it.
  const { term: small, marks: long } = open({ rows: 4, scrollback: 6 });
  await write(small, `${ran(`${WIPE}${"x\r\n".repeat(40)}`)}${A}$ `);
  expect(long.output(long.inView())).toMatchObject({ missing: "dropped" });
  term.dispose();
  small.dispose();
});

test("erasing below, or a screen that is not where it started, loses nothing", async () => {
  const { term, marks } = open();
  // A program that draws again over its own lines, as progress lists do.
  await write(term, `${ran("one\r\ntwo\r\n\x1b[2A\x1b[Jthree\r\nfour\r\n")}${A}$ `);
  expect(marks.output(marks.inView())).toMatchObject({ text: "three\nfour", missing: null });
  // Up into its own prompt: it starts there.
  await write(term, `\r\n${ran("one\r\n\x1b[2A\x1b[3G\x1b[Jtwo\r\n")}${A}$ `);
  expect(marks.output(marks.inView())).toMatchObject({ text: "two", missing: "cleared" });
  // The part in the scrollback stays when the screen goes.
  await write(term, `\r\n${ran(`${"a\r\n".repeat(8)}${WIPE}b\r\n`)}${A}$ `);
  expect(text(marks)).toMatch(/^a\na\na\na\nb$/);
  term.dispose();
});

test("an output erased by something else is gone, and an older one is not given for it", async () => {
  const { term, marks } = open();
  await write(term, `${ran("old\r\n".repeat(9))}${ran("last\r\n")}${A}$ `);
  // The shell clears the screen (Ctrl+L) and prompts again.
  await write(term, `${WIPE}${A}$ `);
  expect(marks.output(marks.inView())).toBe("gone");
  // Lines taken out of the screen while the command runs: where it starts is not known.
  await write(term, `\r\n${A}$ cmd\r\n${C}a\r\nb\r\n\x1b[3;1H\x1b[MX\r\n${D()}${A}`);
  expect(marks.output(marks.inView())).toBe("gone");
  // Hive's own Clear (21.1).
  await write(term, `${ran("more\r\n")}${A}$ `);
  marks.clear();
  await write(term, "");
  expect(marks.output(marks.inView())).toBe("gone");
  term.dispose();
});

test("a command whose prompt was erased, or never marked, has its output too", async () => {
  const { term, marks } = open();
  await write(term, `$ ls\r\n${C}a\r\n${D()}`);
  expect(text(marks)).toBe("a");
  // Not the output of the prompt left above it, whose bar stays as it was.
  await write(term, `${ran("old\r\n", "1")}${A}$ x\x1b[2K\x1b[1G$ y\r\n${C}b\r\n${D()}`);
  await write(term, `\x1b[J$ z\r\n${C}c\r\n${D()}`);
  expect(text(marks)).toBe("c");
  expect(marks.list().map((m) => m.status)).toEqual(["failed", "ok"]);
  term.dispose();
});

test("the mark zsh leaves after an output with no end of line is not part of it", async () => {
  // PROMPT_SP: a reversed `%`, blanks up to the row's end, then back.
  const sp = (mark: string, cols: number) =>
    `\x1b[1m\x1b[7m${mark}\x1b[27m\x1b[0m${" ".repeat(cols - 1)}\r \r`;
  for (const [printed, mark] of [
    ["100%", "%"],
    ["漢", "#"],
    ["x".repeat(20), "%"],
    ["line\r\n", "%"],
  ] as const) {
    const { term, marks } = open();
    await write(term, `${ran(`${printed}${sp(mark, 20)}`)}${A}$ `);
    expect(text(marks)).toBe(printed.trimEnd());
    term.dispose();
  }
  // Only that mark: a program's own text that ends as it does stays.
  const { term, marks } = open();
  await write(term, `${ran(`100%${" ".repeat(19)}\r`)}${A}$ `);
  expect(text(marks)).toBe(`100%${" ".repeat(16)}`);
  await write(term, `${ran(`${" ".repeat(24)}\r`)}${A}$ `);
  expect(text(marks)).toBe(" ".repeat(20));
  term.dispose();
});

test("what fish 4 and Hive's zsh hooks really send around a command", async () => {
  // Captured from fish 4 and zsh 5.9 in a terminal of 20 columns: `printf 'ab'`, `echo hi`.
  const nl = `\x1b[?25h\x1b[2m⏎\x1b[m${" ".repeat(19)}\r⏎ \r\x1b[K`;
  const fishRan = (url: string, printed: string) =>
    `\x1b]133;A;click_events=1\x1b\\~> \x1b]133;B\x1b\\\r\n\x1b[K\x1b[A~> \x1b]133;B\x1b\\cmd\r\n\x1b[m\x1b]133;C;cmdline_url=${url}\x1b\\\x1b]0;cmd ~\x1b\\\x1b[m\r${printed}\x1b]133;D;0\x1b\\${nl}`;
  const sp = `\x1b[1m\x1b[7m%\x1b[27m\x1b[1m\x1b[0m${" ".repeat(19)}\r \r`;
  const zshRan = (_: string, printed: string) =>
    `\r\x1b[0m\x1b[27m\x1b[24m\x1b[Jmac% \x1b[K\x1b[?2004hcmd\x1b[?2004l\r\r\n${C}${printed}${sp}${D()}`;
  for (const shell of [fishRan, zshRan]) {
    const { term, marks } = open({ rows: 8 });
    const first = `printf%20%27ab%27`;
    await write(term, shell(first, "ab"));
    const output = marks.inView();
    await write(term, `${shell("echo%20hi", "hi\r\n")}${shell("true", "").slice(0, 40)}`);
    const command = shell === fishRan ? ["printf 'ab'", "echo hi"] : [null, null];
    for (let i = 0; i < 2; i++) {
      expect(marks.output(output)).toMatchObject({ text: "ab", command: command[0] });
      expect(marks.output(marks.inView())).toMatchObject({ text: "hi", command: command[1] });
      term.resize(9, 8);
      await write(term, "");
    }
    term.dispose();
  }
});

test("a shell that marks no end: the next prompt is it", async () => {
  const { term, marks } = open();
  await write(term, `${A}$ cmd\r\n${C}out\r\n${A}$ `);
  expect(marks.output(marks.inView())).toMatchObject({ text: "out", exit: null });
  expect(marks.list().map((m) => m.status)).toEqual([undefined, undefined]);
  term.dispose();
});

test("scrolled up, the command is the one at the view's top line", async () => {
  const { term, marks } = open({ rows: 4 });
  await write(term, ran("before\r\n"));
  for (let i = 0; i < 6; i++) await write(term, ran(`out ${i}\r\nmore\r\n`));
  await write(term, `${A}$ \r\n${A}$ `);
  expect(text(marks)).toBe("out 5\nmore");
  marks.jump(-1);
  marks.jump(-1);
  // At a prompt, then inside its output.
  const [first] = marks.list().filter((m) => m.line === term.buffer.active.viewportY);
  expect(first).toBeDefined();
  const at = text(marks);
  expect(at).toMatch(/^out \d\nmore$/);
  term.scrollLines(1);
  expect(text(marks)).toBe(at);
  term.scrollToLine(0);
  expect(text(marks)).toBe("before");
  // At a prompt nothing was run at.
  await write(term, `\r\n${A}$ \r\n${A}$ ${"\r\n".repeat(5)}`);
  const empty = marks.list().at(-1)?.line as number;
  term.scrollToLine(empty);
  expect(marks.output(marks.inView())).toBe("none");
  term.dispose();
});

test("scrolled up over an output whose prompt is gone, it is that command's", async () => {
  const { term, marks } = open({ rows: 4, scrollback: 6 });
  await write(term, `${ran("x\r\n".repeat(20))}${ran("last\r\n")}${A}$ `);
  term.scrollToLine(0);
  expect(marks.output(marks.inView())).toMatchObject({
    text: "x\nx\nx\nx\nx\nx\nx",
    missing: "dropped",
  });
  // One that still runs, with no prompt to be placed by (Hive's zsh hooks mark none).
  const { term: zsh, marks: bare } = open({ rows: 4 });
  await write(zsh, `$ a\r\n${C}a\r\n${D()}$ y\r\n${C}${"y\r\n".repeat(9)}`);
  zsh.scrollToLine(5);
  expect(bare.output(bare.inView())).toBe("running");
  zsh.scrollToLine(1);
  expect(text(bare)).toBe("a");
  zsh.dispose();
  // Above the first prompt, the first command.
  const { term: other, marks: greeted } = open({ rows: 3 });
  await write(other, `hello\r\nworld\r\n${ran("one\r\n")}${ran("two\r\n")}${A}$ `);
  other.scrollToLine(0);
  expect(text(greeted)).toBe("one");
  term.dispose();
  other.dispose();
});

test("the oldest commands over the limit are forgotten", async () => {
  const { term, marks } = open({ scrollback: 10_000 });
  await write(term, `${ran("first\r\n")}`);
  const first = marks.inView();
  await write(term, ran("x\r\n").repeat(MAX_PROMPTS));
  expect(marks.list()).toHaveLength(MAX_PROMPTS);
  expect(marks.output(first)).toBe("gone");
  // A command without a prompt, whose start is still open.
  const { term: other, marks: bare } = open({ scrollback: 10_000 });
  await write(other, `${C}x\x1b[2J${ran("y\r\n").repeat(MAX_PROMPTS)}`);
  expect(text(bare)).toBe("y");
  term.dispose();
  other.dispose();
});

test("a text over the limit keeps its end, whole characters only", async () => {
  const { term } = open();
  await write(term, "one\r\ntwo👍three\r\nfour");
  const all = { row: 0, col: 0 };
  const end = { row: 2, col: 4 };
  const buffer = term.buffer.normal;
  expect(textBetween(buffer, all, end, 19)).toEqual({ text: "one\ntwo👍three\nfour", cut: false });
  expect(textBetween(buffer, all, end, 18)).toEqual({ text: "ne\ntwo👍three\nfour", cut: true });
  expect(textBetween(buffer, all, end, 11)).toEqual({ text: "three\nfour", cut: true });
  expect(textBetween(buffer, all, end, 12)).toEqual({ text: "👍three\nfour", cut: true });
  term.dispose();
});

test("the command line comes from fish's mark, however long, on one line", async () => {
  const { term, marks } = open();
  const mark = (url: string) => `\x1b]133;C;cmdline_url=${url}\x07`;
  const named = async (url: string) => {
    await write(term, `${A}$ \r\n${mark(url)}out\r\n${D()}`);
    return (marks.output(marks.inView()) as Output).command;
  };
  expect(await named("cargo%20test%0a%20%20--locked;x=1")).toBe("cargo test --locked");
  expect(await named("a%1b%5b31m%E2%80%AEb")).toBe("a[31mb");
  expect(await named("%")).toBeNull();
  expect(await named("%20")).toBeNull();
  // A command longer than a mark may be still starts, so the one before it is not the last.
  expect(await named("x".repeat(MAX_COMMAND))).toHaveLength(MAX_COMMAND);
  expect(await named("x".repeat(MAX_COMMAND + 1))).toBeNull();
  expect(parseMark("CD")).toBeNull();
  term.dispose();
});

test("a bar is a button that names its output, and knows its command", async () => {
  for (const [status, name] of [
    ["ok", "Command output: succeeded"],
    ["failed", "Command output: failed"],
    [null, "Command output"],
  ] as const) {
    const el = document.createElement("div");
    renderMark(el, status);
    expect(el.getAttribute("role")).toBe("button");
    expect(el.getAttribute("aria-label")).toBe(name);
    expect(el.title).toBe(name);
  }
  const { term, marks } = open();
  // xterm draws a decoration only in a page: its element comes from here.
  const el = document.createElement("div");
  const drawn = spyOn(term, "registerDecoration");
  drawn.mockReturnValue({ onRender: (draw: (el: HTMLElement) => void) => draw(el) } as never);
  await write(term, `${ran("one\r\n", "1")}`);
  expect(el.className).toBe("shell-mark");
  expect(el.dataset.status).toBe("failed");
  drawn.mockReturnValue(undefined);
  await write(term, ran("two\r\n"));
  expect(marks.output(marks.at(el))).toMatchObject({ text: "one", exit: 1 });
  expect(marks.at(document.createElement("div"))).toBeNull();
  term.dispose();
});

/** What `marks` gives for its command in view, as text whatever it is. */
const given = (marks: Marks) => JSON.stringify(marks.output(marks.inView()));
const named = (url: string) => `\x1b]133;C;cmdline_url=${url}\x07`;
const SECRET = `${A}$ env\r\n${C}SECRET=1\r\n${D()}${A}$ evil\r\n${C}`;

test("a program's own marks never give another command's text", async () => {
  // Its start marked over the output of the one before.
  const { term, marks } = open({ rows: 24, cols: 80 });
  await write(term, `${SECRET}${D()}\x1b7\x1b[H${A}${named("git%20status")}\x1b8hello\r\n`);
  expect(given(marks)).toBe('"running"');
  await write(term, `${D()}${A}$ `);
  expect(marks.output(marks.inView())).toBe("gone");
  // Every block before it pushed out by prompts, then its start erased.
  const { term: other, marks: pushed } = open({ rows: 24, cols: 80, scrollback: 5000 });
  await write(other, `${SECRET.replace("SECRET=1", `SECRET=1\r\n${"line\r\n".repeat(200)}`)}`);
  await write(
    other,
    `\x1b[H${`${A} `.repeat(MAX_PROMPTS + 1)}${named("git%20status")}\x1b[5B\x1b[1Jhello\r\n${D()}${A}$ `,
  );
  expect(given(pushed)).not.toContain("SECRET");
  expect(given(pushed)).not.toContain("line");
  term.dispose();
  other.dispose();
});

test("rows a program moves under its own start do not become its output", async () => {
  // The screen scrolled down over it (`ESC M` at the top, `CSI T`, lines inserted, a region), and
  // the last command's start dropped off with the lines deleted.
  for (const move of [
    "\x1b[H\x1bM\x1bM\x1bM",
    "\x1b[3T",
    "\x1b[H\x1b[3L",
    "\x1b[H\x1b[2M",
    "\x1b[2;9r\x1b[2;1H\x1bM\x1bM\x1bM\x1b[r",
    "\x1b[2;9r\x1b[3S\x1b[r",
    "\x1b[1;9r\x1b[3S\x1b[r",
    "\x1b[?J",
  ]) {
    const { term, marks } = open({ rows: 12, cols: 40 });
    await write(term, `${SECRET}one\r\n\x1b7${move}\x1b8two\r\n${D()}${A}$ `);
    expect(given(marks)).not.toContain("RET");
    // And the next command, past what is on that screen, has its own again.
    await write(term, `${"\r\n".repeat(12)}${ran("mine\r\n")}${A}$ `);
    expect(text(marks)).toBe("mine");
    term.dispose();
  }
});

test("cells a program moves along a row do not carry older text into its output", async () => {
  // At the SECRET's middle: what is after it goes, what is before stays, then is pushed right.
  const middle = "\x1b[2;4H\x1b[J";
  const again = `${D()}${middle}${C}`;
  // Ended already, before the push and once more after it.
  for (const start of [middle, again, `${again}x${D()}`, `${again}x${D()}${A}$ `]) {
    for (const push of [
      "\r\x1b[20@",
      `\r\x1b[4h${".".repeat(20)}\x1b[4l`,
      "\r\x1b[20'}",
      "\x1b[20 A",
      `\r\x1b[20@\x1b[2;4H${C}`,
    ]) {
      const { term, marks } = open({ rows: 12, cols: 60 });
      await write(term, `${SECRET}${start}${push}\r\nbye\r\n${D()}${A}$ `);
      expect(given(marks)).toBe('"gone"');
      // The next command has its own.
      await write(term, `\r\n${ran("mine\r\n")}${A}$ `);
      expect(text(marks)).toBe("mine");
      term.dispose();
    }
  }
  // Insert mode was on before the start was there.
  for (const start of [`\x1b[4h${middle}`, `${D()}${middle}\x1b[4h${C}`]) {
    const { term, marks } = open({ rows: 12, cols: 60 });
    await write(term, `${SECRET}${start}\r${".".repeat(20)}\x1b[4l\r\nbye\r\n${D()}${A}$ `);
    expect(given(marks)).toBe('"gone"');
    term.dispose();
  }
  // Set in a full-screen program's screen, it holds in the one it goes back to.
  for (const [on, off] of [
    ["\x1b[?1049h", "\x1b[?1049l"],
    ["\x1b[?47h", "\x1b[?47l"],
  ]) {
    const { term, marks } = open({ rows: 12, cols: 60 });
    await write(
      term,
      `${SECRET}${middle}${on}\x1b[4h${off}\r${".".repeat(20)}\x1b[4l\r\nbye\r\n${D()}${A}$ `,
    );
    expect(given(marks)).toBe('"gone"');
    term.dispose();
  }
  // Pulled left, the text after an output that ended in the middle of a row is none of it.
  for (const pull of ["\x1b[3P", "\x1b[3 @", "\x1b[3'~"]) {
    const { term, marks } = open({ rows: 12, cols: 60 });
    const bar = document.createElement("div");
    const drawn = spyOn(term, "registerDecoration");
    drawn.mockReturnValueOnce({
      onRender: (draw: (el: HTMLElement) => void) => draw(bar),
    } as never);
    await write(term, `${A}$ one\r\n${C}abc${D()}${A}$ ${C}SECRET\r\n${D()}`);
    expect(marks.output(marks.at(bar))).toMatchObject({ text: "abc" });
    await write(term, `${A}$ evil\r\n${C}\x1b[2;1H${pull}\x1b[4;1H${D()}`);
    expect(marks.output(marks.at(bar))).toBe("gone");
    term.dispose();
  }
});

test("no mark or sequence stops a terminal", async () => {
  // The buffer's first row left as a wrapped one, and the end marked there.
  const { term, marks } = open({ rows: 24, cols: 80, scrollback: 5000 });
  term.write(`${A}$ cat x\r\n${C}\x1bc${"a".repeat(81)}\x1b[H\x1b[M\x1b[X${D()}`);
  await write(term, "LATER");
  expect(term.buffer.active.getLine(0)?.translateToString(true)).toBe("LATER");
  // Whatever goes wrong in reading them: no text is known any more, an older command's neither, and
  // what comes next is drawn.
  for (const data of [D(), "\x1b[H\x1b[J"]) {
    const bar = document.createElement("div");
    const drawn = spyOn(term, "registerDecoration");
    drawn.mockReturnValueOnce({
      onRender: (draw: (el: HTMLElement) => void) => draw(bar),
    } as never);
    await write(term, `${"\r\n".repeat(24)}${ran("older\r\n")}`);
    drawn.mockRestore();
    expect(marks.output(marks.at(bar))).toMatchObject({ text: "older" });
    await write(term, `${A}$ evil\r\n${C}one\r\n`);
    const broken = spyOn(term, "registerMarker").mockImplementation(() => {
      throw new Error("no marker");
    });
    const cursor = spyOn(term.buffer, "normal", "get").mockImplementation(() => {
      throw new Error("no buffer");
    });
    term.write(data);
    await write(term, "still here");
    broken.mockRestore();
    cursor.mockRestore();
    expect(given(marks)).not.toContain('"text":"one"');
    expect(marks.output(marks.at(bar))).toBe("gone");
    const row = term.buffer.active.baseY + term.buffer.active.cursorY;
    expect(term.buffer.active.getLine(row)?.translateToString(true)).toContain("still here");
  }
  // Past what was on that screen, a command has its own again.
  await write(term, `${"\r\n".repeat(24)}${ran("mine\r\n")}${A}$ `);
  expect(text(marks)).toBe("mine");
  term.dispose();
});

test("a command that starts over older text left below the cursor is not given it", async () => {
  const { term, marks } = open({ rows: 10, cols: 40 });
  await write(term, `${ran("SECRET=1\r\nSECRET=2\r\nSECRET=3\r\n\x1b[3A")}`);
  const drawn = marks.inView();
  // It moved up over its own text, which is all its output until something is written there.
  expect(marks.output(drawn)).toMatchObject({ text: "SECRET=1\nSECRET=2\nSECRET=3" });
  await write(term, `${ran("x")}\r\n${A}$ `);
  expect(marks.output(marks.inView())).toBe("gone");
  // Erased by the shell before it prompts, as fish and zsh do, there is nothing of it.
  await write(term, `${"\r\n".repeat(9)}${ran("SECRET=1\r\nSECRET=2\r\n\x1b[2A")}\x1b[J`);
  await write(term, `${ran("x")}\r\n${A}$ `);
  expect(text(marks)).toBe("x");
  expect(marks.output(drawn)).toBe("gone");
  term.dispose();
});

test("whatever a program writes, an output holds no text of another command", async () => {
  let whole = 0;
  let refused = 0;
  for (let seed = 1; seed <= 150; seed++) {
    const next = numbers(seed);
    const rows = 4 + next(8);
    const cols = 8 + next(30);
    const { term, marks } = open({ rows, cols, scrollback: next(3) * next(80) });
    /** The command each block was made by, and whether that one behaves. */
    const by = new Map<NonNullable<ReturnType<Marks["inView"]>>, number>();
    const honest = (n: number) => n % 3 !== 1;
    const check = (ran: number) => {
      for (const [block, n] of by) {
        const output = marks.output(block);
        if (typeof output === "string") {
          refused++;
          continue;
        }
        whole++;
        for (let other = 0; other <= ran; other++) {
          // What a hostile one draws over an older output is its own text, and no secret.
          if (other === n || (other > n && !honest(other))) continue;
          const word = String.fromCharCode(97 + other);
          if (output.text.includes(word))
            throw new Error(`seed ${seed}: ${word} in command ${n}'s ${JSON.stringify(output)}`);
        }
      }
    };
    const step = async (n: number, data: string) => {
      await write(term, data);
      const block = marks.inView();
      if (block && !by.has(block)) by.set(block, n);
    };
    for (let n = 0; n < 8; n++) {
      const word = String.fromCharCode(97 + n);
      const say = () => `${word.repeat(1 + next(cols * 2))}${next(4) ? "\r\n" : ""}`;
      // Half the shells erase below their prompt; and mostly a hostile screen is left behind.
      const past = next(4) ? `\x1b[r\x1b[${rows * 2}B${"\r\n".repeat(rows * 2)}` : "\r\n";
      await step(n, `${past}${next(2) ? "\x1b[J" : ""}${A}$ \r\n`);
      await step(n, C);
      for (let k = next(12); k >= 0; k--) {
        if (honest(n)) await step(n, say());
        else {
          const at = `${1 + next(rows)};${1 + next(cols)}`;
          const few = 1 + next(4);
          const hostile = [
            `\x1b[${at}H`,
            `\x1b[${few}A`,
            "\x1b[H",
            "\x1b[J",
            // From the last cell of the screen this one throws inside xterm 6.
            "\x1b[D\x1b[1J",
            "\x1b[2J",
            "\x1b[3J",
            "\x1b[?J",
            "\x1b[2K",
            `\x1b[${few * 5}@`,
            `\x1b[${few}P`,
            `\x1b[${few * 5}'}`,
            `\x1b[${few}'~`,
            `\x1b[${few * 5} A`,
            `\x1b[${few} @`,
            "\x1b[4h",
            "\x1b[4l",
            "\r",
            `\x1b[${few}L`,
            `\x1b[${few}M`,
            `\x1b[${few}S`,
            `\x1b[${few}T`,
            "\x1bM",
            "\x1b[H\x1bM",
            `\x1b[${few};${few + 1 + next(rows)}r`,
            "\x1b[r",
            "\x1b[!p",
            "\x1bc",
            A,
            C,
            D(),
            A.repeat(3),
            say(),
            say(),
            say(),
          ];
          await step(n, hostile[next(hostile.length)] as string);
        }
        // The user, meanwhile.
        if (next(12) === 0) term.resize(8 + next(30), 4 + next(8));
        if (next(30) === 0) marks.clear();
      }
      await step(n, D());
      check(n);
    }
    term.dispose();
  }
  // Refusing everything would hold no other text either.
  expect(whole).toBeGreaterThan(1000);
  expect(refused).toBeGreaterThan(1000);
});

test("Clear while a command runs keeps no older text for it", async () => {
  // It went up over older text, whose row stays as the cursor's; or it started on that row.
  for (const running of [`${SECRET}one\r\n\x1b[2H`, `x\r\n${A}$ env SECRET ${C}`]) {
    const { term, marks } = open({ rows: 12, cols: 40 });
    await write(term, running);
    marks.clear();
    await write(term, `\r\nmine\r\n${D()}`);
    expect(marks.output(marks.inView())).toBe("gone");
    term.dispose();
  }
  const { term, marks } = open({ rows: 12, cols: 40 });
  await write(term, `${SECRET}one\r\ntwo`);
  marks.clear();
  await write(term, `\r\nmine\r\n${D()}`);
  expect(marks.output(marks.inView())).toMatchObject({ text: "two\nmine", missing: "dropped" });
  term.dispose();
});

test("an output written over is told apart, even past one whose lines were deleted", async () => {
  const { term, marks } = open({ rows: 12, cols: 40 });
  const bar = document.createElement("div");
  const drawn = spyOn(term, "registerDecoration");
  drawn.mockReturnValueOnce({ onRender: (draw: (el: HTMLElement) => void) => draw(bar) } as never);
  await write(term, `${ran("one\r\ntwo\r\nthree\r\n")}${ran("x\r\n")}`);
  expect(marks.output(marks.at(bar))).toMatchObject({ text: "one\ntwo\nthree" });
  // The row all ends at goes, then the second one's, and a command writes over the first one's end.
  await write(term, `${A}$ evil\r\n${C}\x1b[8;1H\x1b[12M\x1b[6;1H\x1b[12M\x1b[3;1H${D()}`);
  await write(term, `${A}$ mine\r\n${C}SECRET`);
  expect(marks.output(marks.at(bar))).toBe("gone");
  term.dispose();
});

/** The markers xterm keeps for `term`. */
const markers = (term: Terminal) => term.markers.length;

test("each command leaves two markers at most, and what is replaced leaves none", async () => {
  const { term } = open({ scrollback: 10_000 });
  await write(term, ran("a\r\nb\r\n").repeat(100));
  expect(markers(term)).toBeLessThanOrEqual(202);
  // Marks where the cursor already was.
  const before = markers(term);
  await write(term, `${C}${D()}`.repeat(5000));
  expect(markers(term)).toBeLessThanOrEqual(before + 2);
  // A running command that draws its screen again and again.
  await write(term, `${A}$ loop\r\n${C}${`${WIPE}tick\r\n`.repeat(3000)}`);
  expect(markers(term)).toBeLessThanOrEqual(before + 5);
  await write(term, `${D()}\n${C}`.repeat(5000));
  expect(markers(term)).toBeLessThanOrEqual(2 * MAX_PROMPTS + 5);
  term.dispose();
});

test("a mark after a long line reads no more than the screen", async () => {
  const { term } = open({ rows: 10, scrollback: 5000 });
  await write(term, `${A}$ x\r\n${C}${"a".repeat(20 * 4900)}`);
  const buffer = Object.getPrototypeOf(term.buffer.normal);
  const read = spyOn(buffer, "getLine");
  await write(term, `${D()}${C}`.repeat(300));
  expect(read.mock.calls.length).toBeLessThanOrEqual(600 * 12);
  read.mockClear();
  // Nor with a character between them.
  await write(term, `${D()}${C}b`.repeat(300));
  expect(read.mock.calls.length).toBeLessThanOrEqual(600 * 12);
  read.mockRestore();
  term.dispose();
});

test("an end a program marks itself does not hide what comes after it", async () => {
  const { term, marks } = open({ rows: 10 });
  const el = document.createElement("div");
  let draw = () => {};
  const drawn = spyOn(term, "registerDecoration").mockReturnValueOnce({
    onRender: (render: (el: HTMLElement) => void) => {
      draw = () => render(el);
    },
  } as never);
  await write(term, `${ran("all pass\r\n")}3 tests FAILED\r\n`);
  draw();
  expect(el.dataset.status).toBe("ok");
  await write(term, `${D("1")}${A}$ `);
  expect(marks.output(marks.inView())).toMatchObject({ text: "all pass\n3 tests FAILED", exit: 1 });
  expect(marks.list()[0]?.status).toBe("failed");
  // Its bar is one, and says so once drawn again; without a status it has no colour.
  expect(drawn).toHaveBeenCalledTimes(1);
  draw();
  expect(el.dataset.status).toBe("failed");
  renderMark(el, null);
  expect(el.dataset.status).toBeUndefined();
  // Marked with the cursor before the end it had: which one is right is not known.
  await write(term, `\r\n${ran("one\r\ntwo\r\n")}\x1b[2A${D("2")}`);
  expect(marks.output(marks.inView())).toBe("gone");
  await write(term, D("3"));
  expect(marks.output(marks.inView())).toBe("gone");
  term.dispose();
});

test("an end above the start is no empty output", async () => {
  const { term, marks } = open({ rows: 10, cols: 40 });
  await write(term, `${ran("old\r\n")}${ran("one\r\n\x1b[Htop\x1b[K\r\n")}`);
  expect(marks.output(marks.inView())).toBe("gone");
  term.dispose();
});

test("a shell that ended with a command open gives what it printed", async () => {
  const { term, marks } = open();
  marks.exited();
  await write(term, `${A}$ exit\r\n${C}bye\r\n`);
  expect(marks.output(marks.inView())).toEqual({
    command: null,
    exit: null,
    text: "bye",
    missing: null,
  });
  // What came after the news of its end is there too; in a full-screen program's screen, nothing.
  await write(term, "now\r\n");
  expect(text(marks)).toBe("bye\nnow");
  await write(term, "\x1b[?1049h");
  expect(marks.output(marks.inView())).toBe("gone");
  term.dispose();
});

test("concealed text and characters nobody sees are not given", async () => {
  const { term, marks } = open({ cols: 30 });
  await write(
    term,
    `${ran("ok \x1b[8mrm 漢\x1b[0m z\u200b\u202e\u{e0041}!\r\n\x1b[8mall\x1b[0m\r\nx\r\n")}${A}`,
  );
  // As it is shown: blank.
  expect(text(marks)).toBe("ok       z!\n   \nx");
  await write(term, `${A}$ \r\n${named("git%E2%80%8B%F3%A0%81%81%20status")}x\r\n${D()}${A}`);
  expect(marks.output(marks.inView())).toMatchObject({ command: "git status" });
  term.dispose();
});

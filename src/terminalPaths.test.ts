import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { type ILink, Terminal } from "@xterm/xterm";
import { asMac } from "../test/mac";
import type { TerminalPath } from "./protocol";
import { hostView, useHive } from "./store";
import { PathLinks, pathsAnswered, pathsIn } from "./terminalPaths";
import { transport } from "./transport";

type Links = ILink[] | undefined;
type Hover = NonNullable<ILink["hover"]>;

let find: ReturnType<typeof spyOn<typeof transport, "findPaths">>;
let clock: { mockRestore(): void } | null = null;
const open: { term: Terminal; paths: PathLinks }[] = [];

beforeEach(() => {
  find = spyOn(transport, "findPaths").mockResolvedValue();
  useHive.setState({ openFile: null, openFiles: [], edit: null, editing: false });
});
afterEach(() => {
  for (const { term } of open.splice(0)) term.dispose();
  find.mockRestore();
  clock?.mockRestore();
  clock = null;
});

/** Terminal 5 (or `id`), `cols` wide, with `text` printed and its links' provider. */
async function printed(text: string, cols = 80, id = 5) {
  const term = new Terminal({ allowProposedApi: true, cols, rows: 10 });
  const paths = new PathLinks(id);
  term.loadAddon(paths);
  open.push({ term, paths });
  await new Promise<void>((done) => term.write(text, done));
  return { term, paths };
}

/** What was asked of the service last: its query and texts. */
const asked = () => {
  const [, query, texts] = find.mock.calls.at(-1) as [number, number, string[]];
  return { query, texts };
};
/** The service's answer to the last question: `paths`, in worktree `/r`. */
const answer = (paths: (TerminalPath | null)[], channel = 5, query = asked().query) =>
  pathsAnswered({ channel, query, worktree: "/r", paths });
const file = (path: string, line: number | null = null) => ({ path, line });

/** The links of row `y`, every text a file of its own name. */
async function linksOn(paths: PathLinks, y: number): Promise<ILink[]> {
  const links = new Promise<Links>((found) => paths.provideLinks(y, found));
  answer(asked().texts.map((text) => file(text.split(":")[0] as string, 42)));
  return (await links) ?? [];
}

/** A click on `link`, and what it does once the event is over. */
async function click(link: ILink, init: MouseEventInit = {}) {
  link.activate(new MouseEvent("mouseup", { button: 0, ...init }), link.text);
  await new Promise((done) => setTimeout(done));
}

test("the words of a line that look like a path, without what is around them", () => {
  const texts = (line: string) => pathsIn(line).map((word) => word.text);
  for (const [line, expected] of [
    ["src/a.ts:42", ["src/a.ts:42"]],
    ["error in src/a.ts:42:7", ["src/a.ts:42:7"]],
    ["  at run (src/a.ts:42:7)", ["src/a.ts:42:7"]],
    ["see `a.ts:4`, 'b.ts' and \"c/d\"", ["a.ts:4", "b.ts", "c/d"]],
    ["[src/a.ts:42]: {b.rs}", ["src/a.ts:42", "b.rs"]],
    ["src/a.ts:42: error", ["src/a.ts:42"]],
    ["src/a.ts:42:7: error", ["src/a.ts:42:7"]],
    ["It is in src/a.ts:42. Or b.ts?!", ["src/a.ts:42", "b.ts"]],
    // `grep -n`, and `grep`.
    ["src/a.ts:42:const x = 1", ["src/a.ts:42"]],
    ["src/a.ts:const x", ["src/a.ts"]],
    ["src/a.ts:42x", ["src/a.ts"]],
    // Brackets of the name itself.
    ["(app/(group)/[id]/page.tsx:3)", ["app/(group)/[id]/page.tsx:3"]],
    ["[id].tsx:3 (g)/a.ts)", ["[id].tsx:3", "(g)/a.ts"]],
    ["((a.ts) b.ts))", ["a.ts", "b.ts"]],
    ["│ src/a.ts │ é/字.ts:2 │", ["src/a.ts", "é/字.ts:2"]],
    [
      "Makefile:12 ./run ../x /etc/passwd ~/y",
      ["Makefile:12", "./run", "../x", "/etc/passwd", "~/y"],
    ],
    // Nothing: words, numbers, dates, times, versions, URLs, empty brackets.
    ["cargo test ok 42 1.2 2026/12/26 12:30:45 .. / ... () (:) -", []],
    ["https://example.com/a.ts:3 file:///etc/passwd", []],
    ["", []],
  ] as const) {
    expect([line, texts(line)]).toEqual([line, [...expected]]);
  }
  expect(pathsIn(" (a.ts:4),")).toEqual([{ text: "a.ts:4", start: 2, end: 8 }]);
});

test("a hostile line costs little: a word too long is no path", () => {
  expect(pathsIn("a/".repeat(512))).toHaveLength(1);
  expect(pathsIn(`${"a/".repeat(512)}b`)).toEqual([]);
  expect(pathsIn(`${"a/".repeat(50_000)} b.ts`).map((word) => word.text)).toEqual(["b.ts"]);
  const found = ["(", ")", "(]", "a:1", ":", "."].map((text) => pathsIn(text.repeat(1024)));
  expect(found).toEqual([[], [], [], [], [], []]);
});

test("nothing is asked until the mouse is on a line with a path; the answer makes its links", async () => {
  const { paths } = await printed("ok 42\r\nsee (src/a.ts:42:7), b.ts\r\n");
  expect(find).not.toHaveBeenCalled();
  const none = mock((_: Links) => {});
  paths.provideLinks(1, none);
  paths.provideLinks(99, none);
  expect(none.mock.calls).toEqual([[undefined], [undefined]]);
  expect(find).not.toHaveBeenCalled();
  let links: Links;
  paths.provideLinks(2, (found) => {
    links = found;
  });
  expect(find).toHaveBeenCalledTimes(1);
  expect(find.mock.calls[0]?.[0]).toBe(5);
  expect(asked().texts).toEqual(["src/a.ts:42:7", "b.ts"]);
  // Another terminal's, another question's: not this one's.
  answer([file("src/a.ts", 42), null], 6);
  answer([file("src/a.ts", 42), null], 5, asked().query + 1);
  expect(links).toBeUndefined();
  answer([file("src/a.ts", 42), null]);
  expect(links?.map((link) => [link.text, link.range])).toEqual([
    ["src/a.ts:42:7", { start: { x: 6, y: 2 }, end: { x: 18, y: 2 } }],
  ]);
});

test("a path wrapped over rows is one link, from any of them; wide characters take two cells", async () => {
  // 10 columns: "see src/lo" "ng/name.ts" ":42 b.ts".
  const { paths } = await printed("see src/long/name.ts:42 b.ts\r\nc.ts\r\n", 10);
  const range = { start: { x: 5, y: 1 }, end: { x: 3, y: 3 } };
  for (const y of [1, 2, 3]) {
    const links = await linksOn(paths, y);
    const texts = y === 3 ? ["src/long/name.ts:42", "b.ts"] : ["src/long/name.ts:42"];
    expect([y, links.map((link) => link.text)]).toEqual([y, texts]);
    expect(links[0]?.range).toEqual(range);
  }
  expect((await linksOn(paths, 4)).map((link) => link.range)).toEqual([
    { start: { x: 1, y: 4 }, end: { x: 4, y: 4 } },
  ]);
  // "字 " then a path whose wide character does not fit the row's last cell.
  const wide = await printed("字 /abcd/字é.ts 😀/字\r\n", 10, 6);
  let links: Links;
  wide.paths.provideLinks(1, (found) => {
    links = found;
  });
  expect(asked().texts).toEqual(["/abcd/字é.ts"]);
  answer([file("abcd/字é.ts")], 6);
  const [link] = links as unknown as [ILink];
  expect(link.range.start).toEqual({ x: 4, y: 1 });
  wide.paths.provideLinks(2, (found) => {
    links = found;
  });
  expect(asked().texts[0]).toBe("/abcd/字é.ts");
  answer(
    asked().texts.map((text) => file(text)),
    6,
  );
  expect(links?.map((l) => l.text)).toEqual(asked().texts);
});

test("a wide character at the row's end ends its link two cells on", async () => {
  const { paths } = await printed("a/字\r\n", 20);
  const [link] = (await linksOn(paths, 1)) as [ILink];
  expect(link.range).toEqual({ start: { x: 1, y: 1 }, end: { x: 4, y: 1 } });
  // One that does not fit in the last cell: that cell is not a space in the path.
  const { paths: wrapped } = await printed("ab/d字.ts\r\n", 5, 7);
  wrapped.provideLinks(2, () => {});
  expect(asked().texts).toEqual(["ab/d字.ts"]);
  // Nor is a real space at the row's end lost.
  const { paths: spaced } = await printed("ab/d ef/g\r\n", 5, 8);
  spaced.provideLinks(2, () => {});
  expect(asked().texts).toEqual(["ef/g"]);
});

test("a line of any length is read near the mouse only, at most 32 words of it", async () => {
  const { paths } = await printed(`${"a.ts ".repeat(100)}\r\n${"x/".repeat(1200)}\r\n`, 1000);
  paths.provideLinks(1, () => {});
  expect(asked().texts).toEqual(Array(32).fill("a.ts"));
  answer([]);
  const none = mock((_: Links) => {});
  paths.provideLinks(3, none);
  expect(none).toHaveBeenCalledWith(undefined);
});

/** `ms` later than the last answer. */
function after(ms: number) {
  const now = performance.now();
  clock = spyOn(performance, "now").mockReturnValue(now + ms);
}

test("one question at a time: only the row under the mouse now is asked next, a stale answer dropped", async () => {
  const { paths } = await printed("a.ts\r\nb.ts\r\nc.ts\r\nplain\r\n");
  const row = () => mock((_: Links) => {});
  const [a, b, c, plain] = [row(), row(), row(), row()];
  paths.provideLinks(1, a);
  paths.provideLinks(2, b);
  paths.provideLinks(3, c);
  expect(find).toHaveBeenCalledTimes(1);
  expect(asked().texts).toEqual(["a.ts"]);
  answer([file("a.ts")]);
  expect(find).toHaveBeenCalledTimes(2);
  expect(asked().texts).toEqual(["c.ts"]);
  // The mouse on a line with no path: the answer is nobody's, and nothing more is asked.
  paths.provideLinks(4, plain);
  answer([file("c.ts")]);
  expect(find).toHaveBeenCalledTimes(2);
  expect(plain).toHaveBeenCalledWith(undefined);
  for (const stale of [a, b, c]) expect(stale).not.toHaveBeenCalled();
  // The same row asked again, once drawn anew: only the last callback is called.
  const [first, again] = [row(), row()];
  after(2001);
  paths.provideLinks(1, first);
  paths.provideLinks(1, again);
  answer([file("a.ts")]);
  answer([file("a.ts")]);
  expect(first).not.toHaveBeenCalled();
  expect(again.mock.calls[0]?.[0]).toHaveLength(1);
});

test("a refused or unanswered question gives no links and holds nothing back", async () => {
  const { paths } = await printed("a.ts\r\nb.ts\r\n");
  find.mockRejectedValueOnce(new Error("not connected"));
  expect(await new Promise<Links>((found) => paths.provideLinks(1, found))).toBeUndefined();
  // No worktree: none either.
  const none = mock((_: Links) => {});
  paths.provideLinks(2, none);
  pathsAnswered({ channel: 5, query: asked().query, worktree: null, paths: [] });
  expect(none).toHaveBeenCalledWith(undefined);
  expect(find).toHaveBeenCalledTimes(2);
  const now = spyOn(performance, "now").mockReturnValue(1e9);
  paths.provideLinks(1, none);
  now.mockReturnValue(1e9 + 5000);
  paths.provideLinks(2, none);
  expect(find).toHaveBeenCalledTimes(3);
  now.mockReturnValue(1e9 + 5001);
  paths.provideLinks(2, none);
  now.mockRestore();
  expect(find).toHaveBeenCalledTimes(4);
  expect(asked().texts).toEqual(["b.ts"]);
});

test("a row printed over before the answer has no links", async () => {
  const { term, paths } = await printed("a.ts:4\r\n");
  const found = mock((_: Links) => {});
  paths.provideLinks(1, found);
  await new Promise<void>((done) => term.write("\x1b[1;1Hb.ts:4", done));
  answer([file("a.ts", 4)]);
  expect(found.mock.calls).toEqual([[undefined]]);
});

for (const [platform, held, other] of [
  ["macOS", { metaKey: true }, { ctrlKey: true }],
  ["elsewhere", { ctrlKey: true }, { metaKey: true }],
] as const) {
  test(`only a click with the command key opens the file, at its line (${platform})`, async () => {
    if (platform === "macOS") asMac();
    const { paths } = await printed("src/a.ts:42\r\nb.ts\r\n");
    const [link] = (await linksOn(paths, 1)) as [ILink];
    for (const plain of [
      {},
      other,
      { ...held, altKey: true },
      { ...held, shiftKey: true },
      { ...held, button: 2 },
    ]) {
      await click(link, plain);
      expect(useHive.getState().openFile).toBeNull();
    }
    await click(link, held);
    const s = useHive.getState();
    expect(hostView(s, null).openFile).toMatchObject({ worktree: "/r", path: "src/a.ts" });
    expect(s.gotoLine).toMatchObject({ worktree: "/r", path: "src/a.ts", line: 42 });
    expect(s.editing).toBe(true);
    // Without a line: where the file was.
    useHive.setState({ gotoLine: null });
    let bare: Links;
    paths.provideLinks(2, (found) => {
      bare = found;
    });
    answer([file("b.ts")]);
    await click((bare as unknown as [ILink])[0], held);
    expect(useHive.getState().openFile).toMatchObject({ path: "b.ts" });
    expect(useHive.getState().gotoLine).toBeNull();
  });
}

test("a link under the mouse is underlined, with a pointer, only while the command key is held", async () => {
  const { term, paths } = await printed("src/a.ts:42\r\n");
  const [link] = (await linksOn(paths, 1)) as [ILink];
  const hover = async (init: MouseEventInit = {}) => {
    // It reaches Hive's listener before xterm's, which hovers the link.
    const event = new MouseEvent("mousemove", init);
    window.dispatchEvent(event);
    (link.hover as Hover)(event, link.text);
    // As xterm does once `hover` returns.
    link.decorations = { underline: false, pointerCursor: false };
    await Promise.resolve();
  };
  const shown = () => {
    expect(link.decorations?.pointerCursor).toBe(link.decorations?.underline as boolean);
    return link.decorations?.underline;
  };
  const key = (type: string, init: KeyboardEventInit = {}) =>
    window.dispatchEvent(new KeyboardEvent(type, init));
  await hover();
  expect(shown()).toBe(false);
  key("keydown", { ctrlKey: true });
  expect(shown()).toBe(true);
  key("keyup");
  expect(shown()).toBe(false);
  window.dispatchEvent(new MouseEvent("mousemove", { ctrlKey: true }));
  expect(shown()).toBe(true);
  // Another window took the focus, and the key's release with it.
  window.dispatchEvent(new Event("blur"));
  expect(shown()).toBe(false);
  link.leave?.(new MouseEvent("mousemove"), link.text);
  key("keydown", { ctrlKey: true });
  expect(shown()).toBe(false);
  // Entered with the key held; left before it could show.
  await hover({ ctrlKey: true });
  expect(shown()).toBe(true);
  // The terminal closes under the mouse: nothing listens any more.
  term.dispose();
  key("keyup");
  expect(shown()).toBe(true);
});

/** `text` written over `term`'s first row. */
const over = (term: Terminal, text: string) =>
  new Promise<void>((done) => term.write(`\x1b[1;1H\x1b[2K${text}`, done));

test("a row printed over after its links were given opens nothing, nor is it underlined", async () => {
  const { term, paths } = await printed("src/a.ts:42 b.ts\r\n");
  const [link, other] = (await linksOn(paths, 1)) as [ILink, ILink];
  // The same text elsewhere on the row, another file, another line of it.
  for (const text of [" src/a.ts:42", "src/b.ts:42", "src/a.ts:43"]) {
    await over(term, text);
    await click(link, { ctrlKey: true });
    expect(useHive.getState().openFile).toBeNull();
    window.dispatchEvent(new KeyboardEvent("keydown", { ctrlKey: true }));
    (link.hover as Hover)(new MouseEvent("mousemove"), link.text);
    await Promise.resolve();
    expect(link.decorations).toEqual({ underline: false, pointerCursor: false });
    link.leave?.(new MouseEvent("mousemove"), link.text);
  }
  // As it was: the link's again, whatever else of the row changed.
  await over(term, "src/a.ts:42 c.ts");
  await click(other, { ctrlKey: true });
  expect(useHive.getState().openFile).toBeNull();
  await click(link, { ctrlKey: true });
  expect(useHive.getState().openFile).toMatchObject({ path: "src/a.ts" });
});

test("a row drawn anew under the mouse keeps its link and its underline, and asks once in a while", async () => {
  const { term, paths } = await printed("src/a.ts:42\r\n");
  let [link] = (await linksOn(paths, 1)) as [ILink];
  const hover = async () => {
    (link.hover as Hover)(new MouseEvent("mousemove"), link.text);
    await Promise.resolve();
  };
  await hover();
  window.dispatchEvent(new KeyboardEvent("keydown", { ctrlKey: true }));
  expect(link.decorations?.underline).toBe(true);
  after(2000 - 100);
  for (let i = 0; i < 50; i++) {
    await over(term, "src/a.ts:42");
    // As xterm's linkifier does once the row of the link hovered is drawn.
    link.leave?.(new MouseEvent("mousemove"), link.text);
    let again: Links;
    paths.provideLinks(1, (found) => {
      again = found;
    });
    [link] = again as unknown as [ILink];
    await hover();
    expect(link.decorations).toEqual({ underline: true, pointerCursor: true });
  }
  expect(find).toHaveBeenCalledTimes(1);
  // An answer is not kept for long: the file may be gone, the shell's folder another.
  after(2001);
  const later = mock((_: Links) => {});
  paths.provideLinks(1, later);
  expect(find).toHaveBeenCalledTimes(2);
  answer([null]);
  expect(later.mock.calls).toEqual([[undefined]]);
  // Other words are another question.
  await over(term, "src/b.ts:42");
  paths.provideLinks(1, later);
  expect(asked().texts).toEqual(["src/b.ts:42"]);
  // Output elsewhere asks nothing.
  await new Promise<void>((done) => term.write("\r\nc.ts:1\r\n".repeat(50), done));
  expect(find).toHaveBeenCalledTimes(3);
});

test("a drag that selected text inside a link opens nothing", async () => {
  const { term, paths } = await printed("src/a.ts:42\r\n");
  const [link] = (await linksOn(paths, 1)) as [ILink];
  const selected = spyOn(term, "hasSelection").mockReturnValue(true);
  await click(link, { ctrlKey: true });
  expect(useHive.getState().openFile).toBeNull();
  selected.mockReturnValue(false);
  await click(link, { ctrlKey: true });
  expect(useHive.getState().openFile).toMatchObject({ path: "src/a.ts" });
});

test("a closed terminal asks nothing and drops the answer on its way", async () => {
  const { paths } = await printed("a.ts\r\n");
  const found = mock((_: Links) => {});
  paths.provideLinks(1, found);
  const { query } = asked();
  paths.dispose();
  answer([file("a.ts")], 5, query);
  paths.answered({ channel: 5, query, worktree: "/r", paths: [file("a.ts")] });
  expect(found).not.toHaveBeenCalled();
  paths.provideLinks(1, found);
  expect(found).toHaveBeenCalledWith(undefined);
  expect(find).toHaveBeenCalledTimes(1);
});

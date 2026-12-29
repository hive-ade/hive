import {
  afterAll,
  afterEach,
  beforeEach,
  expect,
  mock,
  setSystemTime,
  spyOn,
  test,
} from "bun:test";
import { FitAddon } from "@xterm/addon-fit";
import type { ILink, ILinkProvider, Terminal } from "@xterm/xterm";
import { asMac } from "../test/mac";
import { notice } from "../test/notice";
import { detachAfterAll } from "../test/transport";
import LIGATURES from "./assets/fonts/ligatures.json";
import { Marks } from "./marks";
import type { AgentState } from "./protocol";
import { apply } from "./reduce";
import {
  DEFAULT_SETTINGS,
  type HiveState,
  initialState,
  setSystemAppearance,
  setWidth,
  useHive,
} from "./store";
import { shownTerminals } from "./tabs";
import { transport } from "./transport";
import { agentStatus } from "./transport/mock";
import { MOCK_SHARED_TERMINALS } from "./transport/mockShared";
import { HIVE_DARK, HIVE_LIGHT, mockThemes, ONE_DARK, ONE_LIGHT } from "./transport/mockThemes";

detachAfterAll();

// happy-dom has no WebGL: a fake addon records what the manager does with the renderer.
type XtermCore = {
  _renderService: { setRenderer(renderer: object): void };
  _createRenderer(): object;
};
let webglFails = false;
const addons: FakeWebgl[] = [];
class FakeWebgl {
  disposed = false;
  lose = () => {};
  onContextLoss(listener: () => void) {
    this.lose = listener;
    return { dispose() {} };
  }
  activate(term: Terminal) {
    if (webglFails) throw new Error("WebGL is not available");
    addons.push(this);
    // As the real addon does, it sets its own renderer: a DOM one stands in for WebGL's.
    const core = (term as unknown as { _core: XtermCore })._core;
    core._renderService.setRenderer(core._createRenderer());
  }
  dispose() {
    this.disposed = true;
  }
}
mock.module("@xterm/addon-webgl", () => ({ WebglAddon: FakeWebgl }));

// Only the manager's ResizeObserver exists in these tests; it is triggered by hand.
let observed: { fire: (target?: Element) => void; disconnected: boolean; on: Element[] } | null =
  null;
globalThis.ResizeObserver = class {
  constructor(callback: ResizeObserverCallback) {
    observed = {
      // The host's size changed, or `target`'s.
      fire: (target: Element = host) =>
        callback([{ target } as unknown as ResizeObserverEntry], this),
      disconnected: false,
      on: [],
    };
  }
  observe(el: Element) {
    observed?.on.push(el);
  }
  unobserve() {}
  disconnect() {
    if (observed) observed.disconnected = true;
  }
};

// happy-dom has no FontFaceSet: a fake one, for this file only, records which faces are
// loaded, finishes when `fontsGate` does and fails one.
const loadedFaces: string[] = [];
const loadedTexts = new Set<string>();
let fontsGate = Promise.resolve();
Object.defineProperty(document, "fonts", {
  configurable: true,
  value: {
    load: async (face: string, text: string) => {
      loadedFaces.push(face);
      loadedTexts.add(text);
      await fontsGate;
      if (face.startsWith("bold")) throw new Error("network error");
      return [];
    },
  },
});
afterAll(() => Reflect.deleteProperty(document, "fonts"));

const {
  ACK_BYTES,
  applyDriving,
  closedTerminal,
  closeTerminal,
  driveNote,
  drivesIt,
  dropFiles,
  followWatched,
  interceptKeys,
  ligatureRanges,
  mountTerminals,
  onExited,
  openTerminal,
  paneOf,
  showAsk,
  showTerminal,
  showTerminals,
  splitTerminal,
  terminal,
  terminalAction,
  terminalAt,
  textInset,
  watchTerminal,
  zoomTerminals,
} = await import("./terminals");
const { onMessage } = await import("./connect");

const written = (term: Terminal) =>
  new Promise<string>((resolve) =>
    term.write("", () => resolve(term.buffer.active.getLine(0)?.translateToString(true) ?? "")),
  );
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

let host: HTMLDivElement;
let unmount: () => void;
const opened: number[] = [];

beforeEach(async () => {
  useHive.setState(initialState, true);
  await transport.connect(apply);
  host = document.createElement("div");
  document.body.append(host);
  unmount = mountTerminals(host);
  await settle(); // the bundled fonts it loads
  webglFails = false;
  addons.length = 0;
});

afterEach(async () => {
  for (const id of opened.splice(0)) closeTerminal(id);
  unmount();
  host.remove();
  interceptKeys(() => false);
  zoomTerminals(0);
  // A test that failed before its own restore leaves no spy for the next.
  (transport.writeTerminal as { mockRestore?: () => void }).mockRestore?.();
  // The mock's answers to `connect` (welcome, projects) arrive on later ticks: let them land
  // now, then reset, so none leaks into the next test file.
  await new Promise((resolve) => setTimeout(resolve, 0));
  useHive.setState(initialState, true);
});

/** Terminal `id`'s pane laid out as `width` × `height`; happy-dom lays out nothing. */
function laidOut(id: number, width = 800, height = 600): HTMLElement {
  const pane = paneOf(id) as HTMLElement;
  pane.getBoundingClientRect = () => new DOMRect(16, 12, width, height);
  return pane;
}

async function open(cwd = "/w") {
  const id = await openTerminal(cwd);
  opened.push(id);
  return { id, term: terminal(id) as Terminal };
}

test("output written before the tab is shown is kept, and the tab opens shown", async () => {
  const openSpy = spyOn(transport, "openTerminal").mockImplementation(async (_c, _w, _h, out) => {
    out(new TextEncoder().encode("early"));
    return 99;
  });
  const { id, term } = await open("/repo/wt");
  expect(id).toBe(99);
  expect(openSpy.mock.calls[0].slice(0, 3)).toEqual(["/repo/wt", 80, 24]);
  openSpy.mockRestore();
  expect(await written(term)).toBe("early");
  expect(term.options.scrollback).toBe(5000);
  const s = useHive.getState();
  expect([s.tabs, s.activeTab, s.selection]).toEqual([
    [{ id: 99, cwd: "/repo/wt" }],
    99,
    "/repo/wt",
  ]);
});

test("output written to the screen is acknowledged in batches, hidden or not (9.19)", async () => {
  const ack = spyOn(transport, "ackTerminal");
  let out = (_bytes: Uint8Array) => {};
  const openSpy = spyOn(transport, "openTerminal").mockImplementation(async (_c, _w, _h, o) => {
    out = o;
    // Before the service answers: counted, acknowledged with the next batch.
    o(new Uint8Array(10));
    return 42;
  });
  const { id, term } = await open();
  openSpy.mockRestore();
  showTerminal(null);
  out(new Uint8Array(ACK_BYTES - 11));
  await written(term);
  expect(ack).not.toHaveBeenCalled();
  out(new Uint8Array(1));
  out(new Uint8Array(ACK_BYTES));
  await written(term);
  expect(ack.mock.calls).toEqual([
    [id, ACK_BYTES],
    [id, ACK_BYTES],
  ]);
  // Once the shell exited nothing is left to slow down.
  apply({ type: "terminal_exited", channel: id, code: 0 });
  out(new Uint8Array(ACK_BYTES));
  await written(term);
  expect(ack).toHaveBeenCalledTimes(2);
  ack.mockRestore();
});

test("the scrollback setting applies to new terminals", async () => {
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.terminal.scrollback = 42;
  useHive.setState({ settings });
  const { term } = await open();
  expect(term.options.scrollback).toBe(42);
});

test("new settings apply at once to open terminals, and the shown one refits", async () => {
  const { id, term } = await open();
  showTerminal(id);
  const hidden = (await open()).term;
  const fit = spyOn(FitAddon.prototype, "fit");
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.terminal = {
    font_family: "Fira Code",
    font_size: 20,
    scrollback: 1234,
    cursor_style: "bar",
    cursor_blink: true,
    copy_on_select: false,
    option_as_meta: "left",
    screen_reader: true,
    shell: "default",
  };
  apply({ type: "settings", settings });
  // The theme the service then sends (30.5): its colours and line height.
  const theme = (a: Partial<typeof settings.appearance>) =>
    apply(mockThemes().theme({ ...DEFAULT_SETTINGS.appearance, ...a }));
  theme({ theme: "one-light" });
  for (const t of [term, hidden]) {
    expect(t.options).toMatchObject({
      fontFamily: "Fira Code",
      fontSize: 20,
      lineHeight: 1.2,
      scrollback: 1234,
      cursorStyle: "bar",
      cursorBlink: true,
      screenReaderMode: true,
    });
    expect(t.options.theme?.background).toBe("#f0f0ee");
    expect(t.options.theme?.brightWhite).toBe(ONE_LIGHT.terminal.colors.brightWhite as string);
  }
  expect(fit).toHaveBeenCalledTimes(2);
  // Anything else changing in the store leaves them alone.
  useHive.setState({ notices: [{ id: 0, kind: "info", text: "x" }] });
  expect(fit).toHaveBeenCalledTimes(2);
  theme({ theme: "one-dark" });
  expect(term.options.theme?.background).toBe("#282c33");
  // System: the terminals follow the system's appearance as it changes (18.33), here between
  // a new install's Hive Dark and Hive Light (33.20).
  theme({ theme: "system" });
  setSystemAppearance("light");
  expect(term.options.theme?.background).toBe(HIVE_LIGHT.terminal.colors.background as string);
  setSystemAppearance("dark");
  expect(term.options.theme?.background).toBe(HIVE_DARK.terminal.colors.background as string);
  fit.mockRestore();
  // No terminal shown: nothing to refit. No font set: the theme's (Q4).
  showTerminal(null);
  apply({ type: "settings", settings: DEFAULT_SETTINGS });
  expect(hidden.options.fontSize).toBe(ONE_DARK.terminal.font_size);
  expect(hidden.options.fontFamily).toBe(ONE_DARK.terminal.font_family);
  // Unmounted, the settings no longer reach them.
  unmount();
  apply({ type: "settings", settings });
  expect(hidden.options.fontSize).toBe(13);
  unmount = mountTerminals(host);
});

test("copy on select copies the selection when the mouse button is released, only when set", async () => {
  const copy = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  const { id, term } = await open();
  showTerminal(id);
  term.write("hello");
  await written(term);
  const pane = term.element?.parentElement as HTMLElement;
  const release = (target: EventTarget = document.body) =>
    target.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
  const drag = (select: () => void, target?: EventTarget) => {
    pane.querySelector(".xterm")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    select();
    release(target);
  };
  drag(() => term.selectAll());
  expect(copy).not.toHaveBeenCalled();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.terminal.copy_on_select = true;
  apply({ type: "settings", settings });
  // A selection change alone (no mouse gesture) copies nothing.
  term.clearSelection();
  term.selectAll();
  expect(copy).not.toHaveBeenCalled();
  // Released outside the terminal too; a click that leaves nothing selected copies nothing.
  drag(() => term.select(0, 0, 4), window);
  expect(copy.mock.calls).toEqual([["hell"]]);
  drag(() => term.clearSelection());
  // Only the press that started in the terminal counts, once.
  release();
  term.selectAll();
  release();
  expect(copy).toHaveBeenCalledTimes(1);
  apply({ type: "settings", settings: DEFAULT_SETTINGS });
  copy.mockRestore();
});

test("an OSC 8 link opens outside the app, only when safe; never a browser dialog or window", async () => {
  const confirmSpy = spyOn(window, "confirm");
  const openSpy = spyOn(window, "open");
  const { id, term } = await open();
  showTerminal(id);
  term.write("\x1b]8;;https://example.com/x\x07web\x1b]8;;\x07");
  await written(term);
  // xterm's own OSC 8 provider, as a click on the link would reach it.
  type Link = { text: string; activate: (event: MouseEvent, text: string) => void };
  type Provider = { provideLinks: (y: number, found: (links?: Link[]) => void) => void };
  const core = (
    term as unknown as { _core: { _linkProviderService: { linkProviders: Provider[] } } }
  )._core;
  const links: Link[] = [];
  for (const provider of core._linkProviderService.linkProviders) {
    provider.provideLinks(1, (found) => links.push(...(found ?? [])));
  }
  expect(links.map((link) => link.text)).toEqual(["https://example.com/x"]);
  const [link] = links as [Link];
  // A link `safeUrl` refuses (xterm already drops non-http ones) opens nothing.
  link.activate(new MouseEvent("click"), "javascript:alert(1)");
  await settle();
  expect(notice()).toBeNull();
  // Outside Tauri `openLink` only says so.
  link.activate(new MouseEvent("click"), link.text);
  await settle();
  expect(notice()).toBe("Only the Hive app opens links: https://example.com/x");
  expect(confirmSpy).not.toHaveBeenCalled();
  expect(openSpy).not.toHaveBeenCalled();
  confirmSpy.mockRestore();
  openSpy.mockRestore();
});

test("a path a terminal printed opens its file on a click with the command key (36.19)", async () => {
  const { id, term } = await open();
  const find = spyOn(transport, "findPaths").mockResolvedValue();
  term.write("\x1b]8;;https://example.com/x\x07web\x1b]8;;\x07 src/a.ts:42\r\n");
  await written(term);
  const { linkProviders } = (
    term as unknown as { _core: { _linkProviderService: { linkProviders: ILinkProvider[] } } }
  )._core._linkProviderService;
  // xterm's OSC 8 provider is before it: its links win.
  expect(linkProviders).toHaveLength(2);
  const links: ILink[] = [];
  linkProviders[1]?.provideLinks(1, (found) => links.push(...(found ?? [])));
  expect(find.mock.calls).toEqual([[id, expect.any(Number), ["src/a.ts:42"]]]);
  const query = find.mock.calls[0]?.[1] as number;
  const paths = [{ path: "src/a.ts", line: 42 }];
  // As the service's answer comes (`connect.ts`).
  onMessage({ type: "terminal_paths", channel: id, query, worktree: "/w", paths });
  links[0]?.activate(new MouseEvent("mouseup", { ctrlKey: true }), "src/a.ts:42");
  await settle();
  expect(useHive.getState().openFile).toMatchObject({ worktree: "/w", path: "src/a.ts" });
  find.mockRestore();
});

test("no OSC 52 handler: what a terminal prints never writes the clipboard (spike §8)", async () => {
  // A teammate may drive a terminal (29.14): a clipboard handler (xterm's ClipboardAddon) would
  // let them write the owner's clipboard. Adding one must fail this test.
  const writeSpy = spyOn(navigator.clipboard, "writeText");
  const { term } = await open();
  // xterm's OSC parser, every handler registered on the terminal the app made: xterm's own
  // (OSC 8 links among them) and the prompt marks' 133, never 52.
  type Parser = { _handlers: Record<string, unknown[]> };
  const core = (
    term as unknown as { _core: { _inputHandler: { _parser: { _oscParser: Parser } } } }
  )._core;
  const handlers = core._inputHandler._parser._oscParser._handlers;
  const registered = Object.keys(handlers).filter((id) => (handlers[id]?.length ?? 0) > 0);
  expect(registered).toContain("8");
  expect(registered).toContain("133");
  expect(registered).not.toContain("52");
  term.write("\x1b]52;c;aGVsbG8=\x07");
  await written(term);
  expect(writeSpy).not.toHaveBeenCalled();
  writeSpy.mockRestore();
  // Nor is the addon a dependency.
  const { dependencies, devDependencies } = await import("../package.json");
  expect(Object.keys({ ...dependencies, ...devDependencies })).not.toContain(
    "@xterm/addon-clipboard",
  );
});

test("a refused open leaves no terminal and no tab", async () => {
  const openSpy = spyOn(transport, "openTerminal").mockRejectedValue(new Error("disconnected"));
  await expect(openTerminal("/w")).rejects.toThrow("disconnected");
  openSpy.mockRestore();
  expect(useHive.getState().tabs).toEqual([]);
});

test("input goes to the service until the shell exits; size changes resize the PTY", async () => {
  const write = spyOn(transport, "writeTerminal");
  const resize = spyOn(transport, "resizeTerminal");
  const { id, term } = await open();
  term.input("ls\r");
  expect(write).toHaveBeenLastCalledWith(id, "ls\r");
  term.resize(100, 30);
  expect(resize).toHaveBeenLastCalledWith(id, 100, 30);
  apply({ type: "terminal_exited", channel: id, code: 0 });
  term.input("more");
  expect(write).toHaveBeenCalledTimes(1);
  write.mockRestore();
  resize.mockRestore();
});

test("an exited terminal keeps its buffer and loses its cursor for good; an unknown one is ignored", async () => {
  const { id, term } = await open();
  const core = (term as unknown as { _core: { coreService: { isCursorHidden: boolean } } })._core;
  const hidden = async (bytes: string) => {
    term.write(bytes);
    await written(term);
    return core.coreService.isCursorHidden;
  };
  // Running, a program hides and shows its cursor as it likes.
  expect([await hidden("done\r\n\x1b[?25l"), await hidden("\x1b[?25h")]).toEqual([true, false]);
  // The service says it exited (the app's message handler: `exited.test.ts`).
  apply({ type: "terminal_exited", channel: id, code: 0 });
  onExited(id);
  await written(term);
  expect(core.coreService.isCursorHidden).toBe(true);
  // Output that lands after the exit cannot bring it back, alone or among other modes.
  // The other modes still apply: autowrap, off then on, alone and beside the cursor's.
  const wraps = () => term.modes.wraparoundMode;
  expect(await hidden("\x1b[?25h")).toBe(true);
  expect([await hidden("\x1b[?7l"), wraps()]).toEqual([true, false]);
  expect([await hidden("\x1b[?7;25h"), wraps()]).toEqual([true, true]);
  await hidden("\x1b[?7l");
  expect([await hidden("\x1b[?7h"), wraps()]).toEqual([true, true]);
  expect(term.buffer.active.getLine(0)?.translateToString(true)).toBe("done");
  expect(() => onExited(id + 1000)).not.toThrow();
});

test("the bundled fonts load when the terminals mount, and the rendered ones measure again", async () => {
  unmount();
  loadedFaces.length = 0;
  let release = () => {};
  fontsGate = new Promise((resolve) => {
    release = resolve;
  });
  unmount = mountTerminals(host);
  expect(loadedFaces).toEqual([
    '1em "Hive Mono"',
    'bold 1em "Hive Mono"',
    '1em "Symbols Nerd Font"',
    '1em "Twemoji"',
  ]);
  // A face loads only for a character its `unicode-range` has (styles.css): Twemoji has no letter.
  expect([...loadedTexts]).toEqual(["a🦀"]);
  // A new terminal does not wait for them.
  const { id, term } = await open();
  const hidden = (await open()).term;
  showTerminal(id);
  const family = term.options.fontFamily;
  const fit = spyOn(FitAddon.prototype, "fit");
  release();
  await settle();
  expect(fit).toHaveBeenCalledTimes(1);
  expect(term.options.fontFamily).toBe(family);
  expect(hidden.element).toBeUndefined();
  fit.mockRestore();
  fontsGate = Promise.resolve();
});

test("the font's ligature sequences are joined, longest first, and nothing else", () => {
  expect(ligatureRanges("a => b !== c")).toEqual([
    [2, 4],
    [7, 10],
  ]);
  expect(ligatureRanges("<!-- www ===")).toEqual([
    [0, 4],
    [5, 8],
    [9, 12],
  ]);
  expect(ligatureRanges("plain text = >")).toEqual([]);
  expect(ligatureRanges("")).toEqual([]);
});

test("indexing the sequences by first character joins exactly what a full scan joins", () => {
  // The scan before 9.23: every sequence tried at every character.
  const scan = (text: string) => {
    const ranges: [number, number][] = [];
    for (let i = 0; i < text.length; ) {
      const found = LIGATURES.find((sequence) => text.startsWith(sequence, i));
      if (found) ranges.push([i, i + found.length]);
      i += found ? found.length : 1;
    }
    return ranges;
  };
  const samples = LIGATURES.flatMap((s) => [s, `a ${s} b`, `${s}${s}`, `${s.slice(0, -1)}x`]);
  samples.push(LIGATURES.join(""), LIGATURES.join(" "), "é → 🙂 <=> ::: plain");
  for (const text of samples) expect([text, ligatureRanges(text)]).toEqual([text, scan(text)]);
  expect(ligatureRanges(LIGATURES.join(" ")).length).toBe(LIGATURES.length);
});

test("a terminal joins ligatures once it is opened, with the proposed API allowed", async () => {
  const { id, term } = await open();
  expect(term.options.allowProposedApi).toBe(true);
  const join = spyOn(term, "registerCharacterJoiner");
  showTerminal(id);
  showTerminal(null);
  showTerminal(id);
  expect(join).toHaveBeenCalledTimes(1);
  expect(join.mock.calls[0][0]).toBe(ligatureRanges);
});

test("only the shown terminal is rendered, with WebGL; hiding it frees the renderer", async () => {
  const one = await open();
  const two = await open();
  const pane = (t: Terminal) => t.element?.parentElement as HTMLElement;
  showTerminal(one.id);
  expect(pane(one.term).parentElement).toBe(host);
  expect(pane(one.term).hidden).toBe(false);
  // Never shown: not even opened, yet it keeps its output.
  expect(two.term.element).toBeUndefined();
  const [first] = addons;
  expect(first.disposed).toBe(false);

  showTerminal(two.id);
  expect(first.disposed).toBe(true);
  expect(pane(one.term).hidden).toBe(true);
  expect(pane(two.term).hidden).toBe(false);
  expect(addons).toHaveLength(2);

  showTerminal(null);
  expect(addons[1].disposed).toBe(true);
  expect(pane(two.term).hidden).toBe(true);
});

test("a hidden terminal takes output but renders nothing; shown again, it renders once, as it was (32.8g)", async () => {
  for (const fails of [false, true]) {
    webglFails = fails; // with WebGL, and on DOM alone
    const one = await open();
    const two = await open();
    const { term } = one;
    const rows = () => term.element?.querySelector(".xterm-rows");
    const drawn = () =>
      [...(rows()?.children ?? [])].map((row) => row.textContent?.trimEnd() ?? "");
    // What its buffer holds where it is scrolled to.
    const screen = () => {
      const { active } = term.buffer;
      const at = (i: number) => active.getLine(active.viewportY + i)?.translateToString(true);
      return Array.from({ length: term.rows }, (_, i) => at(i)?.trimEnd() ?? "");
    };
    const lines = Array.from({ length: 60 }, (_, i) => `line ${i}`);
    showTerminal(one.id);
    term.write(lines.slice(0, 40).join("\r\n"));
    await written(term);
    await frame();
    expect(drawn()).toEqual(screen());
    expect(drawn()).toContain("line 30");
    showTerminal(two.id);
    // Hidden: nothing of it is drawn any more, while its buffer and selection keep up.
    expect(rows()).toBeNull();
    term.write(`\r\n${lines.slice(40).join("\r\n")}`);
    await written(term);
    const top = term.buffer.active.length - term.rows;
    term.select(0, top, 4);
    await frame();
    await frame();
    expect(rows()).toBeNull();
    expect(term.buffer.active.viewportY).toBe(top);

    // Shown again: one render, of its last lines (scrolled with the output), its selection, at
    // its size. (happy-dom cannot scroll a terminal: a scroll kept is the e2e spec's.)
    let renders = 0;
    const counted = term.onRender(() => renders++);
    showTerminal(one.id);
    await frame();
    await frame();
    counted.dispose();
    expect(renders).toBe(1);
    expect(term.buffer.active.viewportY).toBe(top);
    expect(drawn()).toEqual(screen());
    expect(drawn()).toContain("line 50");
    expect(term.getSelection()).toBe(`line`);
    expect(term.element?.querySelector(".xterm-selection")?.children.length).toBeGreaterThan(0);
  }
});

test("a lost WebGL context falls back to the DOM renderer; no WebGL at all is fine too", async () => {
  const { id } = await open();
  showTerminal(id);
  const [addon] = addons;
  addon.lose();
  expect(addon.disposed).toBe(true);
  // Shown again later, it tries WebGL again.
  showTerminal(id);
  expect(addons).toHaveLength(2);
  addon.lose(); // a stale loss changes nothing
  expect(addons[1].disposed).toBe(false);

  webglFails = true;
  const other = await open();
  showTerminal(other.id);
  expect(other.term.element).toBeDefined();
  expect(addons).toHaveLength(2);
});

const frame = () => new Promise((done) => requestAnimationFrame(done));

test("a shown terminal gets WebGL back on the next frame after a loss, a few times in a row", async () => {
  const { id } = await open();
  showTerminal(id);
  for (const n of [1, 2, 3]) {
    addons[n - 1].lose();
    expect(addons[n - 1].disposed).toBe(true);
    expect(addons).toHaveLength(n);
    await frame();
    expect(addons).toHaveLength(n + 1);
    expect(addons[n].disposed).toBe(false);
  }
  // A fourth loss in a row: the GPU keeps losing it, so it stays on DOM.
  addons[3].lose();
  await frame();
  expect(addons).toHaveLength(4);
  // Shown again, it tries WebGL again with every retry.
  showTerminal(null);
  showTerminal(id);
  expect(addons).toHaveLength(5);
  // A renderer that lived a minute lost its context afresh (another sleep): the retries start over.
  setSystemTime(Date.now() + 60_000);
  try {
    for (const n of [5, 6, 7, 8]) {
      addons[n - 1].lose();
      await frame();
      expect(addons).toHaveLength(n + 1);
      setSystemTime(Date.now() + 60_000);
    }
  } finally {
    setSystemTime();
  }
});

test("a terminal hidden or closed before the next frame does not get WebGL back", async () => {
  const one = await open();
  const two = await open();
  showTerminal(one.id);
  addons[0].lose();
  showTerminal(two.id); // one is hidden before the frame
  await frame();
  expect(addons).toHaveLength(2);
  addons[1].lose();
  closeTerminal(two.id);
  opened.splice(opened.indexOf(two.id), 1);
  await frame();
  expect(addons).toHaveLength(2);
});

test("a terminal shown before the host mounts appears once it does", async () => {
  const { id, term } = await open();
  unmount();
  showTerminal(id);
  expect(term.element).toBeUndefined();
  unmount = mountTerminals(host);
  expect(term.element?.parentElement?.parentElement).toBe(host);
});

test("resizes of the host are debounced into one fit of the shown terminal", async () => {
  const fit = spyOn(FitAddon.prototype, "fit");
  const { id } = await open();
  showTerminal(id);
  fit.mockClear();
  observed?.fire();
  observed?.fire();
  await new Promise((resolve) => setTimeout(resolve, 80));
  expect(fit).toHaveBeenCalledTimes(1);
  // After unmount a pending fit is dropped and the observer is gone.
  observed?.fire();
  unmount();
  expect(observed?.disconnected).toBe(true);
  await new Promise((resolve) => setTimeout(resolve, 80));
  expect(fit).toHaveBeenCalledTimes(1);
  unmount = mountTerminals(host);
  fit.mockRestore();
});

test("a fit that changes its own screen's size causes no other one; other cells do (38.23)", async () => {
  const { id, term } = await open();
  const pane = laidOut(id);
  showTerminal(id);
  const screen = pane.querySelector(".xterm-screen") as HTMLElement;
  let text = 770;
  Object.defineProperty(screen, "offsetWidth", { get: () => text });
  type Core = { _renderService: { dimensions: { device: { cell: Record<string, number> } } } };
  const { cell } = (term as unknown as { _core: Core })._core._renderService.dimensions.device;
  const inset = () => pane.style.getPropertyValue("--text-inset");
  const wait = () => new Promise((resolve) => setTimeout(resolve, 80));
  const fit = spyOn(FitAddon.prototype, "fit");
  // Fitted, its screen has another size, its cells of the same device pixels: it is centred again
  // and never fitted again, which could undo that fit, and so on without end.
  text = 760;
  observed?.fire(screen);
  await wait();
  expect(fit).not.toHaveBeenCalled();
  expect(inset()).toBe("20px");
  // Cells of other pixels, by either side, or of a display of another density: one fit each.
  const density = spyOn(globalThis, "devicePixelRatio", "get");
  const others = [
    () => (cell.width = 15),
    () => (cell.height = 33),
    () => density.mockReturnValue(3),
  ];
  for (const [i, change] of others.entries()) {
    change();
    observed?.fire(screen);
    observed?.fire(screen);
    await wait();
    expect(fit).toHaveBeenCalledTimes(i + 1);
    observed?.fire(screen);
    await wait();
    expect(fit).toHaveBeenCalledTimes(i + 1);
  }
  // The host's own size, and a screen's right after it: fitted.
  observed?.fire();
  observed?.fire(screen);
  await wait();
  expect(fit).toHaveBeenCalledTimes(4);
  density.mockRestore();
  fit.mockRestore();
});

test("a fit during which the cells changed is made again, once (38.23)", async () => {
  const { id, term } = await open();
  const pane = laidOut(id);
  showTerminal(id);
  const screen = pane.querySelector(".xterm-screen") as HTMLElement;
  type Core = { _renderService: { dimensions: { device: { cell: Record<string, number> } } } };
  const { cell } = (term as unknown as { _core: Core })._core._renderService.dimensions.device;
  const wait = () => new Promise((resolve) => setTimeout(resolve, 80));
  // xterm measures its font again as it is resized: these columns were counted with the old cells.
  const fit = spyOn(FitAddon.prototype, "fit").mockImplementation(() => {
    cell.width = 21;
  });
  observed?.fire();
  await wait();
  expect(fit).toHaveBeenCalledTimes(1);
  for (let i = 0; i < 2; i++) {
    observed?.fire(screen);
    await wait();
    expect(fit).toHaveBeenCalledTimes(2);
  }
  fit.mockRestore();
});

test("a pane with no room for 3 columns and 2 rows leaves its terminal the size it had", async () => {
  const { id, term } = await open();
  laidOut(id);
  showTerminal(id);
  await written(term);
  const room = spyOn(FitAddon.prototype, "proposeDimensions");
  const fitted = async (cols: number, rows: number) => {
    room.mockReturnValue({ cols, rows });
    observed?.fire();
    await new Promise((resolve) => setTimeout(resolve, 80));
    return [term.cols, term.rows];
  };
  expect(await fitted(70, 20)).toEqual([70, 20]);
  expect(await fitted(2, 18)).toEqual([70, 20]);
  expect(await fitted(60, 1)).toEqual([70, 20]);
  // Room again: the size it asks for.
  expect(await fitted(3, 18)).toEqual([3, 18]);
  expect(await fitted(60, 2)).toEqual([60, 2]);
  room.mockRestore();
});

test("a text's room on the left is half of what is left, on a device pixel, never negative (38.23)", () => {
  expect(textInset({ left: 16, width: 800 }, 760, 1)).toBe(20);
  // To the nearest whole pixel of the page, or half of one on a denser display.
  expect(textInset({ left: 16, width: 800 }, 761, 1)).toBe(20);
  expect(textInset({ left: 16, width: 800 }, 761, 2)).toBe(19.5);
  // A split's right pane begins between two pixels: its text does not.
  expect(textInset({ left: 412.25, width: 300 }, 280, 1)).toBeCloseTo(9.75, 9);
  // Too narrow for two columns: the text begins where the pane does.
  expect(textInset({ left: 16, width: 10 }, 30, 2)).toBe(0);
});

test("a terminal's text is centred in its pane, and again as its cells change size (38.23)", async () => {
  const { id, term } = await open();
  const pane = laidOut(id);
  showTerminal(id);
  const screen = pane.querySelector(".xterm-screen") as HTMLElement;
  let text = 770;
  Object.defineProperty(screen, "offsetWidth", { get: () => text });
  showTerminal(id);
  const inset = () => pane.style.getPropertyValue("--text-inset");
  expect(inset()).toBe("15px");
  expect(term.element?.style.width).toBe("");
  // Its screen is followed, once for each host it is shown in.
  expect(observed?.on.filter((el) => el === screen)).toHaveLength(1);
  text = 780;
  observed?.fire();
  await new Promise((resolve) => setTimeout(resolve, 80));
  expect(inset()).toBe("10px");
  unmount();
  unmount = mountTerminals(host);
  expect(observed?.on).toEqual([host, screen]);
  // Hidden with its host, it has no size: it is as it was when it is shown again.
  laidOut(id, 0, 0);
  showTerminal(id);
  expect(inset()).toBe("10px");
});

function press(term: Terminal, key: string, init: KeyboardEventInit = {}, type = "keydown") {
  const event = new KeyboardEvent(type, {
    key,
    ctrlKey: true,
    shiftKey: true,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  term.textarea?.dispatchEvent(event);
  return event;
}

test("Ctrl+Shift+C copies the selection and Ctrl+Shift+V pastes, nothing reaches the shell", async () => {
  const write = spyOn(transport, "writeTerminal");
  const copy = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  const read = spyOn(navigator.clipboard, "readText").mockResolvedValue("pasted");
  const { id, term } = await open();
  showTerminal(id);
  await new Promise<void>((resolve) => term.write("hello world", resolve));

  // Nothing selected: nothing copied, and off macOS nothing typed either (18.2 is macOS' only).
  expect(press(term, "C").defaultPrevented).toBe(true);
  expect(copy).not.toHaveBeenCalled();
  expect(write).not.toHaveBeenCalled();
  term.select(0, 0, 5);
  expect(press(term, "C").defaultPrevented).toBe(true);
  expect(copy).toHaveBeenCalledWith("hello");
  press(term, "C", {}, "keyup");
  expect(copy).toHaveBeenCalledTimes(1);

  expect(press(term, "V").defaultPrevented).toBe(true);
  await settle();
  expect(read).toHaveBeenCalledTimes(1);
  expect(write.mock.calls).toEqual([[id, "pasted"]]);
  copy.mockRestore();
  read.mockRestore();
  write.mockRestore();
});

test("other keys go to the shell unless an app shortcut takes them first", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  press(term, "c", { shiftKey: false, keyCode: 67 }); // Ctrl+C
  expect(write).toHaveBeenLastCalledWith(id, "\x03");
  press(term, "C", { altKey: true, keyCode: 67 }); // not the copy chord
  expect(write).toHaveBeenCalledTimes(2);

  const seen: string[] = [];
  interceptKeys((event) => {
    seen.push(event.key);
    return event.key === "T";
  });
  press(term, "T", { keyCode: 84 });
  expect(seen).toEqual(["T"]);
  expect(write).toHaveBeenCalledTimes(2);
  write.mockRestore();
});

test("on macOS Cmd+C copies or interrupts and Cmd+V is WebKit's paste, and Ctrl+C and Ctrl+Shift+V reach the shell", async () => {
  asMac();
  const write = spyOn(transport, "writeTerminal");
  const copy = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  const read = spyOn(navigator.clipboard, "readText").mockResolvedValue("pasted");
  const { id, term } = await open();
  showTerminal(id);
  // The shell asked for bracketed paste.
  await new Promise<void>((resolve) => term.write("hello world\x1b[?2004h", resolve));
  term.select(0, 0, 5);
  const cmd = { ctrlKey: false, metaKey: true, shiftKey: false };

  expect(press(term, "c", cmd).defaultPrevented).toBe(true);
  expect(copy).toHaveBeenCalledWith("hello");
  expect(write).not.toHaveBeenCalled(); // a selection: copied, never interrupted
  // Cmd+V: not read from script (WebKit's "Paste" bubble), not typed; the native paste event
  // that follows reaches the shell, bracketed.
  expect(press(term, "v", cmd).defaultPrevented).toBe(false);
  await settle();
  expect(read).not.toHaveBeenCalled();
  expect(write).not.toHaveBeenCalled();
  const paste = new Event("paste", { bubbles: true, cancelable: true });
  const data = new DataTransfer();
  data.setData("text/plain", "pasted");
  Object.defineProperty(paste, "clipboardData", { value: data });
  term.textarea?.dispatchEvent(paste);
  expect(write.mock.calls).toEqual([[id, "\x1b[200~pasted\x1b[201~"]]);

  press(term, "c", { shiftKey: false, keyCode: 67 }); // Ctrl+C
  expect(write).toHaveBeenLastCalledWith(id, "\x03");
  expect(press(term, "V", { keyCode: 86 }).defaultPrevented).toBe(false); // Ctrl+Shift+V
  press(term, "C", { ...cmd, shiftKey: true }); // Cmd+Shift+C: not the copy chord
  expect(copy).toHaveBeenCalledTimes(1);
  expect(read).not.toHaveBeenCalled();

  // 18.2: Cmd+C with nothing selected interrupts as Ctrl+C does, and copies nothing.
  term.clearSelection();
  write.mockClear();
  expect(press(term, "c", cmd).defaultPrevented).toBe(true);
  press(term, "c", cmd, "keyup");
  expect(write.mock.calls).toEqual([[id, "\x03"]]);
  expect(copy).toHaveBeenCalledTimes(1);
  copy.mockRestore();
  read.mockRestore();
  write.mockRestore();
});

/**
 * WebKit's paste event on `term`'s textarea for a clipboard holding `text` and, with `file`, a
 * file as WebKit shows one (type `Files`: its name only).
 */
function pasteEvent(term: Terminal, text: string, file?: string): Event {
  const event = new Event("paste", { bubbles: true, cancelable: true });
  const data = new DataTransfer();
  if (text) data.setData("text/plain", text);
  if (file) data.items.add(new File([], file, { type: "image/png" }));
  Object.defineProperty(event, "clipboardData", { value: data });
  term.textarea?.dispatchEvent(event);
  return event;
}

test("on macOS ⌘V pastes each kind of clipboard: text, files copied in Finder, an image (18.3)", async () => {
  asMac();
  const write = spyOn(transport, "writeTerminal");
  const files = spyOn(transport, "pastedFiles").mockResolvedValue("");
  const { id, term } = await open();
  showTerminal(id);
  // Claude Code (or the shell) asked for bracketed paste.
  await new Promise<void>((resolve) => term.write("\x1b[?2004h", resolve));
  const pasted = async () => {
    await settle();
    const calls = write.mock.calls.map(([to, data]) => [to, data]);
    write.mockClear();
    return calls;
  };

  // Text, several lines (rich text reaches the page as its plain text): pasted by xterm,
  // bracketed, lines ended by CR; WebKit's insertion into the textarea is cancelled.
  const text = pasteEvent(term, "one\ntwo\r\nthree");
  expect(text.defaultPrevented).toBe(true);
  expect(await pasted()).toEqual([[id, "\x1b[200~one\rtwo\rthree\x1b[201~"]]);
  expect(files).not.toHaveBeenCalled();
  expect(term.textarea?.value).toBe("");

  // Files copied in Finder: their paths from the app side, once, bracketed, no Enter.
  files.mockResolvedValueOnce("/Users/me/My\\ Shots/a.png /tmp/b ");
  expect(pasteEvent(term, "", "a.png").defaultPrevented).toBe(true);
  expect(await pasted()).toEqual([[id, "\x1b[200~/Users/me/My\\ Shots/a.png /tmp/b \x1b[201~"]]);
  expect(files).toHaveBeenCalledTimes(1);

  // An image (a screenshot sent to the clipboard): no files, no text, so an empty paste, which
  // Claude Code answers by reading the clipboard's image itself.
  pasteEvent(term, "", "image.png");
  expect(await pasted()).toEqual([[id, "\x1b[200~\x1b[201~"]]);
  // An app that cannot read the clipboard: the event's text.
  files.mockRejectedValueOnce("no clipboard");
  pasteEvent(term, "a.png", "a.png");
  expect(await pasted()).toEqual([[id, "\x1b[200~a.png\x1b[201~"]]);
  expect(files).toHaveBeenCalledTimes(3);
  files.mockRestore();
  write.mockRestore();
});

test("off macOS a paste is xterm's alone, files never asked for", async () => {
  const write = spyOn(transport, "writeTerminal");
  const files = spyOn(transport, "pastedFiles").mockResolvedValue("/tmp/b ");
  const { id, term } = await open();
  showTerminal(id);
  expect(pasteEvent(term, "a.png", "a.png").defaultPrevented).toBe(true);
  await settle();
  expect(write.mock.calls).toEqual([[id, "a.png"]]);
  expect(files).not.toHaveBeenCalled();
  files.mockRestore();
  write.mockRestore();
});

test("on macOS the terminal menu's Paste pastes copied files' paths too, else the text", async () => {
  asMac();
  const write = spyOn(transport, "writeTerminal");
  const read = spyOn(navigator.clipboard, "readText").mockResolvedValue("a.png");
  const files = spyOn(transport, "pastedFiles").mockResolvedValue("/tmp/a.png ");
  const { id } = await open();
  showTerminal(id);
  terminalAction(id, "paste");
  await settle();
  expect(write.mock.calls).toEqual([[id, "/tmp/a.png "]]);
  files.mockResolvedValue("");
  terminalAction(id, "paste");
  await settle();
  expect(write.mock.calls.at(-1)).toEqual([id, "a.png"]);
  files.mockRestore();
  read.mockRestore();
  write.mockRestore();
});

test("on macOS ⌘← ⌘→ ⌘⌫ send line start, end and kill to the shell, ⌘K clears; nothing else does", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  const clear = spyOn(Marks.prototype, "clear");
  const cmd = { ctrlKey: false, metaKey: true, shiftKey: false };
  const sent = () => write.mock.calls.map(([, data]) => data);
  // Not on macOS: Cmd is no command key there, and Ctrl+← is the shell's own.
  press(term, "ArrowLeft", cmd);
  press(term, "k", cmd);
  press(term, "ArrowLeft", { shiftKey: false });
  expect(sent()).not.toContain("\x01");
  expect(clear).not.toHaveBeenCalled();
  write.mockClear();

  asMac();
  expect(press(term, "ArrowLeft", cmd).defaultPrevented).toBe(true);
  press(term, "ArrowRight", cmd);
  press(term, "Backspace", cmd);
  expect(sent()).toEqual(["\x01", "\x05", "\x15"]);
  expect(press(term, "k", cmd).defaultPrevented).toBe(true);
  expect(clear).toHaveBeenCalledTimes(1);
  expect(sent()).toHaveLength(3);
  // With Shift or Option, on key up, or with Ctrl (the shell's): not these keys.
  press(term, "ArrowLeft", { ...cmd, shiftKey: true });
  press(term, "ArrowLeft", { ...cmd, altKey: true });
  press(term, "ArrowLeft", cmd, "keyup");
  press(term, "K", { ...cmd, shiftKey: true });
  press(term, "k", { shiftKey: false, keyCode: 75 }); // Ctrl+K: the shell's kill-line
  expect(sent().filter((d) => ["\x01", "\x05", "\x15"].includes(d))).toHaveLength(3);
  expect(sent()).toContain("\x0b");
  expect(clear).toHaveBeenCalledTimes(1);
  // Cmd + another key is not one of them either.
  press(term, "Home", cmd);
  expect(clear).toHaveBeenCalledTimes(1);
  clear.mockRestore();
  write.mockRestore();
});

test("on macOS Fn + an arrow scrolls the scrollback; in the alternate screen it is the program's", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  const scrolls = {
    pages: spyOn(term, "scrollPages"),
    top: spyOn(term, "scrollToTop"),
    bottom: spyOn(term, "scrollToBottom"),
  };
  const none = { ctrlKey: false, shiftKey: false };
  const sent = () => write.mock.calls.map(([, data]) => data);
  // Not on macOS: PageUp is the shell's.
  press(term, "PageUp", { ...none, keyCode: 33 });
  expect(sent()).toEqual(["\x1b[5~"]);
  expect(scrolls.pages).not.toHaveBeenCalled();
  write.mockClear();

  asMac();
  expect(press(term, "PageUp", none).defaultPrevented).toBe(true);
  press(term, "PageDown", none);
  expect(scrolls.pages.mock.calls).toEqual([[-1], [1]]);
  press(term, "Home", none);
  expect(scrolls.top).toHaveBeenCalledTimes(1);
  press(term, "End", none);
  expect(scrolls.bottom).toHaveBeenCalledTimes(1);
  expect(sent()).toEqual([]);
  // With a modifier, on key up, or another key: not these.
  for (const modifier of ["ctrlKey", "metaKey", "altKey", "shiftKey"])
    press(term, "Home", { ...none, [modifier]: true });
  press(term, "Home", none, "keyup");
  press(term, "ArrowUp", none);
  expect(scrolls.top).toHaveBeenCalledTimes(1);
  // In the alternate screen (vim, less): the program gets the key.
  await new Promise<void>((resolve) => term.write("\x1b[?1049h", resolve));
  write.mockClear();
  press(term, "PageUp", { ...none, keyCode: 33 });
  expect(sent()).toEqual(["\x1b[5~"]);
  expect(scrolls.pages).toHaveBeenCalledTimes(2);
  for (const spy of Object.values(scrolls)) spy.mockRestore();
  write.mockRestore();
});

test("on macOS a pinch on the terminals zooms their font a step per event; not elsewhere", async () => {
  const { id, term } = await open();
  showTerminal(id);
  const size = () => term.options.fontSize;
  const wheel = (deltaY: number, ctrlKey = true) => {
    const event = new WheelEvent("wheel", { deltaY, bubbles: true, cancelable: true });
    // happy-dom's WheelEvent drops the modifiers it is given.
    Object.defineProperty(event, "ctrlKey", { value: ctrlKey });
    term.element?.dispatchEvent(event);
    return event;
  };
  const gesture = (type: string, scale: number) => {
    const event = Object.assign(new Event(type, { bubbles: true, cancelable: true }), { scale });
    term.element?.dispatchEvent(event);
    return event;
  };
  expect(wheel(-20).defaultPrevented).toBe(false);
  expect(gesture("gesturechange", 2).defaultPrevented).toBe(false);
  expect(size()).toBe(13);

  asMac();
  // A plain wheel scrolls, as ever.
  expect(wheel(-20, false).defaultPrevented).toBe(false);
  expect(size()).toBe(13);
  // Chromium: a Ctrl+wheel, out (negative) bigger; small moves add up, one step at most.
  expect(wheel(-4).defaultPrevented).toBe(true);
  expect(size()).toBe(13);
  wheel(-6);
  expect(size()).toBe(14);
  wheel(-500);
  expect(size()).toBe(15);
  wheel(9);
  expect(size()).toBe(15);
  wheel(1);
  expect(size()).toBe(14);
  // WebKit: gesture events, by their scale since the gesture started.
  expect(gesture("gesturestart", 1).defaultPrevented).toBe(true);
  gesture("gesturechange", 1.05);
  expect(size()).toBe(14);
  gesture("gesturechange", 1.1);
  expect(size()).toBe(15);
  gesture("gesturechange", 1.15);
  expect(size()).toBe(15);
  gesture("gesturechange", 4);
  expect(size()).toBe(16);
  gesture("gesturestart", 1);
  gesture("gesturechange", 0.95);
  expect(size()).toBe(16);
  gesture("gesturechange", 0.9);
  expect(size()).toBe(15);
  // No scale (an odd event): nothing.
  gesture("gesturestart", 1);
  term.element?.dispatchEvent(new Event("gesturechange", { bubbles: true }));
  expect(size()).toBe(15);
  // Unmounted: the host listens no more.
  unmount();
  wheel(-20);
  expect(size()).toBe(15);
  unmount = mountTerminals(host);
});

test("the terminal menu finds the right-clicked terminal and whether it has a selection", async () => {
  const { id, term } = await open();
  const other = await open();
  showTerminals([id, other.id], id);
  await new Promise<void>((resolve) => term.write("hello world", resolve));
  const inside = term.element?.querySelector(".xterm-screen") as Element;
  expect(terminalAt(inside)).toEqual({ id, selection: false });
  term.select(0, 0, 5);
  expect(terminalAt(inside)).toEqual({ id, selection: true });
  expect(terminalAt(other.term.textarea as Element)).toEqual({ id: other.id, selection: false });
  // Outside every pane, the host itself, or no element at all.
  expect(terminalAt(host)).toBeNull();
  expect(terminalAt(document.body)).toBeNull();
  expect(terminalAt(null)).toBeNull();
  expect(terminalAt(window)).toBeNull();
  // A pane whose terminal was closed.
  const pane = inside.closest(".terminal-pane") as HTMLElement;
  closeTerminal(id);
  closedTerminal({ type: "terminal_held", channel: id, held: false });
  expect(terminalAt(pane)).toBeNull();
});

test("the terminal menu copies, pastes (bracketed when asked) and clears, then focuses the terminal", async () => {
  const write = spyOn(transport, "writeTerminal");
  const copy = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  const read = spyOn(navigator.clipboard, "readText").mockResolvedValue("pasted");
  const { id, term } = await open();
  const other = await open();
  showTerminals([id, other.id], other.id);
  const clear = spyOn(Marks.prototype, "clear");
  const focus = spyOn(term, "focus");
  await new Promise<void>((resolve) => term.write("hello world\x1b[?2004h", resolve));

  terminalAction(id, "copy"); // nothing selected: nothing copied
  expect(copy).not.toHaveBeenCalled();
  term.select(0, 0, 5);
  terminalAction(id, "copy");
  expect(copy.mock.calls).toEqual([["hello"]]);
  expect(focus).toHaveBeenCalledTimes(2);

  terminalAction(id, "paste");
  await settle();
  expect(write.mock.calls).toEqual([[id, "\x1b[200~pasted\x1b[201~"]]);
  // Refused (WebKit's "Paste" bubble dismissed): nothing pasted, no unhandled rejection.
  read.mockRejectedValueOnce(new DOMException("Not allowed", "NotAllowedError"));
  terminalAction(id, "paste");
  await settle();
  expect(read).toHaveBeenCalledTimes(2);
  expect(write).toHaveBeenCalledTimes(1);

  expect(clear).not.toHaveBeenCalled();
  terminalAction(id, "clear");
  expect(clear).toHaveBeenCalledTimes(1);
  expect(focus).toHaveBeenCalledTimes(5);
  // Only that terminal; an unknown one is ignored.
  expect(write.mock.calls.every(([to]) => to === id)).toBe(true);
  terminalAction(999, "clear");
  expect(focus).toHaveBeenCalledTimes(5);
  expect(clear).toHaveBeenCalledTimes(1);
  clear.mockRestore();
  copy.mockRestore();
  read.mockRestore();
});

test("files dropped on a pane are typed into that terminal, bracketed when asked, never with Enter", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  const other = await open();
  showTerminals([id, other.id], id);
  const focus = spyOn(other.term, "focus");
  // The second terminal's program (Claude Code, a shell) asked for bracketed paste.
  await new Promise<void>((resolve) => other.term.write("\x1b[?2004h", resolve));
  const inside = (term: Terminal) => term.element?.querySelector(".xterm-screen") as Element;
  // What is at each point of the window: each pane, the host around them, nothing.
  const points: Record<string, Element | null> = {
    "10,10": inside(term),
    "500,10": inside(other.term),
    "1,1": host,
    "2,2": document.body,
    "3,3": null,
  };
  const at = spyOn(document, "elementFromPoint").mockImplementation(
    (x, y) => points[`${x},${y}`] ?? null,
  );
  const text = "/Users/me/My\\ Shots/a.png /tmp/b ";
  await settle();
  write.mockClear();

  expect(dropFiles(text, 10, 10)).toBe(true);
  expect(write.mock.calls).toEqual([[id, text]]);
  expect(dropFiles(text, 500, 10)).toBe(true);
  expect(write.mock.calls.at(-1)).toEqual([other.id, `\x1b[200~${text}\x1b[201~`]);
  expect(focus).toHaveBeenCalledTimes(1);
  // Outside every pane: ignored.
  for (const [x, y] of [
    [1, 1],
    [2, 2],
    [3, 3],
  ] as const) {
    expect(dropFiles(text, x, y)).toBe(false);
  }
  expect(write).toHaveBeenCalledTimes(2);
  // A text with a control character is refused: it would act as keys (end the bracketed
  // paste, erase the line, press Enter). Non-ASCII past the C1 range is typed.
  for (const hostile of [
    "/tmp/a\x1b[201~\x15touch ~/PWNED\n ",
    "/tmp/a\nb ",
    "/tmp/a\rb ",
    "/tmp/a\x15b ",
    "/tmp/a\x00 ",
    "/tmp/a\x1f ",
    "/tmp/a\x7f ",
    "/tmp/\x9b201~ ",
    "/tmp/a\x85 ",
  ]) {
    expect(dropFiles(hostile, 500, 10)).toBe(false);
  }
  expect(write).toHaveBeenCalledTimes(2);
  expect(dropFiles("/tmp/\xa0é ", 500, 10)).toBe(true);
  expect(write.mock.calls.at(-1)).toEqual([other.id, "\x1b[200~/tmp/\xa0é \x1b[201~"]);
  at.mockRestore();
  write.mockRestore();
});

test("on macOS ⌘↑ and ⌘↓ jump to the shell's previous and next prompt, never typed", async () => {
  // The jumps themselves are `marks.test.ts`'s: happy-dom does not scroll an opened xterm.
  const jump = spyOn(Marks.prototype, "jump");
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  const cmd = { ctrlKey: false, metaKey: true, shiftKey: false };
  // Not on macOS: no jump.
  press(term, "ArrowUp", cmd);
  expect(jump).not.toHaveBeenCalled();
  write.mockClear();
  asMac();
  expect(press(term, "ArrowUp", cmd).defaultPrevented).toBe(true);
  expect(press(term, "ArrowDown", cmd).defaultPrevented).toBe(true);
  expect(jump.mock.calls).toEqual([[-1], [1]]);
  // With Shift (a selection key) it is not a jump.
  press(term, "ArrowUp", { ...cmd, shiftKey: true });
  expect(jump).toHaveBeenCalledTimes(2);
  expect(write).not.toHaveBeenCalled();
  jump.mockRestore();
  write.mockRestore();
});

test("Option-click selects in a program that takes the mouse; xterm's Option is never Meta", async () => {
  const { term } = await open();
  expect(term.options.macOptionClickForcesSelection).toBe(true);
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.terminal.option_as_meta = "both";
  apply({ type: "settings", settings });
  expect(term.options.macOptionIsMeta).toBe(false);
  expect((await open()).term.options.macOptionIsMeta).toBe(false);
});

test("on macOS the Option keys the setting makes Meta send Esc + the key, the others type (D20.1)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  const sent = () => write.mock.calls.map(([, data]) => data);
  const side = (option_as_meta: typeof DEFAULT_SETTINGS.terminal.option_as_meta) => {
    const settings = structuredClone(DEFAULT_SETTINGS);
    settings.terminal.option_as_meta = option_as_meta;
    apply({ type: "settings", settings });
  };
  const alt = { ctrlKey: false, shiftKey: false, altKey: true };
  const hold = (code: string, type = "keydown") => press(term, "Alt", { ...alt, code }, type);
  const key = (code: string, key: string, init: KeyboardEventInit = {}) =>
    press(term, key, { ...alt, code, ...init });
  asMac();
  side("left");
  hold("AltLeft");
  expect(key("KeyP", "π").defaultPrevented).toBe(true);
  key("KeyP", "∏", { shiftKey: true });
  key("Digit1", "¡");
  key("Digit1", "⁄", { shiftKey: true });
  key("Space", " ");
  expect(sent()).toEqual(["\x1bp", "\x1bP", "\x1b1", "\x1b!", "\x1b "]);
  // Not a key Meta knows, with Cmd or Ctrl, or on key up: xterm's.
  expect(key("ArrowLeft", "ArrowLeft").defaultPrevented).toBe(false);
  expect(key("KeyP", "π", { metaKey: true }).defaultPrevented).toBe(false);
  expect(key("KeyP", "π", { ctrlKey: true }).defaultPrevented).toBe(false);
  expect(press(term, "π", { ...alt, code: "KeyP" }, "keyup").defaultPrevented).toBe(false);
  hold("AltLeft", "keyup");
  write.mockClear();
  // The right Option types: ⌥C reaches xterm.
  hold("AltRight");
  expect(key("KeyC", "ç").defaultPrevented).toBe(false);
  side("right");
  key("KeyC", "ç");
  expect(sent()).toEqual(["\x1bc"]);
  // Losing focus forgets the held keys.
  term.textarea?.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
  expect(key("KeyC", "ç").defaultPrevented).toBe(false);
  side("both");
  key("KeyB", "∫");
  side("off");
  hold("AltLeft");
  expect(key("KeyF", "ƒ").defaultPrevented).toBe(false);
  expect(sent()).toEqual(["\x1bc", "\x1bb"]);
  // Not on macOS.
  Object.defineProperty(navigator, "userAgent", { value: "Linux", configurable: true });
  side("both");
  expect(key("KeyB", "∫").defaultPrevented).toBe(false);
  hold("AltLeft", "keyup");
  write.mockRestore();
});

/**
 * A dead key (`code`: its key code) then `next` on macOS' WebKit, as a WKWebView sends them with
 * a Brazilian layout (traced in one, 29.7), each native event in its own task: the accent's
 * composition, committed before the keydown of the next key. That keydown is the composing one
 * (229) when the two combine (´a → á); else it is the dead key's own code with both characters
 * as its key ("'t"), and the next key's text comes as its keypress and input, unless taken.
 * `then` runs right after that keydown, in its task (a next key typed before xterm sends the
 * accent).
 */
async function deadKey(
  term: Terminal,
  accent: string,
  code: number,
  next: string,
  combined = "",
  then = () => {},
) {
  const area = term.textarea as HTMLTextAreaElement;
  // happy-dom keeps neither a composition's nor an input's data: set on each event.
  const send = (event: Event, data: string | null) => {
    Object.defineProperty(event, "data", { value: data });
    area.dispatchEvent(event);
  };
  const composition = (type: string, data: string) =>
    send(new CompositionEvent(type, { bubbles: true }), data);
  const input = (inputType: string, data: string | null) =>
    send(new InputEvent("input", { inputType, bubbles: true, composed: true }), data);
  const key = (type: string, key: string, keyCode: number, extra: object = {}) => {
    const event = new KeyboardEvent(type, { key, bubbles: true, cancelable: true });
    for (const [name, value] of Object.entries({ keyCode, which: keyCode, ...extra })) {
      Object.defineProperty(event, name, { value });
    }
    area.dispatchEvent(event);
    return event;
  };
  const before = area.value;
  composition("compositionstart", "");
  composition("compositionupdate", accent);
  area.value = before + accent;
  input("insertCompositionText", accent);
  key("keydown", "Dead", 229, { isComposing: true });
  await settle();
  key("keyup", accent, code, { isComposing: true });
  await settle();
  area.value = before;
  input("deleteCompositionText", null);
  area.value = before + (combined || accent);
  input("insertFromComposition", combined || accent);
  composition("compositionend", combined || accent);
  if (combined) key("keydown", combined, 229);
  else if (!key("keydown", accent + next, code).defaultPrevented) {
    const charCode = accent.charCodeAt(0);
    if (!key("keypress", accent + next, charCode, { charCode }).defaultPrevented) {
      area.value += next;
      input("insertText", next);
    }
  }
  then();
  await settle();
  key("keyup", next, next.toUpperCase().charCodeAt(0));
  await settle();
}

test("a dead key then a key it does not combine with types each once, on macOS (29.7)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data);
  // ´ then t: the apostrophe of "don't", as macOS types it, the t right after the accent xterm
  // sends; " then x, ~ then /.
  await deadKey(term, "'", 222, "t");
  expect(sent()).toEqual(["'t"]);
  await deadKey(term, '"', 222, "x");
  await deadKey(term, "˜", 192, "/");
  // The dead ~ itself types ~ (29.22).
  expect(sent().join("")).toBe(`'t"x~/`);
  // ´ then a combine: á, once.
  await deadKey(term, "'", 222, "a", "á");
  expect(sent().join("")).toBe(`'t"x~/á`);
  write.mockClear();
  // A next key typed before xterm sent the accent comes after the taken one: never "'ht".
  const h = () => press(term, "h", { ctrlKey: false, shiftKey: false, keyCode: 72 });
  await deadKey(term, "'", 222, "t", "", h);
  expect(sent().join("")).toBe("'th");
  write.mockRestore();
});

test("only a dead key's shape is taken: a letter's commit, a composing key, off macOS are xterm's (29.7)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data);
  const area = term.textarea as HTMLTextAreaElement;
  const commit = async (text: string) => {
    for (const type of ["compositionstart", "compositionend"]) {
      const event = new CompositionEvent(type, { bubbles: true });
      Object.defineProperty(event, "data", { value: type === "compositionend" ? text : "" });
      if (type === "compositionend") area.value += text;
      area.dispatchEvent(event);
    }
    await settle();
  };
  const none = { ctrlKey: false, shiftKey: false };
  // An IME or press-and-hold commits a letter: Shift and Enter after it stay xterm's.
  await commit("S");
  expect(press(term, "Shift", { ...none, keyCode: 16 }).defaultPrevented).toBe(false);
  await commit("E");
  press(term, "Enter", { ...none, keyCode: 13 });
  expect(sent()).toEqual(["S", "E", "\r"]);
  write.mockClear();
  // A composing keydown that starts with the accent, or one with Cmd: never taken.
  await commit("'");
  expect(press(term, "'t", { ...none, keyCode: 229 }).defaultPrevented).toBe(false);
  await commit("'");
  expect(press(term, "'t", { ...none, metaKey: true, keyCode: 222 }).defaultPrevented).toBe(false);
  expect(sent()).not.toContain("t");
  // A letter's commit (ã, press-and-hold's or an IME's) then a key starting with it: xterm's.
  await commit("ã");
  expect(press(term, "ãx", { ...none, keyCode: 222 }).defaultPrevented).toBe(false);
  write.mockClear();
  // Off macOS xterm keeps its own handling: this records xterm's own loss of the t there (the
  // traced shape is macOS WebKit's), not what Hive wants.
  Object.defineProperty(navigator, "userAgent", { value: "Linux", configurable: true });
  await deadKey(term, "'", 222, "t");
  expect(sent()).not.toContain("t");
  write.mockRestore();
});

test("a key taken after an accent is never lost or reordered, however fast the next keys come (29.7)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data);
  const area = term.textarea as HTMLTextAreaElement;
  const composition = (type: string, data: string) => {
    const event = new CompositionEvent(type, { bubbles: true });
    Object.defineProperty(event, "data", { value: data });
    area.dispatchEvent(event);
  };
  const key = (key: string, keyCode: number) => {
    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
    Object.defineProperty(event, "keyCode", { value: keyCode });
    area.dispatchEvent(event);
    return event;
  };
  // A dead key's composition committed as `text`, in one task, as WebKit sends it fast.
  const accent = (text: string) => {
    key("Dead", 229);
    composition("compositionstart", "");
    composition("compositionupdate", "'");
    area.value += text;
    composition("compositionend", text);
  };
  // ´ t ´ a and ´ t ´ x before xterm sends the first accent: it sends them in one piece.
  accent("'");
  expect(key("'t", 222).defaultPrevented).toBe(true);
  accent("á");
  key("á", 229);
  await settle();
  await settle();
  expect(sent().join("")).toBe("'tá");
  write.mockClear();
  accent("'");
  key("'t", 222);
  accent("'");
  key("'x", 222);
  await settle();
  await settle();
  expect(sent().join("")).toBe("'t'x");
  write.mockClear();
  // A key Hive sends itself meanwhile (a focus report) leaves the t waiting for the accent.
  accent("'");
  key("'t", 222);
  term.input("\x1b[O");
  await settle();
  expect(sent()).toEqual(["\x1b[O", "'t"]);
  write.mockClear();
  // The accent sent already: the t goes at once.
  accent("'");
  await settle();
  key("'t", 222);
  expect(sent()).toEqual(["'", "t"]);
  write.mockClear();
  // An accent xterm never sends as it was (its text gone from the field): the t still goes.
  accent("'");
  key("'t", 222);
  area.value = area.value.slice(0, -1);
  await settle();
  await settle();
  expect(sent()).toEqual(["t"]);
  write.mockClear();
  // 29.21: an accent xterm never sends with no key taken after it (its text gone, as a blur
  // in that window leaves it) leaves nothing waiting: the next fast ´ t h is "'th", not "'ht".
  accent("'");
  area.value = area.value.slice(0, -1);
  await settle();
  await deadKey(term, "'", 222, "t", "", () => key("h", 72));
  expect(sent().join("")).toBe("'th");
  write.mockClear();
  // At most 64 keys wait for their accents: past that, those waiting go first, none lost.
  for (let i = 0; i < 70; i++) {
    accent("'");
    key("'t", 222);
  }
  expect(sent().join("")).toBe("t".repeat(64));
  await settle();
  await settle();
  expect(sent().join("")).toBe(`${"t".repeat(64)}${"'t".repeat(6)}${"'".repeat(64)}`);
  write.mockRestore();
});

test("on macOS the dead ~ and ^ before a key they do not combine with type ~ and ^, not the layout's ˜ and ˆ (29.22, 29.23)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  const sent = () => write.mock.calls.map(([, data]) => data).join("");
  const area = term.textarea as HTMLTextAreaElement;
  const key = (key: string, keyCode: number) => {
    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
    Object.defineProperty(event, "keyCode", { value: keyCode });
    area.dispatchEvent(event);
  };
  // The Brazilian layout's ~ commits ˜ (U+02DC) and its ^ ˆ (U+02C6), which xterm sends on a
  // later task, as a WKWebView does before the next key's keydown (traced, 29.22).
  for (const [accent, typed] of [
    ["˜", "~"],
    ["ˆ", "^"],
  ] as const) {
    asMac();
    write.mockClear();
    const dead = async () => {
      for (const [type, data] of [
        ["compositionstart", ""],
        ["compositionupdate", accent],
      ]) {
        const event = new CompositionEvent(type, { bubbles: true });
        Object.defineProperty(event, "data", { value: data });
        area.dispatchEvent(event);
      }
      await settle();
      area.value += accent;
      const end = new CompositionEvent("compositionend", { bubbles: true });
      Object.defineProperty(end, "data", { value: accent });
      area.dispatchEvent(end);
      await settle();
    };
    // Then /, then t: the mapped accent and the key, once each; nothing went out before the key.
    await dead();
    expect(sent()).toBe("");
    key(`${accent}/`, 191);
    await dead();
    key(`${accent}t`, 84);
    expect(sent()).toBe(`${typed}/${typed}t`);
    write.mockClear();
    // Before xterm sent it (the key in the same task): mapped too.
    await deadKey(term, accent, 192, "/");
    expect(sent()).toBe(`${typed}/`);
    write.mockClear();
    // Any other key, a second dead key, focus loss or a click: the accent as the layout gave it.
    await dead();
    key("Backspace", 8);
    await dead();
    key("Dead", 229);
    for (const close of ["focusout", "mousedown"]) {
      await dead();
      area.dispatchEvent(new Event(close, { bubbles: true }));
    }
    expect(sent()).toBe(`${accent}\x7f${accent}${accent}${accent}`);
    write.mockClear();
    // Pasted or typed any other way it is left alone, and so is another accent.
    term.paste(`${accent}/`);
    term.input(accent);
    await deadKey(term, '"', 222, "/");
    expect(sent()).toBe(`${accent}/${accent}"/`);
    write.mockClear();
    // Off macOS xterm's own handling.
    Object.defineProperty(navigator, "userAgent", { value: "Linux", configurable: true });
    await dead();
    expect(sent()).toBe(accent);
  }
  write.mockRestore();
});

test("on macOS every spacing accent a dead key commits keeps the key after it (29.23)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data).join("");
  // The Brazilian layout's ^ commits ˆ (U+02C6, a modifier letter): ^/ was ˆˆ, the / lost; it
  // now types ^ as the dead ~ types ~ (29.22).
  await deadKey(term, "ˆ", 222, "/");
  expect(sent()).toBe("^/");
  await deadKey(term, "¨", 54, "/");
  await deadKey(term, "`", 222, "/");
  await deadKey(term, "´", 222, "/");
  expect(sent()).toBe("^/¨/`/´/");
  write.mockClear();
  // Other layouts' dead keys: ˇ ˉ ˘ ˙ ˚ ˛ ˝ (each U+02xx, a modifier symbol or letter).
  for (const accent of ["ˇ", "ˉ", "˘", "˙", "˚", "˛", "˝"]) await deadKey(term, accent, 222, "/");
  expect(sent()).toBe("ˇ/ˉ/˘/˙/˚/˛/˝/");
  write.mockClear();
  // An IME's letter commit stays xterm's, a modifier letter (ー, U+30FC; ʰ, U+02B0) too.
  const area = term.textarea as HTMLTextAreaElement;
  for (const letter of ["ー", "ʰ"]) {
    for (const type of ["compositionstart", "compositionend"]) {
      const event = new CompositionEvent(type, { bubbles: true });
      Object.defineProperty(event, "data", { value: type === "compositionend" ? letter : "" });
      if (type === "compositionend") area.value += letter;
      area.dispatchEvent(event);
    }
    await settle();
    const none = { ctrlKey: false, shiftKey: false, keyCode: 222 };
    expect(press(term, `${letter}x`, none).defaultPrevented).toBe(false);
  }
  // Only xterm's own sends: each commit once, no key Hive took after it.
  expect(sent()).toBe("ーʰ");
  write.mockRestore();
});

test("on macOS the held dead ~ goes out before any other data xterm sends after it (29.23)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data).join("");
  const area = term.textarea as HTMLTextAreaElement;
  // The dead ~'s composition committed as `text` in the field, which xterm sends a task later.
  const tilde = async (text = "˜") => {
    for (const [type, data] of [
      ["compositionstart", ""],
      ["compositionupdate", "˜"],
    ]) {
      const event = new CompositionEvent(type, { bubbles: true });
      Object.defineProperty(event, "data", { value: data });
      area.dispatchEvent(event);
    }
    await settle();
    area.value += text;
    const end = new CompositionEvent("compositionend", { bubbles: true });
    Object.defineProperty(end, "data", { value: "˜" });
    area.dispatchEvent(end);
    await settle();
  };
  // Held, then a paste and a focus report: the ˜ first, as the layout gave it.
  await tilde();
  expect(sent()).toBe("");
  term.paste("ab");
  expect(sent()).toBe("˜ab");
  await tilde();
  term.input("\x1b[O");
  expect(sent()).toBe("˜ab˜\x1b[O");
  write.mockClear();
  // xterm sends the ˜ with more after it in one piece: nothing held, in order.
  await tilde("˜x");
  expect(sent()).toBe("˜x");
  write.mockRestore();
});

test("on macOS a dead ~ xterm never sends still types ~ with the key taken after it (29.23)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data).join("");
  const area = term.textarea as HTMLTextAreaElement;
  const key = (key: string, keyCode: number) => {
    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
    Object.defineProperty(event, "keyCode", { value: keyCode });
    area.dispatchEvent(event);
    return event;
  };
  // A dead key's composition committed as `text`, the next key in the same task.
  const accent = (text: string) => {
    key("Dead", 229);
    for (const [type, data] of [
      ["compositionstart", ""],
      ["compositionupdate", text],
    ]) {
      const event = new CompositionEvent(type, { bubbles: true });
      Object.defineProperty(event, "data", { value: data });
      area.dispatchEvent(event);
    }
    area.value += text;
    const end = new CompositionEvent("compositionend", { bubbles: true });
    Object.defineProperty(end, "data", { value: text });
    area.dispatchEvent(end);
  };
  // ~ then /, its ˜ gone from the field before xterm sends it: ~/ all the same.
  accent("˜");
  expect(key("˜/", 191).defaultPrevented).toBe(true);
  area.value = area.value.slice(0, -1);
  await settle();
  await settle();
  expect(sent()).toBe("~/");
  write.mockClear();
  // The dead ^ the same: ^/.
  accent("ˆ");
  key("ˆ/", 191);
  area.value = area.value.slice(0, -1);
  await settle();
  await settle();
  expect(sent()).toBe("^/");
  write.mockClear();
  // Another accent xterm never sends as it was went out otherwise: only its key.
  accent("'");
  key("'t", 222);
  area.value = area.value.slice(0, -1);
  await settle();
  await settle();
  expect(sent()).toBe("t");
  write.mockRestore();
});

/**
 * Holds `letter` down on macOS' WebKit until its accent menu is up (press and hold), as a
 * WKWebView sends it (traced in one, 29.20): its keydown, its repeats as composing keydowns (229,
 * the menu takes them), its keyup. Then `pick` picks from the menu. Each native event in its own
 * task.
 */
async function holdKey(
  term: Terminal,
  letter: string,
  pick: (area: HTMLTextAreaElement) => unknown,
) {
  const area = term.textarea as HTMLTextAreaElement;
  const code = letter.toUpperCase().charCodeAt(0);
  const shiftKey = letter !== letter.toLowerCase();
  // xterm types a capital on its keypress.
  if (!key(area, "keydown", letter, code, { shiftKey }).defaultPrevented) {
    key(area, "keypress", letter, code, { shiftKey, charCode: code });
  }
  await settle();
  for (let i = 0; i < 3; i++) {
    key(area, "keydown", letter, 229);
    await settle();
  }
  key(area, "keyup", letter, code);
  await settle();
  await pick(area);
  await settle();
  await settle();
}

/** Dispatches a key event with `keyCode` (and `extra` fields) on `area`. */
function key(area: HTMLElement, type: string, key: string, keyCode: number, extra: object = {}) {
  const event = new KeyboardEvent(type, { key, bubbles: true, cancelable: true });
  for (const [name, value] of Object.entries({ keyCode, which: keyCode, ...extra })) {
    Object.defineProperty(event, name, { value });
  }
  area.dispatchEvent(event);
  return event;
}

/** Dispatches an input or composition event with `data` (happy-dom keeps neither's). */
function textEvent(area: HTMLElement, event: Event, data: string | null) {
  Object.defineProperty(event, "data", { value: data });
  area.dispatchEvent(event);
}

/** The menu's pick by its number key (`digit`): the letter comes as a plain input, a task later. */
const byNumber = (digit: string, letter: string) => async (area: HTMLTextAreaElement) => {
  key(area, "keydown", digit, 229);
  await settle();
  area.value += letter;
  const input = new InputEvent("input", { inputType: "insertText", bubbles: true, composed: true });
  textEvent(area, input, letter);
  key(area, "keyup", digit, digit.charCodeAt(0));
};

/** Text with no key before it: a pick with the mouse, dictation, the Character Viewer. */
const bare = (letter: string) => async (area: HTMLTextAreaElement) => {
  area.value += letter;
  const input = new InputEvent("input", { inputType: "insertText", bubbles: true, composed: true });
  textEvent(area, input, letter);
};

/** The menu's pick by the arrows then Return: a composition of each letter shown, committed. */
const byArrows = (shown: string[]) => (area: HTMLTextAreaElement) => {
  const before = area.value;
  const composition = (type: string, data: string) =>
    textEvent(area, new CompositionEvent(type, { bubbles: true }), data);
  composition("compositionstart", "");
  for (const letter of shown) {
    composition("compositionupdate", letter);
    area.value = before + letter;
    key(area, "keydown", "ArrowRight", 229, { isComposing: true });
  }
  composition("compositionend", shown.at(-1) ?? "");
  key(area, "keydown", "Enter", 229);
};

test("on macOS a letter picked from the press-and-hold menu replaces the held one, once (29.20)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data).join("");
  // Picked by its number: the held a was sent, a Backspace erases it, then á.
  await holdKey(term, "a", byNumber("2", "á"));
  expect(sent()).toBe("a\x7fá");
  write.mockClear();
  // Picked with the arrows and Return: ã once, after the Backspace.
  await holdKey(term, "a", byArrows(["à", "á", "ã"]));
  expect(sent()).toBe("a\x7fã");
  write.mockClear();
  // Shift held: Ã.
  await holdKey(term, "A", byNumber("6", "Ã"));
  expect(sent()).toBe("A\x7fÃ");
  write.mockClear();
  // Picked with the mouse: a plain input after the keyup, which xterm would send as it is.
  await holdKey(term, "e", bare("é"));
  expect(sent()).toBe("e\x7fé");
  write.mockRestore();
});

test("only the press-and-hold menu's pick replaces a letter; anything else closes it (29.20)", async () => {
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  showTerminal(id);
  asMac();
  const sent = () => write.mock.calls.map(([, data]) => data).join("");
  const area = term.textarea as HTMLTextAreaElement;
  const typed = (letter: string, code: number) => key(area, "keydown", letter, code);
  // Another letter closes the menu and types; a later digit is a digit.
  await holdKey(term, "a", () => typed("b", 66));
  typed("2", 50);
  expect(sent()).toBe("ab2");
  write.mockClear();
  // A dead key while the menu is up closes it: its composition is its own (ã), no Backspace.
  await holdKey(term, "a", byArrows(["˜", "ã"]));
  expect(sent()).toBe("aã");
  write.mockClear();
  // Escape closes it and never reaches the PTY; text that comes later without a key (dictation,
  // the Character Viewer) is no pick.
  await holdKey(term, "a", () => {
    key(area, "keydown", "Escape", 229);
    key(area, "keyup", "Escape", 27);
  });
  await bare("x")(area);
  await settle();
  expect(sent()).toBe("ax");
  write.mockClear();
  // So does focus loss, or a click in the pane.
  for (const close of ["focusout", "mousedown"]) {
    await holdKey(term, "a", () => area.dispatchEvent(new Event(close, { bubbles: true })));
    await bare("x")(area);
    await settle();
  }
  expect(sent()).toBe("axax");
  write.mockClear();
  // The arrows then Escape: the menu commits the held letter again, which is sent once only.
  await holdKey(term, "a", byArrows(["á", "a"]));
  typed("o", 79);
  expect(sent()).toBe("ao");
  write.mockClear();
  // A pick xterm never sends (its text gone from the field) leaves nothing to erase later.
  await holdKey(term, "a", (area) => {
    byArrows(["á"])(area);
    area.value = area.value.slice(0, -1);
  });
  typed("b", 66);
  expect(sent()).toBe("ab");
  write.mockClear();
  // A letter typed twice, a symbol held, Shift released before the letter: never a pick.
  typed("a", 65);
  key(area, "keyup", "a", 65);
  typed("a", 229);
  await settle();
  key(area, "keyup", "a", 65);
  await bare("x")(area);
  await holdKey(term, "1", bare("y"));
  key(area, "keydown", "A", 65, { shiftKey: true });
  key(area, "keypress", "A", 65, { shiftKey: true, charCode: 65 });
  key(area, "keyup", "a", 65);
  typed("A", 229);
  await bare("z")(area);
  await settle();
  expect(sent()).toBe("ax1yAz");
  write.mockClear();
  // Off macOS there is no such menu: xterm's own handling.
  Object.defineProperty(navigator, "userAgent", { value: "Linux", configurable: true });
  await holdKey(term, "a", byNumber("2", "á"));
  expect(sent()).toBe("a");
  write.mockRestore();
});

test("screen reader mode follows the setting, on new terminals and live on open ones", async () => {
  const { term } = await open();
  expect(term.options.screenReaderMode).toBe(false);
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.terminal.screen_reader = true;
  apply({ type: "settings", settings });
  expect(term.options.screenReaderMode).toBe(true);
  expect((await open()).term.options.screenReaderMode).toBe(true);
  apply({ type: "settings", settings: DEFAULT_SETTINGS });
  expect(term.options.screenReaderMode).toBe(false);
});

test("an emoji takes two cells (Unicode 11 widths)", async () => {
  const { term } = await open();
  expect(term.unicode.activeVersion).toBe("11");
  term.write("😀a");
  await written(term);
  const line = term.buffer.active.getLine(0);
  expect(line?.getCell(0)?.getChars()).toBe("😀");
  expect(line?.getCell(0)?.getWidth()).toBe(2);
  expect(line?.getCell(1)?.getWidth()).toBe(0);
  expect(line?.getCell(2)?.getChars()).toBe("a");
});

test("the font zoom stays within the settings' sizes and follows a new size", async () => {
  const { term } = await open();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.terminal.font_size = 31;
  apply({ type: "settings", settings });
  zoomTerminals(1);
  zoomTerminals(1);
  expect(term.options.fontSize).toBe(32);
  // At the top already: one step down is visible at once.
  zoomTerminals(-1);
  expect(term.options.fontSize).toBe(31);
  zoomTerminals(1);
  // A new size keeps the zoom (+1), and a new terminal gets it too.
  settings.terminal.font_size = 20;
  apply({ type: "settings", settings: structuredClone(settings) });
  expect(term.options.fontSize).toBe(21);
  expect((await open()).term.options.fontSize).toBe(21);
  settings.terminal.font_size = 9;
  apply({ type: "settings", settings: structuredClone(settings) });
  for (let i = 0; i < 5; i++) zoomTerminals(-1);
  expect(term.options.fontSize).toBe(8);
  zoomTerminals(1);
  expect(term.options.fontSize).toBe(9);
  zoomTerminals(0);
  expect(term.options.fontSize).toBe(9);
});

test("closing ends a running terminal, drops it and its tab; an exited one is just dropped", async () => {
  // Not held (36.20, `src/closed.test.tsx`): over at once.
  const hold = spyOn(transport, "holdTerminal").mockImplementation(async (channel) =>
    closedTerminal({ type: "terminal_held", channel, held: false }),
  );
  const one = await open();
  const two = await open();
  showTerminal(two.id);
  closeTerminal(two.id);
  expect(hold).toHaveBeenCalledWith(two.id);
  expect(terminal(two.id)).toBeUndefined();
  expect(two.term.element?.isConnected).toBeFalsy();
  expect(useHive.getState().tabs.map((t) => t.id)).toEqual([one.id]);

  apply({ type: "terminal_exited", channel: one.id, code: 1 });
  closeTerminal(one.id);
  expect(hold).toHaveBeenCalledTimes(1);
  expect(useHive.getState().tabs).toEqual([]);
  opened.length = 0;
  hold.mockRestore();
});

test("split terminals both render with WebGL, left then right; showing one alone hides the other", async () => {
  const one = await open();
  const two = await open();
  const pane = (t: Terminal) => t.element?.parentElement as HTMLElement;
  showTerminals([two.id, one.id], two.id);
  expect([pane(two.term).dataset.pane, pane(one.term).dataset.pane]).toEqual(["left", "right"]);
  expect([pane(one.term).hidden, pane(two.term).hidden]).toEqual([false, false]);
  expect(addons.map((a) => a.disposed)).toEqual([false, false]);
  expect(document.activeElement).toBe(two.term.textarea as Element);

  showTerminal(one.id);
  expect(pane(one.term).dataset.pane).toBe("");
  expect(pane(two.term).hidden).toBe(true);
  // The one still shown keeps its renderer.
  expect(addons.map((a) => a.disposed)).toEqual([true, false]);
});

test("a shown pane whose agent is pending on a dialog or an error is marked with its state (17.26)", async () => {
  const one = await open();
  const two = await open();
  const pane = (t: Terminal) => t.element?.parentElement as HTMLElement;
  const state = (id: string, s: AgentState) =>
    apply({ type: "agent_state", id, ...agentStatus(s), subagents: [] });
  // Known before its pane shows: marked when shown.
  apply({
    type: "agent_detected",
    channel: one.id,
    id: "a",
    project: null,
    worktree: null,
    cwd: null,
  });
  state("a", "waiting_permission");
  showTerminals([one.id, two.id], one.id);
  expect(pane(one.term).dataset.attention).toBe("waiting_permission");
  expect(pane(two.term).dataset.attention).toBeUndefined();
  // Follows the service's states while shown: an error, then a pending 🟠 that only finished.
  apply({
    type: "agent_detected",
    channel: two.id,
    id: "b",
    project: null,
    worktree: null,
    cwd: null,
  });
  state("b", "error");
  expect(pane(two.term).dataset.attention).toBe("error");
  state("a", "waiting_you");
  expect(pane(one.term).dataset.attention).toBeUndefined();
  // A hidden pane is not updated; it is when shown again.
  showTerminal(two.id);
  state("a", "waiting_answer");
  expect(pane(one.term).dataset.attention).toBeUndefined();
  showTerminals([one.id, two.id], one.id);
  expect(pane(one.term).dataset.attention).toBe("waiting_answer");
});

test("Ctrl+Shift+D splits with the next tab of the worktree, again un-splits; a click focuses a pane", async () => {
  await open("/elsewhere");
  const one = await open();
  const two = await open();
  // The next tab after the last one of the worktree wraps to its first, skipping other places.
  await splitTerminal(two.id);
  expect(useHive.getState().splits).toEqual([{ left: two.id, right: one.id }]);
  expect(shownTerminals(useHive.getState())).toEqual([two.id, one.id]);
  expect(useHive.getState().activeTab).toBe(one.id);

  // Clicking into the left pane makes it the active tab, the one in view.
  showTerminals([two.id, one.id], one.id);
  const focusIn = (t: Terminal) =>
    t.element?.parentElement?.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
  focusIn(two.term);
  expect(useHive.getState().activeTab).toBe(two.id);

  await splitTerminal(one.id);
  expect(useHive.getState().splits).toEqual([]);
  expect(shownTerminals(useHive.getState())).toEqual([two.id]);
  // Without a split, a pane taking the focus changes nothing.
  focusIn(one.term);
  expect(useHive.getState().activeTab).toBe(two.id);
  await splitTerminal(999);
  expect(useHive.getState().splits).toEqual([]);
  await splitTerminal(one.id);
  expect(useHive.getState().splits).toEqual([{ left: one.id, right: two.id }]);
  await splitTerminal(one.id);
  await splitTerminal(null);
  expect(useHive.getState().splits).toEqual([]);
});

test("a tab alone in its worktree splits beside a new terminal there; closing a pane un-splits", async () => {
  const one = await open();
  await splitTerminal(one.id);
  const {
    splits: [split],
    tabs,
    activeTab,
  } = useHive.getState();
  const right = split?.right as number;
  opened.push(right);
  expect(split?.left).toBe(one.id);
  expect(tabs.map((t) => t.cwd)).toEqual(["/w", "/w"]);
  expect(activeTab).toBe(right);

  // Another tab shown alone leaves the split, which comes back with either of its panes.
  const three = await open();
  expect(shownTerminals(useHive.getState())).toEqual([three.id]);
  useHive.setState({ activeTab: one.id });
  expect(shownTerminals(useHive.getState())).toEqual([one.id, right]);

  // Closing the focused pane shows the other one alone.
  closeTerminal(one.id);
  expect(useHive.getState()).toMatchObject({ splits: [], activeTab: right });
  opened.splice(opened.indexOf(one.id), 1);
});

test("moving the divider refits the shown panes, debounced", async () => {
  const fit = spyOn(FitAddon.prototype, "fit");
  const one = await open();
  const two = await open();
  showTerminals([one.id, two.id], one.id);
  fit.mockClear();
  setWidth("split", 30);
  setWidth("split", 40);
  await new Promise((resolve) => setTimeout(resolve, 80));
  expect(fit).toHaveBeenCalledTimes(2);
  fit.mockRestore();
});

test("a remote's terminal takes no input while its host is down; files from this Mac never drop in", async () => {
  // 26.18: opened on the host shown, it is that host's.
  const linked = { state: "connected" as const, since: 0 };
  useHive.setState({ host: "gpu-box", links: { "gpu-box": linked } });
  const write = spyOn(transport, "writeTerminal");
  const { id, term } = await open();
  expect(useHive.getState().tabs.find((t) => t.id === id)?.host).toBe("gpu-box");
  write.mockClear();
  term.input("a");
  expect(write.mock.calls).toEqual([[id, "a"]]);
  const down = { state: "reconnecting" as const, reason: "gone", retry_secs: 1, since: 0 };
  useHive.setState({ links: { "gpu-box": down } });
  term.input("b");
  expect(write).toHaveBeenCalledTimes(1);
  showTerminals([id], id);
  const pane = term.element?.querySelector(".xterm-screen") as Element;
  const at = spyOn(document, "elementFromPoint").mockReturnValue(pane);
  expect(dropFiles("/Users/me/a.png ", 10, 10)).toBe(false);
  expect(notice()).toBe("Files from this Mac cannot be dropped into a terminal on gpu-box");
  expect(write).toHaveBeenCalledTimes(1);
  at.mockRestore();
  write.mockRestore();
});

test("splitting a remote's terminal opens the new one on its host, whatever host shows (26.18)", async () => {
  useHive.setState({ host: "gpu-box", links: { "gpu-box": { state: "connected", since: 0 } } });
  const { id } = await open();
  const opens = spyOn(transport, "openTerminal");
  // Shown as this Mac's now: the split still goes to gpu-box, not a local shell in its folder.
  useHive.setState({ host: null });
  await splitTerminal(id);
  expect(opens.mock.calls[0]?.[5]).toBe("gpu-box");
  const right = useHive.getState().tabs.at(-1);
  expect(right?.host).toBe("gpu-box");
  opened.push(right?.id as number);
  opens.mockRestore();
});

test("splitting this Mac's terminal while a remote shows opens a tab of this Mac's (26.18 review)", async () => {
  const { id } = await open();
  const opens = spyOn(transport, "openTerminal");
  useHive.setState({ host: "gpu-box", links: { "gpu-box": { state: "connected", since: 0 } } });
  await splitTerminal(id);
  expect(opens.mock.calls[0]?.[5]).toBeNull();
  const right = useHive.getState().tabs.at(-1);
  expect([right?.id === id, right?.host]).toEqual([false, undefined]);
  opened.push(right?.id as number);
  opens.mockRestore();
});

test("a shared terminal is watched read-only at its driver's size, and its tab's close unwatches it", async () => {
  const shared = MOCK_SHARED_TERMINALS[0];
  if (!shared) throw new Error("no shared terminal");
  const write = spyOn(transport, "writeTerminal");
  const resize = spyOn(transport, "resizeTerminal");
  const unwatch = spyOn(transport, "unwatchTerminal");
  const close = spyOn(transport, "closeTerminal");
  const id = await watchTerminal(shared, null);
  const term = terminal(id) as Terminal;
  // At its driver's size, whatever its pane, and it takes no input: it is its driver's.
  expect([term.cols, term.rows]).toEqual([shared.cols, shared.rows]);
  expect(term.options.disableStdin).toBe(true);
  laidOut(id);
  showTerminal(id);
  observed?.fire();
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect([term.cols, term.rows]).toEqual([shared.cols, shared.rows]);
  const pane = host.querySelector<HTMLElement>(`[data-terminal="${id}"]`);
  const label = pane?.querySelector(".watched-label");
  expect(label?.textContent).toBe("120×40 · Alice");
  expect(label?.getAttribute("title")).toBe("120 columns, 40 rows · Alice is driving");
  // A region screen readers name; its screen is scaled to the pane, never its label.
  expect(pane?.getAttribute("role")).toBe("region");
  expect(pane?.getAttribute("aria-label")).toBe("Alice's terminal, read-only");
  expect(term.element?.style.transform).toStartWith("scale(");
  expect(pane?.style.transform).toBe("");
  // Its screen 960×640 px: in a pane with room for half of it beside the scrollbar's 14 px, at half
  // its size; in a larger one, at its own. Centred (38.23), it ends at the pane's edge.
  const sized = (el: Element | null | undefined, sizes: Record<string, number>) => {
    for (const [key, value] of Object.entries(sizes)) {
      Object.defineProperty(el, key, { configurable: true, value });
    }
  };
  sized(pane?.querySelector(".xterm-screen"), { offsetWidth: 960, offsetHeight: 640 });
  const inPane = (width: number, height: number) => {
    laidOut(id, width, height);
    followWatched([shared], null);
  };
  const inset = () => pane?.style.getPropertyValue("--text-inset");
  inPane(494, 2000);
  expect(term.element?.style.transform).toBe("scale(0.5)");
  expect([inset(), term.element?.style.width]).toEqual(["7px", "974px"]);
  expect(term.element?.style.transformOrigin).toBe("top left");
  // Too low for it: its height decides.
  inPane(4000, 160);
  expect(term.element?.style.transform).toBe("scale(0.25)");
  expect(inset()).toBe("1880px");
  inPane(4000, 4000);
  expect(term.element?.style.transform).toBe("scale(1)");
  expect([inset(), term.element?.style.width]).toEqual(["1520px", "2480px"]);
  expect(pane?.style.transform).toBe("");
  term.input("rm -rf /\r");
  term.resize(10, 5);
  expect(write).not.toHaveBeenCalled();
  expect(resize).not.toHaveBeenCalled();
  // Its driver resized it, or another drives it now: it follows, at once; another
  // terminal's listing changes nothing of it.
  followWatched([{ ...shared, id: shared.id + 100, cols: 1, rows: 1 }], null);
  expect([term.cols, term.rows]).toEqual([10, 5]);
  // Another host's terminal with the same id is another terminal.
  followWatched([{ ...shared, cols: 2, rows: 2, driver_name: "Eve" }], "gpu");
  expect([term.cols, term.rows]).toEqual([10, 5]);
  expect(pane?.getAttribute("aria-label")).toBe("Alice's terminal, read-only");
  // A size the page could not show is kept within bounds: never huge, never 0.
  followWatched([{ ...shared, cols: 65535, rows: 65535 }], null);
  expect([term.cols, term.rows]).toEqual([1000, 500]);
  expect(pane?.querySelector(".watched-label")?.textContent).toBe("1000×500 · Alice");
  followWatched([{ ...shared, cols: 0, rows: 0 }], null);
  expect([term.cols, term.rows]).toEqual([2, 1]);
  followWatched([{ ...shared, cols: 100, rows: 30, driver: "bob", driver_name: "Bob" }], null);
  expect([term.cols, term.rows]).toEqual([100, 30]);
  expect(pane?.querySelectorAll(".watched-label").length).toBe(1);
  expect(pane?.querySelector(".watched-label")?.textContent).toBe("100×30 · Bob");
  expect(pane?.getAttribute("aria-label")).toBe("Bob's terminal, read-only");
  expect(resize).not.toHaveBeenCalled();
  // Closing its tab stops watching it; it is never closed.
  closeTerminal(id);
  expect(unwatch).toHaveBeenCalledWith(id);
  expect(close).not.toHaveBeenCalled();
  expect(useHive.getState().tabs).toEqual([]);
  for (const spy of [write, resize, unwatch, close]) spy.mockRestore();
});

// 29.14b: who drives a shared terminal, as the service says (`driving`).
test("a watched terminal says who drives it, asks to drive, and becomes this app's when handed over", async () => {
  const shared = MOCK_SHARED_TERMINALS[0];
  if (!shared) throw new Error("no shared terminal");
  const ask = spyOn(transport, "askToDrive");
  const back = spyOn(transport, "takeBack");
  const write = spyOn(transport, "writeTerminal");
  const resize = spyOn(transport, "resizeTerminal");
  const id = await watchTerminal(shared, null);
  const term = terminal(id) as Terminal;
  showTerminal(id);
  const pane = host.querySelector<HTMLElement>(`[data-terminal="${id}"]`);
  // Watched, nothing said: not this app's.
  expect(drivesIt(id)).toBe(false);
  apply({
    type: "driving",
    channel: id,
    driver: "alice",
    driver_name: "Alice",
    you: false,
    terminal: 101,
    cols: 100,
    rows: 30,
  });
  applyDriving(id);
  expect(term.options.disableStdin).toBe(true);
  // A key pressed there says who drives, with "Ask to drive".
  term.textarea?.dispatchEvent(new KeyboardEvent("keydown", { key: "Shift", bubbles: true }));
  expect(pane?.querySelector(".drive-note")).toBeNull();
  term.textarea?.dispatchEvent(new KeyboardEvent("keydown", { key: "a", bubbles: true }));
  const note = pane?.querySelector(".drive-note");
  expect(note?.textContent).toBe("Alice is drivingAsk to drive");
  note?.querySelector("button")?.click();
  expect(ask).toHaveBeenCalledWith(id);
  // Handed over: it takes input, at this pane's size, told to the service; the note and the
  // driver's label go.
  apply({
    type: "driving",
    channel: id,
    driver: "dev",
    driver_name: "Dev",
    you: true,
    terminal: 101,
    cols: 100,
    rows: 30,
  });
  applyDriving(id);
  expect(term.options.disableStdin).toBe(false);
  expect(resize).toHaveBeenCalledWith(id, term.cols, term.rows);
  expect(pane?.querySelector<HTMLElement>(".watched-label")?.hidden).toBe(true);
  expect(pane?.getAttribute("aria-label")).toBe("Alice's terminal, you are driving");
  term.input("ls\r");
  expect(write).toHaveBeenCalledWith(id, "ls\r");
  // It may give it back.
  const give = pane?.querySelector(".drive-note");
  expect(give?.textContent).toBe("You are drivingGive back");
  give?.querySelector("button")?.click();
  expect(back).toHaveBeenCalledWith(id);
  // Given back: read-only again, at its driver's size.
  apply({
    type: "driving",
    channel: id,
    driver: "alice",
    driver_name: "Alice",
    you: false,
    terminal: 101,
    cols: 100,
    rows: 30,
  });
  applyDriving(id);
  expect([term.cols, term.rows, term.options.disableStdin]).toEqual([100, 30, true]);
  expect(pane?.getAttribute("aria-label")).toBe("Alice's terminal, read-only");
  expect(pane?.querySelector(".drive-note")).toBeNull();
  // A Viewer is told who drives, with no "Ask to drive".
  const links = { gpu: { state: "connected", owner: "alice", you: { role: "viewer" } } };
  useHive.setState({ host: "gpu", links: links as unknown as HiveState["links"] });
  driveNote(id);
  expect(pane?.querySelector(".drive-note")?.textContent).toBe("Alice is driving");
  expect(pane?.querySelectorAll(".drive-note button")).toHaveLength(0);
  useHive.setState({ host: null, links: {} });
  closeTerminal(id);
  for (const spy of [ask, write, resize, back]) spy.mockRestore();
});

test("this app's own terminal another app drives offers Take back, and an ask to drive it Hand over", async () => {
  const take = spyOn(transport, "takeBack");
  const over = spyOn(transport, "handOver");
  const id = await openTerminal("/w");
  laidOut(id);
  showTerminal(id);
  const pane = host.querySelector<HTMLElement>(`[data-terminal="${id}"]`);
  // Its own, nothing said: it drives it; no note, no ask.
  expect(drivesIt(id)).toBe(true);
  showAsk(id);
  expect(pane?.querySelector(".drive-ask")).toBeNull();
  // Bob asks: "Bob asks to drive · Hand over · Ignore".
  apply({ type: "drive_asked", channel: id, terminal: 5, by: "bob", by_name: "Bob", app: "pc" });
  showAsk(id);
  const asked = pane?.querySelector(".drive-ask");
  expect(asked?.textContent).toBe("Bob asks to driveHand overIgnore");
  const [, ignore] = Array.from(asked?.querySelectorAll("button") ?? []);
  ignore?.click();
  expect(pane?.querySelector(".drive-ask")).toBeNull();
  showAsk(id);
  pane?.querySelector<HTMLButtonElement>(".drive-ask button")?.click();
  expect(over).toHaveBeenCalledWith(id, "bob", "pc");
  expect(pane?.querySelector(".drive-ask")).toBeNull();
  // Bob drives it: read-only here, and a key offers to take it back.
  apply({
    type: "driving",
    channel: id,
    driver: "bob",
    driver_name: "Bob",
    you: false,
    terminal: 101,
    cols: 100,
    rows: 30,
  });
  applyDriving(id);
  const term = terminal(id) as Terminal;
  // Read-only here, at his size (the PTY's), scaled to its pane.
  expect([term.cols, term.rows, term.options.disableStdin]).toEqual([100, 30, true]);
  expect(term.element?.style.transform).toStartWith("scale(");
  term.textarea?.dispatchEvent(new KeyboardEvent("keydown", { key: "x", bubbles: true }));
  const note = pane?.querySelector(".drive-note");
  expect(note?.textContent).toBe("Bob is drivingTake back");
  note?.querySelector("button")?.click();
  expect(take).toHaveBeenCalledWith(id);
  // Taken back: its own pane's size again, told to the service.
  apply({
    type: "driving",
    channel: id,
    driver: "dev",
    driver_name: "Dev",
    you: true,
    terminal: 101,
    cols: 100,
    rows: 30,
  });
  applyDriving(id);
  expect(term.options.disableStdin).toBe(false);
  expect(term.element?.style.transform).toBe("");
  expect(term.element?.style.width).toBe("");
  closeTerminal(id);
  take.mockRestore();
  over.mockRestore();
});

test("a field laid over the pane keeps its focus, pastes and compositions; the terminal takes none (36.12)", async () => {
  asMac();
  const write = spyOn(transport, "writeTerminal");
  const copy = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  const { id, term } = await open();
  const { id: other } = await open();
  showTerminals([id, other], other);
  const pane = paneOf(id) as HTMLElement;
  const field = pane.appendChild(document.createElement("input"));

  // Focused by a click, its pane becomes the active one: the terminal under it takes nothing.
  field.focus();
  showTerminals([id, other], id);
  expect(document.activeElement).toBe(field);
  // Another pane still takes the keyboard from it, and its own terminal once it has it no more.
  showTerminals([id, other], other);
  expect(document.activeElement).toBe(terminal(other)?.textarea as HTMLElement);
  showTerminals([id, other], id);
  expect(document.activeElement).toBe(term.textarea as HTMLElement);

  field.focus();
  const event = new Event("paste", { bubbles: true, cancelable: true });
  const data = new DataTransfer();
  data.items.add(new File([], "a.png", { type: "image/png" }));
  Object.defineProperty(event, "clipboardData", { value: data });
  field.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(false);
  // An apostrophe composed in the field (a dead key) is not the terminal's next key's (29.7).
  const composed = new CompositionEvent("compositionend", { bubbles: true });
  Object.defineProperty(composed, "data", { value: "'" });
  field.dispatchEvent(composed);
  const next = new KeyboardEvent("keydown", { key: "'t", bubbles: true, cancelable: true });
  term.textarea?.dispatchEvent(next);
  expect(next.defaultPrevented).toBe(false);
  await settle();
  expect(write).not.toHaveBeenCalled();
  // Nor does a click in it copy what the terminal has selected.
  const { settings } = useHive.getState();
  const copying = { ...settings, terminal: { ...settings.terminal, copy_on_select: true } };
  useHive.setState({ settings: copying });
  await new Promise<void>((resolve) => term.write("hello", resolve));
  term.selectAll();
  field.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  window.dispatchEvent(new MouseEvent("mouseup"));
  expect(copy).not.toHaveBeenCalled();
  copy.mockRestore();
  write.mockRestore();
});

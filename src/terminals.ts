import { FitAddon } from "@xterm/addon-fit";
import { type ISearchOptions, SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebglAddon } from "@xterm/addon-webgl";
import { type ITerminalOptions, type ITheme, Terminal } from "@xterm/xterm";
import LIGATURES from "./assets/fonts/ligatures.json";
import { forgetTerminals, offerUndo, rememberTerminal } from "./closed";
import { type Block, Marks } from "./marks";
import type { AccountDir, HostMessage, SharedTerminal } from "./protocol";
import { openLink, safeUrl } from "./shell/Markdown";
import {
  addTab,
  focusPane,
  type HiveState,
  linkDown,
  type PaneId,
  paneAttention,
  removeTab,
  setSplit,
  showFailure,
  showNotice,
  shownRole,
  type Tab,
  unsplit,
  useHive,
} from "./store";
import {
  type BarItem,
  inBarOrder,
  itemWorktree,
  paneFile,
  paneIdOf,
  splitOf,
  tabWorktree,
} from "./tabs";
import { PathLinks } from "./terminalPaths";
import { shownTheme } from "./theme";
import { type SessionResume, transport } from "./transport";
import { watchLabel, watchScale, watchSize } from "./watched";
import { commandKey, composing, isMac } from "./window";

// xterm.js lives here, outside React (#30): one Terminal per terminal id, fed straight from
// the transport. React renders the host element and says which tab is shown; output never
// goes through React state. Only the shown terminals (one, or two side by side) are rendered,
// with WebGL (#28); hidden ones keep parsing output into their buffer and cost no rendering.

/** The font sizes the settings allow (`terminal.font_size`), which ⌘= / ⌘- stay within. */
const FONT_MIN = 8;
const FONT_MAX = 32;

/**
 * Pixels ⌘= / ⌘- (macOS, 17.14) add to the font size, for every terminal until ⌘0 or a restart:
 * a view's zoom, not a setting.
 */
let zoom = 0;
const zoomed = (size: number) => Math.min(FONT_MAX, Math.max(FONT_MIN, size + zoom));

type ThemeState = Pick<HiveState, "settings" | "theme" | "systemAppearance">;

/**
 * The terminal's font (Q4, 30.5): the settings' family and size where set, else the theme's;
 * Hive Mono at 13, every built-in's, until the service sends a theme.
 */
function font(s: ThemeState) {
  const { font_family, font_size } = s.settings.terminal;
  const theme = shownTheme(s)?.terminal;
  return {
    family:
      font_family ?? theme?.font_family ?? '"Hive Mono", "Symbols Nerd Font", "Twemoji", monospace',
    size: font_size ?? theme?.font_size ?? 13,
  };
}

/**
 * The xterm options the settings and the theme shown give (6.2, 30.5): used by new terminals
 * and live by open ones. The theme's colours are xterm's own fields by name (`ITheme`).
 */
export function termOptions(s: ThemeState): ITerminalOptions {
  const t = s.settings.terminal;
  const theme = shownTheme(s)?.terminal;
  const { family, size } = font(s);
  return {
    fontFamily: family,
    fontSize: zoomed(size),
    lineHeight: theme?.line_height ?? 1.2,
    scrollback: t.scrollback,
    cursorStyle: t.cursor_style,
    cursorBlink: t.cursor_blink,
    screenReaderMode: t.screen_reader,
    ...(theme && { theme: theme.colors as ITheme }),
  };
}

/**
 * ⌘= (1) and ⌘- (-1) make every terminal's font a pixel bigger or smaller, within the
 * settings' limits; ⌘0 (0) gives back the size of the settings or the theme.
 */
export function zoomTerminals(step: -1 | 0 | 1): void {
  const state = useHive.getState();
  const { size } = font(state);
  zoom = step === 0 ? 0 : zoomed(size + step) - size;
  applySettings(state);
}

/** How far a pinch goes before the font changes a step: a Ctrl+wheel's pixels, a gesture's scale. */
const PINCH_PIXELS = 10;
const PINCH_SCALE = 1.1;
let pinched = 0;
let scaled = 1;

/**
 * A trackpad pinch on the terminals is ⌘= / ⌘- (18.34, D18.10, macOS only): Chromium reports it
 * as a Ctrl+wheel, WebKit as gesture events. One step per event at most.
 */
function onPinch(event: Event): void {
  if (!isMac()) return;
  if (event instanceof WheelEvent && !event.ctrlKey) return;
  event.preventDefault();
  event.stopPropagation(); // xterm would scroll
  if (event instanceof WheelEvent) {
    pinched -= event.deltaY;
    if (Math.abs(pinched) < PINCH_PIXELS) return;
    zoomTerminals(pinched > 0 ? 1 : -1);
    pinched = 0;
    return;
  }
  const scale = (event as Event & { scale?: number }).scale ?? 1;
  if (event.type === "gesturestart") scaled = scale;
  const ratio = scale / scaled;
  if (ratio < PINCH_SCALE && ratio > 1 / PINCH_SCALE) return;
  zoomTerminals(ratio > 1 ? 1 : -1);
  scaled = scale;
}

const PINCH_EVENTS = ["wheel", "gesturestart", "gesturechange"];

/**
 * Ligatures (7.11): xterm draws each cell alone, so a font's ligatures never show unless a
 * character joiner hands the WebGL renderer the sequence as one unit. The list is the one the
 * bundled Hive Mono has ligatures for (scripts/build-terminal-font.sh); longest first.
 * Indexed by first character: most characters start none, and each row of every terminal is
 * scanned (9.23).
 */
const BY_FIRST = new Map<string, string[]>();
for (const sequence of LIGATURES)
  BY_FIRST.set(sequence[0] as string, [...(BY_FIRST.get(sequence[0] as string) ?? []), sequence]);

export function ligatureRanges(text: string): [number, number][] {
  const ranges: [number, number][] = [];
  let i = 0;
  while (i < text.length) {
    const found = BY_FIRST.get(text[i] as string)?.find((sequence) => text.startsWith(sequence, i));
    if (found) ranges.push([i, i + found.length]);
    i += found ? found.length : 1;
  }
  return ranges;
}

/**
 * The bundled faces would load only on first use, and xterm measures its cells and caches its
 * glyphs with whatever font is ready then. So they load as soon as the terminals mount, and
 * terminals already rendered by then measure and draw again. A terminal never waits for
 * them: keys typed into a new one are not lost.
 */
const BUNDLED_FACES = [
  '1em "Hive Mono"',
  'bold 1em "Hive Mono"',
  '1em "Symbols Nerd Font"',
  '1em "Twemoji"',
];
/** A face loads only for a text in its `unicode-range`: a letter's, and Twemoji's (36.8). */
const IN_RANGE = "a🦀";
async function loadBundledFonts(): Promise<void> {
  if (!("fonts" in document)) return;
  await Promise.all(
    BUNDLED_FACES.map((face) => document.fonts.load(face, IN_RANGE).catch(() => [])),
  );
  for (const { term } of entries.values()) {
    if (!term.element) continue;
    // A new font family is what makes xterm measure again and drop its glyph cache.
    const family = term.options.fontFamily;
    term.options.fontFamily = "monospace";
    term.options.fontFamily = family;
  }
  fitShown();
}

/**
 * Output written to a terminal's screen is acknowledged to the service in batches of at least
 * this many bytes (9.19). The service stops reading a PTY with more than 512 KiB of its output
 * unacknowledged and reads it again under 128 KiB, so what a batch holds back stays under that.
 */
export const ACK_BYTES = 64 * 1024;

/** How long the host must keep its size before terminals are refitted and the PTY resized. */
export const RESIZE_DEBOUNCE_MS = 50;

type Entry = {
  /** The id its tab knows it by. */
  id: number;
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  el: HTMLDivElement;
  webgl: WebglAddon | null;
  /** Its prompts (17.25), for ⌘↑ / ⌘↓. */
  marks: Marks;
  /** The observer that follows its screen's size: the one of the host it was last shown in. */
  followedBy?: ResizeObserver;
  /** The cells it was last fitted with (`cells`). */
  fitted?: string;
  /**
   * A shared service's terminal this app watches (29.14a): read-only, at its driver's size,
   * scaled to its pane, never refitted.
   */
  watched?: SharedTerminal;
  /** The host of the service it watches on (null: this Mac's), whose `terminals` it follows. */
  watchedOn?: string | null;
  /** Its program ended: the timer that writes so (`sayExit`), until it has. */
  ending?: ReturnType<typeof setTimeout>;
};

const entries = new Map<number, Entry>();
let host: HTMLElement | null = null;
/** Follows the host's size and its terminals' screens' (`mountTerminals`). */
let sizes: ResizeObserver | undefined;
let shown: number[] = [];
let intercept: (event: KeyboardEvent) => boolean = () => false;

/**
 * App shortcuts (1.9): `handler` sees every key event of a focused terminal first; returning
 * true keeps the event from the terminal.
 */
export function interceptKeys(handler: (event: KeyboardEvent) => boolean): void {
  intercept = handler;
}

/** The xterm instance of a terminal, e.g. to read its buffer. */
export const terminal = (id: number): Terminal | undefined => entries.get(id)?.term;

/**
 * Pastes `text` into terminal `id` (one that was shown) as Ctrl+Shift+V does: bracketed when
 * the program in it asked for that, so its newlines do not submit a prompt.
 */
export const pasteToTerminal = (id: number, text: string) => terminal(id)?.paste(text);

/**
 * OSC 8 links in terminal output open as a Markdown link does (8.6), outside the app: never
 * xterm's default, a browser `confirm()` and then `window.open` inside a Hive window (8.20).
 */
const LINKS = {
  activate: (_event: MouseEvent, url: string) => {
    const safe = safeUrl(url);
    if (safe) void openLink(safe, { markdown: true });
  },
};

/**
 * Opens a terminal in `cwd` (a worktree path) and adds its tab, shown. The Terminal exists
 * before the service is asked, so no output is lost before the tab appears. It gets the Claude
 * `account` when given (12.2), else the current one. A chat resumed at launch takes no focus
 * (`focus` false, 28.27: `addTab`).
 */
export const openTerminal = (
  cwd: string,
  account?: AccountDir,
  // The host it runs on (26.18: null for this Mac); the host shown when not given.
  host: string | null = useHive.getState().host,
  focus = true,
): Promise<number> =>
  startTerminal(
    cwd,
    (term, onData) => transport.openTerminal(cwd, term.cols, term.rows, onData, account, host),
    host,
    focus,
  );

/** The errors of the resumes the service refused (32.8q). */
const refusals = new WeakSet<Error>();

/** Whether `error` is a resume the service refused: its `message` says why, as it is shown. */
export const resumeRefused = (error: unknown): error is Error =>
  error instanceof Error && refusals.has(error);

/**
 * The resumes asked of a service, by their terminal's id, until it answers (`done`: why not, or
 * null), with the host they went to (null: this Mac's).
 */
const resuming = new Map<number, { done: (why: string | null) => void; host: string | null }>();

/** Refusals that came before their resume waited for them, by terminal id. */
const refusedEarly = new Map<number, string>();

/** Why a resume whose terminal ended before any answer did not open. */
export const RESUME_ENDED =
  "Cannot resume the session: its terminal ended before the service answered";

/** What settles a waiting resume (32.8q). */
type Settling = Extract<
  HostMessage,
  {
    type:
      | "terminal_opened"
      | "resume_session_failed"
      | "terminal_exited"
      | "not_allowed"
      | "host_link";
  }
>;

/** Settles the resume waiting on terminal `id`, if any: opened (null), or why not. */
function settle(id: number, why: string | null): boolean {
  const waiting = resuming.get(id);
  resuming.delete(id);
  waiting?.done(why);
  return waiting !== undefined;
}

/**
 * Terminal `id`'s program ended (`terminal_exited`): its buffer stays to be read and its tab says
 * "exited"; its cursor goes (DECTCEM off), so the pane no longer looks like it waits for input.
 * Output comes on its own channel and may land after this: an exited terminal ignores a request to
 * show the cursor again (`startTerminal`'s CSI handler). A command left open ends there (38.12).
 * Its last line says so (`sayExit`).
 */
export function onExited(id: number): void {
  const entry = entries.get(id);
  if (!entry) return;
  entry.marks.exited();
  entry.term.write("\x1b[?25l");
  sayExit(entry);
}

/** How long an ended terminal prints nothing before its last line: its output can land late. */
export const EXIT_QUIET_MS = 100;

/**
 * Writes "[exited with code 1]" (39.14; "[exited]" when a signal ended it, or its driver closed
 * it) as the last line of the ended terminal, below all its text: a program killed in the middle
 * leaves its cursor anywhere, with its colours and modes, which are reset. After what still comes.
 */
function sayExit(entry: Entry): void {
  clearTimeout(entry.ending);
  entry.ending = setTimeout(() => {
    entry.ending = undefined;
    const { id, term, marks } = entry;
    // Once what was written is parsed: only then is it known where the text ends.
    term.write("", () => {
      if (entries.get(id) !== entry) return;
      marks.sealed();
      const buffer = term.buffer.active;
      const empty = (row: number) =>
        !buffer.getLine(buffer.baseY + row)?.translateToString(true).length;
      let row = term.rows - 1;
      while (row > buffer.cursorY && empty(row)) row--;
      const code = useHive.getState().terminals[id]?.code ?? null;
      const said = code === null ? "[exited]" : `[exited with code ${code}]`;
      term.write(`\x1b[!p\x1b[${row + 1};1H${empty(row) ? "" : "\r\n"}${said}\x1b[?25l`);
    });
  }, EXIT_QUIET_MS);
}

/**
 * What settles a waiting resume (32.8q), so none waits for ever (its xterm and the app side's
 * channel kept, a launch's restore stuck): the service's answer, its terminal's end, the
 * service refusing the request (a teammate's, `not_allowed`), its host's link going down.
 */
export function onResumed(message: Settling): void {
  if (message.type === "not_allowed" || message.type === "host_link") {
    if (message.type === "not_allowed" && message.request !== "resume_session") return;
    if (message.type === "host_link" && message.state === "connected") return;
    const why =
      message.type === "not_allowed"
        ? "Cannot resume the session: only the owner of this Hive resumes its sessions"
        : `Cannot resume the session: the link to ${message.host} is down`;
    const host = message.host ?? null;
    for (const [id, waiting] of resuming) if (waiting.host === host) settle(id, why);
    return;
  }
  const why =
    message.type === "terminal_opened"
      ? null
      : message.type === "terminal_exited"
        ? RESUME_ENDED
        : message.message;
  if (!settle(message.channel, why) && message.type === "resume_session_failed") {
    refusedEarly.set(message.channel, message.message);
  }
}

/** Waits for the service's answer to the resume on terminal `id`, on `host`: why not, or null. */
const answered = (id: number, host: string | null) =>
  new Promise<string | null>((done) => {
    const early = refusedEarly.get(id);
    refusedEarly.delete(id);
    if (early !== undefined) return done(early);
    // Answered already: the store has its `terminal_opened`, or its end.
    const known = useHive.getState().terminals[id];
    if (known) return done(known.exited ? RESUME_ENDED : null);
    resuming.set(id, { done, host });
  });

/**
 * Resumes a listed session in a new terminal, or starts a new session from it (32.8q): the
 * service picks the account, moves its log and types its resume command; the tab comes once it
 * answers, its output kept meanwhile. Rejects with an error `resumeRefused` tells when it does not open (refused,
 * ended, its link down). A chat resumed at launch takes no focus (`focus` false, 28.27:
 * `addTab`).
 */
export const resumeTerminal = (
  resume: SessionResume,
  // The host it runs on (26.18: null for this Mac); the host shown when not given.
  host: string | null = useHive.getState().host,
  focus = true,
): Promise<number> =>
  startTerminal(
    resume.cwd,
    async (term, onData) => {
      const id = await transport.resumeSession(resume, term.cols, term.rows, onData, host);
      const why = await answered(id, host);
      if (why === null) return id;
      const refused = new Error(why);
      refusals.add(refused);
      throw refused;
    },
    host,
    focus,
  );

/**
 * Terminal `id` back in a page that does not have it (`terminal_kept`): one the app kept through
 * a WebContent crash (18.21), or one a remote service kept while the app was gone (26.16), whose
 * ring the service replays. A new Terminal and tab take its output from now on, then it is
 * redrawn ({@link redraw}) and resized again once its pane is fitted. Its tab takes no focus
 * (28.27: `addTab`).
 */
export const reattachTerminal = (
  id: number,
  cwd: string,
  host?: string,
  // A terminal it watched (29.14a): read-only again, its size its driver's.
  watched?: SharedTerminal,
): Promise<number> =>
  startTerminal(
    cwd,
    async (term, onData) => {
      if (watched) term.resize(...watchSize(watched.cols, watched.rows));
      await transport.attachTerminal(id, onData);
      if (!watched) redraw(id, term);
      return id;
    },
    host ?? null,
    false,
    watched,
  );

/**
 * Terminal `id`, which this page shows, attached again after a reconnect (26.16,
 * `terminal_reattached`): redrawn over the output replayed to it.
 */
export function redrawTerminal(id: number): void {
  const term = terminal(id);
  if (term) redraw(id, term);
}

/**
 * A resize one column wider and back (26.16, Q9): the program gets SIGWINCH and a full-screen
 * one (Claude Code) draws its whole screen again; the service keeps no screen to restore.
 */
function redraw(id: number, term: Terminal): void {
  void transport.resizeTerminal(id, term.cols + 1, term.rows);
  void transport.resizeTerminal(id, term.cols, term.rows);
}

/** A Terminal and its tab, for the channel `connect` resolves with. */
async function startTerminal(
  cwd: string,
  connect: (term: Terminal, onData: (bytes: Uint8Array) => void) => Promise<number>,
  // The host it runs on (26.18: null for this Mac), as its request went: never the one shown
  // since (26.18 review).
  host: string | null,
  // Whether its tab takes the focus (`addTab`).
  focus = true,
  // A shared service's terminal it only watches (29.14a): read-only, at its driver's size.
  watched?: SharedTerminal,
): Promise<number> {
  const term = new Terminal({
    allowProposedApi: true, // registerCharacterJoiner, unicode
    // macOS: Option-drag selects even inside a program that takes the mouse (a TUI).
    macOptionClickForcesSelection: true,
    linkHandler: LINKS,
    ...termOptions(useHive.getState()),
  });
  // Emoji and other wide characters take two cells, as macOS draws them (18.39); before any output.
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  // Before any output: the first prompt is marked too.
  const marks = new Marks(term);
  // 0 until the service answers (terminal channels start at 1): output can come first.
  let id = 0;
  let unacked = 0;
  // An exited terminal keeps its cursor hidden (`onExited`), whatever output arrives after the
  // exit: `CSI ? 25 h` alone is dropped; among other modes, the cursor is hidden again after it.
  term.parser.registerCsiHandler({ prefix: "?", final: "h" }, (params) => {
    if (!params.includes(25) || !useHive.getState().terminals[id]?.exited) return false;
    if (params.length === 1) return true;
    term.write("\x1b[?25l");
    return false;
  });
  // Hidden terminals parse their output too, so they keep acknowledging it.
  const written = (bytes: number) => {
    unacked += bytes;
    if (!id || unacked < ACK_BYTES || useHive.getState().terminals[id]?.exited) return;
    void transport.ackTerminal(id, unacked);
    unacked = 0;
  };
  try {
    id = await connect(term, (bytes) => {
      term.write(bytes, () => written(bytes.length));
      const entry = entries.get(id);
      if (entry?.ending) sayExit(entry);
    });
  } catch (error) {
    term.dispose();
    throw error;
  }
  const fit = new FitAddon();
  term.loadAddon(fit);
  const search = new SearchAddon();
  term.loadAddon(search);
  term.loadAddon(new PathLinks(id));
  const accent = new AccentKey(term);
  const held = new HeldKey(term);
  term.onData((typed) => {
    const s = useHive.getState();
    const data = held.through(accent.through(typed));
    // A remote's terminal takes no input while its link is down (26.18): its overlay says so.
    // Only its driver's reaches it (29.14a, 29.14b): a watcher's goes nowhere.
    if (data && drivesIt(id) && !s.terminals[id]?.exited && !linkDown(s, host)) {
      void transport.writeTerminal(id, data);
    }
  });
  term.onResize(({ cols, rows }) => {
    if (drivesIt(id)) void transport.resizeTerminal(id, cols, rows);
  });
  term.attachCustomKeyEventHandler((event) => {
    held.key(event);
    // A key pressed in a terminal another app drives says who does (29.14b).
    if (event.type === "keydown" && !MODIFIERS.has(event.key) && !drivesIt(id)) driveNote(id);
    return keys(term, marks, accent, event);
  });
  const el = document.createElement("div");
  // Before xterm's own listeners, on its textarea inside the pane. What is typed or pasted in a
  // field laid over the pane (its search, the resume card's note, 36.12) is that field's.
  const typed = <K extends keyof HTMLElementEventMap>(
    type: K,
    take: (event: HTMLElementEventMap[K]) => void,
  ) =>
    el.addEventListener(type, (event) => inTerminal(event.target) && take(event), {
      capture: true,
    });
  typed("compositionstart", () => held.started());
  typed("compositionupdate", (event) => held.updated(event.data));
  typed("compositionend", (event) => {
    accent.ended(event.data);
    held.ended(event.data);
  });
  typed("input", (event) => held.input(event as InputEvent));
  el.className = "terminal-pane";
  el.dataset.terminal = String(id);
  el.hidden = true;
  el.addEventListener("focusin", () => focusPane(id));
  // An Option released while the terminal had no focus never sends its keyup here.
  el.addEventListener("focusout", () => {
    optionsDown.clear();
    held.close();
    accent.release();
  });
  // A click in the pane is never the accent menu's (its own window): the menu closes, and a
  // dead ~ it commits is no ~ (29.22).
  el.addEventListener(
    "mousedown",
    () => {
      held.close();
      accent.release();
    },
    { capture: true },
  );
  typed("paste", (event) => onPaste(term, event));
  copyOnSelect(term, el);
  const watchedOn = watched ? host : undefined;
  entries.set(id, { id, term, fit, search, el, webgl: null, marks, watched, watchedOn });
  if (watched) {
    // Read-only: what is typed goes nowhere, and its size is its driver's.
    term.options.disableStdin = true;
    labelWatched(el, watched);
  }
  addTab(id, cwd, host ?? undefined, focus);
  return id;
}

/**
 * Watches `shared`, a shared service's terminal (29.14a), read-only in a tab of its own: its
 * screen at its driver's size, scaled to fit, with "120×40 · alice". Closing the tab stops
 * watching it; the terminal stays its driver's.
 */
export const watchTerminal = (
  shared: SharedTerminal,
  host: string | null = useHive.getState().host,
): Promise<number> =>
  startTerminal(
    shared.cwd,
    async (term, onData) => {
      term.resize(...watchSize(shared.cols, shared.rows));
      const id = await transport.watchTerminal(shared.id, shared.cwd, onData, host);
      // Its service-wide id, as presence names it (29.14b).
      useHive.setState((s) => {
        const fresh = { id, exited: false, code: null, unhooked: false };
        const known = s.terminals[id] ?? { ...fresh, worktree: null, account: null };
        const terminal = { ...known, shared: shared.id };
        return { terminals: { ...s.terminals, [id]: terminal } };
      });
      return id;
    },
    host,
    true,
    shared,
  );

/**
 * A new "chat": a terminal in `cwd` with `claude` (and `args`, e.g. `--resume <id>`) typed
 * into it as the user would, as the Claude `account` when given; from then on Hive only
 * observes it.
 */
export const openClaude = (
  cwd: string,
  args = "",
  account?: AccountDir,
  host?: string | null,
  // Whether its tab takes the focus: a chat resumed at launch does not (28.27).
  focus = true,
): Promise<number> => openWith(cwd, `claude${args && ` ${args}`}`, account, host, focus);

/**
 * For a click or key that opens a terminal (`openTerminal`, `openClaude`, `openWith`,
 * `splitTerminal`), 9.21: a failure is shown as an error toast, never swallowed.
 */
export const showOpenFailure = (open: Promise<unknown>) =>
  void showFailure(open, "Cannot open a terminal");

/** A terminal in `cwd` with `command` typed into it and Enter pressed, as the user would. */
export async function openWith(
  cwd: string,
  command: string,
  account?: AccountDir,
  // The host it runs on (26.18: null for this Mac); the host shown when not given.
  host?: string | null,
  focus = true,
): Promise<number> {
  const id = await openTerminal(cwd, account, host, focus);
  await transport.writeTerminal(id, `${command}\r`);
  return id;
}

/** macOS' line keys (17.14, D17.2): Cmd + the key sends the shell this. */
const MAC_LINE_KEYS: Record<string, string> = {
  ArrowLeft: "\x01", // line start (Ctrl+A)
  ArrowRight: "\x05", // line end (Ctrl+E)
  Backspace: "\x15", // delete to the line start (Ctrl+U)
};

/** macOS' prompt keys (17.25): Cmd + the key jumps to the previous or next prompt. */
const MAC_JUMP_KEYS: Record<string, -1 | 1> = { ArrowUp: -1, ArrowDown: 1 };

/** macOS' Fn + an arrow (18.34, D18.10): the keys it sends, and how each scrolls the scrollback. */
const MAC_SCROLL_KEYS: Record<string, (term: Terminal) => void> = {
  PageUp: (term) => term.scrollPages(-1),
  PageDown: (term) => term.scrollPages(1),
  Home: (term) => term.scrollToTop(),
  End: (term) => term.scrollToBottom(),
};

/** The terminal's own macOS keys, for the settings' Keyboard section. */
export const MAC_TERMINAL_KEYS: readonly { label: string; keys: string }[] = [
  { label: "Clear the terminal", keys: "⌘K" },
  { label: "Jump to the previous prompt", keys: "⌘↑" },
  { label: "Jump to the next prompt", keys: "⌘↓" },
  { label: "Go to the start of the line", keys: "⌘←" },
  { label: "Go to the end of the line", keys: "⌘→" },
  { label: "Delete to the start of the line", keys: "⌘⌫" },
  { label: "Scroll a page up", keys: "fn↑" },
  { label: "Scroll a page down", keys: "fn↓" },
  { label: "Scroll to the top", keys: "fn←" },
  { label: "Scroll to the bottom", keys: "fn→" },
];

/**
 * On macOS, Fn + an arrow (`MAC_SCROLL_KEYS`) scrolls the scrollback; in the alternate screen
 * (vim, less, Claude Code) it is the program's, as everywhere.
 */
function macScroll(term: Terminal, event: KeyboardEvent): boolean {
  const scroll = Object.hasOwn(MAC_SCROLL_KEYS, event.key) ? MAC_SCROLL_KEYS[event.key] : undefined;
  const modified = event.ctrlKey || event.metaKey || event.altKey || event.shiftKey;
  const alternate = term.buffer.active.type === "alternate";
  if (!isMac() || event.type !== "keydown" || modified || !scroll || alternate) return false;
  event.preventDefault();
  scroll(term);
  return true;
}

/**
 * On macOS, Cmd + an arrow or Backspace (`MAC_LINE_KEYS`), ⌘K (clear) or ⌘↑ / ⌘↓ (the previous
 * or next prompt, 17.25): done, never typed.
 */
function macKey(term: Terminal, marks: Marks, event: KeyboardEvent): boolean {
  const plain = commandKey(event) && !event.shiftKey && !event.altKey;
  if (!isMac() || event.type !== "keydown" || !plain) return false;
  const send = MAC_LINE_KEYS[event.key];
  const jump = MAC_JUMP_KEYS[event.key];
  const clear = event.key.toUpperCase() === "K";
  if (send === undefined && jump === undefined && !clear) return false;
  event.preventDefault();
  if (jump !== undefined) marks.jump(jump);
  else if (send === undefined) marks.clear();
  else term.input(send);
  return true;
}

/**
 * A dead key then a key it does not combine with, on macOS (29.7: ´ then t on a Brazilian
 * layout, the apostrophe of "don't"; " then x; ~ then /). WebKit commits the accent's
 * composition first, which xterm sends, then gives the next key a keydown with the dead key's
 * own code and both characters as its key ("'t"). Left to xterm, that keydown sent the accent
 * again and its key was lost ("''"). It is taken here and only its own character is sent: at
 * once when xterm already sent the accent, else inside xterm's data right after the accent,
 * whatever comes first or with it (a next key, more accents xterm sends in one piece).
 */
class AccentKey {
  /** The text of the composition that ended last, until the next keydown. */
  private text = "";
  /**
   * The accent of the composition that ended last while xterm has not sent it, until a key is
   * taken after it (it then waits in `waiting`). One only: an accent xterm never sends (a blur
   * right after it) is replaced by the next, never left behind to take a later key (29.21).
   */
  // Two identical accents both unsent in one task share this slot, so a key taken after the
  // second could follow the first (`'t'` for `''t`): practically unreachable, since xterm
  // sends each composition on the next task and a dead key's keydown never comes in between.
  private unsent = "";
  /**
   * The accents xterm has not sent yet, oldest first, each with what goes for it (`out`: the
   * accent, or `~` / `^` for the dead ~'s `˜` / ^'s `ˆ`, `DEAD_KEYS`) and the key taken after it.
   */
  private readonly waiting: AccentWaiting[] = [];
  /** A `DEAD_KEYS` accent xterm sent, held back until the next key says what it is (29.22). */
  private held = "";

  constructor(private readonly term: Terminal) {}

  /** A composition ended with `data`, which xterm sends next. */
  ended(data: string): void {
    this.text = data;
    this.unsent = accentText(data) ? data : "";
  }

  /**
   * What goes to the PTY for `data` xterm sends: each waiting accent it starts with, followed
   * by the key taken after it. Anything else (a key Hive sends itself, a focus report) passes
   * as it is, and the accents keep waiting. A `DEAD_KEYS` accent is held back (`held`).
   */
  through(data: string): string {
    // Whatever xterm sends after the held accent (a paste, its own reports) goes after it (29.23).
    let out = this.held;
    this.held = "";
    let left = data;
    while (this.waiting[0] && left.startsWith(this.waiting[0].accent)) {
      const { accent, out: sent, rest } = this.waiting.shift() as AccentWaiting;
      out += sent + rest;
      left = left.slice(accent.length);
    }
    // The accent alone only: held back with more after it, it would go after that.
    if (isMac() && DEAD_KEYS.has(this.unsent) && left === this.unsent) {
      this.held = left;
      left = "";
    }
    // The last accent is sent (with others xterm sends in one piece, or after them).
    if (this.unsent && (this.held || left.includes(this.unsent))) this.unsent = "";
    return out + left;
  }

  /**
   * A `DEAD_KEYS` accent goes as the layout gave it (any other key, focus loss, a click): held
   * back, at once; not sent yet (xterm sends it inside that key's keydown), as xterm sends it.
   */
  release(): void {
    if (DEAD_KEYS.has(this.unsent)) this.unsent = "";
    const held = this.held;
    this.held = "";
    if (held) this.term.input(held);
  }

  /**
   * Takes the keydown of that shape only: after an accent (`accentText`), a key of the accent
   * and exactly one more code point, neither composing nor with Cmd or Ctrl. True when taken.
   */
  keydown(event: KeyboardEvent): boolean {
    if (event.type !== "keydown") return false;
    const text = this.text;
    this.text = "";
    const [first, next, ...more] = [...event.key];
    const plain = !composing(event) && !event.metaKey && !event.ctrlKey;
    if (!isMac() || !accentText(text) || !plain || first !== text || !next || more.length) {
      this.release();
      return false;
    }
    event.preventDefault();
    // The dead ~ or ^ before a key it does not combine with is a ~ or ^ (29.22, 29.23).
    const out = DEAD_KEYS.get(text) ?? text;
    if (this.held) {
      this.held = "";
      return this.send(out + next);
    }
    // xterm sent its accent already.
    if (!this.unsent) return this.send(next);
    // Bounded: past that many in one task, those before go out first, in order.
    if (this.waiting.length >= MAX_WAITING) this.flush();
    this.waiting.push({ accent: this.unsent, out, rest: next });
    this.unsent = "";
    // Never lost: one xterm never sent as it was (its data did not start with it) goes out on
    // a later task, after xterm's own send of the composition, which was asked for first.
    setTimeout(() => this.flush(), 0);
    return true;
  }

  /**
   * Sends what is still waiting, in order (`keydown`): each key, after the `~` or `^` of a
   * `DEAD_KEYS` accent (29.23), whether xterm never sent its `˜` / `ˆ` or sent it otherwise (not
   * first in its data: a paste in the same task gives `X˜~/`, recorded, as 29.21's paste case);
   * any other accent xterm sent otherwise went as it was, and only its key goes.
   */
  private flush(): void {
    const rests = this.waiting
      .splice(0)
      .map(({ accent, out, rest }) => (out === accent ? rest : out + rest));
    if (rests.join("")) this.term.input(rests.join(""));
  }

  private send(next: string): true {
    this.term.input(next);
    return true;
  }
}

/**
 * Press and hold on macOS (29.20): a letter held down shows macOS' accent menu, and the letter
 * picked there replaces the held one. xterm sent the held letter at its keydown; the pick came
 * either as a plain input (by its number, which xterm never sends while that key is down, or by
 * the mouse, which xterm sends after the letter) or as a composition xterm sends after the
 * letter (by the arrows and Return). Hive sends a Backspace (DEL, what xterm's Backspace sends)
 * then the letter picked, once, as Terminal.app erases the held letter; a program reading raw
 * keys gets both, and a DEL cannot undo what the held letter did there. Escape (a composing
 * keydown xterm never sends), focus loss, a click in the pane or any other key closes the menu.
 */
class HeldKey {
  /** The letter of the last keydown that typed one, while that key is down. */
  private down = "";
  /** That letter once a repeat of it went to the menu (a composing keydown): the menu is up. */
  private held = "";
  /** The held letter while the composition going on is the menu's (the arrows'). */
  private menu = "";
  /** What the menu's composition committed, for xterm's next send only. */
  private picked: { text: string; held: string } | null = null;

  constructor(private readonly term: Terminal) {}

  /** Every key event xterm gets: any other key typed closes the menu. */
  key(event: KeyboardEvent): void {
    // Case aside: Shift may be released first (keydown `A`, keyup `a`).
    if (event.type === "keyup" && event.key.toLowerCase() === this.down.toLowerCase()) {
      this.down = "";
    }
    if (event.type !== "keydown") return;
    if (event.keyCode !== COMPOSING) {
      this.close();
      this.down = isMac() && /^\p{L}$/u.test(event.key) ? event.key : "";
    } else if (event.key === "Escape") this.close();
    else if (this.down && event.key === this.down) this.held = this.down;
  }

  /** The menu is closed (Escape, focus loss, a click in the pane, another key). */
  close(): void {
    this.held = "";
  }

  /** A composition starts: the menu's when it is up. */
  started(): void {
    this.menu = this.held;
  }

  /** A composition shows `data`: a dead key's accent is not the menu's (it closed it). */
  updated(data: string): void {
    if (!this.menu || !accentText(data)) return;
    this.menu = "";
    this.held = "";
  }

  /** A composition ended with `data`: the menu's pick, when it was the menu's. */
  ended(data: string): void {
    if (!this.menu) return;
    this.picked = { text: data, held: this.menu };
    this.menu = "";
    this.held = "";
  }

  /** An input: a pick by its number or the mouse while the menu is up, sent after a DEL. */
  input(event: InputEvent): void {
    const data = event.data;
    if (!this.held || event.inputType !== "insertText" || event.isComposing || !data) return;
    this.held = "";
    // xterm never sends it, nor finds it in its field later.
    event.stopImmediatePropagation();
    const area = event.target as HTMLTextAreaElement;
    if (area.value.endsWith(data)) area.value = area.value.slice(0, -data.length);
    this.term.input(`\x7f${data}`);
  }

  /**
   * What goes to the PTY for `data` xterm sends: the menu's pick after a DEL; the held letter
   * itself (the arrows then Escape commit it again) not at all. Only xterm's next send: a pick
   * it never sent (an empty one, a focus loss) leaves nothing behind.
   */
  through(data: string): string {
    const picked = this.picked;
    this.picked = null;
    if (!picked?.text || !data.startsWith(picked.text)) return data;
    if (picked.text === picked.held) return data.slice(picked.text.length);
    return `\x7f${data}`;
  }
}

/** The keyCode of a keydown the input method takes (a composition's, the accent menu's). */
const COMPOSING = 229;

/** A key taken after an accent xterm has not sent yet (`AccentKey`). */
type AccentWaiting = { accent: string; out: string; rest: string };

/**
 * What the Brazilian layout's dead ~ and ^ commit before a key they do not combine with (U+02DC,
 * U+02C6), and what goes for each instead (29.22, 29.23).
 */
const DEAD_KEYS = new Map([
  ["˜", "~"],
  ["ˆ", "^"],
]);

/** At most that many keys wait for their accents (`AccentKey`); far more than a task takes. */
const MAX_WAITING = 64;

/**
 * The spacing accents macOS' dead keys commit, on the Brazilian layout (ˆ ˜ ´ ¨ `) and others
 * (ˇ ˉ ˘ ˙ ˚ ˛ ˝), 29.23. Only the U+02xx ones needed listing (ˆ ˇ ˉ are modifier letters, which
 * `\p{L}` rejects); a list, not that block, so its other modifier letters (ʰ), an IME's, stay
 * xterm's.
 */
const SPACING_ACCENTS = new Set(["ˆ", "˜", "´", "¨", "`", "ˇ", "ˉ", "˘", "˙", "˚", "˛", "˝"]);

/**
 * Whether a composition's text is an accent: one code point, not a letter (an IME's are), or a
 * spacing accent a dead key commits (`SPACING_ACCENTS`).
 */
const accentText = (text: string) =>
  [...text].length === 1 && (SPACING_ACCENTS.has(text) || !/\p{L}/u.test(text));

/** The Option keys held down (`AltLeft`, `AltRight`), for `optionMeta`. */
const optionsDown = new Set<string>();

/** Meta's key for each `event.code` past the letters, unshifted and shifted (a US layout, as xterm's). */
const META_KEYS = new Map(
  Object.entries({
    Digit1: "1!",
    Digit2: "2@",
    Digit3: "3#",
    Digit4: "4$",
    Digit5: "5%",
    Digit6: "6^",
    Digit7: "7&",
    Digit8: "8*",
    Digit9: "9(",
    Digit0: "0)",
    Minus: "-_",
    Equal: "=+",
    BracketLeft: "[{",
    BracketRight: "]}",
    Backslash: "\\|",
    Semicolon: ";:",
    Quote: "'\"",
    Comma: ",<",
    Period: ".>",
    Slash: "/?",
    Backquote: "`~",
    Space: "  ",
  }),
);

/**
 * On macOS, an Option key the settings make Meta (`option_as_meta`, D20.1) + a key sends Esc and
 * the key without Option (`event.code`, Shift kept: ⌥P → `\x1bp`); the other Option falls
 * through to xterm, which types the accent or symbol (⌥C → `ç`, dead keys).
 */
function optionMeta(term: Terminal, event: KeyboardEvent): boolean {
  if (event.code === "AltLeft" || event.code === "AltRight") {
    if (event.type === "keydown") optionsDown.add(event.code);
    if (event.type === "keyup") optionsDown.delete(event.code);
    return false;
  }
  const side = useHive.getState().settings.terminal.option_as_meta;
  const meta =
    side === "both" ||
    (side === "left" && optionsDown.has("AltLeft")) ||
    (side === "right" && optionsDown.has("AltRight"));
  const letter = /^Key([A-Z])$/.exec(event.code)?.[1];
  const pair = letter ? letter.toLowerCase() + letter : META_KEYS.get(event.code);
  const plain = event.altKey && !event.ctrlKey && !event.metaKey;
  if (!isMac() || event.type !== "keydown" || !plain || !meta || !pair) return false;
  event.preventDefault();
  term.input(`\x1b${pair[event.shiftKey ? 1 : 0]}`);
  return true;
}

/**
 * Ctrl+Shift+C copies the selection, Ctrl+Shift+V pastes (#35); on macOS Cmd+C (Ctrl+C's
 * interrupt with nothing selected, 18.2) and Cmd+V, and Ctrl+C stays the shell's, plus macOS'
 * own keys (`macKey`). Every other key is the shell's.
 */
function keys(term: Terminal, marks: Marks, accent: AccentKey, event: KeyboardEvent): boolean {
  const done =
    accent.keydown(event) ||
    intercept(event) ||
    macKey(term, marks, event) ||
    macScroll(term, event);
  if (done || optionMeta(term, event)) return false;
  const chord = commandKey(event) && event.shiftKey !== isMac() && !event.altKey;
  const clipboard = CLIPBOARD_KEYS.get(event.key.toUpperCase());
  if (event.type !== "keydown" || !chord || !clipboard) return true;
  clipboard(term, event);
  return false;
}

/**
 * The clipboard chords of `keys`, by key: Ctrl+Shift+C / Ctrl+Shift+V, ⌘C / ⌘V on macOS. The
 * terminal never types them.
 */
const CLIPBOARD_KEYS = new Map<string, (term: Terminal, event: KeyboardEvent) => void>([
  [
    "C",
    (term, event) => {
      // Nothing else copies: neither the Edit menu's Copy nor the browser's.
      event.preventDefault();
      // 18.2: on macOS ⌘C with nothing selected interrupts, as Ctrl+C does (iTerm2, Ghostty);
      // it never both copies and interrupts.
      if (isMac() && !term.hasSelection()) term.input("\x03");
      else copy(term);
    },
  ],
  [
    "V",
    (term, event) => {
      // 17.8: on macOS Cmd+V is left to WebKit, whose paste (the Edit menu's) reaches xterm's
      // textarea as a paste event, bracketed paste kept; reading the clipboard from script
      // would show WebKit's "Paste" bubble whenever another app filled it. `onPaste` takes
      // that event first, for files copied in Finder (18.3).
      if (isMac()) return;
      // The browser's own paste (Ctrl+Shift+V) would paste a second time.
      event.preventDefault();
      paste(term);
    },
  ],
]);

/** Copies the terminal's selection, if any (Ctrl+Shift+C, ⌘C, the terminal menu's Copy). */
function copy(term: Terminal): void {
  if (term.hasSelection()) void navigator.clipboard.writeText(term.getSelection());
}

/**
 * Pastes the clipboard as Ctrl+Shift+V does, bracketed when the shell asked. It is read from
 * script: WebKit asks first, with its "Paste" bubble, when another app filled the clipboard,
 * and a refused read pastes nothing. On macOS files copied in Finder paste their paths, as
 * ⌘V's do (`onPaste`, 18.3).
 */
function paste(term: Terminal): void {
  // Both asked at once: the read must start inside the click or key that asked for it.
  const files = isMac() ? copiedFiles() : Promise.resolve("");
  void navigator.clipboard.readText().then(
    async (text) => term.paste((await files) || text),
    () => {},
  );
}

/**
 * The files copied in Finder as pasting them types them (18.3): their quoted paths, each
 * followed by a space, read by the app side; empty when there are none or where the app cannot
 * read the clipboard (the browser).
 */
const copiedFiles = () => transport.pastedFiles().catch(() => "");

/**
 * The paste event of WebKit's own paste (⌘V on macOS, 17.8), seen before xterm's listener.
 *
 * - WebKit would also insert the text into xterm's hidden textarea after xterm pasted it, where
 *   it stayed until the next paste: cancelled, xterm pastes it alone.
 * - Files copied in Finder (18.3): WebKit gives a page only their names (`files` without a
 *   path, no text), so xterm pasted an empty paste, which Claude Code takes as "read the clipboard's
 *   image" (Finder puts the file's icon there) and a shell shows as nothing. On macOS their
 *   paths, read by the app side, are pasted instead, bracketed when the program asked, never
 *   with Enter. Without any (an image copied, or a screenshot sent to the clipboard) the
 *   event's own text is pasted, empty for an image: Claude Code then reads the image itself,
 *   as after its own Ctrl+V or Terminal.app's ⌘V.
 */
function onPaste(term: Terminal, event: ClipboardEvent): void {
  event.preventDefault();
  const data = event.clipboardData;
  if (!isMac() || !data?.files.length) return;
  event.stopPropagation();
  // Read now: the event's data is gone once it was handled.
  const text = data.getData("text/plain");
  void copiedFiles().then((files) => term.paste(files || text));
}

/**
 * Whether `target` is in a terminal itself: its pane also holds what is laid over it (its search,
 * the resume card), whose keys, pastes, menu and focus are their own.
 */
export const inTerminal = (target: EventTarget | null): boolean =>
  target instanceof Element && target.closest(".xterm") !== null;

/**
 * The terminal menu (17.20): the terminal whose pane holds `target` (what was right-clicked)
 * and whether it has a selection to copy; null outside every pane.
 */
export function terminalAt(target: EventTarget | null): { id: number; selection: boolean } | null {
  const pane = target instanceof Element ? target.closest<HTMLElement>(".terminal-pane") : null;
  const id = Number(pane?.dataset.terminal);
  const term = terminal(id);
  return term ? { id, selection: term.hasSelection() } : null;
}

/** Terminal `id`'s prompts and commands. */
export const marksOf = (id: number): Marks | undefined => entries.get(id)?.marks;

/** The command whose bar (17.25) holds `target`, and its terminal; null anywhere else. */
export function commandAt(target: EventTarget | null): { id: number; block: Block } | null {
  const bar = target instanceof Element ? target.closest(".shell-mark") : null;
  const id = Number(bar?.closest<HTMLElement>(".terminal-pane")?.dataset.terminal);
  const block = bar && marksOf(id)?.at(bar);
  return block ? { id, block } : null;
}

/** Whether `c` is a C0 or C1 control character or DEL (Rust's `char::is_control`). */
const control = (c: string) => {
  const code = c.charCodeAt(0);
  return code < 0x20 || (code >= 0x7f && code <= 0x9f);
};

/**
 * Files dropped from Finder (18.1): `text`, their shell-quoted paths, is pasted into the
 * terminal whose pane is at (`x`, `y`), found as the terminal menu finds it, bracketed when
 * the program asked and never with Enter; that terminal takes the keyboard. A drop anywhere
 * else (the sidebar, a dialog over the pane, a file tab) is ignored. True when it was typed.
 * A text with a control character is refused: the program would read it as keys (an escape
 * ending the bracketed paste, Enter); the app side never sends one.
 */
export function dropFiles(text: string, x: number, y: number): boolean {
  if ([...text].some(control)) return false;
  const at = terminalAt(document.elementFromPoint(x, y));
  const term = at && terminal(at.id);
  if (!term) return false;
  // A remote's terminal (26.18): the paths are this Mac's, which its host does not have.
  const host = useHive.getState().tabs.find((t) => t.id === at.id)?.host;
  if (host) {
    showNotice("error", `Files from this Mac cannot be dropped into a terminal on ${host}`);
    return false;
  }
  term.paste(text);
  term.focus();
  return true;
}

/**
 * The terminal menu's Copy, Paste and Clear (17.20), as their keys do (Clear as ⌘K); the
 * terminal keeps the keyboard.
 */
export function terminalAction(id: number, action: "copy" | "paste" | "clear"): void {
  const entry = entries.get(id);
  if (!entry) return;
  const { term } = entry;
  if (action === "copy") copy(term);
  else if (action === "paste") paste(term);
  else entry.marks.clear();
  term.focus();
}

/**
 * Copy on select (6.2) copies when the mouse button that made the selection is released,
 * wherever that is: a user gesture, without which WebKit may refuse `writeText` (17.8).
 */
function copyOnSelect(term: Terminal, el: HTMLElement): void {
  const copy = () => {
    const on = useHive.getState().settings.terminal.copy_on_select;
    if (on && term.hasSelection()) void navigator.clipboard.writeText(term.getSelection());
  };
  el.addEventListener(
    "mousedown",
    (event) => {
      if (!inTerminal(event.target)) return;
      window.addEventListener("mouseup", copy, { capture: true, once: true });
    },
    { capture: true },
  );
}

/**
 * Search matches (17.21), drawn over the text in the theme's search colours (30.5: opaque, as
 * xterm wants them); none until the service sends a theme.
 */
function matches(s: ThemeState): ISearchOptions["decorations"] {
  const colors = shownTheme(s)?.terminal.colors;
  if (!colors) return undefined;
  const of = (name: string) => colors[name] ?? "";
  return {
    matchBackground: of("matchBackground"),
    activeMatchBackground: of("activeMatchBackground"),
    activeMatchBorder: of("activeMatchBorder"),
    matchOverviewRuler: of("matchOverviewRuler"),
    activeMatchColorOverviewRuler: of("activeMatchColorOverviewRuler"),
  };
}

/** What a search found: the current match (from 0, -1 for none) and how many there are. */
export type SearchResults = { index: number; count: number };

/**
 * Searches terminal `id`'s scrollback and screen for `text` (17.21), as terminals do: up, from
 * the bottom (the newest output) to the oldest match, or down with `newer`. A changed `text`
 * first tries to keep the current match (typing); `restart` starts again from the bottom.
 * Every match is highlighted; `onSearchResults` hears the count. No text clears the search.
 */
export function searchTerminal(
  id: number,
  text: string,
  options: { caseSensitive: boolean; newer?: boolean; restart?: boolean },
): void {
  const entry = entries.get(id);
  if (!entry) return;
  if (!text) {
    entry.search.clearDecorations();
    return;
  }
  if (options.restart) {
    entry.term.clearSelection();
    // The addon compares new options with the ones it has just stored, so a changed case alone
    // would keep the old matches: forgetting the search makes it count them again.
    entry.search.clearDecorations();
  }
  const find = {
    caseSensitive: options.caseSensitive,
    decorations: matches(useHive.getState()),
  };
  if (options.newer) entry.search.findNext(text, find);
  else entry.search.findPrevious(text, find);
}

/** Calls `listener` with each new result of terminal `id`'s searches. Returns the cleanup. */
export function onSearchResults(id: number, listener: (results: SearchResults) => void) {
  const event = entries
    .get(id)
    ?.search.onDidChangeResults(({ resultIndex, resultCount }) =>
      listener({ index: resultIndex, count: resultCount }),
    );
  return () => event?.dispose();
}

/** Ends terminal `id`'s search: no match highlighted, and the keyboard back in the terminal. */
export function endSearch(id: number): void {
  const entry = entries.get(id);
  entry?.search.clearDecorations();
  entry?.term.focus();
}

/** The element terminal `id` renders in (the search bar sits over it), once it was opened. */
export const paneOf = (id: number): HTMLElement | undefined => entries.get(id)?.el;

/**
 * Closes terminal `id`'s tab. One still running is held by the service for its Undo (36.20): its
 * screen stays, hidden, taking and acknowledging its output, until `closedTerminal` says it is
 * over. One that exited, or that this app only watches, is dropped at once.
 */
export function closeTerminal(id: number): void {
  const entry = entries.get(id);
  const { exited } = useHive.getState().terminals[id] ?? {};
  if (entry && !entry.watched && !exited && rememberTerminal(id)) {
    if (shown.includes(id)) hide(entry);
    transport.holdTerminal(id).catch(() => dropClosed((tab) => tab.id === id));
  } else {
    // A watched one is its driver's: this app only stops watching it (29.14a).
    if (entry?.watched) void transport.unwatchTerminal(id);
    else if (!exited) void transport.closeTerminal(id);
    drop(id);
  }
  shown = shown.filter((s) => s !== id);
  removeTab(id);
}

/** Drops terminal `id`'s xterm instance. */
function drop(id: number): void {
  const entry = entries.get(id);
  entry?.term.dispose();
  entry?.el.remove();
  entries.delete(id);
}

/** Drops the closed terminals that `are` over; which ones they were. */
function dropClosed(are: (tab: Tab) => boolean): number[] {
  const over = forgetTerminals(are);
  for (const id of over) drop(id);
  return over;
}

/**
 * What a service message says of the closed terminals: held, or over (a lost service's all are:
 * it ended them).
 */
export function closedTerminal(m: HostMessage): void {
  if (m.type === "terminal_held" && m.held) offerUndo(m.channel);
  else if (m.type === "terminal_held" || m.type === "terminal_exited")
    dropClosed((tab) => tab.id === m.channel);
  else if (m.type === "disconnected") dropClosed((tab) => !tab.host);
  else if (m.type === "host_link" && m.state !== "connected")
    dropClosed((tab) => tab.host === m.host);
}

/** Undo is no longer wanted (its notice dismissed): the closed terminals end now. */
export function dismissClosed(): void {
  for (const id of dropClosed(() => true)) void transport.closeTerminal(id);
  useHive.setState({ closed: [] });
}

/** Shows terminal `id` alone in the host (hiding the others), or none. */
export const showTerminal = (id: number | null) => showTerminals(id === null ? [] : [id], id);

/**
 * Shows `ids` in the host, left to right (two make a split), hiding every other terminal, and
 * gives `focus` the keyboard, unless a field laid over that very pane has it: a click there makes
 * the pane the focused one, and what is typed next is the field's (36.12).
 */
export function showTerminals(ids: number[], focus: number | null): void {
  for (const id of shown) {
    const entry = entries.get(id);
    if (entry && !ids.includes(id)) hide(entry);
  }
  shown = ids;
  if (!host) return;
  for (const [i, id] of ids.entries()) {
    const entry = entries.get(id);
    if (!entry) continue;
    if (entry.el.parentElement !== host) host.append(entry.el);
    entry.el.dataset.pane = ids.length > 1 ? (i === 0 ? "left" : "right") : "";
    entry.el.hidden = false;
    if (!entry.term.element) {
      entry.term.open(entry.el);
      entry.term.registerCharacterJoiner(ligatureRanges);
    }
    wake(entry);
    fitEntry(entry);
    // Its cells also change size on a display of another density, or as WebGL comes and goes.
    const screen = entry.el.querySelector(".xterm-screen");
    if (screen && entry.followedBy !== sizes) sizes?.observe(screen);
    entry.followedBy = sizes;
  }
  outline();
  const entry = focus === null ? undefined : entries.get(focus);
  const at = document.activeElement;
  if (entry && !(entry.el.contains(at) && !inTerminal(at))) entry.term.focus();
}

/**
 * Marks each shown pane whose agent needs the user (17.26) with that agent's state; the
 * stylesheet outlines it in the state's colour while the terminals are split.
 */
function outline(): void {
  const s = useHive.getState();
  for (const id of shown) {
    const el = entries.get(id)?.el;
    if (!el) continue;
    const state = paneAttention(s, id);
    if (state) el.dataset.attention = state;
    else delete el.dataset.attention;
  }
}

/** Refits every shown terminal to its pane. */
function fitShown(): void {
  for (const id of shown) {
    const entry = entries.get(id);
    if (entry) fitEntry(entry);
  }
}

/**
 * The size of a terminal's cells in device pixels, and the page's density: what a fit starts from
 * and never changes. In CSS pixels a cell of xterm's DOM renderer depends on how many there are
 * (it rounds the whole screen), so there a fit can undo the last one.
 */
function cells(term: Terminal): string {
  const { width, height } = renderCore(term)._renderService?.dimensions.device?.cell ?? {};
  return `${width}×${height} at ${devicePixelRatio}`;
}

/**
 * The screens of the shown terminals changed size with no change of the host. Those with other
 * cells (another display's density, WebGL gone or back) are refitted; the others changed by their
 * own fit and are only centred again, or the two would follow each other without end.
 */
function screensChanged(): void {
  for (const id of shown) {
    const entry = entries.get(id);
    if (!entry) continue;
    if (entry.fitted === cells(entry.term)) centre(entry);
    else fitEntry(entry);
  }
}

/**
 * The room left of a text `width` wide centred in `pane` (38.23), never negative: to the nearest
 * device pixel of the page at `density`, wherever the pane begins, so the text is drawn sharp.
 */
export function textInset(
  pane: { left: number; width: number },
  width: number,
  density: number,
): number {
  const left = pane.left + (pane.width - width) / 2;
  return Math.max(0, Math.round(left * density) / density - pane.left);
}

/** What `FitAddon` keeps beside the columns for xterm's scrollbar, in CSS pixels. */
const SCROLLBAR = 14;

/**
 * Fits a terminal to its pane and centres it there. One another app drives keeps the driver's
 * size (29.14b), as a watched one, and one in a pane squeezed to nothing (beside the panels of a
 * small window) the size it had until it has room: at `FitAddon`'s least, 2 columns or 1 row, its
 * program could draw nothing, and xterm 6, which does not draw such a pane, may take the resize
 * for the user scrolling up and follow no output any more.
 */
function fitEntry(entry: Entry): void {
  // Read before the fit: xterm measures its font again as it is resized, and columns counted with
  // the cells of before are to be counted again.
  const measured = cells(entry.term);
  const room = entry.fit.proposeDimensions();
  const squeezed = room && (room.cols <= 2 || room.rows <= 1);
  if (drivesIt(entry.id) && !squeezed) entry.fit.fit();
  entry.fitted = measured;
  centre(entry);
}

/**
 * Centres a terminal's text in its pane (38.23): what the columns leave, the scrollbar's room
 * included, is shared by the two sides. One at its driver's size is scaled down to fit the pane,
 * never above 100 % (29.14a, `watchScale`).
 */
function centre(entry: Entry): void {
  const own = drivesIt(entry.id);
  const screen = entry.el.querySelector<HTMLElement>(".xterm-screen");
  const xterm = entry.term.element;
  if (!screen || !xterm) return;
  const pane = entry.el.getBoundingClientRect();
  // Not laid out (under a file's tab): as it was, until it is shown again.
  if (pane.width === 0) return;
  const text = { width: screen.offsetWidth, height: screen.offsetHeight };
  const room = { width: Math.max(0, pane.width - SCROLLBAR), height: pane.height };
  const scale = own ? 1 : watchScale(room, text);
  const inset = textInset(pane, text.width * scale, devicePixelRatio);
  // The stylesheet moves the terminal by it, and lines up with the text what floats over it.
  entry.el.style.setProperty("--text-inset", `${inset}px`);
  // The screen is scaled, never its label; its scrollbar stays at the pane's edge.
  xterm.style.transformOrigin = "top left";
  xterm.style.transform = own ? "" : `scale(${scale})`;
  xterm.style.width = own ? "" : `${(pane.width - inset) / scale}px`;
}

/** The region name and the label a watched terminal's pane shows of `watched`. */
function labelWatched(el: HTMLElement, watched: SharedTerminal): void {
  const [cols, rows] = watchSize(watched.cols, watched.rows);
  const driver = watched.driver_name;
  el.setAttribute("role", "region");
  el.setAttribute("aria-label", `${driver}'s terminal, read-only`);
  const label = el.querySelector<HTMLElement>(".watched-label") ?? document.createElement("span");
  label.className = "watched-label";
  label.textContent = watchLabel(cols, rows, driver);
  label.title = `${cols} columns, ${rows} rows · ${driver} is driving`;
  el.append(label);
}

/** The keys that alone type nothing: pressed in a terminal it does not drive, they say nothing. */
const MODIFIERS = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock"]);

/**
 * Whether this app drives terminal `id` (29.14b): as the service last said (`driving`); with
 * no word of it, its own does and a watched one never.
 */
export function drivesIt(id: number): boolean {
  const driving = useHive.getState().terminals[id]?.driving;
  return driving ? driving.you : !entries.get(id)?.watched;
}

/** `cls`'s bar in terminal `id`'s pane, made empty, or a new one. */
function bar(entry: Entry, cls: string, label: string): HTMLElement {
  const old = entry.el.querySelector<HTMLElement>(`.${cls}`);
  const el = old ?? document.createElement("div");
  el.className = cls;
  el.setAttribute("role", "status");
  el.setAttribute("aria-label", label);
  el.replaceChildren();
  entry.el.append(el);
  return el;
}

/** A button of a pane's bar: `text`, doing `act`. */
function barButton(text: string, act: () => void): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "drive-action";
  button.textContent = text;
  button.addEventListener("click", act);
  return button;
}

/**
 * The quiet note in terminal `id`'s pane when a key is pressed there and another app drives it
 * (29.14b, spike §5.1): "Alice is driving · Ask to drive" in a terminal it watches, "· Take
 * back" in one of its own.
 */
export function driveNote(id: number): void {
  const entry = entries.get(id);
  const driving = useHive.getState().terminals[id]?.driving;
  if (!entry || !driving) return;
  const note = bar(entry, "drive-note", "Who drives");
  const who = document.createElement("span");
  who.textContent = `${driving.name} is driving`;
  note.append(who);
  // A Viewer never drives (29.13c's role): no "Ask to drive".
  const viewer = shownRole(useHive.getState()) === "viewer";
  if (!entry.watched) note.append(barButton("Take back", () => void transport.takeBack(id)));
  else if (!viewer) note.append(barButton("Ask to drive", () => void transport.askToDrive(id)));
}

/**
 * A teammate asks to drive terminal `id`, which this app drives (29.14b, `drive_asked`):
 * "Bob asks to drive · Hand over · Ignore" in its pane.
 */
export function showAsk(id: number): void {
  const entry = entries.get(id);
  const asked = useHive.getState().terminals[id]?.asked;
  if (!entry || !asked) return;
  const ask = bar(entry, "drive-ask", "Asked to drive");
  const who = document.createElement("span");
  who.textContent = `${asked.name} asks to drive`;
  const over = barButton("Hand over", () => {
    ask.remove();
    void transport.handOver(id, asked.by, asked.app);
  });
  ask.append(
    who,
    over,
    barButton("Ignore", () => ask.remove()),
  );
}

/**
 * Who drives terminal `id` changed (29.14b, `driving`): driven by this app, it takes input, is
 * fitted to its pane and says its size (the PTY keeps the old one until then); else it is
 * read-only, a watched one at its driver's size. The notes and the ask go.
 */
export function applyDriving(id: number): void {
  const entry = entries.get(id);
  if (!entry) return;
  const you = drivesIt(id);
  const driving = useHive.getState().terminals[id]?.driving;
  entry.term.options.disableStdin = !you;
  for (const el of entry.el.querySelectorAll(".drive-note, .drive-ask")) el.remove();
  const label = entry.el.querySelector<HTMLElement>(".watched-label");
  if (label) label.hidden = you;
  if (entry.watched && driving) {
    // Its region says whose it is and who drives it.
    const owner = entry.watched.opener_name;
    entry.el.setAttribute(
      "aria-label",
      you ? `${owner}'s terminal, you are driving` : `${driving.name}'s terminal, read-only`,
    );
  }
  if (you) {
    fitEntry(entry);
    void transport.resizeTerminal(id, entry.term.cols, entry.term.rows);
    // Handed one it watches, it may give it back (29.14b).
    if (entry.watched) {
      const give = bar(entry, "drive-note", "Who drives");
      const text = document.createElement("span");
      text.textContent = "You are driving";
      give.append(
        text,
        barButton("Give back", () => void transport.takeBack(id)),
      );
    }
  } else if (driving) {
    // At its driver's size (the PTY's), scaled to the pane, its own one too (spike §5.2).
    entry.term.resize(...watchSize(driving.cols, driving.rows));
    fitEntry(entry);
  }
}

/**
 * The `terminals` of the shared service on `host` (29.14a; null: this Mac's): each terminal
 * this page watches there follows its driver's size (and name) from now on, scaled again to
 * its pane. Another host's ids are another host's terminals.
 */
export function followWatched(terminals: SharedTerminal[], host: string | null): void {
  for (const entry of entries.values()) {
    const there = entry.watched && entry.watchedOn === host;
    const now = there && terminals.find((t) => t.id === entry.watched?.id);
    if (!now) continue;
    entry.watched = now;
    entry.term.resize(...watchSize(now.cols, now.rows));
    labelWatched(entry.el, now);
    fitEntry(entry);
  }
}

/**
 * Ctrl+Shift+D and the tab menu's "Split right" (6.11): tab `id` beside the next tab of its
 * worktree in the bar's order that is in no pair (20.5), or beside a new terminal there when it
 * has none; when `id` is already in a pair, that pair ends instead. A terminal goes beside
 * terminals only; a file beside any tab (25.1).
 */
export async function splitTerminal(id: PaneId | null): Promise<void> {
  const s = useHive.getState();
  if (id !== null && splitOf(s, id)) return unsplit(id);
  const file = id !== null && paneFile(s, id);
  if (file) {
    const free = (item: BarItem) =>
      item === file || (itemWorktree(s, item) === file.worktree && !splitOf(s, paneIdOf(item)));
    const same = inBarOrder(s, [...s.tabs, ...s.openFiles].filter(free));
    const next = same[(same.indexOf(file) + 1) % same.length] as BarItem;
    const right = next === file ? await openTerminal(file.worktree) : paneIdOf(next);
    return setSplit({ left: paneIdOf(file), right });
  }
  const tab = s.tabs.find((t) => t.id === id);
  if (!tab) return;
  const place = tabWorktree(s, tab);
  const same = inBarOrder(
    s,
    s.tabs.filter((t) => t === tab || (tabWorktree(s, t) === place && !splitOf(s, t.id))),
  );
  const next = same[(same.indexOf(tab) + 1) % same.length] as typeof tab;
  // On the tab's own host (26.18), never another's shell in its folder.
  const right = next === tab ? await openTerminal(tab.cwd, undefined, tab.host ?? null) : next.id;
  setSplit({ left: tab.id, right });
}

function hide(entry: Entry): void {
  entry.webgl?.dispose();
  entry.webgl = null;
  entry.el.hidden = true;
  rest(entry.term);
}

/**
 * The part of xterm.js's core that swaps a terminal's renderer, as the WebGL addon does (its
 * `activate` and `dispose`): xterm has no public way to stop a terminal rendering.
 */
type RenderCore = {
  _renderService?: {
    readonly dimensions: { device?: { cell: { width: number; height: number } } };
    setRenderer(renderer: object): void;
    handleResize(cols: number, rows: number): void;
  };
  _createRenderer?: () => object;
};

const renderCore = (term: Terminal) => (term as unknown as { _core: RenderCore })._core;

/** A renderer that draws nothing, at the size its terminal was last drawn. */
const idleRenderer = (dimensions: object) => {
  const none = () => {};
  return {
    dimensions,
    onRequestRedraw: () => ({ dispose: none }),
    dispose: none,
    handleDevicePixelRatioChange: none,
    handleResize: none,
    handleCharSizeChanged: none,
    handleBlur: none,
    handleFocus: none,
    handleSelectionChanged: none,
    handleCursorMove: none,
    clear: none,
    renderRows: none,
  };
};

/** Terminals whose renderer is idle (`rest`) until they are shown again (`wake`). */
const resting = new WeakSet<Terminal>();

/**
 * A hidden terminal stops rendering (28.5 §5.2): xterm's DOM renderer, its fallback once WebGL
 * is gone, would keep rebuilding rows and measuring glyphs in a `display: none` pane on every
 * scroll (a third of the main thread with 20 terminals replaying) and keep their DOM. Its
 * buffer, scroll position and selection keep up as before; only drawing them waits for
 * `wake`. Never opened (no renderer yet) or an xterm without these internals: left as it is.
 */
function rest(term: Terminal): void {
  const core = renderCore(term);
  const service = core._renderService;
  if (!term.element || resting.has(term) || !service || !core._createRenderer) return;
  service.setRenderer(idleRenderer(service.dimensions));
  resting.add(term);
}

/**
 * A terminal shown again (`showTerminals`) draws again: WebGL's renderer replaces the idle one
 * when it loads; without WebGL, a DOM renderer does, at the terminal's size. xterm then draws
 * every row once, with its selection, on the next frame.
 */
function wake(entry: Entry): void {
  const { term } = entry;
  const idle = resting.delete(term);
  entry.webgl ??= webgl(entry);
  if (!idle || entry.webgl) return;
  const core = renderCore(term) as Required<RenderCore>;
  core._renderService.setRenderer(core._createRenderer());
  core._renderService.handleResize(term.cols, term.rows);
}

/** Lost contexts in a row a shown terminal recovers WebGL from before it stays on DOM (18.23). */
const WEBGL_RETRIES = 3;
/** A renderer that lived this long (ms) lost its context afresh: the retries start over. */
const WEBGL_SETTLED = 60_000;

/**
 * The WebGL renderer, or null when WebGL is unavailable. A lost context (sleep and wake, a
 * display change) falls back to DOM, and a terminal still shown gets WebGL back on the next
 * frame, `retries` times in a row at most, so a GPU that keeps losing it leaves it on DOM.
 */
function webgl(entry: Entry, retries = WEBGL_RETRIES): WebglAddon | null {
  try {
    const addon = new WebglAddon();
    const born = Date.now();
    addon.onContextLoss(() => {
      addon.dispose();
      if (entry.webgl !== addon) return;
      entry.webgl = null;
      const left = Date.now() - born >= WEBGL_SETTLED ? WEBGL_RETRIES : retries;
      if (left === 0) return;
      requestAnimationFrame(() => {
        if (!entry.webgl && !entry.el.hidden && entry.el.isConnected) {
          entry.webgl = webgl(entry, left - 1);
        }
      });
    });
    entry.term.loadAddon(addon);
    return addon;
  } catch {
    return null;
  }
}

/** New settings apply to every open terminal at once; the shown ones refit to the new font. */
function applySettings(s: ThemeState): void {
  const options = termOptions(s);
  for (const entry of entries.values()) entry.term.options = options;
  fitShown();
}

/**
 * Makes `element` the place terminals render in, follows its size (and the split's divider)
 * and applies new settings. Returns the cleanup.
 */
export function mountTerminals(element: HTMLElement): () => void {
  host = element;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Whether what waits is a fit of every terminal shown, not of its screens' new cells only. */
  let all = false;
  const settle = () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (all) fitShown();
      else screensChanged();
      all = false;
    }, RESIZE_DEBOUNCE_MS);
  };
  const refit = () => {
    all = true;
    settle();
  };
  const unsubscribe = useHive.subscribe((s, prev) => {
    const themed = s.theme !== prev.theme || s.systemAppearance !== prev.systemAppearance;
    if (s.settings !== prev.settings || themed) applySettings(s);
    if (s.splitPercent !== prev.splitPercent) refit();
    if (s.agents !== prev.agents || s.agentStates !== prev.agentStates) outline();
  });
  const observer = new ResizeObserver((changes) =>
    changes.some(({ target }) => target === element) ? refit() : settle(),
  );
  sizes = observer;
  observer.observe(element);
  for (const type of PINCH_EVENTS)
    element.addEventListener(type, onPinch, { capture: true, passive: false });
  showTerminals(shown, null);
  void loadBundledFonts();
  return () => {
    clearTimeout(timer);
    observer.disconnect();
    for (const type of PINCH_EVENTS) element.removeEventListener(type, onPinch, { capture: true });
    unsubscribe();
    if (host === element) host = null;
  };
}

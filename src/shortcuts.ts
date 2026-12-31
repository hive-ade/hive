import { agentIn, putHere } from "./agentPlaces";
import { undoClose } from "./closed";
import { copyOutput, openOutput, pasteOutput } from "./commandOutput";
import { agentHost } from "./hosts";
import { currentAgent, enterSpace, goBack, jumped, jumpsFrom } from "./jumps";
import {
  altGr,
  type Bindable,
  bindablesOf,
  COMMAND_TABLE,
  type Context,
  effective,
  presses,
} from "./keymap";
import { PLACE_NUMBERS } from "./persist";
import { closeViewTab, runPluginCommand } from "./pluginViews";
import { closePrompt, showPrompt } from "./prompts";
import type { Agent, PluginInfo } from "./protocol";
import { openResources } from "./resources";
import { cardAgent, toggleCard } from "./resumeCard";
import { closeFile, goToUnseen, unseenAhead } from "./shell/RightPanel";
import { findInTerminal } from "./shell/TerminalSearch";
import {
  activateTab,
  closeRefused,
  endRestore,
  type HiveState,
  type Jumps,
  makeRoom,
  markdownShown,
  mayChange,
  mayOwn,
  openModal,
  openTimeline,
  owner,
  panelOpen,
  panelWorktree,
  pendingAgents,
  renderedShown,
  searchFiles,
  selectedPlace,
  setOpenFile,
  setRendered,
  setRightPanel,
  showHost,
  showNotice,
  spaceOf,
  spaceProjects,
  terminalShown,
  togglePin,
  useHive,
  withCollapsed,
} from "./store";
import {
  type BarItem,
  barItems,
  fileVisible,
  type PromptTab,
  shownPane,
  shownPrompt,
  shownTab,
  shownViewTab,
  withPrompts,
} from "./tabs";
import {
  closeTerminal,
  endSearch,
  interceptKeys,
  openTerminal,
  showOpenFailure,
  splitTerminal,
  zoomTerminals,
} from "./terminals";
import { completeHere } from "./viewer/completion";
import { goToDiagnostic } from "./viewer/diagnostics";
import { goToOccurrence } from "./viewer/occurrences";
import { sendReference } from "./viewer/reference";
import { atCursor } from "./viewer/references";
import { startComment } from "./viewer/review";
import { composing } from "./window";

// App shortcuts (#35): Ctrl+Shift+letter (Cmd+Shift+letter on macOS), Ctrl+, and F8 by default,
// taken even with the focus in a terminal; on macOS also its own (D17.2, 17.14): ⌘W, ⌘1–9,
// ⇧⌘[ / ⇧⌘], ⌘= / ⌘- / ⌘0, ⇧⌘J and ⌘F (17.21); and (18.34, D18.10) ⌘T, ⌘N, ⌃Tab / ⌃⇧Tab. The
// user's keymap (28.7, `src/keymap.ts`) rebinds any of them. Every other key goes to the
// terminal untouched.

/** The selected project, the project of the selected worktree (or agent), else the current space's first. */
export function currentProject(s: HiveState): string | null {
  return (owner(s.projects, selectedPlace(s)) ?? spaceProjects(s)[0])?.id ?? null;
}

/**
 * F8: goes to the first pending agent (`pendingAgents`: the most urgent, then the one waiting
 * longest) but the one shown; expands its project and worktree and shows its terminal. In a run
 * of jumps (36.14) the ones not visited yet come first, so each is visited once a round, also
 * when looking at one ends its wait and when a more urgent one arrives meanwhile; one that
 * called again since its visit counts as not visited. Does nothing when no agent is pending.
 */
export function nextPending(): void {
  const s = useHive.getState();
  const pending = pendingAgents(s);
  if (pending.length === 0) return;
  const here = currentAgent(s);
  const run = s.jumps;
  // What the agent shown asked while the user was there is seen: no new call of it.
  if (run && here !== null && here in run.visited) {
    useHive.setState({ jumps: jumped(s, run, here) });
  }
  const visited = useHive.getState().jumps?.visited ?? {};
  const others = pending.filter((a) => a.id !== here);
  const fresh = others.find((a) => visited[a.id] !== (s.agentCalls[a.id] ?? 0));
  // Each was visited: a new round.
  if (run && !fresh) useHive.setState({ jumps: { ...run, visited: {} } });
  goToAgent(fresh ?? others[0] ?? (pending[0] as Agent));
}

/**
 * Selects `agent`, opening its project and worktree, and shows its terminal; when it runs in
 * another space, that space becomes the current one (6.14). A jump (36.14): `goBack` returns to
 * where the user was before the first of the run. `apart`: the run it leaves instead of joining
 * the one the user is in (`jumpToAgent`).
 */
export function goToAgent(agent: Agent, apart?: Jumps | null): void {
  // The user's move: the launch restore ends (28.27).
  endRestore();
  const run = jumpsFrom(useHive.getState());
  // Another host's agent (26.18): its host's spaces show first.
  showHost(agentHost(agent.id));
  // The place left behind is the one its space shows again (11.5).
  enterSpace(spaceOf(useHive.getState(), agent.project)?.id);
  const s = useHive.getState();
  const tab = s.tabs.find((t) => t.id === agent.terminal);
  // A group's repository opens its group too (14.1).
  const group = s.projects?.[agent.project ?? ""]?.parent ?? "";
  useHive.setState({
    collapsed: withCollapsed(s.collapsed, {
      [group]: false,
      [agent.project ?? ""]: false,
      [`worktree:${agent.worktree}`]: false,
    }),
    selection: agent.id,
    activeTab: tab?.id ?? s.activeTab,
    fileShown: tab ? false : s.fileShown,
    openView: tab ? null : s.openView,
    ...(tab ? makeRoom(s) : {}),
    jumps: apart === undefined ? jumped(s, run, agent.id) : apart,
  });
}

/**
 * Goes to an agent the user names, by its place or in the switcher (36.16): no part of F8's round,
 * which ends, so F8 then starts from the most urgent; and `goBack` returns to where the user was
 * just before it. One shown already moves nothing, so the way back stays.
 */
export function jumpToAgent(agent: Agent): void {
  const s = useHive.getState();
  const from = currentAgent(s) === agent.id ? s.jumps : jumpsFrom({ ...s, jumps: null });
  goToAgent(agent, from && { ...from, visited: {} });
}

/** Goes to the agent in place `n` (36.16), from anywhere; with none there, a toast says so. */
export function goToPlace(n: number): void {
  const agent = agentIn(useHive.getState(), n);
  if (agent) jumpToAgent(agent);
  else showNotice("info", `No agent runs in place ${n}`);
}

/** Whether `t` is the tab shown now: a prompt over the bar's own, else the open file's or a terminal's. */
function isShown(s: HiveState, t: BarItem | PromptTab): boolean {
  if ("prompt" in t) return shownPrompt(s) === t;
  if (shownPrompt(s)) return false;
  return "path" in t
    ? s.fileShown && s.openFile?.worktree === t.worktree && s.openFile.path === t.path
    : terminalShown(s) && t.id === s.activeTab;
}

function showItem(item: BarItem | PromptTab | undefined): void {
  if (!item) return;
  if ("prompt" in item) showPrompt(item);
  else if ("path" in item) setOpenFile(item);
  else activateTab(item);
}

/** Shows the bar's item `i` (from 0), when there is one: a terminal or a file, as they are numbered. */
export const showBarItem = (i: number) => showItem(barItems(useHive.getState())[i]);

/** ⇧⌘] (1) and ⇧⌘[ (-1): the bar's next or previous tab, prompts among them (38.11), wrapping. */
export function cycleTab(step: 1 | -1): void {
  const s = useHive.getState();
  const items = withPrompts(s);
  const shown = items.findIndex((t) => isShown(s, t));
  showItem(items[(shown + step + items.length) % items.length]);
}

/**
 * ⌘W: closes the tab shown, as its × does (a file with unsaved edits asks first); a pinned one
 * stays, with a toast (29.2).
 */
export function closeActiveTab(): void {
  const s = useHive.getState();
  // A plugin's tab shown (31.2h), or Claude's prompt (38.11), closes first.
  const view = shownViewTab(s);
  if (view) {
    closeViewTab(view);
    return;
  }
  const prompt = shownPrompt(s);
  if (prompt) {
    closePrompt(prompt);
    return;
  }
  const file = s.fileShown && s.openFile && fileVisible(s) ? s.openFile : null;
  const terminal = s.fileShown ? null : s.activeTab;
  // Nothing would close: no toast either.
  if (!file && terminal === null) return;
  const tab = shownTab(s);
  if (tab && closeRefused(tab)) return;
  if (file) closeFile(file);
  else if (terminal !== null) closeTerminal(terminal);
}

/** Pins the tab shown (the focused pane's in a pair), or unpins it (29.2). */
export function pinShownTab(): void {
  const tab = shownTab(useHive.getState());
  if (tab) togglePin(tab);
}

/** ⌘T: a terminal in the selected worktree, as the "+" menu's Terminal; with none, the picker. */
export function newTerminal(): void {
  const worktree = selectedPlace(useHive.getState());
  if (worktree) showOpenFailure(openTerminal(worktree));
  else openModal("worktree-picker");
}

/** An app command (#35, 6.3): what the keymap knows of it (`Bindable`), and what it does. */
export type Command = Bindable & { run: () => void };

/** Whether each context holds now. */
const HOLDS: Record<Context, (s: HiveState) => boolean> = {
  any: () => true,
  terminal: terminalShown,
  markdown: markdownShown,
  // The open file shown as editable text (30.2b, 30.4b).
  editor: (s) => s.fileShown && s.edit !== null,
};

/**
 * What the user's role on a joined Hive must allow for a command (29.13c, spike §3's role
 * table): opening terminals and worktrees needs a Collaborator, adding a project the owner.
 */
const NEEDS: Partial<Record<string, (s: HiveState) => boolean>> = {
  "new-terminal": mayChange,
  "worktree-picker": mayChange,
  "split-terminal": mayChange,
  "new-worktree": mayChange,
  "add-project": mayOwn,
  // Only over an agent, and never a teammate's (36.12): its prompts are the owner's.
  "resume-card": (s) => cardAgent(s) !== null,
  // So what it did (37.8).
  timeline: (s) => cardAgent(s) !== null,
  "next-unseen-file": unseenAhead,
  // Only a place shown has files.
  "search-files": (s) => panelWorktree(s) !== null,
  // The owner's agents take the owner's words only (38.10, D29.4).
  "paste-output": mayOwn,
  // The owner's processes, never a teammate's to see (37.7).
  resources: mayOwn,
};

/** Whether the command `c` may run now, in its context and the user's role. */
export const commandHolds = (c: Command, s: HiveState) =>
  HOLDS[c.context](s) && (NEEDS[c.id]?.(s) ?? true);

/** Shows the resume card (36.12), or hides it and gives the terminal the keyboard back. */
function showCard(): void {
  const shown = useHive.getState().activeTab;
  if (toggleCard() === "closed" && shown !== null) endSearch(shown);
}

/** The terminal shown: a `terminal` command runs only over one. */
const shownTerminal = () => useHive.getState().activeTab as number;

/** What each command of `COMMAND_TABLE` does, by id. */
const RUNS: Record<string, () => void> = {
  palette: () => openModal("palette"),
  settings: () => openModal("settings"),
  "keyboard-settings": () => {
    openModal("settings");
    useHive.setState({ settingsSection: "Keyboard" });
  },
  "worktree-picker": () => openModal("worktree-picker"),
  "new-terminal": newTerminal,
  "new-worktree": () => {
    const s = useHive.getState();
    const project = currentProject(s);
    // No project to add a worktree to: adding a project is the step before. A group (14.1)
    // has no worktrees.
    if (s.projects?.[project ?? ""]?.group) return;
    if (project) openModal("new-worktree", project);
    else openModal("add-project");
  },
  "split-terminal": () => showOpenFailure(splitTerminal(shownPane(useHive.getState()))),
  "toggle-panel": () => setRightPanel(panelOpen(useHive.getState()) ? null : "files"),
  "add-project": () => openModal("add-project"),
  "send-reference": () => sendReference(),
  comment: startComment,
  "next-pending": nextPending,
  "go-back": goBack,
  "switch-agent": () => openModal("agents"),
  "find-in-terminal": findInTerminal,
  "resume-card": showCard,
  timeline: () => {
    const agent = cardAgent(useHive.getState());
    if (agent) openTimeline(agent.id);
  },
  "next-unseen-file": goToUnseen,
  "search-files": searchFiles,
  "copy-output": () => copyOutput(shownTerminal()),
  "open-output": () => openOutput(shownTerminal()),
  "paste-output": () => pasteOutput(shownTerminal()),
  resources: () => openResources(useHive.getState().host),
  "toggle-markdown": () => setRendered(!renderedShown(useHive.getState())),
  "close-tab": closeActiveTab,
  "pin-tab": pinShownTab,
  "undo-close": undoClose,
  "next-tab": () => cycleTab(1),
  "previous-tab": () => cycleTab(-1),
  ...Object.fromEntries(
    [1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => [`tab-${n}`, () => showBarItem(n - 1)]),
  ),
  ...Object.fromEntries(
    PLACE_NUMBERS.flatMap((n) => [
      [`go-to-place-${n}`, () => goToPlace(n)],
      [`put-in-place-${n}`, () => putHere(n)],
    ]),
  ),
  "font-bigger": () => zoomTerminals(1),
  "font-smaller": () => zoomTerminals(-1),
  "font-reset": () => zoomTerminals(0),
  "next-occurrence": () => goToOccurrence(1),
  "previous-occurrence": () => goToOccurrence(-1),
  "go-to-definition": () => atCursor("definition"),
  "find-references": () => atCursor("references"),
  "next-diagnostic": () => goToDiagnostic(1),
  "previous-diagnostic": () => goToDiagnostic(-1),
  complete: completeHere,
};

/**
 * Every app command (`COMMAND_TABLE`) with its action: `shortcut()` runs them, Settings →
 * Keyboard lists and rebinds them, and the command palette (6.3) offers them.
 */
export const COMMANDS: readonly Command[] = COMMAND_TABLE.map((c) => ({
  ...c,
  run: RUNS[c.id] as () => void,
}));

// Runs a plugin's command (31.2d), or opens the view it opens (31.2h).
export { runPluginCommand };

/** The last command list worked out, for the keymap's list it came from. */
let listed: { of: readonly Bindable[]; commands: readonly Command[] } | null = null;

/**
 * Every command now, with its action: `COMMANDS`, then the commands of the plugins in use
 * (`bindablesOf`, 31.2d), run by the service. Worked out again only when the plugins change.
 */
export function commandsOf(plugins: readonly PluginInfo[]): readonly Command[] {
  const of = bindablesOf(plugins);
  if (listed === null || listed.of !== of) {
    const added = of.flatMap(({ plugin, ...c }) =>
      plugin ? [{ ...c, plugin, run: () => runPluginCommand(plugin.id, plugin.command) }] : [],
    );
    listed = { of, commands: [...COMMANDS, ...added] };
  }
  return listed.commands;
}

/**
 * Whether no app command may run now: under the connection block nothing works, and with a
 * dialog open its keys are its own. A dialog closed by Esc clears `modal` only on its `close`
 * event, which the browser sends in a later task: it counts closed as soon as it is.
 */
export function commandsBlocked(s: HiveState): boolean {
  const blocked =
    s.connection.status === "version_mismatch" || s.connection.status === "disconnected";
  return blocked || (s.modal !== null && document.querySelector("dialog[open]") !== null);
}

/**
 * Whether `event` is a field's own: a key its handler already took (CodeMirror's), or one with
 * Alt but neither Ctrl nor Cmd typed into a text field or the editor (an Option character on
 * macOS, AltGr on Windows). A terminal's keys are never a field's: its chords are the app's.
 */
function fieldsOwn(event: KeyboardEvent): boolean {
  if (event.defaultPrevented) return true;
  const target = event.target;
  const field =
    target instanceof Element &&
    target.closest("input, textarea, [contenteditable], .cm-editor") !== null &&
    target.closest(".xterm") === null;
  // Only a key that types a character (Option+P is π): Alt+F8 types none (30.4b).
  const types = [...event.key].length === 1;
  return field && types && event.altKey && !event.ctrlKey && !event.metaKey;
}

/**
 * What `event` does as an app shortcut, or null when it is not one (or nothing may run): the
 * command one of whose effective chords it presses, in its context; of two, the one the user
 * bound beats a default, then table order.
 */
export function shortcut(event: KeyboardEvent): (() => void) | null {
  const s = useHive.getState();
  // A key of a composition (an IME, a dead key: ´ ~ ^, Option+E) is never a shortcut, even
  // one whose physical key an Alt chord names: it is the field's or the terminal's.
  // Ctrl's digits are none (Ctrl+Shift+6 is ABNT2's ¨ yet types nothing), nor ⌃⌥⌘'s (36.16); one
  // with Ctrl+Alt alone may be AltGr's.
  const digit = event.ctrlKey && (!event.altKey || event.metaKey) && event.code.startsWith("Digit");
  const dead = composing(event) || (event.key === "Dead" && !digit);
  if (dead || commandsBlocked(s) || fieldsOwn(event) || altGr(event)) return null;
  const of = effective();
  const pressed = commandsOf(s.plugins.plugins).filter(
    (c) => commandHolds(c, s) && (of.get(c.id)?.chords ?? []).some((k) => presses(k, event)),
  );
  const command = pressed.find((c) => of.get(c.id)?.user) ?? pressed[0];
  return command?.run ?? null;
}

function onKeyDown(event: KeyboardEvent): void {
  const action = shortcut(event);
  if (!action) return;
  event.preventDefault();
  action();
}

/**
 * The WebView's own context menu (reload, print, inspect…) is off everywhere except in text
 * fields and the editor, where it gives copy and paste. Rows with their own menu open it anyway.
 */
function onContextMenu(event: MouseEvent): void {
  const target = event.target;
  if (target instanceof Element && target.closest("input, textarea, .cm-editor")) return;
  event.preventDefault();
}

/**
 * A file or a link dragged from outside that nothing on the way took:
 * its drop would make the WebView open it in place of the app. Refused, and shown as not
 * droppable. The app's own drags (tree, sidebar) are left to their targets. On macOS the drop
 * of files from Finder never reaches the page: the app side takes it and types the paths into
 * the terminal under it (18.1, `dropFiles`).
 */
function onUnhandledDrag(event: DragEvent): void {
  const types = event.dataTransfer?.types ?? [];
  const outside = types.includes("Files") || types.includes("text/uri-list");
  if (event.defaultPrevented || !outside) return;
  event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "none";
}

/**
 * Listens on the window, where every key ends up, including a terminal's: the terminal only
 * lets shortcuts through (xterm leaves them unhandled, so they bubble up) and the window runs
 * them, once. Returns the cleanup.
 */
export function installShortcuts(): () => void {
  interceptKeys((event) => shortcut(event) !== null);
  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("contextmenu", onContextMenu);
  window.addEventListener("dragover", onUnhandledDrag);
  window.addEventListener("drop", onUnhandledDrag);
  return () => {
    interceptKeys(() => false);
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("contextmenu", onContextMenu);
    window.removeEventListener("dragover", onUnhandledDrag);
    window.removeEventListener("drop", onUnhandledDrag);
  };
}

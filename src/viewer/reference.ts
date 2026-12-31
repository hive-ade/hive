import { activateTab, type HiveState, type Lines, showNotice, useHive } from "../store";
import { pasteToTerminal, showTerminal, terminal } from "../terminals";
import { guardEnter } from "./sendEnter";
import { terminalIn } from "./target";

// Selection → agent (3.4, 28.21): the viewer's selected lines become a Claude Code `@` reference
// written into an agent's terminal of that worktree, as input with no Enter, so the user keeps
// typing the prompt.

/**
 * `@src/a.ts (lines 44–46) ` or `@src/a.ts (line 44) `, with a trailing space. A path with
 * whitespace is double-quoted (`@"docs/my notes.md"`), as Claude Code's own `@` completion
 * does; the spike (1.12) confirms it.
 */
export function reference(path: string, { from, to }: Lines): string {
  const at = /\s/.test(path) ? `"${path}"` : path;
  const lines = from === to ? `line ${from}` : `lines ${from}–${to}`;
  return `@${at} (${lines}) `;
}

const NO_SELECTION = "Select lines to send their reference";

/** Why the shown file has no reference to send (no lines selected), or null. */
export const noSelection = (s: Pick<HiveState, "openFile" | "selectedLines">) =>
  s.openFile && s.selectedLines ? null : NO_SELECTION;

/**
 * Where and what "Paste into agent" writes, or why it cannot: it needs selected lines and an agent
 * of the file's worktree (`chosen`, a terminal picked in the menu, else the target, 28.21).
 */
export function referenceTarget(
  s: HiveState,
  chosen?: number,
): { terminal: number; text: string } | { why: string } {
  const { openFile, selectedLines } = s;
  if (!openFile || !selectedLines) return { why: NO_SELECTION };
  const target = terminalIn(s, openFile.worktree, chosen);
  if ("why" in target) return target;
  return { ...target, text: reference(openFile.path, selectedLines) };
}

/**
 * Shows the tab of terminal `id`, in front of a file's tab, and gives it the keyboard: every send
 * to an agent does. The Enter that started the send, held or pressed twice, does not reach it.
 */
export function showAgentTerminal(id: number): void {
  const tab = useHive.getState().tabs.find((t) => t.id === id);
  if (tab) activateTab(tab);
  guardEnter();
  showTerminal(id);
}

/** Says why nothing was sent to an agent. */
export const refuseSend = (why: string) => {
  showNotice("error", "Cannot paste into the agent", why);
};

/** What a program reads as keys, even in a paste (an escape sequence ends one): all control
 * characters but the line breaks and tabs of a text. */
const KEYS = /(?![\n\r\t])\p{Cc}/u;

/**
 * Shows the agent's terminal `id` and pastes `text` there, without Enter; or says why not, and
 * leaves the user where they are. Every text a send gives an agent goes through here (38.15).
 *
 * A program that takes no bracketed paste would read an Enter at each line break. This terminal
 * knows only what it was sent: after a new window or a reattach, a program that asked earlier
 * looks like one that never did. Then only one line of the user's `own` words (their comment, a
 * reference) is pasted, which runs nothing; outside text never is (38.10).
 */
export function pasteToAgent(id: number, text: string, own = false): string | null {
  // xterm keeps the mode of a terminal not shown yet too.
  const term = terminal(id);
  const oneLine = term && own && !/[\n\r]/.test(text);
  if (!oneLine && !term?.modes.bracketedPasteMode)
    return "Hive has not seen the program in its terminal ask for pasted text, so that program could run each line on its own";
  // A comment's (another person's, in a shared Hive) or a file's name may hold one.
  if (KEYS.test(text))
    return "the text holds a control character, which the program would take for a key";
  // First: xterm pastes only into a terminal it has shown.
  showAgentTerminal(id);
  pasteToTerminal(id, text);
  return null;
}

/**
 * Ctrl+Shift+L and the file view's button: pastes the reference into the agent's terminal, shown
 * in front of the file's tab. Pasted, not written: a file's name may hold a line break.
 */
export function sendReference(chosen?: number): void {
  const target = referenceTarget(useHive.getState(), chosen);
  if ("why" in target) return;
  const why = pasteToAgent(target.terminal, target.text, true);
  if (why) refuseSend(why);
}

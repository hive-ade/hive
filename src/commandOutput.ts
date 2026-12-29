import { endOf } from "./bufferText";
import type { Block, Missing, NoOutput, Output } from "./marks";
import { copy } from "./sessions";
import { openModal, showNotice, useHive } from "./store";
import { tabWorktree } from "./tabs";
import { marksOf } from "./terminals";
import { sendQuote } from "./viewer/quote";

// A command's output as one piece (38.12): copied, opened to read, or pasted into an agent of the
// worktree, where the user presses Enter (#52). Of the command whose bar was clicked, or of the one
// the user is at (`Marks.inView`), always by a click or a key.

/** The end of an output sent to be quoted, in UTF-16 units: the service quotes 16 KiB of it. */
export const QUOTE_LIMIT = 64 << 10;

/** Why a command has no output to give, in words. */
export const WHY: Record<NoOutput, string> = {
  unmarked: "No command has run here yet, or this shell does not mark its commands",
  none: "No command was run at this prompt",
  running: "The command is still running",
  gone: "It is no longer in the terminal, or cannot be told from other text there",
  empty: "The command left no text",
};

/** What an output is missing, in words. */
export const MISSING: Record<Missing, string> = {
  dropped: "The beginning is gone: the terminal's scrollback no longer has it.",
  cleared: "The command cleared the screen: only what it printed after that is here.",
  long: "Only the end is here: the output is too long.",
};

/** What the toast says was copied. */
const COPIED: Record<Missing, string> = {
  dropped: "output, but its beginning is gone from the scrollback",
  cleared: "output, from when it cleared the screen",
  long: "end of the output, which is too long",
};

/** What `block`'s command in `terminal` printed, else the one's the user is at; or why not. */
export function outputOf(terminal: number, block?: Block): Output | NoOutput {
  const marks = marksOf(terminal);
  return marks ? marks.output(block ?? marks.inView()) : "unmarked";
}

/** `outputOf`, telling the user why there is none. */
function wanted(what: string, terminal: number, block?: Block): Output | null {
  const output = outputOf(terminal, block);
  if (typeof output !== "string") return output;
  showNotice("error", `Cannot ${what} the output`, WHY[output]);
  return null;
}

/** The worktree of terminal `id`. */
export function worktreeOf(id: number): string {
  const s = useHive.getState();
  const tab = s.tabs.find((t) => t.id === id);
  return tab ? tabWorktree(s, tab) : "";
}

/** Copies `output`; the toast says what it is missing. */
export const copyText = ({ text, missing }: Output) =>
  copy(text, missing ? COPIED[missing] : "output");

export function copyOutput(terminal: number, block?: Block): void {
  const output = wanted("copy", terminal, block);
  if (output) void copyText(output);
}

/** Opens the output in Hive's editor, read-only, in a dialog: it is no file, and none is written. */
export function openOutput(terminal: number, block?: Block): void {
  const output = wanted("open", terminal, block);
  if (!output) return;
  openModal("command-output");
  useHive.setState({ commandOutput: { worktree: worktreeOf(terminal), output } });
}

/** Asks for `output` as a quoted text, pasted into an agent of `worktree` (38.10). */
export function pasteText(worktree: string, output: Output, chosen?: number): void {
  const { command, exit, missing } = output;
  const { text, cut } = endOf(output.text, QUOTE_LIMIT);
  const quote = { command, exit, output: text, cut: cut || missing !== null };
  sendQuote(worktree, { kind: "command_output", ...quote }, chosen);
}

export function pasteOutput(terminal: number, block?: Block): void {
  const output = wanted("paste", terminal, block);
  if (output) pasteText(worktreeOf(terminal), output);
}

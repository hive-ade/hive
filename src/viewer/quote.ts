import type { Picked } from "../elementPicker";
import type { HostMessage } from "../protocol";
import type { PullThread } from "../pulls";
import { showNotice, useHive } from "../store";
import { pasteToTerminal, terminal } from "../terminals";
import { transport } from "../transport";
import { nextQueryId } from "./codeSync";
import { showAgentTerminal } from "./reference";
import { terminalIn } from "./target";

// 38.10: someone else's words (a failed job's log, a review thread) pasted into an agent's
// terminal, the one the user picks (28.21), without Enter. The service alone makes the text
// (`hive::quote`): marked as quoted, bounded, with nothing in it that a terminal or Claude Code
// acts on. A new kind of outside text is a new `Quote`, here and in `hive_protocol`.

/** Mirrors `hive_protocol::Quote`. */
export type Quote =
  | { kind: "job_log"; job: string; workflow: string; run: number; url: string; log: string }
  | { kind: "review_thread"; pull: number; thread: PullThread }
  // An element of `worktree`'s previewed page, and the user's own note on it (38.14).
  | { kind: "element"; worktree: string; picked: Picked; note: string };

/** How long an answer is waited for (ms): a later one would take the user by surprise. */
const LATE = 5000;

/** The last question: whose agents its text goes to. */
type Asked = {
  id: number;
  host: string | null;
  worktree: string;
  chosen: number | undefined;
  at: number;
  /** Once it is pasted. */
  pasted: (() => void) | undefined;
};
let asked: Asked | null = null;

/** The last text asked to be shown before it is sent, and whom to show it. */
let looked: { id: number; host: string | null; show: (text: string) => void } | null = null;

/** Asks for `quote`'s text and hands it to `show`, until the function returned is called. */
export function quoteText(quote: Quote, show: (text: string) => void): () => void {
  const id = nextQueryId();
  looked = { id, host: useHive.getState().host, show };
  transport.quoteForAgent(id, quote).catch(() => {});
  return () => {
    if (looked?.id === id) looked = null;
  };
}

/**
 * Asks the shown host's service for `quote`'s text, to paste into an agent of `worktree`: the one
 * of the terminal `chosen`, picked in the menu, else the target (28.21). A click before the last
 * one's answer takes its place, so a double click pastes once. `pasted` is called once it is.
 */
export function sendQuote(
  worktree: string,
  quote: Quote,
  chosen?: number,
  pasted?: () => void,
): void {
  const id = nextQueryId();
  asked = { id, host: useHive.getState().host, worktree, chosen, at: performance.now(), pasted };
  // Not sent (the link is down): the transport says so.
  transport.quoteForAgent(id, quote).catch(() => {});
}

/** Pastes `text` for what was asked, showing the agent's terminal; or why it is not pasted. */
function paste(ask: Asked, text: string): string | null {
  if (performance.now() - ask.at > LATE) return "the service took too long to answer";
  const state = useHive.getState();
  // Two hosts may have the same folder: the agent is one of the host the click was on.
  if (state.host !== ask.host) return "another host is shown now";
  const target = terminalIn(state, ask.worktree, ask.chosen);
  if ("why" in target) return target.why;
  showAgentTerminal(target.terminal);
  // Without it, each line of the text would be an Enter.
  if (!terminal(target.terminal)?.modes.bracketedPasteMode)
    return "its terminal is not at a prompt that takes pasted text";
  pasteToTerminal(target.terminal, text);
  return null;
}

/** `quoted`: pastes the text, or says why not. */
export function quoteAnswered(message: Extract<HostMessage, { type: "quoted" }>): void {
  if (looked?.id === message.id && looked.host === (message.host ?? null)) {
    looked.show(message.paste);
    looked = null;
    return;
  }
  const ask = asked;
  // A host answers only what it was asked: another's text is not for this agent.
  if (ask?.id !== message.id || ask.host !== (message.host ?? null)) return;
  asked = null;
  const why = paste(ask, message.paste);
  if (why) showNotice("error", "Cannot send to the agent", why);
  else ask.pasted?.();
}

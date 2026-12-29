import type { Picked } from "../elementPicker";
import type { HostMessage } from "../protocol";
import type { PullThread } from "../pulls";
import { showNotice, useHive } from "../store";
import { pasteToTerminal, terminal } from "../terminals";
import { transport } from "../transport";
import { nextQueryId } from "./codeSync";
import { showAgentTerminal } from "./reference";
import { enterRepeats } from "./sendEnter";
import { terminalIn } from "./target";

// 38.10: someone else's words (a failed job's log, a review thread, a command's output, 38.12)
// pasted into an agent's terminal, the one the user picks (28.21), without Enter. The service alone
// makes the text (`hive::quote`): marked as quoted, bounded, with nothing in it that a terminal or
// Claude Code acts on. A new kind of outside text is a new `Quote`, here and in `hive_protocol`.

/** Mirrors `hive_protocol::Quote`. */
export type Quote =
  | {
      kind: "job_log";
      job: string;
      workflow: string;
      run: number;
      branch: string;
      event: string;
      url: string;
      log: string;
    }
  | { kind: "review_thread"; pull: number; thread: PullThread }
  | {
      kind: "command_output";
      command: string | null;
      exit: number | null;
      output: string;
      cut: boolean;
    }
  // An element of `worktree`'s previewed page, and the user's own note on it (38.14).
  | { kind: "element"; worktree: string; picked: Picked; note: string };

/** How long an answer is waited for (ms): a later one would take the user by surprise. */
const LATE = 5000;

/** The last question: the agent's terminal its text goes to, and what ends the wait for it. */
type Asked = {
  id: number;
  host: string | null;
  worktree: string;
  terminal: number;
  timer: ReturnType<typeof setTimeout>;
  /** Once it is pasted. */
  pasted: (() => void) | undefined;
};
let asked: Asked | null = null;

/** The last text asked to be shown before it is sent, and whom to show it. */
let looked: { id: number; host: string | null; show: (text: string) => void } | null = null;

/**
 * Asks for `quote`'s text and hands it to `show`, until the function returned is called. It is only
 * looked at: `sendQuote` asks the service anew, for the terminal the text goes to.
 */
export function quoteText(quote: Quote, show: (text: string) => void): () => void {
  const id = nextQueryId();
  looked = { id, host: useHive.getState().host, show };
  transport.showQuote(id, quote).catch(() => {});
  return () => {
    if (looked?.id === id) looked = null;
  };
}

/** `quote_shown`: the text asked for, unless it is no longer wanted. */
export function quoteShown(message: Extract<HostMessage, { type: "quote_shown" }>): void {
  if (looked?.id !== message.id || looked.host !== (message.host ?? null)) return;
  looked.show(message.text);
  looked = null;
}

/** Ends the wait for the question `id`, if it is still the last one, and gives it. */
function taken(id: number): Asked | null {
  const ask = asked;
  if (ask?.id !== id) return null;
  clearTimeout(ask.timer);
  asked = null;
  return ask;
}

type Quoted = Extract<HostMessage, { type: "quoted" }>;

const refuse = (why: string) => {
  showNotice("error", "Cannot send to the agent", why);
};

/**
 * Asks the shown host's service for `quote`'s text, to paste into an agent of `worktree`: the one
 * of the terminal `chosen`, picked in the menu, else the target (28.21). The service looks at that
 * terminal, so the text goes to it alone. A click before the last one's answer takes its place, so
 * a double click pastes once; a held Enter's repeats ask nothing. No click ends in silence: with no
 * answer in time, a notice. `pasted` is called once the text is.
 */
export function sendQuote(
  worktree: string,
  quote: Quote,
  chosen?: number,
  pasted?: () => void,
): void {
  if (enterRepeats()) return;
  const state = useHive.getState();
  const target = terminalIn(state, worktree, chosen);
  if (asked) taken(asked.id);
  if ("why" in target) {
    refuse(target.why);
    return;
  }
  const id = nextQueryId();
  const timer = setTimeout(() => {
    asked = null;
    refuse("the service took too long to answer");
  }, LATE);
  asked = { id, host: state.host, worktree, terminal: target.terminal, timer, pasted };
  // Not sent (the link is down): the transport says so.
  transport.quoteForAgent(id, quote, target.terminal).catch(() => void taken(id));
}

/** Pastes the answer to what was asked, showing the agent's terminal; or why it is not pasted. */
function paste(ask: Asked, { paste: text, error }: Quoted): string | null {
  const state = useHive.getState();
  // Two hosts may have the same folder: the agent is one of the host the click was on.
  if (state.host !== ask.host) return "another host is shown now";
  const target = terminalIn(state, ask.worktree, ask.terminal);
  if ("why" in target) return target.why;
  // No `claude` runs there: a shell would run the text.
  if (error) return error;
  showAgentTerminal(target.terminal);
  // A program that takes no bracketed paste would read an Enter at the end of each line. This
  // terminal knows only what it was sent: after a new window or a reattach, a program that asked
  // earlier looks like one that never did, and nothing is pasted either. The service saw a `claude`
  // run there, not that the text reaches its prompt: one stopped with Ctrl+Z leaves its shell
  // there, and one in its `!` mode takes the text for a command. There the user's Enter runs it
  // (`docs/defaults-ledger.md`, 38.10).
  if (!terminal(target.terminal)?.modes.bracketedPasteMode)
    return "Hive has not seen the program in its terminal ask for pasted text, without which each line could run on its own";
  pasteToTerminal(target.terminal, text);
  return null;
}

/** `quoted`: pastes the text, or says why not. */
export function quoteAnswered(message: Quoted): void {
  // A host answers only what it was asked: another's text is not for this agent.
  if (asked?.host !== (message.host ?? null)) return;
  const ask = taken(message.id);
  const why = ask && paste(ask, message);
  if (why) refuse(why);
  else ask?.pasted?.();
}

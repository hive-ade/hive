import type { PluginGrammar } from "../protocol";
import { type Compiled, compile, type Stack, type Token, tokenize } from "./grammarTokens";

/**
 * The worker that runs a plugin's grammar (31.2b, spike §5.1): Hive's own script, interpreting
 * the grammar's JSON (no plugin code), off the window's thread, so a pattern that takes too long
 * freezes nothing: `grammarHighlight.ts` terminates it after 250 ms on a range of lines.
 */

/** What the worker is asked: the grammar to run once, then ranges of lines from a state. */
export type GrammarRequest =
  | { type: "grammar"; grammar: PluginGrammar }
  | { type: "lines"; id: number; lines: string[]; stack: Stack };

/**
 * What it answers: the grammar compiled (`ready`), or why it can't run; then each line of a range
 * as soon as it is read (`index` in the range), so the line it was on when stopped is known.
 */
export type GrammarReply =
  | { type: "ready" }
  | { type: "line"; id: number; index: number; tokens: Token[]; stack: Stack }
  | { type: "error"; message: string };

/** A worker's handler of requests, answering through `post`. */
export function serve(post: (reply: GrammarReply) => void): (request: GrammarRequest) => void {
  let states: Compiled | null = null;
  return (request) => {
    if (request.type === "grammar") {
      try {
        states = compile(request.grammar);
        post({ type: "ready" });
      } catch (error) {
        post({ type: "error", message: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    if (!states) return;
    let stack = request.stack;
    request.lines.forEach((line, index) => {
      const read = tokenize(states as Compiled, line, stack);
      stack = read.stack;
      post({ type: "line", id: request.id, index, tokens: read.tokens, stack });
    });
  };
}

/** A worker's global scope, as far as this needs it. */
export type WorkerScope = {
  onmessage: ((event: MessageEvent<GrammarRequest>) => void) | null;
  postMessage(reply: GrammarReply): void;
};

/** Answers the requests that come to `scope`. */
export function listen(scope: WorkerScope): void {
  const handle = serve((reply) => scope.postMessage(reply));
  scope.onmessage = (event) => handle(event.data);
}

// Only in a worker (no window): imported by a page or a test, nothing listens.
if (typeof window === "undefined") listen(globalThis as unknown as WorkerScope);

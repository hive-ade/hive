import type { GrammarToken, PluginGrammar } from "../protocol";

/**
 * A plugin grammar's reader (31.2b, spike §5.1), run in `grammarWorker.ts` only: the service
 * checked the grammar (its shape, limits and patterns), and this interprets it, a line at a time,
 * as CodeMirror's stream modes do. Every pattern runs as a sticky `uy` regex at the reader's
 * place; the first rule of the current state that matches wins, else one character is plain.
 */

/** The most states one over another (`push`): a push past it changes nothing. */
export const STACK_LIMIT = 32;
/** The most characters of a line read: the rest is plain, as a minified file's long line. */
export const LINE_LIMIT = 10_000;

/** A rule ready to run. */
type Rule = {
  regex: RegExp;
  token: GrammarToken;
  next?: string;
  push?: string;
  pop: boolean;
};

/** A grammar ready to run: its states' rules. */
export type Compiled = Map<string, Rule[]>;

/** The states the reader is in, the current one last: `["start"]` at a file's start. */
export type Stack = string[];

/** A coloured part of a line: from, to (UTF-16 offsets in it) and its token. */
export type Token = [number, number, Exclude<GrammarToken, "plain">];

/** `grammar`'s rules as regexes; throws, naming the pattern, on one JavaScript refuses. */
export function compile(grammar: PluginGrammar): Compiled {
  const compiled: Compiled = new Map();
  for (const [name, rules] of Object.entries(grammar.states)) {
    compiled.set(
      name,
      rules.map((rule) => {
        let regex: RegExp;
        try {
          regex = new RegExp(rule.match, "uy");
        } catch (error) {
          throw new Error(`the pattern ${JSON.stringify(rule.match)} is refused: ${error}`);
        }
        return { regex, token: rule.token, next: rule.next, push: rule.push, pop: !!rule.pop };
      }),
    );
  }
  return compiled;
}

/** The first rule of `rules` that matches `line` at `at`, and how far it reaches. */
function match(rules: Rule[], line: string, at: number): [Rule, number] | null {
  for (const rule of rules) {
    rule.regex.lastIndex = at;
    // A match of nothing never moves the reader: as no match (the service refuses those).
    if (rule.regex.test(line) && rule.regex.lastIndex > at) return [rule, rule.regex.lastIndex];
  }
  return null;
}

/** The state after `rule` matched in `stack` (a copy when it changes). */
function moved(stack: Stack, rule: Rule, states: Compiled): Stack {
  if (rule.pop) return stack.length > 1 ? stack.slice(0, -1) : stack;
  if (rule.push && states.has(rule.push) && stack.length < STACK_LIMIT) {
    return [...stack, rule.push];
  }
  if (rule.next && states.has(rule.next)) return [...stack.slice(0, -1), rule.next];
  return stack;
}

/** Reads `line` from the state `stack`: its tokens, and the state it ends in. */
export function tokenize(
  states: Compiled,
  line: string,
  stack: Stack,
): { tokens: Token[]; stack: Stack } {
  const tokens: Token[] = [];
  const end = Math.min(line.length, LINE_LIMIT);
  const text = line.slice(0, end);
  let at = 0;
  while (at < end) {
    const found = match(states.get(stack[stack.length - 1] ?? "start") ?? [], text, at);
    if (!found) {
      // One character (a whole one, never half of a surrogate pair) is plain.
      at += (text.codePointAt(at) ?? 0) > 0xffff ? 2 : 1;
      continue;
    }
    const [rule, to] = found;
    if (rule.token !== "plain") {
      const last = tokens[tokens.length - 1];
      // Two parts of one token side by side are one.
      if (last && last[1] === at && last[2] === rule.token) last[1] = to;
      else tokens.push([at, to, rule.token]);
    }
    stack = moved(stack, rule, states);
    at = to;
  }
  return { tokens, stack };
}

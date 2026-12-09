import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { GrammarRule, PluginGrammar } from "../protocol";
import { MOCK_GRAMMARS } from "../transport/mock";
import { compile, LINE_LIMIT, STACK_LIMIT, type Stack, tokenize } from "./grammarTokens";

// 31.2b: a plugin grammar's reader, on the mock's Dusk (written by the service's check) and on
// grammars made here to reach each rule of the reader.

const dusk = MOCK_GRAMMARS[0] as PluginGrammar;

/** Each line of `text` read in turn: its tokens as `[text, token]`, and the state it ends in. */
function read(grammar: PluginGrammar, text: string) {
  const states = compile(grammar);
  let stack: Stack = ["start"];
  return text.split("\n").map((line) => {
    const done = tokenize(states, line, stack);
    stack = done.stack;
    return { tokens: done.tokens.map(([from, to, token]) => [line.slice(from, to), token]), stack };
  });
}

/** A grammar of the one state `start` holding `rules`, and `more` states. */
const of = (rules: GrammarRule[], more: Record<string, GrammarRule[]> = {}): PluginGrammar => ({
  plugin: "p",
  file: "grammars/g.json",
  name: "G",
  files: ["*.g"],
  comment: {},
  states: { start: rules, ...more },
});

test("the mock's Dusk colours its fixture line by line, its states carried over", () => {
  const text = readFileSync(join(import.meta.dir, "fixtures", "sample.dusk"), "utf8");
  const lines = read(dusk, text);
  expect(lines.map((l) => l.tokens)).toEqual([
    [["# A sample in Dusk, the mock plugin's language", "comment"]],
    // A block comment pushed: the next line starts in it.
    [["/* a block comment", "comment"]],
    [
      ["   over two lines */", "comment"],
      ["let", "keyword"],
      ["Total", "type"],
      ["=", "operator"],
      ["42", "constant"],
    ],
    // `fn` pushes the state of a function's name, which the name pops.
    [
      ["fn", "keyword"],
      ["greet", "function"],
      ["name", "name"],
    ],
    [
      ["return", "keyword"],
      ['"hi, \\""', "string"],
      ["+", "operator"],
      ["name", "name"],
    ],
    [],
    [
      ["let", "keyword"],
      ["ok", "name"],
      ["=", "operator"],
      ["true", "constant"],
      ["!=", "operator"],
      ["nil", "constant"],
    ],
    [],
  ]);
  expect(lines.map((l) => l.stack.join("/"))).toEqual([
    "start",
    "start/comment",
    "start",
    "start",
    "start",
    "start",
    "start",
    "start",
  ]);
});

test("a pattern JavaScript refuses is named", () => {
  expect(() => compile(of([{ match: "(", token: "plain" }]))).toThrow(
    /^the pattern "\(" is refused: SyntaxError/,
  );
});

test("the state moves by next, push and pop, within the states and the stack's limit", () => {
  const grammar = of(
    [
      { match: "n", token: "keyword", next: "other" },
      { match: "p", token: "keyword", push: "other" },
      { match: "x", token: "keyword", push: "nowhere" },
      { match: "y", token: "keyword", next: "nowhere" },
    ],
    {
      other: [
        { match: "o", token: "string", pop: true },
        { match: "p", token: "string", push: "other" },
        { match: "s", token: "string", next: "start" },
      ],
    },
  );
  const states = compile(grammar);
  const end = (line: string, stack: Stack = ["start"]) => tokenize(states, line, stack).stack;
  expect(end("n")).toEqual(["other"]);
  expect(end("p")).toEqual(["start", "other"]);
  expect(end("po")).toEqual(["start"]);
  expect(end("ps")).toEqual(["start", "start"]);
  // A pop at the bottom stays; a state that is not there is never entered.
  expect(end("no")).toEqual(["other"]);
  expect(end("x")).toEqual(["start"]);
  expect(end("y")).toEqual(["start"]);
  // At most STACK_LIMIT deep: one more push changes nothing.
  const deep = end(`p${"p".repeat(STACK_LIMIT)}`);
  expect(deep.length).toBe(STACK_LIMIT);
  // A state the stack names that is gone, or no stack at all: plain, or from the start.
  expect(tokenize(states, "n", ["gone"]).tokens).toEqual([]);
  expect(tokenize(states, "n", []).stack).toEqual(["other"]);
});

test("one token side by side is one part, and plain is never a part", () => {
  const states = compile(
    of([
      { match: "a", token: "keyword" },
      { match: "b", token: "keyword" },
      { match: "c", token: "plain" },
      { match: "d", token: "string" },
    ]),
  );
  expect(tokenize(states, "abcabdd", ["start"]).tokens).toEqual([
    [0, 2, "keyword"],
    [3, 5, "keyword"],
    [5, 7, "string"],
  ]);
});

test("a rule that matches nothing never holds the reader", () => {
  const states = compile(
    of([
      { match: "a*", token: "keyword" },
      { match: "b", token: "string" },
    ]),
  );
  expect(tokenize(states, "xbaa", ["start"]).tokens).toEqual([
    [1, 2, "string"],
    [2, 4, "keyword"],
  ]);
});

test("a character outside the basic plane is passed whole", () => {
  const states = compile(of([{ match: "a", token: "keyword" }]));
  expect(tokenize(states, "😀a", ["start"]).tokens).toEqual([[2, 3, "keyword"]]);
  // A pattern sees it as one character (`u`).
  const any = compile(of([{ match: ".", token: "string" }]));
  expect(tokenize(any, "😀", ["start"]).tokens).toEqual([[0, 2, "string"]]);
});

test("a line is read up to LINE_LIMIT characters, the rest plain", () => {
  const states = compile(of([{ match: "a+", token: "keyword" }]));
  const line = "a".repeat(LINE_LIMIT + 50);
  expect(tokenize(states, line, ["start"]).tokens).toEqual([[0, LINE_LIMIT, "keyword"]]);
});

import { expect, test } from "bun:test";
import type { PluginGrammar } from "../protocol";
import { MOCK_EXAMPLE } from "../transport/mockPlugins";
import { compile, LINE_LIMIT, type Stack, tokenize } from "./grammarTokens";
import { languageFor } from "./languages";

// 31.2k: Prisma left Hive's built-in languages (the human, 2026-12-08) for the example plugin
// `plugins/example-prisma-dusk`, whose grammar (as the service checked it, `mockExample.json`)
// must paint what 30.1's stream mode painted. Each token is the theme group 30.1's tag took:
// an attribute's `annotation` and a number are `type`, an enum value's `variableName.constant`
// and a boolean `constant`, a field's `propertyName` and a variable `name`.

const prisma = MOCK_EXAMPLE.grammars[0] as PluginGrammar;
const states = compile(prisma);

/** 30.1's Prisma fixture (`src/viewer/fixtures/schema.prisma` until 31.2k), as it was. */
const FIXTURE = `// The database.
datasource db {
  provider = "postgresql"
  url      = env("DATABASE_URL")
}

/// A person who signs in.
model User {
  id      Int      @id @default(autoincrement())
  email   String   @unique @db.VarChar(255)
  admin   Boolean  @default(false)
  posts   Post[]
  manager User?    @relation(fields: [managerId], references: [id])
  score   Float    @default(-1.5)

  @@index([email])
}

enum Role {
  USER
  ADMIN
}
`;

/**
 * Each painted part of `text`, read a line at a time from the file's start: [its text, its
 * token]. A line's first word is read with the spaces before it (the format has no look-behind
 * for "first on its line"), which no theme paints, so they are left out here.
 */
function painted(text: string, from: Stack = ["start"]): [string, string][] {
  let stack = from;
  return text.split("\n").flatMap((line) => {
    const read = tokenize(states, line, stack);
    stack = read.stack;
    return read.tokens.map(([start, end, token]): [string, string] => [
      line.slice(start, end).trimStart(),
      token,
    ]);
  });
}

test("the plugin's Prisma grammar paints 30.1's fixture as 30.1's mode did", () => {
  expect(painted(FIXTURE)).toEqual([
    ["// The database.", "comment"],
    ["datasource", "keyword"],
    ["db", "type"],
    ["provider", "name"],
    ["=", "operator"],
    ['"postgresql"', "string"],
    ["url", "name"],
    ["=", "operator"],
    // A function's `(` takes its colour: the format has no look-ahead (the Defaults ledger).
    ["env(", "function"],
    ['"DATABASE_URL"', "string"],
    ["/// A person who signs in.", "comment"],
    ["model", "keyword"],
    ["User", "type"],
    ["id", "name"],
    ["Int", "type"],
    ["@id", "type"],
    ["@default", "type"],
    ["autoincrement(", "function"],
    ["email", "name"],
    ["String", "type"],
    ["@unique", "type"],
    ["@db.VarChar", "type"],
    ["255", "type"],
    ["admin", "name"],
    ["Boolean", "type"],
    ["@default", "type"],
    ["false", "constant"],
    ["posts", "name"],
    ["Post", "type"],
    ["[]", "operator"],
    ["manager", "name"],
    ["User", "type"],
    ["?", "operator"],
    ["@relation", "type"],
    ["fields", "name"],
    ["[", "operator"],
    ["managerId", "name"],
    ["]", "operator"],
    ["references", "name"],
    ["[", "operator"],
    ["id", "name"],
    ["]", "operator"],
    ["score", "name"],
    ["Float", "type"],
    ["@default", "type"],
    ["-1.5", "type"],
    ["@@index", "type"],
    ["[", "operator"],
    ["email", "name"],
    ["]", "operator"],
    ["enum", "keyword"],
    ["Role", "type"],
    ["USER", "constant"],
    ["ADMIN", "constant"],
  ]);
});

test("Prisma's `model {` names nothing; a block ends at its `}`", () => {
  expect(painted("model {\n  id Int\n}\nUser")).toEqual([
    ["model", "keyword"],
    ["id", "name"],
    ["Int", "type"],
    // Outside a block a word is a name again.
    ["User", "name"],
  ]);
  // A block's name may come on the next line; a comment between changes nothing.
  expect(painted("enum // the roles\nRole {\n  A\n}")).toEqual([
    ["enum", "keyword"],
    ["// the roles", "comment"],
    ["Role", "type"],
    ["A", "constant"],
  ]);
  expect(painted("generator client {\n  provider = true\n}")).toEqual([
    ["generator", "keyword"],
    ["client", "type"],
    ["provider", "name"],
    ["=", "operator"],
    ["true", "constant"],
  ]);
  expect(painted("type T {}\nview V {}")).toEqual([
    ["type", "keyword"],
    ["T", "type"],
    ["view", "keyword"],
    ["V", "type"],
  ]);
});

test("a line's first word in a block is a field, a value or a call as 30.1 read it", () => {
  // A model's or enum's line starting with a boolean, a call or a number.
  expect(painted("  true\n  f(x)\n  12 x\n\tg", ["model"])).toEqual([
    ["true", "constant"],
    ["f(", "function"],
    ["x", "name"],
    ["12", "type"],
    ["x", "type"],
    ["g", "name"],
  ]);
  expect(painted("false\n  h()\n  B x", ["enum"])).toEqual([
    ["false", "constant"],
    ["h(", "function"],
    ["B", "constant"],
    ["x", "name"],
  ]);
  // Inside `( … )`, over lines too, every word is a name; nested calls are read to their end.
  expect(painted('@x(a: f(1, "s"),\n  b)\n  c', ["model"])).toEqual([
    ["@x", "type"],
    ["a", "name"],
    ["f(", "function"],
    ["1", "type"],
    ['"s"', "string"],
    ["b", "name"],
    ["c", "name"],
  ]);
  // A word that only starts like a keyword or a boolean is a word.
  expect(painted("models truex (y)")).toEqual([
    ["models", "name"],
    ["truex", "name"],
    ["y", "name"],
  ]);
});

test("a stray character is plain, an open string runs to the line's end", () => {
  expect(painted("~ < , ; -")).toEqual([]);
  expect(painted('x = "open\ny', ["config"])).toEqual([
    ["x", "name"],
    ["=", "operator"],
    ['"open', "string"],
    ["y", "name"],
  ]);
  expect(painted('"a\\"b"')).toEqual([['"a\\"b"', "string"]]);
});

test("`*.prisma` files are the plugin's language, not a built-in", () => {
  expect(languageFor("prisma/schema.prisma")).toBeNull();
  expect(languageFor("prisma/schema.prisma", MOCK_EXAMPLE.grammars)?.name).toBe("Prisma");
});

/** A seeded generator (mulberry32), so the corpus is the same on every run. */
function random(seed: number) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let r = Math.imul(a ^ (a >>> 15), 1 | a);
    r = (r + Math.imul(r ^ (r >>> 7), 61 | r)) ^ r;
    return ((r ^ (r >>> 14)) >>> 0) / 4294967296;
  };
}

/** The grammar's states, each a stack a line may start in. */
const STACKS: Stack[] = Object.keys(prisma.states).map((state) => ["start", state]);
/** Characters the grammar reads specially, then printable ASCII. */
const SPECIAL = `"'[]{}()\\/@?=:.-_ \t09aZ`;
const PRINTABLE = Array.from({ length: 95 }, (_, i) => String.fromCharCode(32 + i)).join("");

test("arbitrary printable lines are read in every state, each part after the one before", () => {
  const next = random(31_2);
  const pick = (chars: string) => chars[Math.floor(next() * chars.length)];
  for (const stack of STACKS) {
    for (let file = 0; file < 40; file++) {
      const line = Array.from({ length: Math.floor(next() * 80) }, () =>
        pick(next() < 0.5 ? SPECIAL : PRINTABLE),
      ).join("");
      const read = tokenize(states, line, stack);
      let end = 0;
      for (const [from, to] of read.tokens) {
        expect([stack, line, from >= end && to > from && to <= line.length]).toEqual([
          stack,
          line,
          true,
        ]);
        end = to;
      }
      expect(read.stack.every((s) => s in prisma.states)).toBe(true);
    }
  }
});

/**
 * The CPU time this thread takes reading `line` from `stack` `times` times, in ms. Neither other
 * processes' load nor this process's other threads (JavaScriptCore's concurrent collector and
 * JIT, which `process.cpuUsage` counts) add to it.
 */
function readTime(line: string, stack: Stack, times: number) {
  const start = process.threadCpuUsage();
  for (let i = 0; i < times; i++) tokenize(states, line, stack);
  const { user, system } = process.threadCpuUsage(start);
  return (user + system) / 1000;
}

const SHAPES = ["a", "a(", "((", "@", "@a.", '"', '\\"', "//", "1.", "-1", "a ", " ", "a:", "}{"];

test("one long line is read in linear time in every state, as 30.1's mode was", () => {
  const lines = SHAPES.map((shape) => {
    const short = shape.repeat(Math.ceil(LINE_LIMIT / 8 / shape.length));
    return { shape, short, long: short.repeat(8).slice(0, LINE_LIMIT) };
  });
  // Warmed up once, so the JIT's tier-ups happen before any timing, not inside one run.
  for (const stack of STACKS) {
    for (const { short, long } of lines) for (const line of [short, long]) readTime(line, stack, 1);
  }
  // Earlier tests' garbage collected once, not before each shape: in the whole suite's heap a
  // full collection takes 0.1–0.6 s, so one per shape outruns the test's time.
  Bun.gc(true);
  for (const stack of STACKS) {
    for (const { shape, short, long } of lines) {
      // A line 8 times longer takes about 8 times as long when reading is linear, 64 when
      // quadratic: a ratio of CPU times per read (best of interleaved runs, which drops the
      // pauses), never a wall-clock limit. Each run reads the short line enough times (doubled
      // until they take 4 ms) to be well above the floor below, as one read can take 0.001 ms,
      // and the long line an eighth as many times.
      let shortTimes = 1;
      while (shortTimes < 65_536 && readTime(short, stack, shortTimes) < 4) shortTimes *= 2;
      const longTimes = Math.ceil(shortTimes / 8);
      let shortBest = Number.POSITIVE_INFINITY;
      let longBest = Number.POSITIVE_INFINITY;
      for (let run = 0; run < 3; run++) {
        shortBest = Math.min(shortBest, readTime(short, stack, shortTimes));
        longBest = Math.min(longBest, readTime(long, stack, longTimes));
      }
      // A floor under the short runs, so a sub-millisecond one cannot inflate the ratio.
      const ratio = longBest / longTimes / (Math.max(shortBest, 0.5) / shortTimes);
      expect([stack, shape, ratio < 24]).toEqual([stack, shape, true]);
    }
  }
  // As 30.1's: a slow runner's time limit, not the check's.
}, 120_000);

// A 40,000-character line (30.1's hardening): the reader takes its first LINE_LIMIT (10,000)
// characters and leaves the rest plain, so what this times is those 10,000 and the cut.
test("a 40,000-character line is read to LINE_LIMIT and stays fast in every state", () => {
  for (const stack of STACKS) {
    for (const shape of SHAPES) {
      const line = shape.repeat(Math.ceil(40_000 / shape.length));
      expect([stack, shape, readTime(line, stack, 1) < 500]).toEqual([stack, shape, true]);
    }
  }
});

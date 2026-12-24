import { expect, test } from "bun:test";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState, type Extension } from "@codemirror/state";
import { highlightTree, type Tag, tags as t, tagHighlighter } from "@lezer/highlight";
import { ONE_DARK, ONE_LIGHT } from "../transport/mockThemes";
import { codeHighlighter, languageFor } from "./languages";

const fixture = (name: string) => readFileSync(join(import.meta.dir, "fixtures", name), "utf8");

/** Each standard tag the tests look for, by name; the most specific one names a token. */
const names = tagHighlighter([
  { tag: t.keyword, class: "keyword" },
  { tag: t.controlKeyword, class: "controlKeyword" },
  { tag: t.comment, class: "comment" },
  { tag: t.string, class: "string" },
  { tag: t.special(t.string), class: "special(string)" },
  { tag: t.number, class: "number" },
  { tag: t.bool, class: "bool" },
  { tag: t.null, class: "null" },
  { tag: t.propertyName, class: "propertyName" },
  { tag: t.definition(t.propertyName), class: "definition(propertyName)" },
  { tag: t.typeName, class: "typeName" },
  { tag: t.annotation, class: "annotation" },
  { tag: t.labelName, class: "labelName" },
  { tag: t.variableName, class: "variableName" },
  { tag: t.definition(t.variableName), class: "definition(variableName)" },
  { tag: t.function(t.variableName), class: "function(variableName)" },
  { tag: t.constant(t.variableName), class: "constant(variableName)" },
  { tag: t.special(t.variableName), class: "special(variableName)" },
  { tag: t.operator, class: "operator" },
  { tag: t.escape, class: "escape" },
  { tag: t.meta, class: "meta" },
  { tag: t.content, class: "content" },
  { tag: t.heading, class: "heading" },
  { tag: t.brace, class: "brace" },
  { tag: t.squareBracket, class: "squareBracket" },
  { tag: t.paren, class: "paren" },
  { tag: t.separator, class: "separator" },
  { tag: t.tagName, class: "tagName" },
]);

/** The language `path` gets, loaded, or a failed test. */
async function load(path: string) {
  const description = languageFor(path);
  if (!description) throw new Error(`no language for ${path}`);
  return { name: description.name, support: await description.load() };
}

/** Every highlighted stretch of `text` read as the file at `path`: [from, to, its tag's name]. */
async function spans(path: string, text: string): Promise<[number, number, string][]> {
  const { support } = await load(path);
  const state = EditorState.create({ doc: text, extensions: support });
  const tree = ensureSyntaxTree(state, state.doc.length, 5000);
  if (!tree) throw new Error(`${path} did not parse`);
  const found: [number, number, string][] = [];
  highlightTree(tree, names, (from, to, name) => found.push([from, to, name]));
  return found;
}

/** Every highlighted stretch of `text` read as the file at `path`: [its text, its tag's name]. */
async function tokens(path: string, text: string): Promise<[string, string][]> {
  return (await spans(path, text)).map(([from, to, name]) => [text.slice(from, to), name]);
}

test("each file name gets its language, Hive's before language-data's (30.1)", () => {
  const cases: [string, string | null][] = [
    ["README.md", "Markdown"],
    ["docs/notes.markdown", "Markdown"],
    [".github/workflows/ci.yml", "YAML"],
    ["compose.yaml", "YAML"],
    ["tsconfig.json", "JSONC"],
    ["packages/app/tsconfig.build.json", "JSONC"],
    ["jsconfig.json", "JSONC"],
    ["deno.jsonc", "JSONC"],
    ["bun.lock", "JSONC"],
    [".vscode/settings.json", "JSONC"],
    ["/home/me/repo/.vscode/launch.json", "JSONC"],
    ["package.json", "JSON"],
    ["vscode/settings.json", "JSON"],
    [".vscode/notes/a.json", "JSON"],
    // Not built in since 31.2k: the example plugin `prisma-dusk` adds it.
    ["prisma/schema.prisma", null],
    ["schema.graphql", "GraphQL"],
    ["queries/user.gql", "GraphQL"],
    [".gitignore", "Ignore"],
    [".dockerignore", "Ignore"],
    [".npmignore", "Ignore"],
    ["Makefile", "Makefile"],
    ["makefile", "Makefile"],
    ["GNUmakefile", "Makefile"],
    ["rules.mk", "Makefile"],
    ["justfile", "Justfile"],
    ["Justfile", "Justfile"],
    [".justfile", "Justfile"],
    ["tasks.just", "Justfile"],
    ["Cargo.lock", "TOML"],
    ["uv.lock", "TOML"],
    ["Cargo.toml", "TOML"],
    [".env", "Properties files"],
    [".env.example", "Properties files"],
    [".env.local", "Properties files"],
    ["Dockerfile", "Dockerfile"],
    ["Dockerfile.dev", "Dockerfile"],
    ["api.Dockerfile", "Dockerfile"],
    ["Containerfile", "Dockerfile"],
    ["Containerfile.prod", "Dockerfile"],
    [".zshrc", "Shell"],
    [".bashrc", "Shell"],
    [".bash_profile", "Shell"],
    [".profile", "Shell"],
    [".zprofile", "Shell"],
    [".envrc", "Shell"],
    ["prompt.zsh", "Shell"],
    ["gates.sh", "Shell"],
    ["Info.plist", "XML"],
    ["App.csproj", "XML"],
    ["src/main.rs", "Rust"],
    ["notes.unknown-extension", null],
    ["package-lock.lock", null],
  ];
  for (const [path, name] of cases) {
    expect([path, languageFor(path)?.name ?? null]).toEqual([path, name]);
  }
});

/** Expects `found` to hold each of `expected`, in this order (other tokens may come between). */
function expectInOrder(found: [string, string][], expected: [string, string][]) {
  let at = 0;
  for (const token of expected) {
    const next = found.findIndex((f, i) => i >= at && f[0] === token[0] && f[1] === token[1]);
    expect([token, next >= 0]).toEqual([token, true]);
    at = next + 1;
  }
}

test("YAML: keys, plain values and block scalars as content; numbers, booleans and null; comments (30.1)", async () => {
  const found = await tokens("ci.yml", fixture("ci.yml"));
  expectInOrder(found, [
    ["# The checks of every push.", "comment"],
    ["name", "definition(propertyName)"],
    ["ci", "content"],
    ["main", "content"],
    ["ubuntu-latest", "content"],
    // Numbers, booleans and null are their own since @codemirror/lang-yaml 6.1.4 (its core
    // schema), no longer content.
    ["30", "number"],
    ["false", "bool"],
    ["null", "null"],
    ["actions/checkout@v4", "content"],
    ['"Install"', "string"],
    ["|", "special(string)"],
    ["          bun install --frozen-lockfile\n          bun test", "content"],
  ]);
});

test("Markdown: fenced code in the fence's language, prose plain (30.1)", async () => {
  // A fence's language is used once it has loaded.
  await load("a.ts");
  await load("a.yml");
  const found = await tokens("README.md", fixture("README.md"));
  expectInOrder(found, [
    [" Sample", "heading"],
    ["Some prose stays plain.", "content"],
    ["const", "keyword"],
    ["42", "number"],
    ["mode", "definition(propertyName)"],
    ["fast", "content"],
    ["type", "keyword"],
    ["User", "typeName"],
    ["@key", "annotation"],
    ["id", "propertyName"],
  ]);
});

test("JSONC: comments, keys, values and trailing commas, as JSON is coloured (30.1)", async () => {
  const found = await tokens("tsconfig.json", fixture("tsconfig.txt"));
  expectInOrder(found, [
    ["{", "brace"],
    ["// The compiler's options.", "comment"],
    ['"compilerOptions"', "propertyName"],
    [":", "separator"],
    ["true", "bool"],
    ["/* no implicit any */", "comment"],
    ['"ES2022"', "string"],
    ["[", "squareBracket"],
    [",", "separator"],
    ["]", "squareBracket"],
    ["null", "null"],
    ["-1.5e2", "number"],
    ["/* a comment", "comment"],
    ["     over two lines */", "comment"],
    ['"include"', "propertyName"],
  ]);
  expectInOrder(await tokens("bun.lock", '{\n  "lockfileVersion": 1,\n}\n'), [
    ['"lockfileVersion"', "propertyName"],
    ["1", "number"],
  ]);
});

test("GraphQL: keywords, types, fields, variables, directives, block strings (30.1)", async () => {
  const found = await tokens("schema.graphql", fixture("schema.graphql"));
  expectInOrder(found, [
    ["# The schema.", "comment"],
    ['"""', "string"],
    ["A person who signs in.", "string"],
    ['"""', "string"],
    ["type", "keyword"],
    ["User", "typeName"],
    ["implements", "keyword"],
    ["@key", "annotation"],
    ['"id"', "string"],
    ["id", "propertyName"],
    ["!", "operator"],
    ["10", "number"],
    ["query", "keyword"],
    ["$id", "variableName"],
    ["true", "bool"],
    ["...", "operator"],
    ["-1.5", "number"],
    ["null", "null"],
    ["union", "keyword"],
    ["|", "operator"],
  ]);
});

test("ignore files: comments, negation, wildcards, escapes (30.1)", async () => {
  expect(await tokens(".gitignore", fixture("gitignore.txt"))).toEqual([
    ["# Build output", "comment"],
    ["*", "operator"],
    ["**", "operator"],
    ["!", "operator"],
    ["?", "operator"],
    ["[Tt]", "operator"],
    ["\\#", "escape"],
  ]);
});

test("Makefiles: directives, variables, targets, recipes (30.1)", async () => {
  const found = await tokens("Makefile", fixture("Makefile.txt"));
  expectInOrder(found, [
    ["# Builds the app.", "comment"],
    ["CC", "definition(variableName)"],
    [":=", "operator"],
    ["?=", "operator"],
    [".PHONY", "labelName"],
    ["all", "labelName"],
    [":", "operator"],
    ["\t@", "operator"],
    ['"building $(CC)"', "string"],
    ["$(FLAGS)", "special(variableName)"],
    ["$@", "special(variableName)"],
    ["\t-", "operator"],
    ["'out.o'", "string"],
    ["# cleanup", "comment"],
    ["include", "keyword"],
    ["ifeq", "keyword"],
    ["$(OS)", "special(variableName)"],
    ["EXE", "definition(variableName)"],
    ["endif", "keyword"],
  ]);
});

test("justfiles: settings, variables, attributes, recipes, interpolation (30.1)", async () => {
  const found = await tokens("justfile", fixture("justfile.txt"));
  expectInOrder(found, [
    ["# Runs the gates.", "comment"],
    ["set", "keyword"],
    ['"bash"', "string"],
    ["version", "definition(variableName)"],
    ["`git describe`", "special(string)"],
    ["[private]", "meta"],
    ["build", "labelName"],
    ["'debug'", "string"],
    ["{{", "meta"],
    ["}}", "meta"],
    ["# done", "comment"],
    ["@test", "labelName"],
    ["if", "controlKeyword"],
    ["==", "operator"],
    ["else", "controlKeyword"],
  ]);
});

test("the file names that reuse a language get its tokens (30.1)", async () => {
  const cases: [string, string, [string, string]][] = [
    ["Cargo.lock", 'version = 4\n[[package]]\nname = "hive"\n', ['"hive"', "string"]],
    [".env.example", "# The token.\nAPI_TOKEN=secret\n", ["# The token.", "comment"]],
    ["Dockerfile.dev", "FROM rust:1.90\nRUN cargo build\n", ["RUN", "keyword"]],
    [".zshrc", 'export EDITOR="vim"\n', ['"vim"', "string"]],
    ["Info.plist", "<plist><key>A</key></plist>\n", ["key", "tagName"]],
  ];
  for (const [path, text, token] of cases) {
    expect([path, await tokens(path, text)]).toEqual([path, expect.arrayContaining([token])]);
  }
});

test("a stray character is plain in Hive's modes; an open comment runs to the end (30.1)", async () => {
  expect(await tokens("a.jsonc", "nope ~")).toEqual([]);
  expect(await tokens("a.graphql", "~ <")).toEqual([]);
  expect(await tokens("a.just", "    ~ x")).toEqual([]);
  expect(await tokens("a.mk", "\t~ x")).toEqual([]);
  expect(await tokens("a.jsonc", "/* open\nstill")).toEqual([
    ["/* open", "comment"],
    ["still", "comment"],
  ]);
  expect(await tokens("a.graphql", '"""open\nstill')).toEqual([
    ['"""open', "string"],
    ["still", "string"],
  ]);
});

test("an ignore file's unclosed `[` and trailing `\\` are plain, never a stuck parser", async () => {
  expect(await tokens(".gitignore", "[")).toEqual([]);
  expect(await tokens(".gitignore", "foo[bar\n[[[")).toEqual([]);
  expect(await tokens(".gitignore", "a[\\")).toEqual([["\\", "escape"]]);
  expect(await tokens(".gitignore", "x\\")).toEqual([["\\", "escape"]]);
  expect(await tokens(".gitignore", "[a[b]")).toEqual([["[b]", "operator"]]);
});

test("GraphQL's keywords are fields inside a selection, but `on`", async () => {
  expectInOrder(await tokens("a.graphql", "{ node { type input ... on User } }"), [
    ["type", "propertyName"],
    ["input", "propertyName"],
    ["on", "keyword"],
    ["User", "typeName"],
  ]);
  expectInOrder(await tokens("a.graphql", "{ a }\ntype T { b: Int }"), [
    ["type", "keyword"],
    ["b", "propertyName"],
  ]);
});

test("a justfile line's first word is a recipe only before a `:` that is not `:=`", async () => {
  expect(await tokens("justfile", "build a b='x': dep")).toContainEqual(["build", "labelName"]);
  expect(await tokens("justfile", "x y := 1")).not.toContainEqual(["x", "labelName"]);
  expect(await tokens("justfile", "word only")).toEqual([]);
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

/** A file for each of Hive's own modes. */
const MODES = ["a.jsonc", ".gitignore", "Makefile", "justfile", "a.graphql"];
/** Characters every mode reads specially, then printable ASCII. */
const SPECIAL = `"'\`[]{}()\\/*?!#@$:=|&.-+\t `;
const PRINTABLE = Array.from({ length: 95 }, (_, i) => String.fromCharCode(32 + i)).join("");

test("every Hive mode reads arbitrary printable lines without throwing (30.1)", async () => {
  const next = random(30_1);
  const pick = (chars: string) => chars[Math.floor(next() * chars.length)];
  for (const path of MODES) {
    for (let file = 0; file < 40; file++) {
      const lines = Array.from({ length: 12 }, () =>
        Array.from({ length: Math.floor(next() * 60) }, () =>
          pick(next() < 0.5 ? SPECIAL : PRINTABLE),
        ).join(""),
      );
      const text = lines.join("\n");
      // Every token is a non-empty stretch of the text, after the one before it.
      let end = 0;
      for (const [from, to] of await spans(path, text)) {
        expect([path, text, from >= end && to > from && to <= text.length]).toEqual([
          path,
          text,
          true,
        ]);
        end = to;
      }
    }
  }
});

/**
 * The CPU time this thread takes parsing `text` with `support` `times` times, in ms. Neither other
 * processes' load nor this process's other threads (JavaScriptCore's concurrent collector and
 * JIT, which `process.cpuUsage` counts) add to it. A parse still unfinished after 10 s fails, the
 * guard against a hang.
 */
function parseTime(support: Extension, text: string, times: number) {
  const start = process.threadCpuUsage();
  for (let i = 0; i < times; i++) {
    const state = EditorState.create({ doc: text, extensions: support });
    if (!ensureSyntaxTree(state, state.doc.length, 10_000)) throw new Error("did not parse");
  }
  const { user, system } = process.threadCpuUsage(start);
  return (user + system) / 1000;
}

test("one long line parses in linear time in every Hive mode (30.1)", async () => {
  const shapes = ["a", "[", "a[", "a-", ":", "a:=", '"', '"""', "/*", "@", "$(", "{", "a ", "\\"];
  const lines = shapes.map((shape) => {
    const short = shape.repeat(Math.ceil(10_000 / shape.length));
    return { shape, short, long: short.repeat(8) };
  });
  for (const path of MODES) {
    const { support } = await load(path);
    // Warmed up once, so the JIT's tier-ups happen before any timing, not inside one run.
    for (const { short, long } of lines)
      for (const text of [short, long]) parseTime(support, text, 1);
    for (const { shape, short, long } of lines) {
      // A line 8 times longer takes about 8 times as long when parsing is linear, 64 when
      // quadratic. A ratio of CPU times per parse, not a wall-clock limit, so a loaded machine
      // cannot fail it; the best of interleaved runs drops the pauses.
      let shortBest = Number.POSITIVE_INFINITY;
      let longBest = Number.POSITIVE_INFINITY;
      // Earlier tests' garbage would be collected in the middle of a run.
      Bun.gc(true);
      // Each run parses the short line enough times (doubled until they take 4 ms) to be well
      // above the floor below, as one parse can take 0.02 ms, and the long line an eighth as many.
      let shortTimes = 1;
      while (shortTimes < 65_536 && parseTime(support, short, shortTimes) < 4) shortTimes *= 2;
      const longTimes = Math.ceil(shortTimes / 8);
      for (let run = 0; run < 3; run++) {
        shortBest = Math.min(shortBest, parseTime(support, short, shortTimes));
        longBest = Math.min(longBest, parseTime(support, long, longTimes));
      }
      // A floor under the short runs, so a sub-millisecond one cannot inflate the ratio.
      const ratio = longBest / longTimes / (Math.max(shortBest, 0.5) / shortTimes);
      expect([path, shape, ratio < 24]).toEqual([path, shape, true]);
    }
  }
}, 120_000);

// One Dark's highlight style (`oneDarkHighlightStyle`), rule for rule, as classes (28.25, 30.5a).
test("every highlight group gets One Dark's class, its later rule winning (30.5a)", () => {
  const groups: [Tag, string][] = [
    [t.keyword, "tok-keyword"],
    [t.controlKeyword, "tok-keyword"],
    [t.name, "tok-name"],
    [t.propertyName, "tok-name"],
    [t.deleted, "tok-name"],
    [t.character, "tok-name"],
    [t.macroName, "tok-name"],
    [t.function(t.variableName), "tok-function"],
    [t.labelName, "tok-function"],
    [t.color, "tok-constant"],
    [t.constant(t.name), "tok-constant"],
    [t.standard(t.name), "tok-constant"],
    [t.atom, "tok-constant"],
    [t.bool, "tok-constant"],
    [t.special(t.variableName), "tok-constant"],
    [t.definition(t.name), "tok-plain"],
    [t.separator, "tok-plain"],
    [t.typeName, "tok-type"],
    [t.className, "tok-type"],
    [t.number, "tok-type"],
    [t.changed, "tok-type"],
    [t.annotation, "tok-type"],
    [t.modifier, "tok-type"],
    [t.self, "tok-type"],
    [t.namespace, "tok-type"],
    [t.operator, "tok-operator"],
    [t.operatorKeyword, "tok-operator"],
    [t.url, "tok-operator"],
    [t.escape, "tok-operator"],
    [t.regexp, "tok-operator"],
    [t.special(t.string), "tok-operator"],
    // oneDark's link rule comes after its operator rule, so a link is a link.
    [t.link, "tok-link"],
    [t.meta, "tok-comment"],
    [t.comment, "tok-comment"],
    [t.lineComment, "tok-comment"],
    [t.strong, "tok-strong"],
    [t.emphasis, "tok-emphasis"],
    [t.strikethrough, "tok-strikethrough"],
    [t.heading, "tok-heading"],
    [t.heading1, "tok-heading"],
    [t.processingInstruction, "tok-string"],
    [t.string, "tok-string"],
    [t.inserted, "tok-string"],
    [t.invalid, "tok-invalid"],
  ];
  for (const [tag, cls] of groups) {
    expect({ tag: `${tag}`, cls: codeHighlighter.style([tag]) }).toEqual({ tag: `${tag}`, cls });
  }
  expect(codeHighlighter.style([t.content])).toBeNull();
  // A heading's mark has both classes; the style sheet's order decides (below).
  expect(codeHighlighter.style([t.heading, t.processingInstruction])).toBe(
    "tok-heading tok-string",
  );
});

/** Every rule of `selector` in src/styles.css, in order: its place and its declarations. */
function rulesOf(css: string, selector: string): [number, string[]][] {
  const found: [number, string[]][] = [];
  let at = css.indexOf(`\n${selector} {\n`);
  while (at >= 0) {
    const body = css.slice(at + selector.length + 4, css.indexOf("}", at));
    found.push([
      at,
      body
        .split(";")
        .map((d) => d.trim())
        .filter(Boolean),
    ]);
    at = css.indexOf(`\n${selector} {\n`, at + 1);
  }
  return found;
}

test("the style sheet gives each class its group's tokens, in One Dark's rule order (30.5a)", () => {
  const css = readFileSync(join(import.meta.dir, "..", "styles.css"), "utf8");
  // The colour and markup rules, in oneDarkHighlightStyle's order: a later rule wins on a token
  // with two classes (a heading's mark: the string's colour, the heading's bold).
  const expected: [string, string[]][] = [
    [".tok-keyword", ["color: var(--syn-keyword)"]],
    [".tok-name", ["color: var(--syn-name)"]],
    [".tok-function", ["color: var(--syn-function)"]],
    [".tok-constant", ["color: var(--syn-constant)"]],
    [".tok-plain", ["color: var(--syn-plain)"]],
    [".tok-type", ["color: var(--syn-type)"]],
    [".tok-operator", ["color: var(--syn-operator)"]],
    [".tok-comment", ["color: var(--syn-comment)"]],
    [".markdown-doc .tok-plain", ["color: inherit"]],
    [".tok-strong", ["font-weight: bold"]],
    [".tok-emphasis", ["font-style: italic"]],
    [".tok-strikethrough", ["text-decoration: line-through"]],
    [".tok-link", ["color: var(--syn-comment)", "text-decoration: underline"]],
    [".tok-heading", ["color: var(--syn-name)", "font-weight: bold"]],
    [".tok-string", ["color: var(--syn-string)"]],
    [".tok-invalid", ["color: var(--syn-invalid)"]],
  ];
  let last = -1;
  for (const [selector, declarations] of expected) {
    const rule = rulesOf(css, selector).find(([, d]) => !d[0]?.startsWith("font-style: var"));
    expect({ selector, declarations: rule?.[1] }).toEqual({ selector, declarations });
    expect({ selector, after: (rule?.[0] ?? -1) > last }).toEqual({ selector, after: true });
    last = rule?.[0] ?? -1;
  }
  // Each group's style and weight, before every colour, so markup's bold and italic win.
  const firstColour = rulesOf(css, ".tok-keyword")[1]?.[0] ?? 0;
  const groups = ["keyword", "name", "function", "constant", "plain", "type", "operator"];
  for (const group of [...groups, "comment", "string", "invalid"]) {
    const [at, shape] = rulesOf(css, `.tok-${group}`)[0] ?? [Infinity, []];
    expect({ group, shape }).toEqual({
      group,
      shape: [`font-style: var(--syn-${group}-style)`, `font-weight: var(--syn-${group}-weight)`],
    });
    expect(at).toBeLessThan(firstColour);
  }
  // Every token those rules name is set by both built-ins, as the service resolves them (30.5).
  const names = new Set([...css.matchAll(/var\((--syn-[a-z-]+)\)/g)].map((m) => m[1] as string));
  expect(names.size).toBe(30);
  for (const name of names) {
    expect({ name, dark: name in ONE_DARK.vars }).toEqual({ name, dark: true });
    expect({ name, light: name in ONE_LIGHT.vars }).toEqual({ name, light: true });
  }
});

test("the service's list of built-in languages is this one (31.2b)", async () => {
  const { builtinLanguages } = await import("./languages");
  const path = join(import.meta.dir, "../../crates/hive/src/plugins/languages.json");
  const now = `${JSON.stringify(builtinLanguages(), null, 2)}\n`;
  let before = "";
  try {
    before = readFileSync(path, "utf8");
  } catch {}
  // Written only when it changed (as the service's fixtures are): commit it then.
  if (before !== now) writeFileSync(path, now);
  expect(before === now, `${path} was stale and has been rewritten: commit it`).toBe(true);
  expect(builtinLanguages().find((l) => l.name === "GraphQL")?.extensions).toEqual([
    "graphql",
    "gql",
  ]);
  expect(builtinLanguages().find((l) => l.name === "TypeScript")?.extensions).toContain("ts");
  // Prisma comes only from a plugin (31.2k, the human 2026-12-08): no name, alias or ending.
  const prisma = (l: { name: string; alias: readonly string[]; extensions: readonly string[] }) =>
    [l.name, ...l.alias, ...l.extensions].some((word) => word.toLowerCase() === "prisma");
  expect(builtinLanguages().filter(prisma)).toEqual([]);
});

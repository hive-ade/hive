import {
  HighlightStyle,
  type Language,
  LanguageDescription,
  LanguageSupport,
  StreamLanguage,
  type StreamParser,
  type StringStream,
  syntaxHighlighting,
} from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import type { Extension } from "@codemirror/state";
import { tags as t, tagHighlighter } from "@lezer/highlight";
import type { PluginGrammar } from "../protocol";
import { pluginLanguage } from "./grammarHighlight";

/**
 * The editor's languages by file name (30.1, code-intelligence spike §3.2): language-data's, with
 * Hive's own descriptions before them for what it leaves plain. Every token gets a standard
 * `@lezer/highlight` tag, coloured by `codeHighlighter`.
 */

/**
 * The code's tokens as classes (30.5a): One Dark's highlight groups (`oneDarkHighlightStyle`,
 * rule for rule) as `tok-*` classes, which `src/styles.css` colours with the theme's `--syn-*`
 * tokens, in the editor, the diff and the Markdown preview alike. A later rule for a tag wins.
 */
export const codeHighlighter = tagHighlighter([
  { tag: t.keyword, class: "tok-keyword" },
  { tag: [t.name, t.deleted, t.character, t.propertyName, t.macroName], class: "tok-name" },
  { tag: [t.function(t.variableName), t.labelName], class: "tok-function" },
  { tag: [t.color, t.constant(t.name), t.standard(t.name)], class: "tok-constant" },
  { tag: [t.definition(t.name), t.separator], class: "tok-plain" },
  {
    tag: [
      t.typeName,
      t.className,
      t.number,
      t.changed,
      t.annotation,
      t.modifier,
      t.self,
      t.namespace,
    ],
    class: "tok-type",
  },
  {
    tag: [t.operator, t.operatorKeyword, t.url, t.escape, t.regexp, t.special(t.string)],
    class: "tok-operator",
  },
  { tag: [t.meta, t.comment], class: "tok-comment" },
  { tag: t.strong, class: "tok-strong" },
  { tag: t.emphasis, class: "tok-emphasis" },
  { tag: t.strikethrough, class: "tok-strikethrough" },
  { tag: t.link, class: "tok-link" },
  { tag: t.heading, class: "tok-heading" },
  { tag: [t.atom, t.bool, t.special(t.variableName)], class: "tok-constant" },
  { tag: [t.processingInstruction, t.string, t.inserted], class: "tok-string" },
  { tag: t.invalid, class: "tok-invalid" },
]);

/** A block comment's state: whether the line starts inside one. */
type Comment = { comment: boolean };

/** The rest of a `/* … *\/` comment from the stream's place; `state` says if it goes on. */
function blockComment(stream: StringStream, state: Comment): string {
  state.comment = !stream.skipTo("*/");
  if (state.comment) stream.skipToEnd();
  else stream.pos += 2;
  return "blockComment";
}

/** A string in double quotes from its opening quote, its escapes kept inside. */
const quoted = (stream: StringStream) => stream.match(/^"(?:[^"\\]|\\.)*"?/);

/** JSON with comments and trailing commas (`tsconfig.json`, `bun.lock`), coloured as JSON is. */
const jsonc: StreamParser<Comment> = {
  name: "jsonc",
  startState: () => ({ comment: false }),
  token(stream, state) {
    if (state.comment) return blockComment(stream, state);
    if (stream.eatSpace()) return null;
    if (stream.match("//")) {
      stream.skipToEnd();
      return "lineComment";
    }
    if (stream.match("/*")) return blockComment(stream, state);
    if (quoted(stream)) return stream.match(/^\s*:/, false) ? "propertyName" : "string";
    if (stream.match(/^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/)) return "number";
    if (stream.match(/^(?:true|false)\b/)) return "bool";
    if (stream.match(/^null\b/)) return "null";
    const ch = stream.next();
    return ch === "{" || ch === "}"
      ? "brace"
      : ch === "[" || ch === "]"
        ? "squareBracket"
        : ch === "," || ch === ":"
          ? "separator"
          : null;
  },
  languageData: { commentTokens: { line: "//", block: { open: "/*", close: "*/" } } },
};

/** `.gitignore` and its kin: comments, a pattern's `!` negation and its wildcards. */
const ignore: StreamParser<unknown> = {
  name: "ignore",
  token(stream) {
    if (stream.sol() && stream.match("#")) {
      stream.skipToEnd();
      return "lineComment";
    }
    if (stream.sol() && stream.match("!")) return "operator";
    if (stream.match(/^(?:\*\*|\*|\?)/)) return "operator";
    // A class never holds a `[`, so an unclosed one is read once, not again from each `[`.
    if (stream.match(/^\[(?:[^\][\\]|\\.)*\]/)) return "operator";
    if (stream.match("\\")) {
      stream.next();
      return "escape";
    }
    // An unclosed `[` is a plain character.
    if (!stream.eatWhile(/[^*?[\\]/)) stream.next();
    return null;
  },
  languageData: { commentTokens: { line: "#" } },
};

/** A `#` comment to the end of the line, if the stream is at one. */
function hashComment(stream: StringStream): string | null {
  if (!stream.match("#")) return null;
  stream.skipToEnd();
  return "lineComment";
}

/** A string in single or double quotes from its opening quote. */
const anyQuoted = (stream: StringStream) => stream.match(/^(?:"(?:[^"\\]|\\.)*"?|'[^']*'?)/);

const MAKE_KEYWORDS =
  /^-?(?:include|sinclude|ifeq|ifneq|ifdef|ifndef|else|endif|define|endef|export|unexport|override|private|vpath)\b/;

/** Makefiles: directives, variables and their uses, targets, recipes' strings. */
const makefile: StreamParser<unknown> = {
  name: "makefile",
  token(stream) {
    if (stream.sol() && !stream.match("\t", false)) {
      if (stream.match(MAKE_KEYWORDS)) return "keyword";
      if (stream.match(/^[\w.-]+(?=\s*(?:::=|:=|\?=|\+=|!=|=))/)) return "variableName.definition";
      if (stream.match(/^[^\s:=#$][^:=#$]*(?=:(?!=))/)) return "labelName";
    }
    if (stream.sol() && stream.match(/^\t[@+-]+/)) return "operator";
    if (stream.eatSpace()) return null;
    const comment = hashComment(stream);
    if (comment) return comment;
    if (stream.match(/^\$(?:\([^)]*\)?|\{[^}]*\}?|.)/)) return "variableName.special";
    if (anyQuoted(stream)) return "string";
    if (stream.match(/^(?:::=|:=|\?=|\+=|!=|=|::?|\|)/)) return "operator";
    stream.next();
    stream.eatWhile(/[^\s#$"':=|]/);
    return null;
  },
  languageData: { commentTokens: { line: "#" } },
};

const JUST_KEYWORDS = /^(?:set|alias|export|import|mod|unexport)\b/;

/**
 * A word starting a justfile's line: a recipe's name when the line's first `:` after it is not
 * `:=` (its parameters come between), else plain. One scan of the line, so a long one is linear.
 */
function justRecipe(stream: StringStream): string | null {
  const colon = stream.string.indexOf(":", stream.pos);
  return colon >= 0 && stream.string[colon + 1] !== "=" ? "labelName" : null;
}

/** justfiles: settings, variables, recipes and their attributes, `{{ … }}` interpolation. */
const justfile: StreamParser<unknown> = {
  name: "justfile",
  token(stream) {
    if (stream.sol() && !stream.match(/^\s/, false)) {
      if (stream.match(/^\[[^\]]*\]/)) return "meta";
      if (stream.match(JUST_KEYWORDS)) return "keyword";
      if (stream.match(/^[A-Za-z_][\w-]*(?=\s*:=)/)) return "variableName.definition";
      if (stream.match(/^@?[A-Za-z_][\w-]*/)) return justRecipe(stream);
    }
    if (stream.eatSpace()) return null;
    if (stream.match("{{")) return "meta";
    if (stream.match("}}")) return "meta";
    const comment = hashComment(stream);
    if (comment) return comment;
    if (stream.match(/^`[^`]*`?/)) return "string.special";
    if (anyQuoted(stream)) return "string";
    if (stream.match(/^(?:if|else)\b/)) return "controlKeyword";
    if (stream.match(/^(?::=|==|!=|=~|&&|\|\||:|\+|\/|\*)/)) return "operator";
    stream.next();
    stream.eatWhile(/[^\s#"'`{}:=!+/*&|]/);
    return null;
  },
  languageData: { commentTokens: { line: "#" } },
};

/** Where a Prisma schema's reader is: its block, a block's name next, how deep in `( … )`. */
type PrismaState = { block: "model" | "enum" | "config" | null; named: boolean; depth: number };

const PRISMA_BLOCKS = /^(?:model|type|view|enum|generator|datasource)\b/;

/**
 * A word in a Prisma block: an argument's name or value inside `( … )`; else a line's first word
 * is a field (an enum's value, a setting's key) and a model's next one its type.
 */
function prismaWord(stream: StringStream, state: PrismaState): string {
  if (state.depth > 0) return stream.match(/^\s*:/, false) ? "propertyName" : "variableName";
  if (stream.string.slice(0, stream.start).trim() === "") {
    return state.block === "enum" ? "variableName.constant" : "propertyName";
  }
  return state.block === "model" ? "typeName" : "variableName";
}

/** Prisma schemas: blocks and their names, fields and types, `@` attributes, functions. */
const prisma: StreamParser<PrismaState> = {
  name: "prisma",
  startState: () => ({ block: null, named: false, depth: 0 }),
  token(stream, state) {
    if (stream.eatSpace()) return null;
    if (stream.match("//")) {
      stream.skipToEnd();
      return "lineComment";
    }
    if (state.block === null && stream.match(PRISMA_BLOCKS)) {
      const kind = stream.current();
      state.block =
        kind === "enum"
          ? "enum"
          : kind === "generator" || kind === "datasource"
            ? "config"
            : "model";
      state.named = true;
      return "keyword";
    }
    // Only the word right after a block's keyword is its name (`model {` has none).
    const named = state.named;
    state.named = false;
    if (named && stream.match(/^\w+/)) return "typeName";
    if (stream.match(/^@@?[\w.]+/)) return "annotation";
    if (quoted(stream)) return "string";
    if (stream.match(/^-?\d+(?:\.\d+)?/)) return "number";
    if (stream.match(/^(?:true|false)\b/)) return "bool";
    if (stream.match(/^\w+(?=\()/)) return "variableName.function";
    if (stream.match(/^\w+/)) return prismaWord(stream, state);
    const ch = stream.next();
    if (ch === "(") state.depth++;
    if (ch === ")") state.depth = Math.max(0, state.depth - 1);
    if (ch === "}") state.block = null;
    return ch === "{" || ch === "}"
      ? "brace"
      : ch === "(" || ch === ")"
        ? "paren"
        : ch === "?" || ch === "[" || ch === "]" || ch === "="
          ? "operator"
          : null;
  },
  languageData: { commentTokens: { line: "//" } },
};

const GRAPHQL_KEYWORDS =
  /^(?:query|mutation|subscription|fragment|on|type|interface|union|enum|input|scalar|schema|extend|directive|implements|repeatable)\b/;

/** Whether a GraphQL reader is inside a `"""` block string, and how deep in `{ … }`. */
type GraphqlState = { block: boolean; depth: number };

/** The rest of a `"""` block string from the stream's place; `state` says if it goes on. */
function blockString(stream: StringStream, state: GraphqlState): string {
  state.block = !stream.skipTo('"""');
  if (state.block) stream.skipToEnd();
  else stream.pos += 3;
  return "string";
}

/** GraphQL schemas and queries: keywords, types, fields, variables, directives, strings. */
const graphql: StreamParser<GraphqlState> = {
  name: "graphql",
  startState: () => ({ block: false, depth: 0 }),
  token(stream, state) {
    if (state.block) return blockString(stream, state);
    if (stream.eatSpace()) return null;
    const comment = hashComment(stream);
    if (comment) return comment;
    if (stream.match('"""')) return blockString(stream, state);
    if (quoted(stream)) return "string";
    // Inside `{ … }` a keyword's word is a field (`{ node { type } }`), but `... on`.
    if (stream.match(state.depth > 0 ? /^on\b/ : GRAPHQL_KEYWORDS)) return "keyword";
    if (stream.match(/^(?:true|false)\b/)) return "bool";
    if (stream.match(/^null\b/)) return "null";
    if (stream.match(/^\$\w+/)) return "variableName";
    if (stream.match(/^@\w+/)) return "annotation";
    if (stream.match(/^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/)) return "number";
    if (stream.match(/^[A-Z]\w*/)) return "typeName";
    if (stream.match(/^[_a-z]\w*/)) return "propertyName";
    if (stream.match("...")) return "operator";
    const ch = stream.next();
    if (ch === "{") state.depth++;
    if (ch === "}") state.depth = Math.max(0, state.depth - 1);
    return ch === "{" || ch === "}"
      ? "brace"
      : ch === "(" || ch === ")"
        ? "paren"
        : ch === "!" || ch === "=" || ch === "|" || ch === "&" || ch === ":"
          ? "operator"
          : null;
  },
  languageData: { commentTokens: { line: "#" } },
};

/** A description of Hive's own for a stream parser. */
const own = <S>(
  name: string,
  parser: StreamParser<S>,
  spec: { alias?: string[]; extensions?: string[]; filename?: RegExp },
) =>
  LanguageDescription.of({
    name,
    ...spec,
    support: new LanguageSupport(StreamLanguage.define(parser)),
  });

/**
 * language-data's `name` again for more file names: the same loader, so both share what loads.
 * Several of its descriptions never share a name, so this gives one at most.
 */
const like = (name: string, spec: { extensions?: string[]; filename?: RegExp }) =>
  languages
    .filter((d) => d.name === name)
    .map((d) => LanguageDescription.of({ name, alias: d.alias, ...spec, load: () => d.load() }));

let yamlStyle: Promise<Extension> | null = null;

/**
 * YAML's plain values and block scalars are `content` in `@lezer/yaml`, which no style colours:
 * coloured as strings, in YAML only (other grammars use `content` for prose). Loads YAML once.
 */
function yamlValues(): Promise<Extension> {
  yamlStyle ??= (async () => {
    const yaml = await LanguageDescription.matchLanguageName(languages, "YAML")?.load();
    const style = (scope: Language) =>
      syntaxHighlighting(
        HighlightStyle.define([{ tag: t.content, class: "tok-string" }], { scope }),
      );
    return yaml ? style(yaml.language) : [];
  })();
  return yamlStyle;
}

/** YAML with its values coloured (`yamlValues`). */
const yaml = languages
  .filter((d) => d.name === "YAML")
  .map((d) =>
    LanguageDescription.of({
      name: d.name,
      alias: d.alias,
      extensions: d.extensions,
      async load() {
        const { language, support } = await d.load();
        return new LanguageSupport(language, [support, await yamlValues()]);
      },
    }),
  );

/**
 * Markdown with its fenced code coloured by the code's language (any of `all`), YAML's values
 * too (its style is scoped to YAML, so it must be in the editor for a fence to use it).
 */
const markdown = LanguageDescription.of({
  name: "Markdown",
  extensions: ["md", "markdown", "mkd"],
  async load() {
    const { markdown } = await import("@codemirror/lang-markdown");
    const { language, support } = markdown({ codeLanguages: all });
    return new LanguageSupport(language, [support, await yamlValues()]);
  },
});

/** The JSONC language, also for `.vscode/*.json` (by its folder, see `languageFor`). */
const jsoncDescription = own("JSONC", jsonc, {
  extensions: ["jsonc"],
  filename: /^(?:[tj]sconfig.*\.json|bun\.lock)$/,
});

/** Hive's descriptions, matched before language-data's. */
export const extraLanguages: LanguageDescription[] = [
  markdown,
  ...yaml,
  jsoncDescription,
  own("Prisma", prisma, { extensions: ["prisma"] }),
  own("GraphQL", graphql, {
    alias: ["gql"],
    extensions: ["graphql", "gql"],
  }),
  own("Ignore", ignore, { alias: ["gitignore"], filename: /^\.[\w-]*ignore$/ }),
  own("Makefile", makefile, {
    alias: ["make"],
    extensions: ["mk", "mak"],
    filename: /^(?:GNUmakefile|[Mm]akefile)$/,
  }),
  own("Justfile", justfile, {
    alias: ["just"],
    extensions: ["just"],
    filename: /^\.?[Jj]ustfile$/,
  }),
  ...like("TOML", { filename: /^(?:Cargo|uv)\.lock$/ }),
  ...like("Properties files", { filename: /^\.env(?:\..+)?$/ }),
  ...like("Dockerfile", {
    extensions: ["Dockerfile", "dockerfile", "Containerfile"],
    filename: /^(?:Dockerfile|Containerfile)(?:\..+)?$/,
  }),
  ...like("Shell", {
    extensions: ["zsh"],
    filename:
      /^\.(?:bashrc|bash_profile|bash_aliases|bash_logout|profile|zshrc|zshenv|zprofile|zlogin|zlogout|envrc)$/,
  }),
  ...like("XML", { extensions: ["plist", "csproj"] }),
];

/** Every language the editor knows, Hive's first (for file names and fenced code alike). */
const all: LanguageDescription[] = [...extraLanguages, ...languages];

/**
 * The language of the file at `path` (its name, or `.vscode/*.json` by its folder), or null: a
 * built-in one first, else one of the plugins' `grammars` (31.2b), which never replace a built-in.
 */
export function languageFor(
  path: string,
  grammars: readonly PluginGrammar[] = [],
): LanguageDescription | null {
  if (/(?:^|\/)\.vscode\/[^/]+\.json$/.test(path)) return jsoncDescription;
  const name = path.split("/").pop() ?? path;
  return LanguageDescription.matchFilename(all, name) ?? pluginLanguage(grammars, name);
}

/**
 * Every built-in language's name, aliases and file endings (31.2b): the service refuses a
 * plugin's grammar that would replace one (`crates/hive/src/plugins/languages.json`, written by
 * this file's tests from this list, never by hand).
 */
export function builtinLanguages() {
  return all.map((d) => ({ name: d.name, alias: d.alias, extensions: d.extensions }));
}

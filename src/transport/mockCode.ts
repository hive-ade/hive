import type {
  CodeDiagnostic,
  CodeServerInfo,
  CodeStatus,
  CodeSymbol,
  ServiceMessage,
  Settings,
} from "../protocol";

// The fake service's language servers (30.2a), with fixed answers: a TypeScript server in each
// project's node_modules, no rust-analyzer, and pyright on the PATH.

/** The servers Settings lists (`code_servers`). */
export const MOCK_CODE_SERVERS: CodeServerInfo[] = [
  {
    language: "typescript",
    name: "TypeScript",
    program: "tsc",
    path: null,
    version: null,
    note: "Looked for in each project's node_modules only",
  },
  {
    language: "typescript",
    name: "TypeScript",
    program: "typescript-language-server",
    path: null,
    version: null,
    note: "Not found on PATH",
  },
  {
    language: "rust",
    name: "Rust",
    program: "rust-analyzer",
    path: null,
    version: null,
    note: "Not found on PATH",
  },
  {
    language: "python",
    name: "Python",
    program: "pyright-langserver",
    path: "/usr/local/bin/pyright-langserver",
    version: "pyright 1.1.400",
    note: null,
  },
];

/**
 * What `outline` answers for a file whose server is ready: offsets in the mock's
 * src/server.ts (lines "// server line N"), "total" on its 10th line.
 */
export const MOCK_SYMBOLS: CodeSymbol[] = [
  { name: "Cart", kind: "class", at: 47, depth: 0 },
  { name: "items", kind: "property", at: 53, depth: 1 },
  { name: "add", kind: "method", at: 87, depth: 1 },
  { name: "total", kind: "method", at: 155, depth: 1 },
  { name: "formatPrice", kind: "function", at: 259, depth: 0 },
];

/** What `get_code_log` answers. */
export const MOCK_CODE_LOG = "Starting the server…\nerror: tsconfig.json: unknown option";

/**
 * The fake TypeScript server's diagnostics of `text` (30.4b): an error on its first five
 * characters and a warning over its second line, when it has them.
 */
export function mockDiagnostics(text: string): CodeDiagnostic[] {
  const items: CodeDiagnostic[] = [];
  const first = Math.min(text.length, 5);
  if (first > 0) {
    const message = "Cannot find name 'shop'.";
    items.push({ from: 0, to: first, severity: "error", message, code: "2304" });
  }
  const second = text.indexOf("\n") + 1;
  if (second > 0 && second < text.length) {
    const end = text.indexOf("\n", second);
    const to = end === -1 ? text.length : end;
    const message = "'x' is declared but its value is never read.";
    items.push({ from: second, to, severity: "warning", message, code: "6133" });
  }
  return items;
}
/** What `hover` answers over a name of a TypeScript file whose server is ready. */
export const MOCK_HOVER =
  "```typescript\nfunction greet(name: string): string\n```\n\nSays hello to **name**.";

/** The fake service's language for a file, by its name (the service decides it). */
function language(path: string): string | null {
  if (/\.(ts|tsx|js|jsx|mjs|cjs)$/.test(path)) return "typescript";
  if (path.endsWith(".rs")) return "rust";
  return null;
}

const WORD = /[\p{L}\p{N}_$]/u;

/** The whole-word matches of the name at (or just before) `at` in `text`, as offsets. */
export function wordMatches(text: string, at: number): { from: number; to: number }[] {
  let from = at;
  while (from > 0 && WORD.test(text[from - 1] ?? "")) from--;
  let to = at;
  while (to < text.length && WORD.test(text[to] ?? "")) to++;
  const word = text.slice(from, to);
  if (!word) return [];
  const ranges: { from: number; to: number }[] = [];
  for (let i = text.indexOf(word); i >= 0; i = text.indexOf(word, i + word.length)) {
    const end = i + word.length;
    if (!WORD.test(text[i - 1] ?? "") && !WORD.test(text[end] ?? ""))
      ranges.push({ from: i, to: end });
  }
  return ranges;
}

/** Where the fake TypeScript server says a name is defined outside the worktree (30.3, Q5). */
export const MOCK_LIBRARY = "/usr/local/lib/node_modules/typescript/lib/lib.es5.d.ts";

/** The text of `MOCK_LIBRARY`, which `open_file` reads once a definition named it. */
export const MOCK_LIBRARY_TEXT = [
  '/// <reference no-default-lib="true"/>',
  "",
  "interface Value {",
  "  readonly value: number;",
  "}",
  "",
].join("\n");

/**
 * Every whole-word, case-sensitive match of `symbol` in `text`, by line (as `git grep -w -F`
 * would find them, each of a line's): 0-based lines, UTF-16 columns, lines cut at 300.
 */
export function wholeWords(text: string, symbol: string) {
  if (!symbol) return [];
  return text.split("\n").flatMap((line, i) => {
    const found = [];
    for (let at = line.indexOf(symbol); at >= 0; at = line.indexOf(symbol, at + 1)) {
      const end = at + symbol.length;
      if (!WORD.test(line[at - 1] ?? "") && !WORD.test(line[end] ?? ""))
        found.push({ line: i, character: at, length: symbol.length, text: line.slice(0, 300) });
    }
    return found;
  });
}

/** The project settings' allowed flag (`code`), absent until answered. */
const trustOf = (settings: Settings, project: string) => settings.projects[project]?.code;

/**
 * The fake service's code intelligence: `send` delivers a message later, `projectOf` names a
 * worktree's project, `settings` reads the fake settings and `trusted` changes a project's.
 */
export function createMockCode(
  send: (message: ServiceMessage) => void,
  projectOf: (worktree: string) => string | null,
  settings: () => Settings,
  trusted: (project: string, allowed: boolean) => void,
) {
  /** The files open in the editor, by worktree and path, with the text they were opened with. */
  const open = new Map<string, { worktree: string; path: string; text: string }>();
  const status = (
    worktree: string,
    path: string | null,
    lang: string | null,
    state: CodeStatus["state"],
    message: string | null = null,
    progress: string | null = null,
  ): ServiceMessage => ({
    type: "code_status",
    worktree,
    project: projectOf(worktree) ?? worktree,
    path,
    language: lang,
    state,
    message,
    progress,
  });
  /** The state of the file's server, as the service would say it. */
  function statusOf(worktree: string, path: string): ServiceMessage[] {
    const lang = language(path);
    if (lang === "rust") {
      const missing = "No Rust server: rust-analyzer not found on PATH";
      return [status(worktree, path, lang, "missing", missing)];
    }
    if (!lang) return [status(worktree, path, null, "unsupported")];
    if (settings().code.off.includes(lang)) {
      return [status(worktree, path, lang, "off", "TypeScript: off in Settings")];
    }
    const trust = trustOf(settings(), projectOf(worktree) ?? worktree);
    if (trust === false) {
      return [status(worktree, path, lang, "not_trusted", "Not allowed for this project")];
    }
    if (trust !== true) {
      const ask = "Code intelligence runs this project's build tools";
      return [status(worktree, path, lang, "ask", ask)];
    }
    const indexing = status(worktree, path, lang, "indexing", "TypeScript: indexing…", "3/12");
    const ready = [indexing, status(worktree, null, lang, "ready")];
    if (settings().code.diagnostics_off.includes(lang)) return ready;
    const text = open.get(`${worktree}\n${path}`)?.text ?? "";
    const items = mockDiagnostics(text);
    return [...ready, { type: "code_diagnostics", worktree, path, seq: 0, items }];
  }
  /** Whether the file is open and its server ready: only then does it answer (30.3, 30.4a). */
  function ready(worktree: string, path: string): boolean {
    // Its statuses end ready (its diagnostics, 30.4b, may follow).
    const up = statusOf(worktree, path).some(
      (m) => m.type === "code_status" && m.state === "ready",
    );
    return open.has(`${worktree}\n${path}`) && up;
  }
  return {
    codeOpen(worktree: string, path: string, text = "") {
      open.set(`${worktree}\n${path}`, { worktree, path, text });
      for (const m of statusOf(worktree, path)) send(m);
    },
    codeClose(worktree: string, path: string) {
      open.delete(`${worktree}\n${path}`);
    },
    trustProject(project: string, allowed: boolean) {
      trusted(project, allowed);
      // The open files' servers start or stop at once.
      for (const f of open.values()) {
        if (projectOf(f.worktree) === project)
          for (const m of statusOf(f.worktree, f.path)) send(m);
      }
    },
    restartCodeServer(worktree: string, lang: string) {
      send(status(worktree, null, lang, "ready"));
    },
    getCodeLog(worktree: string, lang: string) {
      send({ type: "code_log", worktree, language: lang, text: MOCK_CODE_LOG });
    },
    listCodeServers() {
      send({ type: "code_servers", servers: MOCK_CODE_SERVERS });
    },
    /** The settings were `before`: the open files whose diagnostics were turned off lose them. */
    settingsChanged(before: Settings) {
      const off = settings().code.diagnostics_off;
      for (const { worktree, path } of open.values()) {
        const lang = language(path);
        if (lang && off.includes(lang) && !before.code.diagnostics_off.includes(lang))
          send({ type: "code_diagnostics", worktree, path, seq: 0, items: [] });
      }
    },
    /**
     * `find_occurrences` (30.2b): a ready server's answer, the whole-word matches of the name
     * at `at` in the text the file was opened with (its edits are not kept); else none, from
     * "text", for the editor to find.
     */
    findOccurrences(id: number, worktree: string, path: string, at: number) {
      const file = open.get(`${worktree}\n${path}`);
      if (!file || !ready(worktree, path)) {
        send({ type: "occurrences", id, ranges: [], source: "text" });
        return;
      }
      send({ type: "occurrences", id, ranges: wordMatches(file.text, at), source: "server" });
    },
    /** Its fixed text for an open file whose server is ready, else nothing (no text fallback). */
    hover(id: number, worktree: string, path: string) {
      send({
        type: "hover_info",
        id,
        markdown: ready(worktree, path) ? MOCK_HOVER : "",
        range: null,
      });
    },
    ready,
    /** The name at `at` of the text the open file was opened with; "" for none. */
    wordAt(worktree: string, path: string, at: number): string {
      const text = open.get(`${worktree}\n${path}`)?.text ?? "";
      const [first] = wordMatches(text, at).filter((r) => r.from <= at && at <= r.to);
      return first ? text.slice(first.from, first.to) : "";
    },
    /** The paths outside the worktree a definition named (the service keeps them per app). */
    named: new Set<string>(),
    /** The same symbols for any open file whose server is ready (30.4c), else why not. */
    outline(id: number, worktree: string, path: string) {
      const up = ready(worktree, path);
      const items = up ? MOCK_SYMBOLS : [];
      const error = up ? null : "No language server for this file";
      send({ type: "symbols", id, items, truncated: false, error });
    },
  };
}

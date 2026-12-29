import type {
  CodeChange,
  CodeDiagnostic,
  CodeHelp,
  CodeServerInfo,
  CodeStatus,
  CodeSymbol,
  ServiceMessage,
  Settings,
  StoredServer,
} from "../protocol";

// The fake service's language servers (30.2a), with fixed answers: a TypeScript server in each
// project's node_modules, pyright on the PATH, and no rust-analyzer but the one of the fake store
// (38.21d), offered once.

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

/**
 * What the fake TypeScript server completes (31.5), in its order: typing `cons` shows what
 * the human's screenshot of Zed shows. `text` is what accepting inserts (a snippet already made
 * plain text by the service), `docs` the selected item's Markdown, `import` an edit at the
 * file's start that comes when it is resolved. `const`'s docs only repeat its label, as the
 * real server's (32.11's screenshot); `quickS` and `drawEvery` match two items each, a list of
 * short labels and one whose label is long, for the popup's layout (32.11).
 */
export const MOCK_COMPLETIONS: {
  label: string;
  detail: string | null;
  text?: string;
  docs?: string;
  import?: string;
}[] = [
  { label: "const", detail: null, docs: "```typescript\nconst\n```" },
  {
    label: "console",
    detail: "var console: Console",
    docs: "```typescript\nvar console: Console\n```\n\nThe **console** object gives access to the debugging console.",
  },
  { label: "ConstantSourceNode", detail: "interface ConstantSourceNode" },
  {
    label: "consoleLog",
    detail: "function consoleLog(message: string): void",
    text: "consoleLog(message)",
  },
  { label: "Console", detail: "interface Console" },
  { label: "continue", detail: null },
  { label: "confirm", detail: "function confirm(message?: string): boolean" },
  { label: "ConvolverNode", detail: "interface ConvolverNode" },
  {
    label: "CountQueuingStrategy",
    detail:
      "var CountQueuingStrategy: { new (init: QueuingStrategyInit): CountQueuingStrategy; prototype: CountQueuingStrategy }",
  },
  { label: "CompositionEvent", detail: "interface CompositionEvent" },
  { label: "close", detail: "function close(): void" },
  { label: "closed", detail: "var closed: boolean" },
  { label: "clearTimeout", detail: "function clearTimeout(id: number | undefined): void" },
  { label: "crypto", detail: "var crypto: Crypto" },
  { label: "customElements", detail: "var customElements: CustomElementRegistry" },
  {
    label: "formatPrice",
    detail: "function formatPrice(cents: number): string",
    docs: "```typescript\nfunction formatPrice(cents: number): string\n```\n\nFormats a price in cents.",
    import: 'import { formatPrice } from "./price";\n',
  },
  {
    label: "quickSort",
    detail: "function quickSort(xs: number[]): number[]",
    docs: "```typescript\nfunction quickSort(xs: number[]): number[]\n```",
  },
  { label: "quickSelect", detail: null },
  {
    label:
      "drawEveryPendingFrameOfTheWholeWindowAfterTheLayoutHasSettledDownAgainAndTheFontsLoaded",
    detail: "function drawEveryPendingFrame(): void",
    docs: "```typescript\nfunction drawEveryPendingFrame(): void\n```\n\nDraws every pending frame of the whole window once its layout has settled down again and its fonts have loaded, so that nothing is measured twice.",
  },
  { label: "drawEveryFrame", detail: null },
];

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

/** What the service says of a file whose project's TypeScript is older (38.21c). */
export const MOCK_HIDDEN =
  "Read with TypeScript 7; this project uses 5.9, so its errors are hidden.";

/** Whether the fake project's TypeScript is older for the file: one named `legacy…`. */
const isOlder = (path: string) => /(^|\/)legacy[^/]*$/.test(path);

/** How long an offer stands once no file of its language is open, as the service has it. */
const OFFER_KEPT_MS = 60_000;

/** The names of the languages the fake service serves, by id. */
const NAMES: Record<string, string> = {
  typescript: "TypeScript",
  rust: "Rust",
  python: "Python",
  go: "Go",
};

/** The languages with a server of the user's own; Rust's is the fake store's. */
const OWN = ["typescript", "python"];

/** The user's own answer for a language in the project; null until there is one (38.21d). */
function answerOf(settings: Settings, project: string, lang: string): boolean | null {
  const { code, code_languages } = settings.projects[project] ?? {};
  if (code === false) return false;
  const answer = code_languages?.[lang];
  return typeof answer === "boolean" ? answer : null;
}

/** Whether the one "allowed" from before 38.21d still stands for the language. */
function isBefore(settings: Settings, project: string, lang: string): boolean {
  const { code, code_languages } = settings.projects[project] ?? {};
  const stands = code === true || code_languages?.[lang] === "before";
  return stands && answerOf(settings, project, lang) === null;
}

/**
 * The fake service's code intelligence: `send` delivers a message later, `projectOf` names a
 * worktree's project, `settings` reads the fake settings, `trusted` changes a project's answers
 * and `store` is the fake store's server of a plugin.
 */
export function createMockCode(
  send: (message: ServiceMessage) => void,
  projectOf: (worktree: string) => string | null,
  settings: () => Settings,
  trusted: (
    project: string,
    change: { code?: boolean | null; code_languages?: Record<string, unknown> },
  ) => void,
  store: (plugin: string) => StoredServer | undefined,
  projects: () => { id: string; name: string }[],
  /** On a remote host: it installs nothing, and says a refusal, shown nowhere else (38.21d). */
  remote = false,
) {
  /** The languages offered, and those whose offer still stands (38.21d). */
  const offered = new Set<string>();
  const standing = new Set<string>();
  /** The worktrees whose hidden errors were asked for (38.21c). */
  const shown = new Set<string>();
  /** When the last Rust file was closed; none while one is open. */
  let closed: number | null = null;
  /** The files open in the editor, by worktree and path, with the text they were opened with. */
  const open = new Map<string, { worktree: string; path: string; text: string }>();
  const status = (
    worktree: string,
    path: string | null,
    lang: string | null,
    state: CodeStatus["state"],
    message: string | null = null,
    progress: string | null = null,
    help: CodeHelp | null = null,
  ): ServiceMessage => ({
    type: "code_status",
    worktree,
    project: projectOf(worktree) ?? worktree,
    path,
    language: lang,
    state,
    message,
    progress,
    help,
  });
  /** Why there is no Rust server: the store's own, its offer made once, or nothing to say. */
  function rust(server: StoredServer): [CodeStatus["state"], string | null, string | null] {
    const mb = (bytes: number) => (bytes / 1e6).toFixed(1);
    if (server.download) {
      const { received, size } = server.download;
      return ["installing", "Installing Rust", `${mb(received)} of ${mb(size)} MB`];
    }
    if (server.failed) return ["failed", server.failed.message, null];
    if (offered.has("rust") && !standing.has("rust")) return ["missing", null, null];
    offered.add("rust");
    standing.add("rust");
    return ["offer", "Rust can show definitions, references and errors here.", null];
  }
  /** The state of the file's server, as the service would say it. */
  function statusOf(worktree: string, path: string): ServiceMessage[] {
    const lang = language(path);
    if (!lang) return [status(worktree, path, null, "unsupported")];
    const project = projectOf(worktree) ?? worktree;
    const trust =
      answerOf(settings(), project, lang) ??
      (OWN.includes(lang) && isBefore(settings(), project, lang));
    if (answerOf(settings(), project, lang) === false) {
      const why = remote ? "Not allowed for this project" : null;
      return [status(worktree, path, lang, "not_trusted", why)];
    }
    const name = NAMES[lang] ?? lang;
    if (settings().code.off.includes(lang)) {
      return [status(worktree, path, lang, "off", `${name}: off in Settings`)];
    }
    const server = store("rust");
    if (lang === "rust" && remote) {
      const missing = "No Rust server: rust-analyzer not found on PATH";
      return [status(worktree, path, lang, "missing", missing)];
    }
    if (lang === "rust" && server?.offered && !server.installed) {
      const { bytes: size } = server.offered;
      const help = { kind: "server", plugin: "rust", size, report: false } as const;
      return [status(worktree, path, lang, ...rust(server), help)];
    }
    if (!trust) {
      const folder = project.split("/").at(-1);
      const ask = `${name}'s server can run this project's code and any program, as you. Allow it in ${folder}?`;
      return [status(worktree, path, lang, "ask", ask)];
    }
    const indexing = status(worktree, path, lang, "indexing", `${name}: indexing…`, "3/12");
    const ready = [indexing, status(worktree, null, lang, "ready")];
    if (lang === "rust" || settings().code.diagnostics_off.includes(lang)) return ready;
    const text = open.get(`${worktree}\n${path}`)?.text ?? "";
    if (isOlder(path) && !shown.has(worktree)) {
      const hidden = MOCK_HIDDEN;
      return [...ready, { type: "code_diagnostics", worktree, path, seq: 0, items: [], hidden }];
    }
    const items = mockDiagnostics(text);
    return [...ready, { type: "code_diagnostics", worktree, path, seq: 0, items }];
  }
  /** Tells the open files' states again, of the language `lang` or of `project`. */
  function tell(of: { lang?: string; project?: string }) {
    for (const f of open.values()) {
      const same = of.lang ? language(f.path) === of.lang : projectOf(f.worktree) === of.project;
      if (same) for (const m of statusOf(f.worktree, f.path)) send(m);
    }
  }
  /** Whether the file is open and its server ready: only then does it answer (30.3, 30.4a). */
  function ready(worktree: string, path: string): boolean {
    // Its statuses end ready (its diagnostics, 30.4b, may follow).
    const up = statusOf(worktree, path).some(
      (m) => m.type === "code_status" && m.state === "ready",
    );
    return open.has(`${worktree}\n${path}`) && up;
  }
  /** Each open file's text as the editor has it now, its edits applied, and their `seq` (31.5). */
  const buffers = new Map<string, { text: string; seq: number }>();
  /** The last completion answered: its id and the items it listed. */
  let completed: { id: number; items: typeof MOCK_COMPLETIONS } = { id: 0, items: [] };
  return {
    codeOpen(worktree: string, path: string, text = "") {
      open.set(`${worktree}\n${path}`, { worktree, path, text });
      if (language(path) === "rust") {
        if (closed !== null && Date.now() - closed >= OFFER_KEPT_MS) standing.delete("rust");
        closed = null;
      }
      buffers.set(`${worktree}\n${path}`, { text, seq: 0 });
      for (const m of statusOf(worktree, path)) send(m);
    },
    /** The editor's changes at `seq`, each on the text the one before left (UTF-16 offsets). */
    codeEdit(worktree: string, path: string, seq: number, changes: CodeChange[]) {
      const key = `${worktree}\n${path}`;
      const buffer = buffers.get(key);
      if (buffer === undefined) return;
      let text = buffer.text;
      for (const c of changes) text = text.slice(0, c.from) + c.text + text.slice(c.to);
      buffers.set(key, { text, seq });
    },
    /**
     * `complete` (31.5): a ready server's items after a word or a `.`, or when asked, each
     * replacing the word typed before `at`; else none.
     */
    complete(id: number, worktree: string, path: string, at: number, explicit: boolean) {
      const text = buffers.get(`${worktree}\n${path}`)?.text ?? "";
      let from = Math.min(at, text.length);
      while (from > 0 && WORD.test(text[from - 1] ?? "")) from--;
      const asked = explicit || from < at || text[at - 1] === ".";
      const items = ready(worktree, path) && asked ? MOCK_COMPLETIONS : [];
      completed = { id, items };
      send({
        type: "completions",
        id,
        from,
        items: items.map((item) => ({
          label: item.label,
          detail: item.detail,
          edit: { from, to: at, text: item.text ?? item.label },
          edits: [],
        })),
        incomplete: false,
      });
    },
    /**
     * `resolve_completion`: the item's docs from the last completion, and its import only when
     * asked about the text as it is (`seq`), as the service answers.
     */
    resolveCompletion(
      id: number,
      worktree: string,
      path: string,
      seq: number,
      completion: number,
      index: number,
    ) {
      const item = completion === completed.id ? completed.items[index] : undefined;
      const current = buffers.get(`${worktree}\n${path}`)?.seq === seq;
      const edits = item?.import && current ? [{ from: 0, to: 0, text: item.import }] : [];
      send({ type: "completion_doc", id, markdown: item?.docs ?? "", edits });
    },
    codeClose(worktree: string, path: string) {
      open.delete(`${worktree}\n${path}`);
      if (![...open.values()].some((f) => language(f.path) === "rust")) closed ??= Date.now();
    },
    /**
     * As the service keeps an answer (38.21d): one against the project's for every language takes
     * its place, the others told by name; the whole refusal lifted, no "allowed" is kept.
     */
    trustProject(project: string, lang: string | null, allowed: boolean) {
      const { code, code_languages: kept = {} } = settings().projects[project] ?? {};
      const against = code === !allowed;
      if (lang !== null) {
        const said = allowed ? false : "before";
        const named = Object.fromEntries(Object.keys(NAMES).map((id) => [id, said]));
        trusted(project, {
          ...(against && { code: null }),
          code_languages: {
            ...(against && named),
            ...(!(against && allowed) && kept),
            [lang]: allowed,
          },
        });
      } else if (!allowed) trusted(project, { code: false });
      else if (against) {
        const left = Object.entries(kept).filter(([, a]) => a !== true && a !== "before");
        trusted(project, { code: null, code_languages: Object.fromEntries(left) });
      }
      // The open files' servers start or stop at once.
      tell({ project });
    },
    dismissCodeOffer(lang: string) {
      standing.delete(lang);
      tell({ lang });
    },
    listCodeLanguages() {
      const server = store("rust");
      const free = server?.offered && !server.installed && !server.download;
      send({
        type: "code_languages",
        available: free ? [{ plugin: "rust", name: "Rust", size: server.offered?.bytes ?? 0 }] : [],
        projects: projects().map(({ id, name }) => ({
          id,
          name,
          refused: settings().projects[id]?.code === false,
          languages: Object.entries(NAMES).map(([language, name]) => {
            const allowed = answerOf(settings(), id, language);
            const before = isBefore(settings(), id, language);
            return { language, name, allowed, before, limited: false };
          }),
        })),
      });
    },
    /** The store's server of `plugin` changed (38.21a): the open files of its language follow. */
    storeChanged(plugin: string) {
      if (store(plugin)?.installed) standing.delete(plugin);
      tell({ lang: plugin });
    },
    restartCodeServer(worktree: string, lang: string) {
      send(status(worktree, null, lang, "ready"));
    },
    showCodeErrors(worktree: string, lang: string) {
      shown.add(worktree);
      tell({ lang });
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

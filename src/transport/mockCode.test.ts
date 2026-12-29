import { expect, spyOn, test } from "bun:test";
import type { ServiceMessage } from "../protocol";
import { DEFAULT_SETTINGS, NO_SCRIPTS } from "../store";
import { createMockTransport, MOCK_REPOS, type MockOptions } from "./mock";
import {
  MOCK_CODE_LOG,
  MOCK_CODE_SERVERS,
  MOCK_COMPLETIONS,
  MOCK_HIDDEN,
  MOCK_HOVER,
  MOCK_LIBRARY,
  MOCK_LIBRARY_TEXT,
  MOCK_SYMBOLS,
  mockDiagnostics,
  wholeWords,
  wordMatches,
} from "./mockCode";

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
const [shop] = MOCK_REPOS;

async function connected(options: MockOptions = {}) {
  const transport = createMockTransport(null, null, options);
  const messages: ServiceMessage[] = [];
  await transport.connect((m) => messages.push(m));
  await tick();
  messages.length = 0;
  return { transport, messages };
}

const states = (messages: ServiceMessage[]) =>
  messages.flatMap((m) => (m.type === "code_status" ? [[m.path, m.language, m.state]] : []));

test("a TypeScript file asks first; allowed, its server indexes then is ready", async () => {
  const { transport, messages } = await connected();
  await transport.codeOpen(shop.id, "src/a.ts", "", null);
  await tick();
  expect(states(messages)).toEqual([["src/a.ts", "typescript", "ask"]]);
  expect(messages[0]).toMatchObject({ project: shop.id });
  messages.length = 0;
  await transport.trustProject(shop.id, "typescript", true, null);
  await tick();
  const settings = messages.find((m) => m.type === "settings");
  expect(settings?.type === "settings" && settings.settings.projects[shop.id]).toMatchObject({
    code_languages: { typescript: true },
  });
  expect(states(messages)).toEqual([
    ["src/a.ts", "typescript", "indexing"],
    [null, "typescript", "ready"],
  ]);
  messages.length = 0;
  await transport.trustProject(shop.id, "typescript", false, null);
  await transport.trustProject("/elsewhere", "typescript", true, null);
  await tick();
  expect(states(messages)).toEqual([["src/a.ts", "typescript", "not_trusted"]]);
  // Closed: no longer told of.
  await transport.codeEdit(shop.id, "src/a.ts", 1, [], null);
  await transport.codeClose(shop.id, "src/a.ts", null);
  messages.length = 0;
  await transport.trustProject(shop.id, "typescript", true, null);
  await tick();
  expect(states(messages)).toEqual([]);
});

test("a Rust file is offered a server, a Markdown one has none known, an off language is off", async () => {
  const { transport, messages } = await connected();
  await transport.codeOpen(shop.id, "src/main.rs", "", null);
  await transport.codeOpen(shop.id, "README.md", "", null);
  await transport.codeOpen("/not/followed", "a.md", "", null);
  await transport.setSettings({
    ...DEFAULT_SETTINGS,
    code: { ...DEFAULT_SETTINGS.code, off: ["typescript"] },
  });
  await transport.codeOpen(shop.id, "b.tsx", "", null);
  await tick();
  expect(states(messages)).toEqual([
    ["src/main.rs", "rust", "offer"],
    ["README.md", null, "unsupported"],
    ["a.md", null, "unsupported"],
    ["b.tsx", "typescript", "off"],
  ]);
  const away = messages.find((m) => m.type === "code_status" && m.path === "a.md");
  expect(away).toMatchObject({ project: "/not/followed" });
});

test("a restart is ready; the log and the servers have fixed answers", async () => {
  const { transport, messages } = await connected();
  await transport.restartCodeServer(shop.id, "typescript");
  await transport.getCodeLog(shop.id, "typescript");
  await transport.listCodeServers();
  await tick();
  expect(states(messages)).toEqual([[null, "typescript", "ready"]]);
  expect(messages[1]).toEqual({
    type: "code_log",
    worktree: shop.id,
    language: "typescript",
    text: MOCK_CODE_LOG,
  });
  expect(messages[2]).toEqual({ type: "code_servers", servers: MOCK_CODE_SERVERS });
});

test("a ready TypeScript file gets fixed diagnostics of its text, none with them off", async () => {
  const { transport, messages } = await connected();
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.codeOpen(shop.id, "src/a.ts", "const x = 1;\nlet y;\n", null);
  await tick();
  const sent = messages.filter((m) => m.type === "code_diagnostics");
  expect(sent).toEqual([
    {
      type: "code_diagnostics",
      worktree: shop.id,
      path: "src/a.ts",
      seq: 0,
      items: mockDiagnostics("const x = 1;\nlet y;\n"),
    },
  ]);
  messages.length = 0;
  await transport.setSettings({
    ...DEFAULT_SETTINGS,
    projects: { [shop.id]: { scripts: { setup: null, archive: null, run: [] }, code: true } },
    code: { ...DEFAULT_SETTINGS.code, diagnostics_off: ["typescript"] },
  });
  await transport.codeOpen(shop.id, "src/b.ts", "x", null);
  await tick();
  // Turned off: the open file's are taken away, and a file opened then gets none.
  const cleared = {
    type: "code_diagnostics" as const,
    worktree: shop.id,
    path: "src/a.ts",
    seq: 0,
  };
  expect(messages.filter((m) => m.type === "code_diagnostics")).toEqual([
    { ...cleared, items: [] },
  ]);
  // Another change leaves them be.
  messages.length = 0;
  const still = { ...DEFAULT_SETTINGS.code, diagnostics_off: ["typescript"], idle_minutes: 20 };
  await transport.setSettings({ ...DEFAULT_SETTINGS, code: still });
  await tick();
  expect(messages.filter((m) => m.type === "code_diagnostics")).toEqual([]);
});

test("the fake diagnostics: an error on the first characters, a warning over the second line", () => {
  expect(mockDiagnostics("")).toEqual([]);
  expect(mockDiagnostics("ab").map((d) => [d.from, d.to, d.severity])).toEqual([[0, 2, "error"]]);
  expect(mockDiagnostics("abcdefg\nhi\nj").map((d) => [d.from, d.to, d.severity])).toEqual([
    [0, 5, "error"],
    [8, 10, "warning"],
  ]);
  expect(mockDiagnostics("a\nbc").map((d) => [d.from, d.to])).toEqual([
    [0, 4],
    [2, 4],
  ]);
  // A last line break starts no second line.
  expect(mockDiagnostics("a\n")).toHaveLength(1);
});

test("occurrences come from a ready server as the name's whole words, else from text", async () => {
  const { transport, messages } = await connected();
  const found = () => messages.filter((m) => m.type === "occurrences");
  const text = "let item = items[0];\nitem.x = $a + $a;";
  await transport.findOccurrences(1, shop.id, "src/a.ts", 0, 5, null);
  await transport.codeOpen(shop.id, "src/a.ts", text, null);
  await transport.findOccurrences(2, shop.id, "src/a.ts", 0, 5, null);
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.findOccurrences(3, shop.id, "src/a.ts", 0, 6, null);
  await transport.codeOpen(shop.id, "README.md", "item", null);
  await transport.findOccurrences(4, shop.id, "README.md", 0, 0, null);
  await transport.cancelQuery(4, null);
  await tick();
  expect(found()).toEqual([
    { type: "occurrences", id: 1, ranges: [], source: "text" },
    { type: "occurrences", id: 2, ranges: [], source: "text" },
    {
      type: "occurrences",
      id: 3,
      ranges: [
        { from: 4, to: 8 },
        { from: 21, to: 25 },
      ],
      source: "server",
    },
    { type: "occurrences", id: 4, ranges: [], source: "text" },
  ]);
  // At the end of a name, `$` a part of it; off any name, nothing.
  expect(wordMatches(text, 8)).toEqual([
    { from: 4, to: 8 },
    { from: 21, to: 25 },
  ]);
  expect(wordMatches("x $a + $a", 4)).toEqual([
    { from: 2, to: 4 },
    { from: 7, to: 9 },
  ]);
  expect(wordMatches(text, 3)).toEqual([{ from: 0, to: 3 }]);
  expect(wordMatches("a + b", 2)).toEqual([]);
});

test("a hover has the fixed text only over a file whose server is ready (30.4a)", async () => {
  const { transport, messages } = await connected();
  const hovers = () =>
    messages.flatMap((m) => (m.type === "hover_info" ? [[m.id, m.markdown]] : []));
  // Not open, then open but never allowed, a Rust file with no server: nothing.
  await transport.hover(1, shop.id, "src/a.ts", 0, 0, null);
  await transport.codeOpen(shop.id, "src/a.ts", "", null);
  await transport.hover(2, shop.id, "src/a.ts", 0, 0, null);
  await transport.codeOpen(shop.id, "src/main.rs", "", null);
  await transport.hover(3, shop.id, "src/main.rs", 0, 0, null);
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.hover(4, shop.id, "src/a.ts", 0, 0, null);
  await tick();
  expect(hovers()).toEqual([
    [1, ""],
    [2, ""],
    [3, ""],
    [4, MOCK_HOVER],
  ]);
});

test("whole words of a text by line, at their UTF-16 places", () => {
  expect(wholeWords("a value; values\nvalue = value_x\n", "value")).toEqual([
    { line: 0, character: 2, length: 5, text: "a value; values" },
    { line: 1, character: 0, length: 5, text: "value = value_x" },
  ]);
  expect(wholeWords("x", "")).toEqual([]);
  expect(wholeWords("v".repeat(400), "v".repeat(400))[0]?.text).toHaveLength(300);
});

test("references are the worktree's whole words, from the server once it is ready (30.3)", async () => {
  const { transport, messages } = await connected();
  const answers = () => messages.filter((m) => m.type === "references");
  await transport.findReferences(1, shop.id, "src/a.ts", 0, 0, "value", null);
  await transport.codeOpen(shop.id, "src/a.ts", "value", null);
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.findReferences(2, shop.id, "src/a.ts", 0, 0, "value", null);
  await transport.findReferences(3, "/nowhere", "a.ts", 0, 0, "value", null);
  await tick();
  const [text, server, nowhere] = answers();
  expect(text).toMatchObject({ id: 1, symbol: "value", source: "text", error: null });
  expect(server).toMatchObject({ id: 2, source: "server", truncated: false });
  const found = text?.type === "references" ? text.files : [];
  expect(found.length).toBeGreaterThan(1);
  expect(found[0]?.matches[0]).toEqual({
    line: 1,
    character: 13,
    length: 5,
    text: "export const value = 1;",
  });
  expect(nowhere).toMatchObject({
    files: [],
    error: "/nowhere is not a worktree of a followed project",
  });
});

test("a definition: the fake library first, read-only once named, then the worktree's (30.3)", async () => {
  const { transport, messages } = await connected();
  const of = (type: string) => messages.filter((m) => m.type === type);
  // Never named: refused.
  await transport.openFile(shop.id, MOCK_LIBRARY, "head");
  await transport.findDefinition(1, shop.id, "src/a.ts", 0, 1, null);
  await transport.codeOpen(shop.id, "src/a.ts", "value", null);
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.findDefinition(2, shop.id, "src/a.ts", 0, 1, null);
  await tick();
  await transport.openFile(shop.id, MOCK_LIBRARY, "head");
  await tick();
  const [none, two] = of("definition");
  expect(none).toEqual({ type: "definition", id: 1, locations: [] });
  const locations = two?.type === "definition" ? two.locations : [];
  expect(locations[0]).toEqual({ path: MOCK_LIBRARY, line: 2, character: 10, external: true });
  expect(locations.slice(1).map((l) => l.external)).toEqual([false, false]);
  const [refused, read] = of("file");
  expect(refused).toMatchObject({
    path: MOCK_LIBRARY,
    content: null,
    external: true,
    error: "not a definition a language server named in this app",
  });
  expect(read).toMatchObject({ content: MOCK_LIBRARY_TEXT, external: true, error: null });
});

test("a ready server completes after a word or a dot, or when asked, over the typed word (31.5)", async () => {
  const { transport, messages } = await connected();
  const answers = () => messages.flatMap((m) => (m.type === "completions" ? [m] : []));
  const labels = (n: number) => answers()[n]?.items.map((i) => i.label);
  // Not allowed yet: nothing.
  await transport.codeOpen(shop.id, "src/a.ts", "x co", null);
  await transport.complete(1, shop.id, "src/a.ts", 0, 4, false, null);
  await transport.trustProject(shop.id, "typescript", true, null);
  // Its edits are kept: the word typed is the one the editor has.
  await transport.codeEdit(shop.id, "src/a.ts", 1, [{ from: 4, to: 4, text: "ns" }], null);
  await transport.complete(2, shop.id, "src/a.ts", 1, 6, false, null);
  await transport.codeEdit(shop.id, "src/a.ts", 2, [{ from: 6, to: 6, text: " a." }], null);
  await transport.complete(3, shop.id, "src/a.ts", 2, 9, false, null);
  await transport.codeEdit(shop.id, "src/a.ts", 3, [{ from: 9, to: 9, text: " " }], null);
  await transport.complete(4, shop.id, "src/a.ts", 3, 10, false, null);
  await transport.complete(5, shop.id, "src/a.ts", 3, 10, true, null);
  // A file not open, or one never edited: nothing typed there.
  await transport.codeEdit(shop.id, "src/none.ts", 1, [{ from: 0, to: 0, text: "x" }], null);
  await transport.complete(6, shop.id, "src/none.ts", 1, 1, true, null);
  await tick();
  expect(answers().map((a) => [a.id, a.from, a.items.length])).toEqual([
    [1, 2, 0],
    [2, 2, MOCK_COMPLETIONS.length],
    [3, 9, MOCK_COMPLETIONS.length],
    [4, 10, 0],
    [5, 10, MOCK_COMPLETIONS.length],
    [6, 0, 0],
  ]);
  expect(labels(1)?.slice(0, 3)).toEqual(["const", "console", "ConstantSourceNode"]);
  expect(answers()[1]?.items[3]).toEqual({
    label: "consoleLog",
    detail: "function consoleLog(message: string): void",
    edit: { from: 2, to: 6, text: "consoleLog(message)" },
    edits: [],
  });
});

test("an item's docs and import are the last completion's (31.5)", async () => {
  const { transport, messages } = await connected();
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.codeOpen(shop.id, "src/a.ts", "fo", null);
  await transport.complete(1, shop.id, "src/a.ts", 0, 2, false, null);
  const price = MOCK_COMPLETIONS.findIndex((i) => i.label === "formatPrice");
  const console = MOCK_COMPLETIONS.findIndex((i) => i.label === "console");
  const keyword = MOCK_COMPLETIONS.findIndex((i) => i.label === "continue");
  // An item of the list without docs, not an index past the items.
  expect(keyword).toBeGreaterThanOrEqual(0);
  expect(MOCK_COMPLETIONS[keyword]?.docs).toBeUndefined();
  await transport.resolveCompletion(2, shop.id, "src/a.ts", 0, 1, price, null);
  await transport.resolveCompletion(3, shop.id, "src/a.ts", 0, 1, console, null);
  await transport.resolveCompletion(4, shop.id, "src/a.ts", 0, 1, keyword, null);
  // Another completion's, or past its items: nothing.
  await transport.resolveCompletion(5, shop.id, "src/a.ts", 0, 9, console, null);
  await transport.resolveCompletion(6, shop.id, "src/a.ts", 0, 1, 999, null);
  // Asked about a text since edited: its docs, no import; about the text now: its import.
  await transport.codeEdit(shop.id, "src/a.ts", 1, [{ from: 2, to: 2, text: "r" }], null);
  await transport.resolveCompletion(7, shop.id, "src/a.ts", 0, 1, price, null);
  await transport.resolveCompletion(8, shop.id, "src/a.ts", 1, 1, price, null);
  await tick();
  const docs = messages.flatMap((m) => (m.type === "completion_doc" ? [m] : []));
  expect(docs.map((d) => [d.id, d.markdown.length > 0, d.edits.length])).toEqual([
    [2, true, 1],
    [3, true, 0],
    [4, false, 0],
    [5, false, 0],
    [6, false, 0],
    [7, true, 0],
    [8, true, 1],
  ]);
  expect(docs[0]?.edits[0]).toEqual({
    from: 0,
    to: 0,
    text: 'import { formatPrice } from "./price";\n',
  });
});

test("an open file whose server is ready has the fixed symbols; another, why not (30.4c)", async () => {
  const { transport, messages } = await connected();
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.codeOpen(shop.id, "src/a.ts", "", null);
  await transport.codeOpen(shop.id, "src/main.rs", "", null);
  await transport.outline(1, shop.id, "src/a.ts", 0, null);
  await transport.outline(2, shop.id, "src/main.rs", 0, null);
  await transport.outline(3, shop.id, "src/b.ts", 0, null);
  await tick();
  const answers = messages.flatMap((m) => (m.type === "symbols" ? [m] : []));
  const none = { items: [], truncated: false, error: "No language server for this file" };
  expect(answers).toEqual([
    { type: "symbols", id: 1, items: MOCK_SYMBOLS, truncated: false, error: null },
    { type: "symbols", id: 2, ...none },
    { type: "symbols", id: 3, ...none },
  ]);
});

/** The states told of, with the message, the progress and the help. */
const lines = (messages: ServiceMessage[]) =>
  messages.flatMap((m) =>
    m.type === "code_status" ? [[m.state, m.message, m.progress, m.help?.kind ?? null]] : [],
  );
test("Rust's server (38.21d): offered once, installed, asked about, then ready", async () => {
  // The download's steps, made by hand.
  const steps: (() => void)[] = [];
  const { transport, messages } = await connected({ wait: (step) => steps.push(step) });
  const offer = "Rust can show definitions, references and errors here.";
  await transport.codeOpen(shop.id, "a.rs", "", null);
  await transport.dismissCodeOffer("rust");
  await tick();
  expect(lines(messages)).toEqual([
    ["offer", offer, null, "server"],
    ["missing", null, null, "server"],
  ]);
  // From the palette all the same; cancelled, it is not offered again.
  messages.length = 0;
  await transport.listCodeLanguages();
  await transport.installServer("rust");
  await transport.listCodeLanguages();
  await transport.cancelServer("rust");
  await tick();
  const available = messages.flatMap((m) => (m.type === "code_languages" ? [m.available] : []));
  expect(available).toEqual([[{ plugin: "rust", name: "Rust", size: 14_555_362 }], []]);
  expect(lines(messages)).toEqual([
    ["installing", "Installing Rust", "0.0 of 14.6 MB", "server"],
    ["missing", null, null, "server"],
  ]);
  messages.length = 0;
  await transport.installServer("rust");
  for (let step = steps.shift(); step; step = steps.shift()) step();
  await tick();
  const told = lines(messages);
  expect(told.at(-2)).toEqual(["installing", "Installing Rust", "14.6 of 14.6 MB", "server"]);
  expect(told.at(-1)?.slice(0, 2)).toEqual([
    "ask",
    "Rust's server can run this project's code and any program, as you. Allow it in shop?",
  ]);
  messages.length = 0;
  await transport.trustProject(shop.id, "rust", true, null);
  await tick();
  expect(lines(messages).map(([state]) => state)).toEqual(["indexing", "ready"]);
});

test("the offer ends a minute after the last file of its language", async () => {
  const { transport, messages } = await connected();
  await transport.codeOpen(shop.id, "a.rs", "", null);
  await transport.codeOpen(shop.id, "b.rs", "", null);
  await transport.codeClose(shop.id, "a.rs", null);
  await transport.codeOpen(shop.id, "a.rs", "", null);
  await transport.codeClose(shop.id, "a.rs", null);
  await transport.codeClose(shop.id, "b.rs", null);
  // The editor closes one file to show another.
  const start = Date.now();
  const now = spyOn(Date, "now").mockImplementation(() => start + 59_000);
  await transport.codeOpen(shop.id, "a.rs", "", null);
  await transport.codeClose(shop.id, "a.rs", null);
  now.mockImplementation(() => start + 119_000);
  await transport.codeOpen(shop.id, "a.rs", "", null);
  now.mockRestore();
  await tick();
  const states = lines(messages).map(([state]) => state);
  expect(states).toEqual(["offer", "offer", "offer", "offer", "missing"]);
});

test("the projects' answers: one language, all refused, one allowed again alone, asked again", async () => {
  const { transport, messages } = await connected();
  const answers = async () => {
    messages.length = 0;
    await transport.listCodeLanguages();
    await tick();
    const told = messages.find((m) => m.type === "code_languages");
    const project = told?.type === "code_languages" && told.projects.find((p) => p.id === shop.id);
    if (!project) throw new Error("not told of");
    return [project.refused, ...project.languages.map((l) => (l.before ? "before" : l.allowed))];
  };
  expect(await answers()).toEqual([false, null, null, null, null]);
  await transport.trustProject(shop.id, "python", false, null);
  expect(await answers()).toEqual([false, null, null, false, null]);
  await transport.trustProject(shop.id, null, false, null);
  expect(await answers()).toEqual([true, false, false, false, false]);
  // One allowed allows it alone.
  await transport.trustProject(shop.id, "rust", true, null);
  expect(await answers()).toEqual([false, false, true, false, false]);
  // Not refused as a whole: nothing to lift.
  await transport.trustProject(shop.id, null, true, null);
  expect(await answers()).toEqual([false, false, true, false, false]);
  // Lifted, each is asked about again but what was refused by name.
  await transport.trustProject(shop.id, null, false, null);
  await transport.trustProject(shop.id, null, true, null);
  expect(await answers()).toEqual([false, false, null, false, false]);
});

test("a project allowed before each language had its answer: the user's servers alone", async () => {
  const projects = { [shop.id]: { scripts: NO_SCRIPTS, code: true } };
  const { transport, messages } = await connected({ settings: { ...DEFAULT_SETTINGS, projects } });
  const told = async () => {
    messages.length = 0;
    await transport.listCodeLanguages();
    await tick();
    const all = messages.flatMap((m) => (m.type === "code_languages" ? m.projects : []));
    const project = all.find((p) => p.id === shop.id);
    return project?.languages.map((l) => (l.before ? "before" : l.allowed));
  };
  expect(await told()).toEqual(["before", "before", "before", "before"]);
  await transport.codeOpen(shop.id, "a.ts", "", null);
  await transport.installServer("rust");
  await transport.codeOpen(shop.id, "a.rs", "", null);
  await tick();
  const states = lines(messages).map(([state]) => state);
  expect(states).toEqual(["indexing", "ready", "installing"]);
  // One refused: the old answer goes, and what it said of each other language stays.
  await transport.trustProject(shop.id, "typescript", false, null);
  expect(await told()).toEqual([false, "before", "before", "before"]);
});

test("a remote host installs nothing and says what it refused", async () => {
  const messages: ServiceMessage[] = [];
  const transport = createMockTransport(null, null, { remote: true });
  await transport.connect((m) => messages.push(m));
  await transport.trustProject(shop.id, "typescript", false, null);
  await tick();
  messages.length = 0;
  await transport.codeOpen(shop.id, "a.rs", "", null);
  await transport.codeOpen(shop.id, "a.ts", "", null);
  await tick();
  expect(lines(messages)).toEqual([
    ["missing", "No Rust server: rust-analyzer not found on PATH", null, null],
    ["not_trusted", "Not allowed for this project", null, null],
  ]);
});

test("an older project's errors are hidden until they are asked for (38.21c)", async () => {
  const { transport, messages } = await connected();
  await transport.trustProject(shop.id, "typescript", true, null);
  await transport.codeOpen(shop.id, "src/legacy.ts", "const x", null);
  await tick();
  const told = () => messages.filter((m) => m.type === "code_diagnostics");
  const of = { type: "code_diagnostics", worktree: shop.id, path: "src/legacy.ts", seq: 0 };
  expect<unknown[]>(told()).toEqual([{ ...of, items: [], hidden: MOCK_HIDDEN }]);
  messages.length = 0;
  await transport.showCodeErrors(shop.id, "typescript");
  await tick();
  expect<unknown[]>(told()).toEqual([{ ...of, items: mockDiagnostics("const x") }]);
});

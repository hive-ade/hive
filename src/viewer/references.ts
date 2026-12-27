import { Facet } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import type { DefinitionLocation, ReferenceFile, References } from "../protocol";
import {
  codeStatusOf,
  hostView,
  onHost,
  type ReferencesShown,
  setEditing,
  setOpenFile,
  showNotice,
  shownRole,
  showPanelView,
  useHive,
} from "../store";
import { transport } from "../transport";
import { commandKey } from "../window";
import { isDirty } from "./buffer";
import { nextQueryId } from "./codeSync";
import { shownEditor } from "./occurrences";

// 30.3: find all references (Shift+F12) and go to definition (F12, ⌘-click), asked of the
// file's host about the word at a place of its buffer. References fill the References view,
// grouped by file: the server's, or, without one, the worktree's whole-word text matches
// (`git grep`, "Text matches for …"). A definition opens at its line: inside the worktree as
// editable text, outside it read-only (Q5); several open the first and list them all.

/** The file an editor asks about: on the host `on` it was opened on, at the buffer's `seq()`. */
export type CodeFile = { worktree: string; path: string; on: string | null; seq: () => number };

/** The editor's file, for the commands that act on the editor shown. */
const codeFile = Facet.define<CodeFile, CodeFile | null>({ combine: (all) => all[0] ?? null });

type Kind = "references" | "definition";

/** A query waiting for its answer; a references one with the view its host showed before. */
type Asked = { id: number; file: CodeFile; symbol: string; before?: ReferencesShown | null };

/** One query waiting of each kind: a newer one of the same kind cancels it, never the other. */
const waiting: Record<Kind, Asked | null> = { references: null, definition: null };

/** The answer `id` from `host` is the one of `kind` waited for: taken, it waits no more. */
function take(id: number, host: string | null | undefined, kind: Kind): Asked | null {
  const asked = waiting[kind];
  if (asked?.id !== id || (host ?? null) !== asked.file.on) return null;
  waiting[kind] = null;
  return asked;
}

const shownHost = () => useHive.getState().host ?? null;

/**
 * `references` (null: none) for the References view of the host `on`: its data, shown or kept
 * while another host shows, so an answer that comes meanwhile is there when it shows again. The
 * view opens when that host shows.
 */
function showList(on: string | null, references: ReferencesShown | null) {
  useHive.setState((s) => onHost(s, on, () => ({ references })));
  if (shownHost() === on) showPanelView("references");
}

/**
 * Asks the file's host about the word at `pos` of `view` (none there, or no file: nothing): its
 * references or its definition. A teammate's editor asks nothing: the owner's servers are the
 * owner's.
 */
export function ask(view: EditorView, pos: number, kind: Kind): boolean {
  const file = view.state.facet(codeFile);
  const word = view.state.wordAt(pos);
  if (!file || !word) return false;
  const symbol = view.state.sliceDoc(word.from, word.to);
  if (!owned(file)) {
    showNotice("info", "References and definitions come from the owner's language servers");
    return true;
  }
  const previous = waiting[kind];
  if (previous) {
    void transport.cancelQuery(previous.id, previous.file.on);
    // Its view as it was before it: never left searching.
    if (kind === "references") showList(previous.file.on, previous.before ?? null);
  }
  const id = nextQueryId();
  const { worktree, path, on } = file;
  const seq = file.seq();
  if (kind === "references") {
    const before = hostView(useHive.getState(), on).references;
    waiting.references = { id, file, symbol, before };
    showList(on, {
      worktree,
      symbol,
      kind: "references",
      files: null,
      truncated: false,
      error: null,
    });
  } else waiting.definition = { id, file, symbol };
  const asked =
    kind === "references"
      ? transport.findReferences(id, worktree, path, seq, pos, symbol, on)
      : transport.findDefinition(id, worktree, path, seq, pos, on);
  void asked.catch((err: unknown) => {
    if (waiting[kind]?.id !== id) return;
    waiting[kind] = null;
    const why = `Cannot ask for the ${kind === "references" ? "references" : "definition"}: ${err}`;
    if (kind === "definition") showNotice("error", why);
    else
      showList(on, {
        worktree,
        symbol,
        kind: "references",
        files: [],
        truncated: false,
        error: why,
      });
  });
  return true;
}

/** Whether the file's host is this app's own, or one whose owner it is. */
const owned = (file: CodeFile) =>
  shownRole({ host: file.on, links: useHive.getState().links }) === "owner";

/** A `references` came: the query waiting for it fills its host's References view. */
export function referencesAnswered(m: References & { host?: string | null }): void {
  const asked = take(m.id, m.host, "references");
  if (!asked) return;
  const { truncated, error, files } = m;
  const kind = m.source === "server" ? "references" : "text";
  const { worktree, on } = asked.file;
  showList(on, { worktree, symbol: asked.symbol, kind, files, truncated, error });
}

/** Why no definition came for `symbol`: the file's server is not there, starting, or knew none. */
function noDefinition(file: CodeFile, symbol: string): string {
  const state = codeStatusOf(useHive.getState(), file.worktree, file.path)?.state;
  if (state === "ready") return `No definition found for “${symbol}”`;
  if (state === "starting" || state === "indexing")
    return `The language server is starting: no definition of “${symbol}” yet`;
  return `No language server to find the definition of “${symbol}”`;
}

/** Definitions grouped by file, in the order they came, each listed once. */
function byFile(locations: DefinitionLocation[]): (ReferenceFile & { external: boolean })[] {
  const files = new Map<string, ReferenceFile & { external: boolean }>();
  for (const d of locations) {
    const file = files.get(d.path) ?? { path: d.path, external: d.external, matches: [] };
    files.set(d.path, file);
    const place = { line: d.line, character: d.character, length: 0, text: "" };
    const same = (m: typeof place) => m.line === place.line && m.character === place.character;
    if (!file.matches.some(same)) file.matches.push(place);
  }
  return [...files.values()];
}

/**
 * A `definition` came: the query waiting for it opens the first one at its line, on the host
 * still shown; several are all listed in the References view, the first too, to go back to it.
 * None says why in a toast.
 */
export function definitionAnswered(m: {
  id: number;
  locations: DefinitionLocation[];
  host?: string | null;
}): void {
  const asked = take(m.id, m.host, "definition");
  if (!asked || shownHost() !== asked.file.on) return;
  const [first] = m.locations;
  const { worktree, on } = asked.file;
  if (!first) {
    showNotice("info", noDefinition(asked.file, asked.symbol));
    return;
  }
  openAt(worktree, first.path, first.line, first.external);
  if (m.locations.length === 1) return;
  const list = { worktree, symbol: asked.symbol, truncated: false, error: null };
  showList(on, { ...list, kind: "definitions", files: byFile(m.locations) });
}

/**
 * Opens `path` of `worktree` at the 0-based `line` (null: where it was), as `leaveFile`
 * (RightPanel) opens a search result: editable text, or, outside the worktree (`external`), its
 * read-only text.
 */
export function openAt(
  worktree: string,
  path: string,
  line: number | null,
  external = false,
): void {
  const editing = !external;
  setOpenFile({ worktree, path }, editing, line === null ? undefined : line + 1);
  const s = useHive.getState();
  if (s.editing !== editing && !(s.edit && isDirty(s.edit))) setEditing(editing);
}

/**
 * ⌘-click (Ctrl+click off macOS) on a word: its definition. A teammate's click stays
 * CodeMirror's own: the servers are the owner's.
 */
export function definitionClick(event: MouseEvent, view: EditorView): boolean {
  const held = commandKey(event) && !event.altKey && !event.shiftKey;
  const file = view.state.facet(codeFile);
  if (event.button !== 0 || !held || !file || !owned(file)) return false;
  const pos = view.posAtCoords({ x: event.clientX, y: event.clientY });
  if (pos === null || !ask(view, pos, "definition")) return false;
  event.preventDefault();
  return true;
}

/** The editor's references and definitions, asked about `file`. */
export const navigation = (file: CodeFile) => [
  codeFile.of(file),
  EditorView.domEventHandlers({ mousedown: definitionClick }),
];

/** The keymap's "go-to-definition" / "find-references" (30.3): at the shown editor's cursor. */
export function atCursor(kind: Kind): void {
  const view = shownEditor();
  if (view) ask(view, view.state.selection.main.head, kind);
}

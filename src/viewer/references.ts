import { Facet } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import type { DefinitionLocation, ReferenceFile, References } from "../protocol";
import {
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
// editable text, outside it read-only (Q5); several open the first and list the rest.

/** The file an editor asks about: on the host `on` it was opened on, at the buffer's `seq()`. */
export type CodeFile = { worktree: string; path: string; on: string | null; seq: () => number };

/** The editor's file, for the commands that act on the editor shown. */
const codeFile = Facet.define<CodeFile, CodeFile | null>({ combine: (all) => all[0] ?? null });

type Kind = "references" | "definition";

/** The one query waiting for its answer: a newer one cancels it. */
let waiting: { id: number; kind: Kind; file: CodeFile; symbol: string } | null = null;

/** The answer `m` (`id` from `host`) is the one waited for, of `kind`: taken, it waits no more. */
function take(id: number, host: string | null | undefined, kind: Kind) {
  const asked = waiting;
  if (asked?.id !== id || asked.kind !== kind || (host ?? null) !== asked.file.on) return null;
  waiting = null;
  // A file opens, and the view lists, on the host shown: one switched since drops it.
  return (useHive.getState().host ?? null) === asked.file.on ? asked : null;
}

const showList = (references: ReferencesShown) => {
  useHive.setState({ references });
  showPanelView("references");
};

/**
 * Asks the file's host about the word at `pos` of `view` (none there: nothing): its references
 * or its definition. A teammate's editor asks nothing: the owner's servers are the owner's.
 */
export function ask(view: EditorView, pos: number, kind: Kind): boolean {
  const file = view.state.facet(codeFile);
  const word = view.state.wordAt(pos);
  if (!file || !word) return false;
  const symbol = view.state.sliceDoc(word.from, word.to);
  if (waiting) void transport.cancelQuery(waiting.id, waiting.file.on);
  waiting = null;
  if (shownRole({ host: file.on, links: useHive.getState().links }) !== "owner") {
    showNotice("info", "References and definitions come from the owner's language servers");
    return true;
  }
  const id = nextQueryId();
  waiting = { id, kind, file, symbol };
  const { worktree, path, on } = file;
  const seq = file.seq();
  if (kind === "references") {
    const searching = { truncated: false, error: null, files: null };
    showList({ worktree, symbol, kind: "references", ...searching });
  }
  const asked =
    kind === "references"
      ? transport.findReferences(id, worktree, path, seq, pos, symbol, on)
      : transport.findDefinition(id, worktree, path, seq, pos, on);
  void asked.catch((err: unknown) => {
    if (waiting?.id !== id) return;
    waiting = null;
    const why = `Cannot ask for the ${kind === "references" ? "references" : "definition"}: ${err}`;
    if (kind === "definition") showNotice("error", why);
    else
      showList({ worktree, symbol, kind: "references", files: [], truncated: false, error: why });
  });
  return true;
}

/** A `references` came: the query waiting for it fills the References view. */
export function referencesAnswered(m: References & { host?: string | null }): void {
  const asked = take(m.id, m.host, "references");
  if (!asked) return;
  const { truncated, error, files } = m;
  const kind = m.source === "server" ? "references" : "text";
  showList({ worktree: asked.file.worktree, symbol: asked.symbol, kind, files, truncated, error });
}

/**
 * A `definition` came: the query waiting for it opens the first one at its line, and lists the
 * others in the References view; none is said in a toast.
 */
export function definitionAnswered(m: {
  id: number;
  locations: DefinitionLocation[];
  host?: string | null;
}): void {
  const asked = take(m.id, m.host, "definition");
  if (!asked) return;
  const [first, ...rest] = m.locations;
  const { worktree } = asked.file;
  if (!first) {
    showNotice("info", `No definition found for “${asked.symbol}”`);
    return;
  }
  openAt(worktree, first.path, first.line, first.external);
  if (rest.length === 0) return;
  const files = rest.map((d): ReferenceFile & { external: boolean } => ({
    path: d.path,
    external: d.external,
    matches: [{ line: d.line, character: d.character, length: 0, text: "" }],
  }));
  const list = { worktree, symbol: asked.symbol, files, truncated: false, error: null };
  showList({ ...list, kind: "definitions" });
}

/**
 * Opens `path` of `worktree` at the 0-based `line`, as `leaveFile` (RightPanel) opens a search
 * result: editable text, or, outside the worktree (`external`), its read-only text.
 */
export function openAt(worktree: string, path: string, line: number, external = false): void {
  const editing = !external;
  setOpenFile({ worktree, path }, editing, line + 1);
  const s = useHive.getState();
  if (s.editing !== editing && !(s.edit && isDirty(s.edit))) setEditing(editing);
}

/** ⌘-click (Ctrl+click off macOS) on a word: its definition, instead of a new cursor. */
export function definitionClick(event: MouseEvent, view: EditorView): boolean {
  const held = commandKey(event) && !event.altKey && !event.shiftKey;
  if (event.button !== 0 || !held) return false;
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

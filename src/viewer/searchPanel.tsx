import {
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  replaceAll,
  replaceNext,
  SearchQuery,
  setSearchQuery,
} from "@codemirror/search";
import type { EditorState, Text } from "@codemirror/state";
import { type EditorView, type Panel, runScopeHandlers, type ViewUpdate } from "@codemirror/view";
import { ArrowDownIcon, ArrowUpIcon, XIcon } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { ICON } from "../shell/icons";
import { composing, keyText } from "../window";

// 23.10: the editor's find bar, CodeMirror's search panel drawn with the app's fields and
// buttons. Only the look is ours: every control runs CodeMirror's own command, and its keymap
// (`editorSearchKeymap`) still runs inside the bar, as in the stock panel. The table view's bar
// (24.12) is the same `FindBar` over its own matches.

type Option = "caseSensitive" | "regexp" | "wholeWord";

/** The field's toggles: the text they show and what they are called. */
const OPTIONS: { option: Option; text: string; label: string }[] = [
  { option: "caseSensitive", text: "Aa", label: "Match case" },
  { option: "regexp", text: ".*", label: "Use regular expression" },
  { option: "wholeWord", text: "ab", label: "Match whole word" },
];

/** `query` with `change` applied, as CodeMirror's panel builds it (every field it reads). */
function changed(
  query: SearchQuery,
  change: Partial<Record<Option, boolean>> & Partial<Record<"search" | "replace", string>>,
): SearchQuery {
  const { search, caseSensitive, literal, regexp, wholeWord, replace } = query;
  return new SearchQuery({ search, caseSensitive, literal, regexp, wholeWord, replace, ...change });
}

/** Whether `query` is a regular expression that does not compile (24.12). */
export const badRegExp = (query: SearchQuery) => query.regexp && !!query.search && !query.valid;

export interface FindBarProps {
  query: SearchQuery;
  /** A new query, from the field or a toggle. */
  onQuery: (query: SearchQuery) => void;
  onNext: () => void;
  onPrevious: () => void;
  onClose: () => void;
  /** The replace row's actions, only where the text can change. */
  replace?: { next: () => void; all: () => void };
  /** What the bar says after the field (the table's count), unless the regexp is bad. */
  status?: string;
  /** The status changed by itself (the cursor moved, not a search): it is not read aloud. */
  quiet?: boolean;
}

/**
 * The find bar's rows, shared by the editor's panel and the table view (24.12): the field with
 * its toggles, previous / next, close and, given `replace`, the replace row. Enter in the find
 * field goes to the next match (Shift: the previous one); a regexp that does not compile marks
 * the field and says so.
 */
export function FindBar(props: FindBarProps) {
  const { query, onQuery, onNext, onPrevious, onClose, replace } = props;
  const set = (change: Parameters<typeof changed>[1]) => onQuery(changed(query, change));
  const bad = badRegExp(query);
  const status = bad ? "Invalid regular expression" : props.status;
  const button = (label: string, title: string, run: () => void, content: ReactNode) => (
    <button
      type="button"
      className="ghost"
      aria-label={label}
      title={keyText(title)}
      onClick={() => run()}
    >
      {content}
    </button>
  );
  return (
    <>
      <div className="find-row">
        <div className="find-field">
          <input
            type="text"
            name="search"
            main-field="true"
            spellCheck={false}
            autoComplete="off"
            placeholder="Find"
            aria-label="Find"
            aria-invalid={bad}
            value={query.search}
            onChange={(e) => set({ search: e.target.value })}
            onKeyDown={(e) => {
              if (e.key !== "Enter" || composing(e.nativeEvent)) return;
              e.preventDefault();
              (e.shiftKey ? onPrevious : onNext)();
            }}
          />
          {OPTIONS.map(({ option, text, label }) => (
            <button
              key={option}
              type="button"
              className="find-toggle"
              name={option}
              aria-label={label}
              title={label}
              aria-pressed={query[option]}
              onClick={() => set({ [option]: !query[option] })}
            >
              {text}
            </button>
          ))}
        </div>
        {/* Kept while empty: the buttons after it stay in their place (35.1). */}
        <span className="find-count" aria-live={props.quiet ? "off" : "polite"}>
          {status && <span className="find-status">{status}</span>}
        </span>
        {button(
          "Previous match",
          "Previous match (Shift+Enter)",
          onPrevious,
          <ArrowUpIcon {...ICON} />,
        )}
        {button("Next match", "Next match (Enter)", onNext, <ArrowDownIcon {...ICON} />)}
        <span className="find-gap" />
        {button("Close search", "Close (Esc)", onClose, <XIcon {...ICON} />)}
      </div>
      {replace && (
        <div className="find-row">
          <div className="find-field">
            <input
              type="text"
              name="replace"
              spellCheck={false}
              autoComplete="off"
              placeholder="Replace"
              aria-label="Replace"
              value={query.replace}
              onChange={(e) => set({ replace: e.target.value })}
            />
          </div>
          <button
            type="button"
            className="ghost text"
            title={keyText("Replace the current match (Enter)")}
            onClick={() => replace.next()}
          >
            Replace
          </button>
          <button
            type="button"
            className="ghost text"
            title="Replace every match"
            onClick={() => replace.all()}
          >
            Replace all
          </button>
        </div>
      )}
    </>
  );
}

/** The most matches counted; past it the bar says "1000+" (a count, never a full scan). */
export const COUNT_LIMIT = 1000;

const counted = (n: number) => (n > COUNT_LIMIT ? `${COUNT_LIMIT}+` : `${n}`);

/** The matches of `query` in `doc`, in order: at most one past {@link COUNT_LIMIT}. */
type Matches = { doc: Text; query: SearchQuery; ranges: { from: number; to: number }[] };

/** `last` when it is still about this text and query; else the text searched again. */
export function findMatches(state: EditorState, query: SearchQuery, last?: Matches): Matches {
  if (last?.doc === state.doc && last.query.eq(query)) return last;
  const ranges: Matches["ranges"] = [];
  if (query.search && query.valid) {
    const cursor = query.getCursor(state);
    for (let next = cursor.next(); !next.done; next = cursor.next()) {
      ranges.push({ from: next.value.from, to: next.value.to });
      if (ranges.length > COUNT_LIMIT) break;
    }
  }
  return { doc: state.doc, query, ranges };
}

/**
 * What the editor's bar says after its field (35.1, as the table's bar, 24.12): "3 of 41" when
 * the selection is a match, "41 matches" before, "No results"; nothing for an empty or invalid
 * query. Counting stops past {@link COUNT_LIMIT}. `matches` are the query's, when known.
 */
export function findStatus(
  state: EditorState,
  query: SearchQuery,
  matches: Matches = findMatches(state, query),
): string | undefined {
  if (!query.search || !query.valid) return undefined;
  const { from, to } = state.selection.main;
  const total = matches.ranges.length;
  const current = matches.ranges.findIndex((m) => m.from === from && m.to === to);
  if (total === 0) return "No results";
  if (current >= 0) return `${current + 1} of ${counted(total)}`;
  return `${counted(total)} ${total === 1 ? "match" : "matches"}`;
}

/** The editor's bar for `view` showing `query`; the replace row only when the text can change. */
function EditorFindBar(props: {
  view: EditorView;
  query: SearchQuery;
  status?: string;
  quiet: boolean;
}) {
  const { view, query, status, quiet } = props;
  return (
    <FindBar
      query={query}
      status={status}
      quiet={quiet}
      onQuery={(next) => view.dispatch({ effects: setSearchQuery.of(next) })}
      onNext={() => findNext(view)}
      onPrevious={() => findPrevious(view)}
      onClose={() => closeSearchPanel(view)}
      replace={
        view.state.readOnly
          ? undefined
          : { next: () => replaceNext(view), all: () => replaceAll(view) }
      }
    />
  );
}

/**
 * The search panel for `search({ createPanel })`: a React root in the panel's box, drawn again
 * when the query or the read-only state changes. Keys in the bar run the "search-panel" scope of
 * the editor's keymap (Esc, ⌘G / F3, ⌘F); Enter in the find field goes to the next match
 * (Shift: the previous one), in the replace field replaces the current one.
 */
export function createSearchPanel(view: EditorView): Panel {
  const dom = document.createElement("div");
  dom.className = "cm-search find-bar";
  dom.setAttribute("role", "search");
  dom.setAttribute("aria-label", "Find in the file");
  const root = createRoot(dom);
  let shown: { query: SearchQuery; readOnly: boolean; status?: string } | null = null;
  let matches: Matches | undefined;
  const draw = (quiet: boolean) => {
    const query = getSearchQuery(view.state);
    const readOnly = view.state.readOnly;
    matches = findMatches(view.state, query, matches);
    const status = findStatus(view.state, query, matches);
    if (shown?.query.eq(query) && shown.readOnly === readOnly && shown.status === status) return;
    shown = { query, readOnly, status };
    root.render(<EditorFindBar view={view} query={query} status={status} quiet={quiet} />);
  };
  // Drawn at once: CodeMirror gives its field the keyboard right after creating the panel.
  flushSync(() => draw(false));
  dom.addEventListener("keydown", (e) => {
    const field = (e.target as HTMLInputElement).name;
    if (runScopeHandlers(view, e, "search-panel")) e.preventDefault();
    else if (e.key === "Enter" && !e.isComposing && field === "replace") {
      e.preventDefault();
      replaceNext(view);
    }
  });
  return {
    dom,
    top: true,
    mount() {
      const field = dom.querySelector<HTMLInputElement>("[main-field]");
      field?.focus();
      field?.select();
    },
    // The count follows the text and the selection (a match found is the selection); it is read
    // aloud after a search only, not on each move of the cursor.
    update(u: ViewUpdate) {
      if (u.transactions.length === 0) return;
      // Another language may have other word characters ("whole word").
      if (u.transactions.some((tr) => tr.reconfigured)) matches = undefined;
      const query = getSearchQuery(u.state);
      const searched =
        !getSearchQuery(u.startState).eq(query) ||
        u.transactions.some((tr) => tr.isUserEvent("select.search"));
      draw(!searched);
    },
    // Later: the bar may close from one of its own buttons, while React handles the click.
    destroy() {
      queueMicrotask(() => root.unmount());
    },
  };
}

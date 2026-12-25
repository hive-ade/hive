import { useKeymap, withKeys } from "../keymap";
import type { ReferenceMatch } from "../protocol";
import { type ReferencesShown, useHive } from "../store";
import { openAt } from "../viewer/references";
import { TreeFileIcon } from "./RightPanel";

// 30.3: the References view of the side panel: what the last "Find all references" or a
// definition with several answers found in the shown worktree, grouped by file with a count
// each; a line opens its file there.

/** The view's title: whose references, and found how. */
export function referencesTitle({ kind, symbol }: Pick<ReferencesShown, "kind" | "symbol">) {
  const by = {
    references: "References to",
    text: "Text matches for",
    definitions: "Definitions of",
  };
  return `${by[kind]} “${symbol}”`;
}

/** A line's text with the match marked (its UTF-16 place, as JavaScript counts). */
function Marked({ match }: { match: ReferenceMatch }) {
  const { text, character, length } = match;
  const end = character + length;
  if (length === 0 || end > text.length) return <>{text}</>;
  return (
    <>
      {text.slice(0, character)}
      <mark>{text.slice(character, end)}</mark>
      {text.slice(end)}
    </>
  );
}

/** The References view for the shown worktree: its last list, or how to fill it. */
export function ReferencesView({ worktree }: { worktree: string }) {
  // Its hint names the keymap's chord (28.7).
  useKeymap();
  const shown = useHive((s) => (s.references?.worktree === worktree ? s.references : null));
  if (!shown) {
    const how = withKeys("Find all references", "find-references");
    return <div className="hint search-hint">{how}: on a name in the editor.</div>;
  }
  const { files } = shown;
  const count = files?.reduce((n, f) => n + f.matches.length, 0) ?? 0;
  return (
    <>
      <div className="references-title" role="status">
        <span className="references-symbol">{referencesTitle(shown)}</span>
        {/* Over the language server's error, no "0 in 0 files" (35.2). */}
        {files && !shown.error && (
          <span className="references-count">
            {count} in {files.length} {files.length === 1 ? "file" : "files"}
          </span>
        )}
      </div>
      {shown.error && <p className="panel-error">{shown.error}</p>}
      {!files ? (
        <div className="hint search-hint">Searching…</div>
      ) : (
        <ul
          className="search-results references-list hive-scroll"
          aria-label={referencesTitle(shown)}
        >
          {files.length === 0 && !shown.error && <li className="hint">None found.</li>}
          {files.map((file) => {
            const slash = file.path.lastIndexOf("/");
            return (
              <li key={file.path}>
                <div className="result-file" title={file.path}>
                  {/* As the Files search's rows (35.2: these had no icon). */}
                  <TreeFileIcon name={file.path.slice(slash + 1)} />
                  <span className="result-name">{file.path.slice(slash + 1)}</span>
                  <span className="result-folder">{file.path.slice(0, Math.max(slash, 0))}</span>
                  <span className="result-count">{file.matches.length}</span>
                </div>
                <ul>
                  {file.matches.map((m) => (
                    <li key={`${m.line}:${m.character}:${m.length}`}>
                      <button
                        type="button"
                        className="result-line"
                        title={`${file.path}:${m.line + 1}`}
                        onClick={() => openAt(worktree, file.path, m.line, file.external)}
                      >
                        <span className="line-number">{m.line + 1}</span>
                        <span className="line-text">
                          <Marked match={m} />
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </li>
            );
          })}
          {shown.truncated && <li className="hint">Too many: only the first {count} show.</li>}
        </ul>
      )}
    </>
  );
}

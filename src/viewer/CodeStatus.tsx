import type { CodeStatus as Status } from "../protocol";
import { CloseIcon } from "../shell/icons";
import { openLink } from "../shell/Markdown";
import { showModal } from "../shell/WorktreeMenu";
import { closeCodeLog, codeStatusOf, diagnosticsOf, useHive } from "../store";
import { transport } from "../transport";
import { countText } from "./diagnostics";

// The file's language server under its header (30.2a, spike §6.6): nothing while it is ready,
// else the line the service wrote and what the user can do about it, and the count of the file's
// diagnostics (30.4b) whatever the state. The service decides the language, the state and the
// text (#37).

/** Where the docs say which servers Hive looks for and how to install one. */
export const CODE_DOCS_URL = "https://github.com/lucasreali/hive#code-intelligence";

/** The status line's text, or null when there is nothing to show. */
export function statusText(status: Status): string | null {
  switch (status.state) {
    case "ready":
    case "unsupported":
      return null;
    case "indexing":
      return [status.message, status.progress].filter(Boolean).join(" ") || null;
    default:
      return status.message;
  }
}

/** The open file `path` of `worktree`'s language server, under the file's header. */
export function CodeStatusLine({ worktree, path }: { worktree: string; path: string }) {
  const status = useHive((s) => codeStatusOf(s, worktree, path));
  const found = useHive((s) => diagnosticsOf(s, worktree, path));
  const log = useHive((s) => s.codeLog);
  if (!status?.language) return null;
  const text = statusText(status);
  const count = found ? countText(found.items) : null;
  if (text === null && count === null) return null;
  const { project, language, state } = status;
  const trust = (allowed: boolean) => void transport.trustProject(project, allowed);
  const shown = log?.worktree === worktree && log.language === language ? log : null;
  return (
    <div className="code-status" data-state={state}>
      {count && (
        <span
          className="code-status-count"
          data-errors={found?.items.some((d) => d.severity === "error") || undefined}
        >
          {count}
        </span>
      )}
      <span className="code-status-text" role="status" aria-live="polite">
        {text}
      </span>
      {(state === "ask" || state === "not_trusted") && (
        <button type="button" className="conflict-choice" onClick={() => trust(true)}>
          Allow
        </button>
      )}
      {state === "ask" && (
        <button type="button" className="conflict-choice" onClick={() => trust(false)}>
          Not now
        </button>
      )}
      {(state === "stopped" || state === "crashed") && (
        <>
          <button
            type="button"
            className="conflict-choice"
            onClick={() => void transport.restartCodeServer(worktree, language)}
          >
            Restart
          </button>
          <button
            type="button"
            className="conflict-choice"
            onClick={() => void transport.getCodeLog(worktree, language)}
          >
            Show log
          </button>
        </>
      )}
      {state === "missing" && (
        <button
          type="button"
          className="conflict-choice"
          onClick={() => void openLink(CODE_DOCS_URL)}
        >
          Install a server
        </button>
      )}
      {shown && <CodeLogDialog text={shown.text} />}
    </div>
  );
}

/** A server's error output ("Show log"): Esc or Close closes it. */
function CodeLogDialog({ text }: { text: string }) {
  return (
    <dialog
      className="dialog code-log"
      aria-labelledby="code-log-title"
      ref={showModal(".secondary")}
      onClose={closeCodeLog}
    >
      <header>
        <h2 id="code-log-title">Server log</h2>
        <button type="button" className="ghost" title="Close (Esc)" onClick={closeCodeLog}>
          <CloseIcon />
        </button>
      </header>
      <div className="dialog-body">
        {/* biome-ignore lint/a11y/noNoninteractiveTabindex: the log scrolls by keyboard too. */}
        <pre className="code-log-text" tabIndex={0}>
          {text || "The server wrote nothing."}
        </pre>
      </div>
      <footer>
        <button type="button" className="secondary" onClick={closeCodeLog}>
          Close
        </button>
      </footer>
    </dialog>
  );
}

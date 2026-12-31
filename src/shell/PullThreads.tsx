import { CaretRightIcon } from "@phosphor-icons/react";
import { openLink } from "../links";
import type { OpenPull, PullThread, ThreadLines } from "../pulls";
import { ago } from "../sessions";
import { mayOwn, useHive } from "../store";
import { sendQuote } from "../viewer/quote";
import { SendButton } from "../viewer/SendButton";
import { Markdown } from "./Late";
import { Meta, PanelHead } from "./panelParts";

/** Why a run's log or a pull request's thread has no agent to go to: its branch is not here. */
export const NO_WORKTREE = "No worktree is on its branch";
/** A fork's branch may be in one Hive made (`pr-<number>-…`), which it does not match (38.10). */
const FORK = "From a fork: Hive does not know which worktree has its branch";

/** ":12" or ":12–14"; "" for a thread on the whole file. */
const linesOf = (lines: ThreadLines | null) => {
  if (!lines) return "";
  return lines.from === lines.to ? `:${lines.to}` : `:${lines.from}–${lines.to}`;
};

/** "3h ago" from GitHub's ISO 8601 time; nothing when it cannot be read. */
const since = (iso: string) => {
  const ms = Date.parse(iso);
  return Number.isNaN(ms) ? null : ago(ms);
};

/**
 * One review thread: its file and lines, then its comments and Send to agent. Resolved, or on
 * code that changed since, it is folded and says so.
 */
function Thread(props: {
  pull: number;
  thread: PullThread;
  worktree: string | null;
  none: string;
}) {
  const { thread: t, worktree } = props;
  // The owner's agents take the owner's words only (D29.4): a teammate reads.
  const acts = useHive(mayOwn);
  const cut = t.path.lastIndexOf("/") + 1;
  const lines = linesOf(t.lines);
  const where = `${t.path}${lines}`;
  const { url } = t;
  return (
    <li className="run-job pull-thread" data-done={t.resolved || t.outdated || undefined}>
      <details open={!t.resolved && !t.outdated}>
        <summary className="run-job-summary" title={where}>
          <CaretRightIcon className="run-job-caret" size={10} weight="bold" aria-hidden="true" />
          <span className="pull-thread-where">
            <span className="pull-thread-name">{t.path.slice(cut)}</span>
            <span className="pull-thread-lines">{lines}</span>
            <span className="pull-thread-folder">{t.path.slice(0, Math.max(0, cut - 1))}</span>
          </span>
          <Meta
            items={[
              t.lines?.old && "Removed lines",
              t.resolved ? "Resolved" : t.outdated && "Outdated",
            ]}
          />
        </summary>
        <ul className="pull-thread-comments">
          {t.comments.map((c) => (
            <li key={c.id} className="pull-note">
              <Meta items={[<b key="who">{c.author}</b>, since(c.at)]} />
              <Markdown text={c.body} />
            </li>
          ))}
        </ul>
        {t.more > 0 && (
          <div className="hint">{`${t.more} more ${t.more === 1 ? "reply" : "replies"} on GitHub`}</div>
        )}
        <div className="run-log-actions">
          {acts && (
            <SendButton
              worktree={worktree ?? ""}
              why={worktree ? null : props.none}
              className="ghost text"
              label={`Send to agent: ${where}`}
              title="Paste the thread into the agent's terminal, without Enter"
              onSend={(chosen) =>
                sendQuote(
                  worktree ?? "",
                  { kind: "review_thread", pull: props.pull, thread: t },
                  chosen,
                )
              }
            >
              Send to agent
            </SendButton>
          )}
          {url && (
            <button
              type="button"
              className="ghost text"
              aria-label={`Open on GitHub: ${where}`}
              onClick={() => void openLink(url)}
            >
              Open on GitHub
            </button>
          )}
        </div>
      </details>
    </li>
  );
}

/**
 * The review threads of the open pull request (38.10), by file and line: the service sends them
 * once it has the details, the open ones first.
 */
export function PullThreads({ open, worktree }: { open: OpenPull; worktree: string | null }) {
  const { threads: found, number } = open;
  const threads = found?.threads ?? [];
  const none = open.detail?.summary.fork ? FORK : NO_WORKTREE;
  const count = found && !found.error ? threads.length : undefined;
  return (
    <section aria-label={`Review threads${count === undefined ? "" : ` (${count})`}`}>
      <PanelHead title="Review threads" count={count} as="h4" />
      {!found && <div className="hint">Loading…</div>}
      {found?.error && (
        <p className="panel-error" role="alert">
          {`Cannot load the review threads: ${found.error}`}
        </p>
      )}
      {count === 0 && !found?.more && <div className="hint">None</div>}
      {threads.length > 0 && (
        <ul>
          {threads.map((t) => (
            <Thread key={t.id} pull={number} thread={t} worktree={worktree} none={none} />
          ))}
        </ul>
      )}
      {!!found?.more && <div className="hint">{`${found.more} more on GitHub`}</div>}
    </section>
  );
}

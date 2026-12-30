import { useEffect, useRef } from "react";
import { installServer, megabytes } from "../codeInstall";
import { ISSUE_URL } from "../menu";
import type { CodeStatus as Status } from "../protocol";
import { copy } from "../sessions";
import { openLink } from "../shell/Markdown";
import { openSettings } from "../shell/SettingsDialog";
import { closeCodeLog, codeStatusOf, diagnosticsOf, showNotice, useHive } from "../store";
import { transport } from "../transport";
import { CANCEL, Dialog } from "../ui/Dialog";
import { countText, worstOf } from "./diagnostics";

// The file's language server under its header (30.2a, spike §6.6): nothing while it is ready,
// else the line the service wrote and what the user can do about it, and the count of the file's
// diagnostics (30.4b) whatever the state, or why they are not shown (38.21c). The service decides the language, the state and the
// text (#37).

/** Where the docs say which servers Hive looks for and how to install one. */
export const CODE_DOCS_URL = "https://github.com/hive-ade/hive#code-intelligence";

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

/**
 * The open file `path` of `worktree`'s language server, under the file's header. Its text is
 * always there, empty or not, so a screen reader hears what comes into it; it never takes the
 * focus, and `leave` puts it back in the file when an answer takes its button away.
 */
export function CodeStatusLine(props: { worktree: string; path: string; leave: () => void }) {
  const { worktree, path, leave } = props;
  const status = useHive((s) => codeStatusOf(s, worktree, path));
  const found = useHive((s) => diagnosticsOf(s, worktree, path));
  const log = useHive((s) => s.codeLog);
  const host = useHive((s) => s.host);
  const language = status?.language ?? null;
  const state = status?.state ?? "unsupported";
  // The server's own line first: why the errors are hidden is all there is to say once it is ready.
  const hidden = (language !== null && found?.hidden) || null;
  const text = status && language !== null ? (statusText(status) ?? hidden) : null;
  const count = found && language !== null ? countText(found.items) : null;
  const shown = log?.worktree === worktree && log.language === language ? log : null;
  const line = useRef<HTMLDivElement>(null);
  // The one of its buttons with the focus: gone when the state changed, the focus goes to the
  // file, never nowhere.
  const held = useRef<Element | null>(null);
  useEffect(() => {
    const at = line.current;
    const enter = (event: FocusEvent) => {
      held.current = event.target as Element;
    };
    const out = (event: FocusEvent) => {
      // The user's own leaving ends it. One taken away leaves while it is still there (Chromium)
      // or never: known once React is done.
      const left = event.target as Element;
      queueMicrotask(() => {
        if (left.isConnected && held.current === left) held.current = null;
      });
    };
    at?.addEventListener("focusin", enter);
    at?.addEventListener("focusout", out);
    return () => {
      at?.removeEventListener("focusin", enter);
      at?.removeEventListener("focusout", out);
    };
  }, []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: looked at when the state changes.
  useEffect(() => {
    const lost = held.current && !held.current.isConnected;
    if (lost) held.current = null;
    if (lost && document.activeElement === document.body) leave();
  }, [state, hidden]);
  // The command itself is the line; why it is there is read out.
  const command = status?.help?.kind === "command" && host === null ? status.help.command : null;
  return (
    <div
      className="code-status"
      data-state={state}
      data-empty={(text === null && count === null) || undefined}
      ref={line}
    >
      {count && (
        <span className="code-status-count" data-worst={worstOf(found?.items ?? [])}>
          {count}
        </span>
      )}
      <span className="code-status-text">
        <span role="status" aria-live="polite" className={command ? "sr-only" : undefined}>
          {text}
        </span>
        {/* Its numbers change all the time: seen, not read out. */}
        {state === "installing" && status?.progress && `: ${status.progress}`}
        {command && <code title={text ?? undefined}>{command}</code>}
      </span>
      {status && language !== null && text !== null && (
        <span className="code-status-choices">
          <Actions key={state} status={status} language={language} hidden={hidden !== null} />
        </span>
      )}
      {shown && <CodeLogDialog text={shown.text} />}
    </div>
  );
}

/** What the user can do about the state. What Hive downloads is this Mac's alone. */
function Actions(props: { status: Status; language: string; hidden: boolean }) {
  const { status, language, hidden } = props;
  const { worktree, project, state, help } = status;
  const host = useHive((s) => s.host);
  const button = (label: string, run: () => unknown) => (
    <button type="button" className="conflict-choice" onClick={() => void run()}>
      {label}
    </button>
  );
  const trust = (allowed: boolean) => transport.trustProject(project, language, allowed, host);
  // On this Mac a refusal, or an offer put off, leaves no line behind: where it is changed.
  const refuse = () => {
    void trust(false);
    if (host === null) showNotice("info", "Allow it later in Settings → Plugins");
  };
  const notNow = () => {
    void transport.dismissCodeOffer(language);
    showNotice("info", "Install it later from the palette");
  };
  const restart = () => transport.restartCodeServer(worktree, language);
  const checkAgain = button("Check again", restart);
  const again = (
    <>
      {button("Restart", restart)}
      {button("Show log", () => transport.getCodeLog(worktree, language))}
    </>
  );
  const server = help?.kind === "server" && host === null ? help : null;
  const install = (label: string) => server && button(label, () => installServer(server.plugin));
  const plugins = server && button("Open Plugins", () => openSettings("Plugins"));
  switch (state) {
    case "ask":
      return (
        <>
          {button("Allow", () => trust(true))}
          {button("Don't allow", refuse)}
          {help?.kind === "unconfined" && again}
        </>
      );
    // Only a remote host's says so here (38.21d); this Mac's are in Settings → Plugins.
    case "not_trusted":
      return button("Allow", () => trust(true));
    case "stopped":
    case "crashed":
      return again;
    case "missing":
      return button("Install a server", () => openLink(CODE_DOCS_URL));
    case "offer":
      return (
        <>
          {install(`Install, ${megabytes(server?.size ?? 0)}`)}
          {server && button("Not now", notNow)}
        </>
      );
    case "installing":
      return server && button("Cancel", () => transport.cancelServer(server.plugin));
    case "failed":
      return (
        <>
          {install("Try again")}
          {server?.report && button("Report it", () => openLink(ISSUE_URL))}
          {plugins}
        </>
      );
    case "damaged":
      return install("Install again");
    case "needs_tool":
      return (
        <>
          {help?.kind === "tool" && button(`How to install ${help.name}`, () => openLink(help.url))}
          {checkAgain}
        </>
      );
    case "command":
      return (
        <>
          {help?.kind === "command" &&
            host === null &&
            button("Copy", () => copy(help.command, "command"))}
          {checkAgain}
        </>
      );
    case "ready":
      return hidden && button("Show errors", () => transport.showCodeErrors(worktree, language));
    default:
      return null;
  }
}

/** A server's error output ("Show log"): Esc or Close closes it. */
function CodeLogDialog({ text }: { text: string }) {
  return (
    <Dialog className="code-log" focus={CANCEL} onClose={closeCodeLog}>
      <Dialog.Header>Server log</Dialog.Header>
      <Dialog.Body>
        {/* biome-ignore lint/a11y/noNoninteractiveTabindex: the log scrolls by keyboard too. */}
        <pre className="code-log-text" tabIndex={0}>
          {text || "The server wrote nothing."}
        </pre>
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel>Close</Dialog.Cancel>
      </Dialog.Footer>
    </Dialog>
  );
}

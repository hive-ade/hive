import { bounceFor } from "./dock";
import { keyed, taken } from "./hosts";
import { runMenuItem } from "./menu";
import { goToClicked, notify } from "./notify";
import { promptAgain } from "./prompts";
import type { HostMessage } from "./protocol";
import { apply } from "./reduce";
import { openLocated, restore } from "./sessions";
import { requestQuit } from "./shell/CloseAppDialog";
import { onUninstalled } from "./shell/UninstallDialog";
import { hostView, reattachDone, reattachStarted, useHive } from "./store";
import { pathsAnswered } from "./terminalPaths";
import {
  applyDriving,
  closedTerminal,
  dropFiles,
  followWatched,
  onExited,
  onResumed,
  reattachTerminal,
  redrawTerminal,
  showAsk,
  showOpenFailure,
} from "./terminals";
import { transport } from "./transport";
import { completionAnswered } from "./viewer/completion";
import { openTarget } from "./viewer/external";
import { hoverAnswered } from "./viewer/hover";
import { quoteAnswered, quoteShown } from "./viewer/quote";
import { definitionAnswered, referencesAnswered } from "./viewer/references";

/**
 * Every service message: `notify` first (it compares with the state still stored), then the
 * store. A remote host's (26.18) only when the UI takes it of a remote (`taken`), its agents
 * keyed by host; none of the local service's handlers below acts on one.
 */
export function onMessage(received: HostMessage): void {
  if (!taken(received)) return;
  const message = keyed(received);
  notify(message);
  bounceFor(message);
  apply(message);
  promptAgain(message);
  if (message.type === "session_located") void openLocated(message);
  // An ended program's pane loses its cursor (34.2).
  if (message.type === "terminal_exited") onExited(message.channel);
  // A closed terminal's Undo is offered, or over (36.20).
  closedTerminal(message);
  // What settles a waiting resume (32.8q).
  switch (message.type) {
    case "terminal_opened":
    case "resume_session_failed":
    case "terminal_exited":
    case "not_allowed":
    case "host_link":
      onResumed(message);
  }
  if (message.type === "restore_sessions") void restore(message.sessions);
  if (message.type === "editor_target") void openTarget(message);
  if (message.type === "hover_info") hoverAnswered(message);
  if (message.type === "completions" || message.type === "completion_doc")
    completionAnswered(message);
  if (message.type === "references") referencesAnswered(message);
  if (message.type === "definition") definitionAnswered(message);
  if (message.type === "terminal_paths") pathsAnswered(message);
  if (message.type === "quoted") quoteAnswered(message);
  if (message.type === "quote_shown") quoteShown(message);
  // An OS notification's click (13.5) or a pending agent chosen in the menu bar icon (17.22).
  if (message.type === "notification_clicked" || message.type === "tray_clicked") {
    goToClicked(message.agent);
  }
  if (message.type === "quit_requested") requestQuit();
  if (message.type === "uninstalled") onUninstalled(message.failed);
  if (message.type === "menu") runMenuItem(message.item);
  if (message.type === "files_dropped") dropFiles(message.text, message.x, message.y);
  if (message.type === "terminal_kept") {
    // The launch restore ends once its kept terminals are reattached (28.27).
    reattachStarted();
    const watched = keptWatch(message);
    showOpenFailure(
      reattachTerminal(message.channel, message.cwd, message.host, watched).finally(reattachDone),
    );
  }
  // Who drives a terminal, and a teammate asking to (29.14b).
  if (message.type === "driving") applyDriving(message.channel);
  if (message.type === "drive_asked") showAsk(message.channel);
  // A watched terminal follows its driver's size (29.14a).
  if (message.type === "terminals") followWatched(message.terminals, message.host ?? null);
  if (message.type === "terminal_reattached") redrawTerminal(message.channel);
}

/**
 * The shared terminal a kept one was watching (29.14a, `terminal_kept.watched`): as its host's
 * `terminals` last listed it, else at the size it had, until the next `terminals` says.
 */
function keptWatch(message: Extract<HostMessage, { type: "terminal_kept" }>) {
  if (message.watched == null) return undefined;
  const s = useHive.getState();
  const listed = hostView(s, message.host ?? null).sharedTerminals;
  const known = listed.find((t) => t.id === message.watched);
  const unknown = {
    id: message.watched,
    opener: "",
    opener_name: "",
    driver: "",
    driver_name: "",
    cwd: message.cwd,
    worktree: message.worktree,
    cols: 80,
    rows: 24,
    account: message.account ?? "",
  };
  return known ?? unknown;
}

/** Connects to the service, at startup and on "Reconnect", always with the same handler. */
export const connect = () => transport.connect(onMessage);

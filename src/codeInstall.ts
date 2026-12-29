import type { CodeLanguage, StoredServer } from "./protocol";
import { codeStatusOf, type HiveState, type Notice, onRemote, showNotice, useHive } from "./store";
import { paneFile, shownPanes } from "./tabs";
import { transport } from "./transport";

// The language servers Hive downloads (38.21a), as the editor and the palette use them (38.21d):
// the service decides what is offered and says how it goes; the app shows it.

/** A download's size as the line and the palette show it ("14.6 MB"), as the service counts. */
export const megabytes = (bytes: number): string => `${(bytes / 1e6).toFixed(1)} MB`;

/**
 * Whether a file whose line tells of `plugin`'s server is in view, in either pane. `s` is this
 * Mac's view (`applied`), whose files are not what a remote space shows.
 */
function lineShown(s: HiveState, plugin: string): boolean {
  if (onRemote(useHive.getState())) return false;
  const files = shownPanes(s).flatMap((id) =>
    typeof id === "string" ? (paneFile(s, id) ?? []) : [],
  );
  return files.some((file) => {
    const help = codeStatusOf(s, file.worktree, file.path)?.help;
    return help?.kind === "server" && help.plugin === plugin;
  });
}

/**
 * The toast for an install that just ended as `server` says (§10 of the design): null when its
 * line is in view, which says it, and for one the user cancelled.
 */
export function installEnded(
  s: HiveState,
  server: StoredServer,
): { kind: Notice["kind"]; text: string } | null {
  if (lineShown(s, server.plugin)) return null;
  const { name, failed, installed, update } = server;
  if (failed) return { kind: "error", text: `${name} was not installed. ${failed.message}` };
  return installed && !update
    ? { kind: "info", text: `Installed ${name} ${installed.version}` }
    : null;
}

/** Installs `plugin`'s server for the editor's line or the palette: a toast says a refusal. */
export function installServer(plugin: string): void {
  useHive.setState({ installAsked: plugin });
  void transport.installServer(plugin);
}

/** The palette's "Install language support": a toast says it started, unless its line does. */
export function installLanguage({ plugin, name, size }: CodeLanguage): void {
  installServer(plugin);
  if (lineShown(useHive.getState(), plugin)) return;
  showNotice("info", `Installing ${name}, ${megabytes(size)}`);
}

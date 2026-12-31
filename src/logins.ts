import { useEffect } from "react";
import type { ClaudeLogin } from "./protocol";
import { openModal, panelWorktree, useHive } from "./store";
import { openClaude, showOpenFailure } from "./terminals";
import { transport } from "./transport";

/**
 * Whether the account whose folder is `dir` (null: the default one) has logged in (21.6): yes
 * until the service says otherwise.
 */
export const loggedIn = (logins: ClaudeLogin[] | null, dir: string | null) =>
  logins?.find((l) => l.config_dir === dir)?.logged_in ?? true;

/**
 * Asks the service whether each Claude account has logged in (21.6): once connected, whenever
 * the accounts change, and whenever the window comes back to the front (a `/login` finishes in
 * the browser).
 */
export function useClaudeLogins() {
  const connected = useHive((s) => s.connection.status === "connected");
  const accounts = useHive((s) => s.settings.claude.accounts);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `accounts` says when to ask again.
  useEffect(() => {
    if (!connected) return;
    const ask = () => void transport.listClaudeLogins();
    ask();
    window.addEventListener("focus", ask);
    return () => window.removeEventListener("focus", ask);
  }, [connected, accounts]);
}

/**
 * Opens a new terminal where a new terminal would open (the files panel's worktree) running
 * `claude` as the account whose folder is `dir` (null: the default one), where the user types
 * `/login`; null while no worktree is selected. Hive never reads or writes credentials (#45).
 */
export function useLogIn(dir: string | null): (() => void) | null {
  const where = useHive((s) => panelWorktree(s)?.worktree.path ?? null);
  if (where === null) return null;
  return () => {
    openModal(null);
    showOpenFailure(openClaude(where, "", { config_dir: dir }));
  };
}

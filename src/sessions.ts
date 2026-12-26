import { isTauri } from "@tauri-apps/api/core";
import { agentKey } from "./hosts";
import type { OpenSession, ServiceMessage, Session, SessionTarget } from "./protocol";
import { activateTab, ask, resumeAtLaunch, resumeFailed, showNotice, useHive } from "./store";
import { resumeRefused, resumeTerminal } from "./terminals";
import { transport } from "./transport";
import { openPath } from "./viewer/external";

// What the sidebar's Sessions do with a Claude session. Claude runs in a Hive terminal as the
// user would run it; logs and folders open with Windows' own apps.

type Located = Extract<ServiceMessage, { type: "session_located" }>;
type Handing = "open" | "reveal";

/** How each located path goes to Windows, by `<id>:<target>`, until the service answers. */
const pending = new Map<string, Handing>();

/** What a rewind loses when a session moves (its `file-history` stays behind, 21.10). */
export const MOVE_NOTE =
  "Its log moves into that account's folder: rewind checkpoints from before the move are lost.";

/** Why a resume did not open, as shown: the service's own words, else the terminal's failure. */
const why = (error: unknown, cwd: string) =>
  resumeRefused(error) ? error.message : `Cannot open a terminal in ${cwd}: ${error}`;

/**
 * Goes on with the session: shows its terminal when it runs in one, else asks the service to
 * resume it (32.8q, #37), or always to start a new session from it (`fork`), as the Claude
 * `account` asked ("Continue in", 21.10; left out: the service picks it). It opens on the
 * session's own host (26.18 review), even when another is shown once the service answered.
 */
export async function resume(
  session: Session,
  fork = false,
  account?: string | null,
): Promise<void> {
  const s = useHive.getState();
  const agent = s.agents[agentKey(s.host, session.id)];
  const tab = agent && s.tabs.find((t) => t.id === agent.terminal);
  if (tab && !fork) return activateTab(tab);
  const asked = account === undefined ? {} : { account: { config_dir: account } };
  try {
    await resumeTerminal({ id: session.id, fork, cwd: session.cwd, ...asked }, s.host);
  } catch (error) {
    showNotice("error", why(error, session.cwd));
  }
}

/**
 * The sessions that ran in Hive's terminals when the app last closed: each is resumed in a new
 * terminal in its folder, as its terminal's Claude account, one after the other; none takes the
 * focus (28.27): the worktree's history picks the tab shown.
 */
export async function restore(sessions: OpenSession[]): Promise<void> {
  // The launch restore lasts until each is named (28.27).
  resumeAtLaunch(sessions.map((x) => x.id));
  for (const { id, cwd, config_dir } of sessions) {
    try {
      await resumeTerminal({ id, fork: false, cwd, account: { config_dir } }, undefined, false);
    } catch (error) {
      resumeFailed(id);
      const reason = resumeRefused(error) ? error.message : error;
      showNotice("error", `Cannot resume the session in ${cwd}: ${reason}`);
    }
  }
}

/** Asks the service where Windows sees the session's log or folder, to open or reveal it. */
export function locate(session: Session, target: SessionTarget, handing: Handing): void {
  pending.set(`${session.id}:${target}`, handing);
  void transport.locateSession(session.id, target);
}

/**
 * The service's answer to `locate`: opens the path with Windows' default app (or shows it in
 * the Explorer). Outside Tauri, or when it failed, an error toast says so.
 */
export async function openLocated(located: Located, tauri = isTauri()): Promise<void> {
  const key = `${located.id}:${located.target}`;
  const handing = pending.get(key);
  pending.delete(key);
  if (!handing) return;
  if (!located.windows_path) return showNotice("error", located.error ?? "No path");
  if (!tauri) return showNotice("error", `Only the Hive app opens ${located.windows_path}`);
  try {
    await openPath(located.windows_path, handing === "reveal");
  } catch (error) {
    showNotice("error", String(error));
  }
}

/** Copies `text`, saying so (or why not) in a toast. */
export const copy = (text: string, what: string) =>
  navigator.clipboard
    .writeText(text)
    .then(() => showNotice("info", `Copied the ${what}`))
    .catch((error) => showNotice("error", `Cannot copy the ${what}: ${error}`));

/** A session's name: its title, else its id. */
export const sessionName = (session: Session) => session.title ?? session.id;

/** Deletes the session's log once the user agrees. */
export function remove(session: Session): void {
  ask({
    title: "Delete session?",
    text: `Delete "${sessionName(session)}"? Its log is removed and it cannot be resumed.`,
    action: "Delete",
    run: () => void transport.deleteSession(session.id),
  });
}

/** A token count, short: "950", "84k", "1.2M". */
export function tokens(n: number): string {
  if (n < 1000) return `${n}`;
  // Below what would round to "1000k".
  if (n < 999_500) return `${Math.round(n / 1000)}k`;
  return `${(n / 1_000_000).toFixed(1)}M`;
}

/** A session's tokens for its card ("84k ctx · 12k out"); null before any usage. */
export const sessionTokens = (x: Session) =>
  x.context_tokens > 0 ? `${tokens(x.context_tokens)} ctx · ${tokens(x.output_tokens)} out` : null;

/** "now", "5m ago", "3h ago", "2d ago", else the date. */
export function ago(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes}m ago`;
  if (minutes < 60 * 24) return `${Math.floor(minutes / 60)}h ago`;
  if (minutes < 60 * 24 * 30) return `${Math.floor(minutes / (60 * 24))}d ago`;
  // Older: the date in English whatever the machine's locale (rule 2; 35.2 saw "9/27/2026"),
  // its year only when it is not this one.
  const date = new Date(ms);
  const year = date.getFullYear() === new Date(now).getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString("en-US", { month: "short", day: "numeric", year });
}

/**
 * A changed file's path as its row shows it (28.22): the file's name, then its folder split
 * before its last folder, so the row can cut it in the middle: the head gives way first, and the
 * folder holding the file stays.
 */
export function pathParts(path: string): { name: string; head: string; tail: string } {
  const slash = path.lastIndexOf("/");
  const folder = path.slice(0, Math.max(slash, 0));
  const cut = Math.max(folder.lastIndexOf("/"), 0);
  return { name: path.slice(slash + 1), head: folder.slice(0, cut), tail: folder.slice(cut) };
}

import { WarningCircleIcon } from "@phosphor-icons/react";
import { type ReactNode, useEffect } from "react";
import { version } from "../../package.json";
import type { ShareRole } from "../protocol";
import {
  currentSpace,
  mayOwn,
  openModal,
  ROLE_NAME,
  remoteAccount,
  spaceAccount,
  useHive,
} from "../store";
import { transport } from "../transport";
import { usageLines } from "../usage";
import { isMac } from "../window";
import { HostsItem, LOCAL_LABEL } from "./Hosts";
import { LayoutSlot } from "./LayoutSlot";
import { PluginStatusItem } from "./PluginView";
import { loggedIn, useClaudeLogins, useLogIn } from "./SettingsDialog";

/**
 * The current space's Claude account (22.5, D22.15), read-only: the space's terminals get it.
 * Only shown when there is an account besides the default one. Pressed, it opens the space's
 * dialog, where it is changed. An account that never logged in (21.6) carries one small mark
 * (22.6) whose click opens the log-in terminal (`useLogIn`).
 */
function SpaceAccount() {
  const host = useHive((s) => s.host);
  return host === null ? <LocalAccount /> : <RemoteAccount host={host} />;
}

/** This Mac's space's account, from the settings' accounts (22.5). */
function LocalAccount() {
  const { accounts, default_name } = useHive((s) => s.settings.claude);
  const logins = useHive((s) => s.claudeLogins);
  const space = useHive(currentSpace);
  const dir = useHive((s) => spaceAccount(s, currentSpace(s)));
  if (accounts.length === 0 || !space) return null;
  const name = accounts.find((a) => a.config_dir === dir)?.name ?? default_name;
  const title = `Claude account of ${space.name}; change it in the space's settings`;
  return <AccountName name={name} title={title} dir={dir} loggedIn={loggedIn(logins, dir)} />;
}

/**
 * A remote space's account (27.11): its host's own, as that host's service tells it, never this
 * Mac's (#45). Without a `claude` on the host, or with no account of it logged in, it says so.
 * Nothing until the host told.
 */
function RemoteAccount({ host }: { host: string }) {
  const account = useHive(remoteAccount);
  const named = useHive((s) => (s.hostClaude?.logins.length ?? 0) > 1);
  const space = useHive(currentSpace);
  const dir = useHive((s) => spaceAccount(s, currentSpace(s)));
  if (account === null || !space) return null;
  if (account === "no-claude") {
    return (
      <span
        className="space-account-note"
        title={`Claude Code is not installed on ${host}: install it there to run agents`}
      >
        No Claude on {host}
      </span>
    );
  }
  // Only its default account, never logged in: the host has no account yet.
  const name = account.logged_in || named ? account.name : `No Claude account on ${host}`;
  const title = `Claude account of ${space.name} on ${host}; change it in the space's settings`;
  return <AccountName name={name} title={title} dir={dir} loggedIn={account.logged_in} />;
}

/**
 * The account's name, pressed to open the space's dialog, where it is changed. One that never
 * logged in (21.6) carries a small mark (22.6) whose click opens the log-in terminal
 * (`useLogIn`), on the space's host.
 */
function AccountName(props: {
  name: string;
  title: string;
  dir: string | null;
  loggedIn: boolean;
}) {
  const { name, title, dir } = props;
  const logIn = useLogIn(dir);
  // On a joined Hive (29.13c) the space and its account are the owner's: only its name.
  const own = useHive(mayOwn);
  if (!own) return <span className="space-account-note">{name}</span>;
  return (
    <span className="space-account-wrap">
      <button
        type="button"
        className="ghost space-account"
        title={title}
        onClick={() => openModal("edit-space")}
      >
        {name}
      </button>
      {props.loggedIn ? null : (
        <button
          type="button"
          className="ghost not-logged-in-mark"
          aria-label={`${name} is not logged in: click to log in`}
          title={
            logIn === null
              ? "Not logged in: select a worktree to log in"
              : "Not logged in: click to log in"
          }
          disabled={logIn === null}
          onClick={logIn ?? undefined}
        >
          <WarningCircleIcon size={12} weight="fill" />
        </button>
      )}
    </span>
  );
}

/**
 * Asks a remote host shown (27.11) for its own Claude accounts: once it is linked, whenever
 * another host is shown, and whenever the window comes back to the front (a `/login` finished).
 */
function useHostClaude() {
  const host = useHive((s) => s.host);
  const linked = useHive((s) => s.host !== null && s.links[s.host]?.state === "connected");
  // A joined Hive's Claude logins are its owner's, never shown to a teammate (29.13c, §3).
  const own = useHive(mayOwn);
  useEffect(() => {
    if (host === null || !linked || !own) return;
    const ask = () => void transport.listClaudeLogins(host);
    ask();
    window.addEventListener("focus", ask);
    return () => window.removeEventListener("focus", ask);
  }, [host, linked, own]);
}

// The place and connection state (#141), the space's Claude account (22.5) with its session usage
// (12.1), and the app version, each where the layout puts it (31.2e); never a message (10.3:
// `Toasts`). The folder warning stays after the left slot: a warning is never moved.
export function StatusBar() {
  useClaudeLogins();
  useHostClaude();
  const connection = useHive((s) => s.connection);
  // The service's files could not move into `~/.hive` (22.1): it said why.
  const warning = connection.status === "connected" ? connection.warning : null;
  return (
    <footer className="statusbar">
      <StatusSlot slot="statusbar.left" />
      {warning ? (
        <span className="folder-warning" title={warning}>
          <WarningCircleIcon
            className="folder-warning-icon"
            size={12}
            weight="fill"
            aria-hidden="true"
          />
          Old folders in use
        </span>
      ) : null}
      <StatusSlot slot="statusbar.right" />
    </footer>
  );
}

/** The status bar's elements a layout may hide or move (31.2e), by id. */
const STATUS_ITEMS: Record<string, () => ReactNode> = {
  "statusbar.connection": Connection,
  "statusbar.joined": JoinedAs,
  "statusbar.account": SpaceAccount,
  "statusbar.usage": SessionUsage,
  "statusbar.version": Version,
};

/** A plugin's status item (31.2h), by its id `<plugin>.<id>`. */
const pluginStatus = (id: string) => <PluginStatusItem id={id} />;

/** A slot of the status bar: its elements in the layout's order (31.2e). */
function StatusSlot({ slot }: { slot: "statusbar.left" | "statusbar.right" }) {
  return (
    <div className="statusbar-slot" data-slot={slot}>
      <LayoutSlot slot={slot} items={STATUS_ITEMS} plugin={pluginStatus} />
    </div>
  );
}

/** Where the service runs and its connection's state, or every link's with remote hosts. */
function Connection() {
  const connection = useHive((s) => s.connection);
  // The service reports its distribution in `welcome`; until then only "WSL" is known. On
  // macOS, and on Windows in native mode (12.5.4), the service runs natively and reports none.
  const windows = useHive((s) => s.appMode?.mode === "native");
  const distro = connection.status === "connected" ? connection.distro : null;
  const place = windows ? "Windows" : distro ? `WSL: ${distro}` : isMac() ? "This Mac" : "WSL";
  // With remote hosts (27.8), one item sums up every link, this Mac's too.
  const hosts = useHive((s) => Object.keys(s.links).length > 0);
  if (hosts) return <HostsItem />;
  return (
    <div
      className="connection"
      data-status={connection.status}
      title={isMac() || windows ? "Service connection" : "WSL connection"}
    >
      <span className="connection-dot" />
      <span>{place}</span>
      <span className="connection-state">{LOCAL_LABEL[connection.status]}</span>
    </div>
  );
}

function Version() {
  return <span className="app-version">v{version}</span>;
}

/** What each role may do on a joined Hive, as its tooltip says it (spike §3's role table). */
const ROLE_HELP: Record<ShareRole, string> = {
  viewer: "you watch its shared spaces and comment; you change nothing",
  collaborator:
    "you open terminals, edit files, make worktrees and commit, as them; you do not push",
};

/**
 * Who the joined Hive shown takes the user for (29.13c): "Bob · Viewer on alice's Hive", its
 * service's `welcome.you`, while its link is up.
 */
function JoinedAs() {
  const link = useHive((s) => (s.host === null ? undefined : s.links[s.host]));
  if (!link?.owner || link.state !== "connected" || !link.you) return null;
  const { display, name, role } = link.you;
  const title = `${link.owner}'s Hive takes you for ${display} (${name}), a ${ROLE_NAME[role]}: ${ROLE_HELP[role]}`;
  return (
    <span className="joined-as" title={title}>
      {`${display} · ${ROLE_NAME[role]} on ${link.owner}'s Hive`}
    </span>
  );
}

/** The ring turns the warning colour from this share of the window it shows (15.3). */
const USAGE_WARNING = 80;

/** The empty ring's tooltip: no window for the current account yet (21.8). */
const NO_USAGE = "No usage yet: it appears once an agent of this account answers";

/**
 * The session (5-hour) window as a ring filled to its percentage (15.3), else the 7-day one
 * when it came alone (28.1), with "Session 42% · resets 14:30" and "Week 41% · resets Mon
 * 09:00", each for a window the service sent, as its tooltip
 * (on hover and keyboard focus) and accessible name, each followed by its pace when the service
 * forecasts a limit before the reset (17.23, `usageLines`, the menu bar icon's too). With none
 * (none came yet, or it reset), a dim empty ring that says so while the service is connected
 * (21.8). Only for an account that logged in: not beside this Mac's space's account marked as
 * never logged in (34.1), and in a remote space (27.11) for that host's logged-in account.
 * Pressed, it opens the usage history by day, project and worktree (37.10), the owner's only.
 */
function SessionUsage() {
  const usage = useHive((s) => s.sessionUsage);
  const week = useHive((s) => s.weekUsage);
  const limits = useHive((s) => s.usageLimits);
  const connected = useHive((s) => s.connection.status === "connected");
  const remote = useHive((s) => s.host !== null);
  const account = useHive(remoteAccount);
  const own = useHive(mayOwn);
  // This Mac's space's account that never logged in has no window: its mark says so (22.6).
  // With no account set up there is no name and no mark (`LocalAccount`): the ring stays.
  const marked = useHive(
    (s) =>
      s.settings.claude.accounts.length > 0 &&
      !!currentSpace(s) &&
      !loggedIn(s.claudeLogins, spaceAccount(s, currentSpace(s))),
  );
  if (remote && (account === null || account === "no-claude" || !account.logged_in)) return null;
  if (!remote && marked) return null;
  const shown = usage ?? week;
  if (!shown && !connected) return null;
  const lines = shown ? usageLines(usage, week, limits) : [NO_USAGE];
  return (
    // For a teammate a button only so the keyboard reaches its tooltip (as the ARIA tooltip
    // pattern).
    <button
      type="button"
      className="session-usage"
      aria-label={lines.join(", ")}
      data-empty={!shown || undefined}
      data-warning={(shown && shown.used_percentage >= USAGE_WARNING) || undefined}
      aria-haspopup={own ? "dialog" : undefined}
      onClick={own ? () => openModal("usage") : undefined}
    >
      <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
        <circle className="usage-track" cx="7" cy="7" r="5.5" />
        <circle
          className="usage-arc"
          cx="7"
          cy="7"
          r="5.5"
          pathLength={100}
          strokeDasharray={`${shown?.used_percentage ?? 0} 100`}
          transform="rotate(-90 7 7)"
        />
      </svg>
      <span className="usage-tip" aria-hidden="true">
        {lines.map((line) => (
          <span key={line}>{line}</span>
        ))}
      </span>
    </button>
  );
}

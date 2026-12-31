import type { Text } from "@codemirror/state";
import { create } from "zustand";
import type { ClosedTab } from "./closed";
import type { GitState, PushTarget, Workflows } from "./git";
import type { KeptHunks } from "./hunks";
import { DEFAULT_LAYOUT, type Layout } from "./layout";
import type { Output } from "./marks";
import {
  clampWidth,
  type HostPlaces,
  hostPlacesSaved,
  NO_HOST_PLACES,
  ORDER_LIMIT,
  remembered,
  type Side,
  saveAgentOrder,
  saveAgentPlaces,
  saveAlertEvery,
  savedAgentOrder,
  savedAgentPlaces,
  savedAlertEvery,
  savedFileOrder,
  savedHostPlaces,
  savedLayout,
  savedPlaces,
  savedSpacePlaces,
  savedTabOrder,
  savedUnseenOnly,
  savedWidths,
  saveFileOrder,
  saveHostPlaces,
  saveLayout,
  savePlaces,
  saveSpacePlaces,
  saveTabOrder,
  saveUnseenOnly,
  saveWidths,
  widthKey,
} from "./persist";
import type {
  Agent,
  AgentState,
  AgentStatus,
  AgentUsage,
  AppMode,
  ArchivePlan,
  ArchiveRestorePlan,
  ArchiveRisk,
  Archives,
  Branches,
  BringBackPlan,
  Changes,
  ClaudeLogin,
  CodeDiagnostic,
  CodeLanguages,
  CodeServerInfo,
  CodeStatus,
  Commits,
  CreateFailure,
  Diagnostics,
  DiffBase,
  Dirs,
  FileText,
  Following,
  GhAccounts,
  GhIdentity,
  HostLinkOf,
  LineEdit,
  LineOrigin,
  LineSide,
  Mention,
  MovedText,
  NameCheck,
  NoteTarget,
  NotificationPermission,
  Occurrences,
  PluginGrammar,
  PluginInfo,
  PluginProblem,
  PluginReview,
  PluginUpdate,
  PresencePerson,
  ProgressState,
  Project,
  ProjectScripts,
  PromptCache,
  ReferenceFile,
  Resources,
  RestoreFrom,
  RestorePlan,
  ResumeTurn,
  ReviewComment,
  SearchResults,
  ServiceMessage,
  Session,
  SessionFile,
  SessionWindow,
  Settings,
  Shared,
  SharedTerminal,
  ShareRole,
  SharingState,
  Silence,
  Space,
  Stop,
  Symbols,
  TableEdit,
  TableText,
  ThemeInfo,
  Timeline,
  Turns,
  UninstallFailure,
  UninstallList,
  UsageHistory,
  ViewContent,
  Worktree,
  WorktreeConflicts,
  WorktreeFiles,
  WorktreeScripts,
  WorktreeUse,
} from "./protocol";
import type { OpenPull, PullBusy, PullError, PullState, Pulls } from "./pulls";
import { type FileOrder, startsFolded } from "./reading";
import { moveNextTo } from "./reorder";
import type { JobLog, OpenRun, RunBusy, RunError, Runs } from "./runs";
import {
  type BarItem,
  barItems,
  barKey,
  dropFile,
  droppable,
  editFor,
  fileKey,
  fileVisible,
  isPinned,
  itemLabel,
  itemWorktree,
  kept,
  lastShown,
  onShownHost,
  opened,
  type PromptRef,
  type PromptTab,
  paneFile,
  paneIdOf,
  paneKey,
  patchEdits,
  pinsFollowed,
  placeKey,
  shownInstead,
  shownOver,
  shownPane,
  shownSplit,
  splitOf,
  tabsPlace,
  tabWorktree,
  type ViewTab,
  visibleTabs,
  withKey,
  withPin,
  withShown,
} from "./tabs";
import { type EditBuffer, hasText, isDirty, isFor } from "./viewer/buffer";

// The one store (#30, #38). UI state is set by components; service data changes only through
// `apply` (reduce.ts).

export type Connection =
  | { status: "connecting" }
  | { status: "connected"; version: string; distro: string | null; warning?: string | null }
  | {
      status: "version_mismatch";
      protocol: number;
      version: string;
      app_protocol: number;
      app_version: string;
      bundled: boolean;
    }
  | { status: "disconnected"; reason: string; bundled: boolean };

export type Terminal = {
  id: number;
  exited: boolean;
  code: number | null;
  /** A `claude` runs in it without Hive's hooks (`unhooked_agent`), until it is over. */
  unhooked: boolean;
  /** Set with `hive badge`; cleared when the terminal exits. */
  badge?: string;
  /** A program's OSC 9;4 progress (17.25), the tab's hint; none once cleared or exited. */
  progress?: { state: ProgressState; value: number };
  /**
   * The followed worktree the service placed its cwd in (`terminal_opened`), null outside
   * every project or until the service answered: its tab's place (`tabWorktree`).
   */
  worktree: string | null;
  /** The name of the Claude account it runs as (21.7), null until the service answered. */
  account: string | null;
  /**
   * The remote host it runs on (26.18), absent for the local service's: its `worktree` is a
   * path of that host's, never matched against another host's (`tabWorktree`).
   */
  host?: string;
  /**
   * Who drives it on a shared service (29.14b, `driving`): a login, their display name, and
   * whether it is this app. Absent while nothing was said (this app's own, driven by it).
   */
  driving?: { driver: string; name: string; you: boolean; cols: number; rows: number };
  /** A teammate asking this app, its driver, to hand it over (29.14b, `drive_asked`). */
  asked?: { by: string; name: string; app: string | null };
  /** The shared terminal it watches (29.14b): its service-wide id, as presence names it. */
  shared?: number;
};

/** The file shown under the files tree, in the viewer or its diff. */
export type OpenFile = { worktree: string; path: string };
/**
 * An open file's tab (8.21). While another file is the open one, it keeps that file's own
 * editor state: editable text or diff, its edit buffer, and its view (selection and scroll).
 * `rendered`: a Markdown file shows rendered (11.2), an SVG as its image (38.22), not as text.
 */
export type FileTab = OpenFile & {
  editing: boolean;
  edit: EditBuffer | null;
  view: unknown;
  /**
   * The preview tab (11.1), at most one: opening another file replaces it. It is kept (false)
   * once kept (a double click) or given unsaved edits.
   */
  preview?: boolean;
  rendered?: boolean;
  /** A table file (23.6, `isTable`) shows as text, not as its table. */
  asText?: boolean;
  /**
   * Its diff is "Since I saw it" (37.12): with the text it was marked seen with, not the base.
   * Gone once it is no longer offered (marked seen again) or the worktree's base is picked.
   */
  sinceSeen?: boolean;
  /**
   * The last "Seen" of its header did not mark it: it changed after it was shown (37.12). Until
   * it is marked.
   */
  notMarked?: boolean;
  /** The rendered view's scroll as it was last seen (21.3), in pixels. */
  renderedScroll?: number;
  /**
   * The line (and how far into it) to put at the top when the file next shows (21.3): set when
   * it switches between text and rendered, so the other view starts at the same place.
   */
  place?: number;
  /** In a pair, while another file is the open one (25.1): its pane's last answers. */
  text?: FileText | null;
  table?: TableText | null;
};

/** A session's context menu, at the pointer. */
export type SessionMenu = { session: string; x: number; y: number };
/**
 * A file tree's menu target: new files go in `folder` (relative to the worktree, "" for its
 * root); `path` is the file or folder to rename (a folder: `folder` itself), null for the tree's
 * background.
 */
export type FileTarget = { worktree: string; folder: string; path: string | null };
/** What the file name dialog does: a new file or folder in `folder`, or rename `path`. */
export type FileDialogKind = "file" | "folder" | "rename";
/** The "New file" / "New folder" / "Rename" dialog: its target and the service's refusal. */
export type FileDialog = FileTarget & { kind: FileDialogKind; error: string | null };

/** A 1-based, inclusive range of lines. */
export type Lines = { from: number; to: number };

/**
 * "Who wrote this line?" (27.5): a line of a worktree's file on its `side`, and where on screen
 * its answer shows (by the line, or the gutter menu's pointer).
 */
export type LineAsk = OpenFile & { line: number; side: LineSide; x: number; y: number };
/** The last line asked about, with the service's answer once it came (null until then). */
export type Provenance = LineAsk & { origin: LineOrigin | null };
/**
 * The edit the Sessions view shows (27.5): its session's row, with file `path` highlighted;
 * `opened` when showing it opened the session's files list (closed again with it).
 */
export type SessionFocus = { edit: LineEdit; path: string; opened: boolean };
/** A session's changed files, as the service last listed them (27.5). */
export type SessionFiles = { files: SessionFile[]; truncated: boolean };

/** Answers for the new-worktree dialog; reset whenever a dialog opens. */
export type WorktreeDialog = {
  branches: Branches | null;
  /** By name: answers can arrive out of order while the user types. */
  nameChecks: Record<string, NameCheck>;
  created: { project: string; path: string; notes: string[] } | null;
  createFailure: CreateFailure | null;
  /** Why deleting (`name` null) or renaming (to `name`) the worktree `path` failed. */
  failure: { path: string; name: string | null; message: string } | null;
  /** Why deleting each worktree failed, by path (removing merged worktrees sends several). */
  removeFailures: Record<string, string>;
  /** What bringing a review's changes back would do (27.4), as the service last answered. */
  plan: BringBackPlan | null;
  /** Why bringing the review `path`'s changes back failed. */
  bringFailure: { path: string; message: string } | null;
};

/**
 * One alert `notify` raised, kept for the bell's inbox (6.5): an agent's, a terminal's (17.25), or
 * an offer to remove a worktree whose pull request ended (17.27). `id` grows with each alert.
 */
export type InboxItem = { id: number } & Alerted;
/** An alert as `notify` raises it, `T` what it is about. */
export type Alerted<T = InboxSubject> = {
  /** Wall clock, ms since the epoch. */
  at: number;
  /** E.g. "fix login is waiting for permission". */
  text: string;
  /** The agent's (or worktree's) space, once the store knows spaces (6.14): the item names it. */
  space?: string;
  /** The remote host it came from (26.18); absent for the local service's. */
  host?: string;
} & T;
/** What an inbox item is about. */
export type InboxSubject =
  /**
   * The agent's session id: clicking the item goes to it while it runs. `stop`: it stopped with
   * others (36.11), whose items are under one row.
   */
  | { agent: string; state: AgentState; stop?: Stop }
  /** A usage alert (17.23), about no agent: clicking the item only closes the inbox. */
  | { agent: null; state: null }
  /** The agent, by its key, that met one of the user's own rules (37.9): clicking goes to it. */
  | { ruled: string }
  /** Clicking the item opens the dialog removing the worktree while it is there. */
  | { offer: RemoveOffer }
  /**
   * A terminal's item (17.25: a long command, a program's notification): clicking it shows that
   * terminal while it is open. `failed`: a command that ended with a non-zero status.
   */
  | { terminal: number; failed: boolean }
  /**
   * A remote host's agents that came to wait while its link was down (26.18), its `host`'s:
   * clicking the item shows that host's spaces.
   */
  | { summary: true };
/** A worktree whose pull request merged or closed, as the service said (`pull_ended`). */
export type RemoveOffer = { worktree: string; number: number; title: string; state: PullState };
/** An alert about an agent. */
export type AgentAlert = Alerted<{ agent: string; state: AgentState; stop?: Stop }>;
/**
 * What `notify` noted of an agent while Hive's window was without the focus (36.13): how its last
 * turn `ended` (the alert it raised: an error, or it finished), if one did, and whether it came to
 * wait for the user (`waits`) and has waited since.
 */
export type AwayAgent = { agent: string; ended: AgentAlert | null; waits: boolean };
/**
 * What happened while the user was away (36.13), the newest first: the bell's "While you were
 * away". `at`: when they came back (wall clock).
 */
export type Away = {
  at: number;
  agents: AwayAgent[];
  pulls: Alerted<{ offer: RemoveOffer }>[];
};
/** At most this many alerts are kept, the newest first. */
export const INBOX_LIMIT = 100;

export const NO_SCRIPTS: ProjectScripts = { setup: null, run: [], archive: null };

/** The scripts of the project `id`, none when it has no settings. */
export const scriptsOf = (settings: Settings, id: string | undefined): ProjectScripts =>
  (id !== undefined && settings.projects[id]?.scripts) || NO_SCRIPTS;

/**
 * The service's settings with no settings file, a new install's (`settings::new_install`: the
 * defaults on Hive Dark and Hive Light, 33.20), used until its `settings` arrive.
 */
export const DEFAULT_SETTINGS: Settings = {
  terminal: {
    font_family: null,
    font_size: null,
    scrollback: 5000,
    cursor_style: "block",
    cursor_blink: false,
    copy_on_select: false,
    option_as_meta: "off",
    screen_reader: false,
    shell: "default",
  },
  appearance: {
    theme: "hive-dark",
    dark_theme: "hive-dark",
    light_theme: "hive-light",
    diff_colors: "standard",
  },
  notifications: {
    volume: 100,
    bounce: true,
    menu_bar: true,
    command_secs: 10,
    away_minutes: 10,
  },
  agents: {
    silence_secs: 5,
    long_command_mins: 20,
    confirm_close: true,
    keep_awake: true,
    prompt_in_hive: true,
    alert_rules: [],
  },
  worktrees: { default_base: null },
  projects: {},
  claude: {
    accounts: [],
    default_name: "Default",
    share_sessions: false,
    share_instructions: true,
  },
  gh: { config_dirs: [] },
  remote: { hosts: [], keep_minutes: 1440, joined: [] },
  keymap: {},
  layout: [],
  code: {
    max_servers: 4,
    memory_mib: 3072,
    idle_minutes: 10,
    off: [],
    diagnostics_off: [],
    servers: [],
  },
};

/** A tab of the terminal area: a terminal, and the worktree path it was opened in (its title's source). */
export type Tab = {
  id: number;
  cwd: string;
  /** The remote host it runs on (26.18); absent for the local service's. */
  host?: string;
};
/**
 * A tab as a pane of a pair: a terminal by its id, any other tab by its key in the bar (a file's
 * `fileKey`, 25.1).
 */
export type PaneId = number | string;
/** Two tabs side by side (6.11, a pair: 20.5, any kind: 25.1), left and right, of one worktree. */
export type Split = { left: PaneId; right: PaneId };

/** A place to go back to (36.14): what was selected and shown on a host, and the focus. */
export type ReturnPlace = {
  host: string | null;
  space: string | null;
  selection: string | null;
  /** The place whose tabs the bar showed (`tabsPlace`) and the selection's project. */
  place: string | null;
  project: string | null;
  /** The pane that had the focus (`shownPane`): a terminal, a file or a plugin's tab. */
  pane: PaneId | null;
  /** The element that had the keyboard, null when none did. */
  focus: HTMLElement | null;
};

/**
 * A run of jumps to agents (36.14): from the first one until the user goes back or moves by hand
 * (`followJumps` in `src/jumps.ts`).
 */
export type Jumps = {
  /** Where the user was before the first one. */
  from: ReturnPlace;
  /** The agents visited in this round, each with its last call then (`agentCalls`, else 0). */
  visited: Record<string, number>;
};

/** What Settings → Plugins shows (31.2a, 31.2i), from the service's messages. */
export type PluginsState = {
  /** The last `plugins`. */
  plugins: PluginInfo[];
  /** The last `plugin_problems`. */
  problems: PluginProblem[];
  /** The install dialogs (`plugin_review`) waiting for an answer, the one shown first. */
  reviews: PluginReview[];
  /** The last `plugin_updates`: null until checked. */
  updates: PluginUpdate[] | null;
  /** Why the last check could not ask a plugin. */
  updateProblems: string[];
  /** The last `plugin_grammars` (31.2b), for the editor's languages. */
  grammars: PluginGrammar[];
  /** The last `plugin_log` of each plugin, by id (31.2f's log, asked when its Log opens). */
  logs: Record<string, string>;
  /** The last `plugin_failed`, until the next change. */
  error: string | null;
  /** A request sent whose answer has not come: the dialog's fetch, or the check for updates. */
  waiting: "install" | "updates" | null;
};

export const NO_PLUGINS: PluginsState = {
  plugins: [],
  problems: [],
  grammars: [],
  reviews: [],
  updates: null,
  updateProblems: [],
  logs: {},
  error: null,
  waiting: null,
};

/** A command's output as it was when it was opened (38.12), and the worktree of its terminal. */
export type ShownOutput = { worktree: string; output: Output };
export type Modal =
  | "plugin-install"
  | "new-worktree"
  | "add-project"
  | "worktree-picker"
  | "close-app"
  | "update-app"
  | "update-waiting"
  | "translocated"
  | "uninstall"
  | "usage"
  | "remove-worktree"
  | "rename-worktree"
  | "note"
  | "turn-history"
  | "restore"
  | "archive-worktree"
  | "archives"
  | "restore-archive"
  | "timeline"
  | "command-output"
  | "resources"
  | "review-worktree"
  | "bring-back"
  | "discard-review"
  | "new-space"
  | "edit-space"
  | "silence-space"
  | "settings"
  | "remove-merged"
  | "palette"
  | "themes"
  | "agents"
  | "file-name"
  | "confirm"
  | "new-pull"
  | "push"
  | "run-workflow"
  | "conflicts"
  | null;
/**
 * A restore the user is asked about (37.13): of the worktree `path`, or of its one `file`, to
 * `from`. `plan` is what the service says it changes, null while it looks.
 */
export type RestoreAsked = {
  path: string;
  from: RestoreFrom;
  file: string | null;
  plan: RestorePlan | null;
  /** Its restore runs. */
  busy: boolean;
  /** Why the last one was refused: nothing changed, and the plan is asked for again. */
  refused: string | null;
};
/**
 * A restore done, or stopped half way (`error`), that Undo takes back (37.13): offered until it
 * has, or is dismissed. `undoing` while the service undoes it; `failed` says why the last try did
 * not, or stopped.
 */
export type UndoRestore = {
  host: string | null;
  path: string;
  save: number;
  files: number;
  error: string | null;
  undoing: boolean;
  failed: string | null;
  /** The file a change was discarded in (37.15); none: it was a restore. */
  discarded?: string;
  /** How many lines that change has, in words. */
  counts?: string;
  /** What was offered before it and not undone: offered again once this one is. */
  earlier?: UndoRestore;
};
/**
 * What an archive's dialog asks the service (38.13): its `plan`, null while the service looks;
 * `busy` while it does it; why it last `refused`, nothing done, the plan then asked for again.
 */
type Planned<P> = { plan: P | null; busy: boolean; refused: string | null };
/** The archived worktrees (38.13), as far as the service answered. */
export type Archiving = {
  list: Archives | null;
  /** The worktree being archived, and what the service said the user may go past (`risks`). */
  asked: (Planned<ArchivePlan> & { path: string; name: string; risks: ArchiveRisk[] }) | null;
  /** The archive being restored. */
  back: (Planned<ArchiveRestorePlan> & { id: number; name: string }) | null;
  /** Why the last delete did nothing. */
  failure: string | null;
  /** By path: what the measured worktrees take. */
  uses: Record<string, WorktreeUse>;
};
/** What the note dialog edits (36.12). */
export type NoteDialog = { target: NoteTarget; host: string | null; name: string };

/**
 * What the timeline dialog shows (37.8): the agent's key and its name as it opened, the turn picked
 * (null: the newest, whichever that is), what the service last sent and when that came; and when the
 * agent ended, if it did meanwhile, which leaves the picture as it was. Ms on this app's clock.
 */
export type TimelineView = {
  agent: string;
  name: string;
  turn: number | null;
  sent: Timeline | null;
  at: number;
  ended: number | null;
};

/**
 * What the CPU and memory dialog shows (37.7): the processes of `host` (null: this Mac's), as last
 * `sent`, the terminal of `agent` (its key) unfolded; and, by process (`processKey`), those asked
 * to end: null until the service answers, then why one was not.
 */
export type ResourcesView = {
  host: string | null;
  agent: string | null;
  sent: Resources | null;
  ending: Record<string, string | null>;
};

/**
 * An agent's resume card (36.12): one line, or the whole of it (`expanded`); whether the user
 * asked for it (it then takes the keyboard, and shows even with nothing to tell); and the last
 * turn as the service read it, null until then.
 */
export type ResumeCard = { expanded: boolean; asked: boolean; turn: ResumeTurn | null };

/**
 * A message shown as a toast (10.3): an `error` (why something failed, 9.21) stays until
 * dismissed; an `info` confirmation ("Copied …") fades after `INFO_MS` (`Toasts`).
 */
export type Notice = {
  id: number;
  kind: "error" | "info";
  text: string;
  /** What `text` ends with that is not Hive's words: a reason the system gave, a path (36.1). */
  detail?: string;
};

/**
 * A newer release in the title bar (33.17): downloading, downloaded (the restart button),
 * waiting for the agents mid-turn, counting down to the restart, or restarting.
 */
export type UpdateSlot =
  | { phase: "downloading"; version: string; percent: number | null }
  | { phase: "ready"; version: string }
  | { phase: "waiting"; version: string; agents: number; unsaved: number }
  | { phase: "countdown"; version: string; seconds: number }
  | { phase: "restarting"; version: string };

/**
 * A yes/no question asked in a Hive dialog (8.20), never the WebView's `confirm`: `run` happens
 * only when the user picks `action` (e.g. "Discard", "Delete").
 */
export type Question = {
  title: string;
  text: string;
  action: string;
  run: () => void;
  /** It only asks to go on (39.14): opened on its action, so Enter answers it, not on Cancel. */
  goOn?: boolean;
  /** The dialog asked from, shown again (still open underneath) once answered. */
  back?: Modal;
  /** The deleted files with unsaved edits it asks about: a later deletion adds to them. */
  deleted?: OpenFile[];
  /**
   * The host shown when it was asked (26.18): `run` acts on that host's service, so it runs
   * only while that host shows. Showing another host closes the question.
   */
  host?: string | null;
};
/** An agent's context menu (36.9), by its key in the store, at the pointer. */
export type AgentMenuAt = { agent: string; x: number; y: number };
/**
 * What a numbered place holds (36.16): an agent, by its key in the store, and the terminal it runs
 * in, null until this run sees it there.
 */
export type AgentPlace = { agent: string; terminal: number | null };
/** A worktree row's context menu, at the pointer. */
export type WorktreeMenu = { worktree: string; x: number; y: number };
/** A project row's context menu, at the pointer. */
export type ProjectMenu = { project: string; x: number; y: number };
export type RightPanel = "files" | null;
/**
 * The References view's list (30.3): `kind` "references" (the server's), "text" (`git grep`'s
 * whole words, Q3) or "definitions" (those after the first, which opened); `files` null while the
 * service looks. A file outside the worktree (`external`) has an absolute path.
 */
export type ReferencesShown = {
  worktree: string;
  symbol: string;
  kind: "references" | "text" | "definitions";
  files: (ReferenceFile & { external?: boolean })[] | null;
  truncated: boolean;
  error: string | null;
};
/** What the right panel shows. */
export type PanelView =
  | "files"
  | "references"
  | "changes"
  | "comments"
  | "sessions"
  | "pulls"
  | "actions"
  | "scripts"
  // A plugin's panel view (31.2h): `<plugin>.<id>`, as the layout names it.
  | `${string}.${string}`;
/** The key of a project's Actions runs on `branch` (all branches: null) in `HiveState.runs`. */
export const runsKey = (project: string, branch: string | null) => `${project}\n${branch ?? ""}`;

export type HiveState = {
  // UI state
  modal: Modal;
  menu: WorktreeMenu | null;
  projectMenu: ProjectMenu | null;
  /** The menu of an agent (36.9), by its key in the store, at the pointer. */
  agentMenu: AgentMenuAt | null;
  sessionMenu: SessionMenu | null;
  /** The file tree's menu; `file` is the file it is of, one deleted included. */
  fileMenu: (FileTarget & { file?: string; x: number; y: number }) | null;
  /** The editor's line number menu (27.5), at the pointer. */
  lineMenu: LineAsk | null;
  /** The last "Who wrote this line?" (27.5): its popover shows the answer that is not a row. */
  provenance: Provenance | null;
  /** The hunks of the open files' diffs (37.15), by `fileKey`. */
  hunks: Record<string, KeptHunks>;
  /**
   * The discards of a change this window asked for and no service answered yet (37.15), by their
   * host and file: how many lines each has.
   */
  discards: Record<string, string>;
  /** The restores (37.13) this window asked for and no service answered yet: host and worktree. */
  restores: string[];
  /** The session edit the Sessions view shows (27.5), until another is asked. */
  sessionFocus: SessionFocus | null;
  /** The session rows whose "Files changed" list is open (27.5). */
  openSessionFiles: string[];
  /** Each session's changed files, by session id, once asked (27.5). */
  sessionFiles: Record<string, SessionFiles>;
  fileDialog: FileDialog | null;
  /**
   * Folders created from the tree, by worktree: git lists no empty folder, so the tree shows
   * these too.
   */
  // ponytail: kept for the window's life, even if the folder goes away outside Hive.
  newFolders: Record<string, string[]>;
  /**
   * The entry just renamed or moved: the Files tree makes its row the active one once listed;
   * with `diff`, the file just gone to in the Diff view, for its tree (37.14).
   */
  movedRow: (OpenFile & { diff?: true }) | null;
  /** The question of the "confirm" modal (`ask`). */
  question: Question | null;
  /** The toasts shown (10.3), oldest first, at most `NOTICE_LIMIT`. */
  notices: Notice[];
  /** The title bar's update slot (33.17), as the app side last said; null: nothing to show. */
  update: UpdateSlot | null;
  /** A check the menu asked for (17.13) has not answered yet: "Checking for updates…". */
  updateChecking: boolean;
  /** macOS runs Hive from a read-only copy (17.10): the update button explains the fix instead. */
  translocated: boolean;
  /** Whether an element of the previewed page can be pointed at (38.14): null anywhere but on
   * macOS, false on one too old. */
  elementPicker: boolean | null;
  /** The worktree whose preview is to start pointing at its elements (38.14), until it does. */
  pointAsked: string | null;
  /** "Search in files" was run (39.14): the Files view takes the keyboard for its search. */
  searchAsked: boolean;
  /** Whether the OS lets Hive notify (17.19), as the app last said (`notification_permission`). */
  notificationPermission: NotificationPermission;
  /** What macOS lets programs in Hive's terminals do (25.5), as the app last said. */
  terminalPermissions: {
    screenRecording: NotificationPermission;
    accessibility: NotificationPermission;
  };
  /** Whether the right panel's view is open (Ctrl+Shift+B closes it); kept between runs (28.27). */
  rightPanel: RightPanel;
  /**
   * Whether that view is put aside for want of room (38.15, `makeRoom`): not shown, though the
   * user left it open. Never kept between runs; it comes back by itself once there is room.
   */
  panelAside: boolean;
  /** Whether the left sidebar shows (the View menu hides it, 17.13); kept between runs (28.27). */
  sidebarShown: boolean;
  /** What the right panel shows, for the shown worktree. */
  panelView: PanelView;
  /**
   * The view a command, a link or the rail last opened this run (31.2e): shown even while the
   * layout hides its rail icon. Any other view whose icon is hidden (the default, one a worktree
   * remembered) gives way to the rail's first.
   */
  panelViewOpened: PanelView | null;
  /** The left sidebar's and the right panel's widths, in pixels (see `shell/resize.tsx`). */
  sidebarWidth: number;
  panelWidth: number;
  /** The left pane's share of a split terminal area, in percent. */
  splitPercent: number;
  /** Session ids in the order the user put the agents in (8.2); others follow in arrival order. */
  agentOrder: string[];
  /**
   * The nine numbered places (36.16), each with the agent the user put there, of any host, by its
   * key. Kept when it ends, so the same session resumed is there again. Between runs too.
   */
  agentPlaces: Record<number, AgentPlace>;
  /** The agents the user last visited (36.16), the latest first, ended ones too; kept as well. */
  agentVisits: string[];
  /**
   * The tab bar's order (8.21): tab keys (`barKey`) in the order they opened, as the user moved
   * them; each bar shows its own tabs in this order. Kept between runs, like the widths.
   */
  tabOrder: string[];
  /**
   * By worktree (`placeKey`): the bar keys of the tabs it showed (28.19), the most recent last,
   * at most `HISTORY_LIMIT`: closing the shown tab and coming back to the worktree show the one
   * shown last. Kept between runs, beside the tab order.
   */
  tabHistory: Record<string, string[]>;
  /**
   * `tabHistory` as the last run left it (28.27): the tabs it reopens come back one by one, and
   * the one each worktree showed last takes over from those shown meanwhile.
   */
  lastRunHistory: Record<string, string[]>;
  /**
   * The tabs the launch reopened (28.27): terminals reattached after a reload and chats resumed.
   * They do not take the focus as they come; the history picks, until the launch restore ends.
   */
  quietTabs: number[];
  /**
   * The launch restore is on (28.27): reopened tabs are picked by `lastRunHistory` and the pairs
   * of the last run wait for their chats. It ends for good (`endRestore`) at the user's first
   * move (another tab, file or place), once the chats it resumes are all named, or when a link
   * drops (a later reconnect is not the launch).
   */
  restoring: boolean;
  /** The sessions the launch resumes (`restore_sessions`) not named yet; null before any. */
  resuming: string[] | null;
  /** The agent the current space was left on, not known yet at launch: selected once it is. */
  placeAwaited: string | null;
  /**
   * The launch's kept terminals being reattached (`terminal_kept`), null before any: once none
   * is left and no chat is resumed, the restore ends.
   */
  reattaching: number | null;
  /** By worktree (`placeKey`): the right panel's view it showed last (28.19), kept between runs. */
  panelViews: Record<string, PanelView>;
  /** Every open file's tab, in the order they opened; reopened after a restart (28.27). */
  openFiles: FileTab[];
  /** The file of the file tabs whose view shows (when `fileShown`) and whose state is live. */
  openFile: OpenFile | null;
  /** The open file's tab is the one shown, in place of the active terminal. */
  fileShown: boolean;
  /**
   * The plugins' tab views open (31.2h), each a tab of its worktree's bar after the bar's own; and
   * the one shown over the bar's tab, null when none (showing a terminal or a file hides it).
   */
  viewTabs: ViewTab[];
  openView: ViewTab | PromptRef | null;
  /** Claude's prompts open in Hive (38.11), of every host; `openView` names the one shown. */
  prompts: PromptTab[];
  /** What each plugin view and status item shows (31.2h), by `viewKey` of its place. */
  pluginViews: Record<string, ViewContent>;
  /** Why the last action of a plugin's view failed (31.2h), by `<plugin>.<view>`, until it renders again. */
  pluginActionErrors: Record<string, string>;
  /**
   * What each status item (`<plugin>.<id>`) last showed, anywhere (31.2h): kept while its new
   * place renders, so it does not blink when the worktree changes.
   */
  pluginStatusLast: Record<string, ViewContent>;
  /** The lines selected in the open file's viewer (new-file numbers, 1-based), or null. */
  selectedLines: Lines | null;
  /** Review comments by worktree path, as the service last sent them (6.7, 27.3). */
  comments: Record<string, ReviewComment[]>;
  /** The lines the comment input is open for, in the open file of `worktree`, or null. */
  commenting: (Lines & OpenFile) | null;
  selection: string | null;
  /**
   * By space id: the place selected when the user left that space and its project (11.5), to
   * select again on coming back, and at launch (28.27); kept between runs. Null: nothing was
   * selected.
   */
  spacePlaces: Record<string, SpacePlace | null>;
  /**
   * Whether the launch selected the place the current space was left on (28.27): once the
   * projects and the spaces are there. Until then the current space's place is not saved.
   */
  placesRestored: boolean;
  /**
   * Collapsed tree nodes: a project by its id, a worktree by `worktree:<id>` (a main worktree
   * has its project's id), a folder of the Files or Diff tree by `files:` or `changes:<worktree>/<path>`
   * (folders start collapsed: one is open only when its entry is false). Kept between runs
   * (28.27).
   */
  collapsed: Record<string, boolean>;
  /** Terminal tabs in the order they opened, and the one shown. */
  tabs: Tab[];
  activeTab: number | null;
  /**
   * The pairs of split tabs (6.11, 20.5, 25.1), a tab in one at most: showing either tab of a pair
   * shows the pair, that tab the focused pane; a tab outside every pair shows alone.
   */
  splits: Split[];
  /**
   * Pairs of the last run (28.27) waiting for a chat of theirs to be resumed: their bar keys, a
   * file's or a chat's (`session:<id>`); each becomes a pair once both its tabs are open.
   */
  pendingSplits: [string, string][];
  /**
   * The pinned tabs (29.2) by their bar keys: a pinned tab has no ×, and the user's ways to close
   * it (⌘W, the palette, its menu) refuse. A terminal is pinned by its channel and, while a Claude
   * session runs in it, by its session too (`followPins`), so the pin outlasts either; only
   * files' and sessions' keys are kept between runs, per host (28.27's places).
   */
  pinnedTabs: string[];
  /** The tabs closed a moment ago, the last one last (36.20, `src/closed.ts`). */
  closed: ClosedTab[];
  /**
   * The terminal whose search bar is open (17.21): it shows while that terminal is the active
   * tab, over its pane.
   */
  terminalSearch: number | null;
  /** The alerts raised, the newest first (at most `INBOX_LIMIT`), and the newest id seen. */
  inbox: InboxItem[];
  /** The summary of the last absence with something to say (36.13), until the next one's. */
  away: Away | null;
  inboxSeen: number;
  /**
   * The pending agents seen when the bell was last opened, with the state they were pending in
   * (8.5): the bell's badge counts the others. An agent leaves it when it stops being pending in
   * that state, so a new alert counts again. One the user keeps pending (36.9) is never in it.
   */
  pendingSeen: Record<string, AgentState>;
  /**
   * The calls (33.23): every `agent_state` that carried the service's `alert` takes the next
   * number of `callSeq`, kept by agent (every host's, by their keys). A state cell arrives only
   * for a call newer than any it saw (`useArrival`); nothing else in the app reads them.
   */
  callSeq: number;
  agentCalls: Record<string, number>;
  /** The run of jumps to agents the user is in (36.14), null when none; one window's life. */
  jumps: Jumps | null;
  /** Whether the app window has the focus (`watchFocus` in `src/window.ts`). */
  focused: boolean;
  /** The system's appearance (`watchColorScheme` in `src/window.ts`), for a System theme. */
  systemAppearance: "dark" | "light";
  /** The last `themes` (30.5): the themes Settings → Appearance lists, and the folder's problems. */
  themes: { themes: ThemeInfo[]; problems: string[] };
  /** The last `theme`: the theme shown, resolved by the service (`shownTheme` in `theme.ts`). */
  theme: Omit<Extract<ServiceMessage, { type: "theme" }>, "type"> | null;
  /** Settings → Plugins (31.2a, 31.2i). */
  plugins: PluginsState;
  /**
   * The plugin grammars the app stopped (31.2b): too slow on a line, or a pattern the worker
   * could not use. Each is off, its files plain, until the grammar changes (`stopKey`); for the
   * file's note and Settings → Plugins (31.2i).
   */
  grammarStops: GrammarStop[];
  /** The last `layout` of the local service (31.2e): each slot's elements, and its changes. */
  layout: Layout;
  /**
   * Whether the app window is visible at all (`watchVisible` in `src/window.ts`): timed
   * refreshes pause while it is hidden (D18.11).
   */
  visible: boolean;
  // Hosts (26.18)
  /**
   * The host whose service data `HOST_FIELDS` hold (a remote's alias; null: this Mac's
   * service): the current space's. The other hosts' are kept in `stash` until shown.
   */
  host: string | null;
  /** The service data (`HOST_FIELDS`) of each host not shown, by `hostKey`. */
  stash: Record<string, HostData>;
  /** Each remote host's link as the app side last told it, and since when (ms since the epoch). */
  links: Record<string, LinkState>;
  // Service data
  connection: Connection;
  /**
   * When this Mac's service was first lost (ms since the epoch), kept through every failed
   * Reconnect until it answers again (34.1): the connection block's "Since".
   */
  serviceLostAt: number | null;
  /**
   * Where the service runs, WSL or Windows (12.5.4; `mode` null until chosen), and whether WSL
   * is there to choose; null where the app offers no choice (macOS, or not offered yet).
   */
  appMode: { mode: AppMode | null; wsl: boolean } | null;
  /** The current account's 5-hour window, as the service decides it (12.1). */
  sessionUsage: SessionWindow | null;
  /** Its 7-day window (15.3), only alongside the 5-hour one. */
  weekUsage: SessionWindow | null;
  /** When each window reaches 100% at its pace (17.23, Unix s), null when it lasts. */
  usageLimits: { session: number | null; week: number | null };
  /** The service's settings (the defaults until they arrive). */
  settings: Settings;
  /** Why the last `set_settings` was refused, or the settings file was ignored. */
  settingsError: string | null;
  /** The problems the service found in the settings it sent (the keymap's, 28.7). */
  settingsProblems: string[];
  /** A `set_settings` sent and not answered yet: the next save waits for its answer (9.24). */
  settingsPending: boolean;
  /** The last `diagnostics`, or null until asked. */
  diagnostics: Diagnostics | null;
  /** The last `shared` (21.9), or null until asked. */
  shared: Shared | null;
  /** The last `uninstall_list` (23.5), or null until asked. */
  uninstallList: UninstallList | null;
  /** What could not be removed once Hive is uninstalled (`uninstalled`); null before. */
  uninstallFailed: UninstallFailure[] | null;
  /** In the service's order; `null` until the service sent the list. */
  projects: Record<string, Project> | null;
  /** Why the last add-project request was refused. */
  addProjectError: string | null;
  /** The last new project the service made (23.2), until the dialog opens again. */
  projectCreated: { project: Project; path: string } | null;
  /** The folder field's last "New folder" answer (23.2): made, or why not. */
  newDir: { parent: string; name: string; error: string | null } | null;
  /** Every space and the current one's id (whose projects show); null until the service sent them. */
  spaces: Space[] | null;
  currentSpace: string | null;
  /**
   * The spaces this app asked for (`enterSpace`) that the service has not answered yet, the oldest
   * first: it answers in order. `moved`: the selection already went there (a jump, going back), so
   * while such a request is the last one no answer moves it (36.14).
   */
  spaceAsked: readonly { id: string; moved: boolean }[];
  /** The request a role was refused last, and whose (38.15): a dialog waiting for it stops. */
  notAllowed: { host: string | null; request: string } | null;
  /** The silenced spaces (36.15), by id: the service's word. */
  silences: Record<string, Silence>;
  /** Why the last space request was refused. */
  spaceError: string | null;
  /** What the silence dialog asked for (36.15): it closes on the `silences` that says so. */
  silencing: { id: string; silence: Silence } | null;
  /**
   * The last `gh_accounts` answer (9.30) of each gh config folder (24.13), by folder ("": `gh`'s
   * own config), for the space dialog and the settings; a folder is missing until asked.
   */
  ghAccounts: Record<string, GhAccounts>;
  /** The last `gh_identity` or `gh_identity_failed` answer (21.5), for the space dialog. */
  ghIdentity: GhIdentity | null;
  /** The last `claude_logins` answer (21.6) of this Mac's service; null until asked. */
  claudeLogins: ClaudeLogin[] | null;
  /**
   * A remote host's own Claude accounts (27.11), its last `claude_logins`: the default one
   * first, and whether it has a `claude`; null until asked, and for this Mac (whose accounts are
   * the settings').
   */
  hostClaude: { logins: ClaudeLogin[]; claude: boolean } | null;
  /**
   * Each remote host's Settings → Sharing (29.12), by host: its last `sharing`, with why its
   * last save was refused (`failed`, null when it was not). A host is missing until asked.
   */
  sharing: Record<string, SharingView>;
  /** Each host's mentions of the user (29.17), by host (`hostKey`), as its service last sent. */
  mentions: Record<string, Mention[]>;
  /**
   * Each host's notes of the user's (36.12), by host (`hostKey`), then by what each is on
   * (`noteKey`), as its service last sent them.
   */
  notes: Record<string, Record<string, string>>;
  /** What the note dialog edits (36.12), of which host, and its name. */
  noteDialog: NoteDialog | null;
  /** The last answer to "Usage history" (37.10), of the shown host; null before the first. */
  usageHistory: UsageHistory | null;
  /** The timeline dialog's (37.8); null once it closed, so nothing of it stays. */
  timeline: TimelineView | null;
  /** The CPU and memory dialog's (37.7), the last one opened; null when none was. */
  resources: ResourcesView | null;
  /** The resume cards open over their terminals (36.12), by agent (`src/resumeCard.ts`). */
  resumeCards: Record<string, ResumeCard>;
  /** The project a dialog opened for (e.g. the row's "New worktree"). */
  modalProject: string | null;
  /** The section Settings opens on (27.8: the hosts popover opens Hosts); null: its default. */
  settingsSection: string | null;
  /** The worktree a dialog opened for (its row's menu). */
  modalWorktree: string | null;
  /** What the "command-output" modal shows (38.12). */
  commandOutput: ShownOutput | null;
  worktreeDialog: WorktreeDialog;
  terminals: Record<number, Terminal>;
  agents: Record<string, Agent>;
  /** By session id; kept apart from `agents` so either message may arrive first. */
  agentStates: Record<string, AgentStatus>;
  /** A running agent's session name (the user's, else Claude's), by session id. */
  agentTitles: Record<string, string>;
  /** A running agent's tokens from its transcript, by session id. */
  agentUsage: Record<string, AgentUsage>;
  /** An agent's prompt cache, while its Claude Code reports one (36.17), by session id. */
  agentCaches: Record<string, PromptCache>;
  /**
   * The worktrees a live subagent works in as its own and no agent runs in (the service's):
   * they show under their subagent only, not in their project's list.
   */
  subagentWorktrees: string[];
  /** The files of the worktree the files panel shows (see `panelWorktree`); check `path`. */
  worktreeFiles: WorktreeFiles | null;
  /** By worktree path: the last `changes` the service sent for it. */
  changes: Record<string, Changes>;
  /** By worktree path: the last `commits` the service sent for it (27.2). */
  commits: Record<string, Commits>;
  /** Each worktree's turn history (37.13), as last listed. */
  turns: Record<string, Turns>;
  /** The restore the dialog asks about (37.13). */
  restoreAsked: RestoreAsked | null;
  /** The archived worktrees (38.13), and what their dialogs ask. */
  archiving: Archiving;
  /** The last restore, while its notice offers its Undo (37.13). */
  undoRestore: UndoRestore | null;
  /**
   * By worktree path: what it would conflict with if merged (37.11), and its project, whose next
   * `conflicts` replaces it. One the service has nothing to say of is not here.
   */
  conflicts: Record<string, WorktreeConflicts & { project: string }>;
  /** By worktree path: the last `scripts` the service sent for it (23.4). */
  scripts: Record<string, WorktreeScripts>;
  /** By terminal id: the script it was opened to run (UI state, `src/scripts.ts`). */
  scriptRuns: Record<number, { worktree: string; name: string; command: string }>;
  /** By worktree path: how many `changes` arrived, equal ones too (the open file re-asks). */
  changesSeen: Record<string, number>;
  /** The lines that moved in the diffs shown (37.16), by file (`fileKey`). */
  moved: Record<string, MovedText>;
  /** By worktree path: the base picked in the Changes panel (UI state, kept between runs). */
  diffBases: Record<string, DiffBase>;
  /** The Diff view lists only the files not marked seen (27.1; kept between runs, 28.27). */
  unseenOnly: boolean;
  /** How the Diff view lists the files (37.14; kept between runs). */
  fileOrder: FileOrder;
  /**
   * "Alert me for every shared agent" (29.16, the bell's menu): this app's own setting, kept
   * between runs and sent to each remote host as `alert_for`; off: only my agents.
   */
  alertEvery: boolean;
  /** The last `file` the service sent; shown only while it is the open file. */
  file: FileText | null;
  /** The last `table` the service sent (23.6); shown only while it is the open file's. */
  table: TableText | null;
  /**
   * What the service is asked of a table being edited (25.4), in order, one at a time: each is
   * applied to the text the last one left, the first is on its way (`followTableEdits`).
   */
  tableAsks: TableAsk[];
  /** The text `tableAsks`' first was sent from: its answer applies to that text only. */
  tableSentFrom: Text | null;
  /** The file whose save waits for its `tableAsks` to be answered, so it holds their edits. */
  saveAfterAsks: OpenFile | null;
  /** The open file shows as editable text (UI state), not as its read-only diff. */
  editing: boolean;
  /** The open file's edit buffer while editing (UI state, kept when the panel closes). */
  edit: EditBuffer | null;
  /** Why "Open in external editor" did not open the file, shown under its header. */
  editorNotice: string | null;
  /** The last contents search the service answered. */
  searchResults: SearchResults | null;
  /** Each worktree's language servers' states (30.2a), by `codeKey(worktree, language)`. */
  codeStatus: Record<string, CodeStatus>;
  /**
   * The language of each file the editor opened (30.2a, `code_status`'s answer to `code_open`),
   * by `codeKey(worktree, path)`: null when no server is known for its type.
   */
  codeFiles: Record<string, string | null>;
  /**
   * Each open file's diagnostics (30.4b, `code_diagnostics`) by `codeKey(worktree, path)`, at
   * the edit `seq` they are about.
   */
  codeDiagnostics: Record<string, { seq: number; items: CodeDiagnostic[]; hidden?: string }>;
  /** The last `code_languages` (38.21d), this Mac's: null until the palette or Settings asked. */
  codeLanguages: CodeLanguages | null;
  /** The plugins whose language server is being downloaded (38.21a). */
  installing: string[];
  /** The plugin whose server was asked for in the editor or the palette, until told of it. */
  installAsked: string | null;
  /** The last server log asked for ("Show log"), until closed. */
  codeLog: { worktree: string; language: string; text: string } | null;
  /** The last outline the service answered (30.4c), kept only for the `id` the palette asked. */
  symbols: Symbols | null;
  /** The language servers this Mac's service finds (Settings, 30.2a); null until asked. */
  codeServers: CodeServerInfo[] | null;
  /**
   * The last `occurrences` any service answered (30.2b), whichever host: the editor that asked
   * takes it by its query's id (one id space for the app).
   */
  occurrences: (Occurrences & { host: string | null }) | null;
  /** What the References view lists (30.3): the last references or definitions asked for. */
  references: ReferencesShown | null;
  /** The last folder listing for "Add project". */
  dirs: Dirs | null;
  /** A shared service's terminals (29.14a, `terminals`), to watch from the sidebar. */
  sharedTerminals: SharedTerminal[];
  /** Claude sessions of the followed projects, the most recent first; null until listed. */
  sessions: Session[] | null;
  /** Why the service could not list them. */
  sessionsError: string | null;
  /** Older sessions were left out of the list. */
  sessionsTruncated: boolean;
  /** A line to show once the open file's text is there (a search result), then cleared. */
  /** `at`, a UTF-16 offset (30.4c: a symbol of the outline), wins over `line` where given. */
  /** `moved`: the side its line counts on, for a moved block's other end (37.16). */
  gotoLine: (OpenFile & { line: number; at?: number; moved?: LineSide }) | null;
  /**
   * What going to a moved block's other end (37.16) did to its file beside showing it: "Since I
   * saw it" went off (`whole`), or its unsaved edits kept its diff from showing (`edits`). Until
   * a file is opened.
   */
  movedSaid: (OpenFile & { what: "whole" | "edits" }) | null;
  /** The other apps of the host's shared service and where they are (29.15, `presence`). */
  presence: PresencePerson[];
  /**
   * The app this one follows (29.15) on `host`: its worktree, tab and top line shown as they
   * move, until a click, a key or a scroll (`src/following.ts`).
   */
  following: (Following & { host: string | null }) | null;
  /** The first line in view of the file or diff shown, for presence (29.15). */
  viewLine: (OpenFile & { line: number }) | null;
  /** A line to bring to the top of a file's view, followed (29.15), then cleared. */
  followTop: (OpenFile & { line: number }) | null;
  /** The last `pulls` of each project (9.31). */
  pulls: Record<string, Pulls>;
  /** The pull request whose details the Pull requests view shows, or null for the list. */
  openPull: OpenPull | null;
  pullBusy: PullBusy | null;
  pullError: PullError | null;
  /** The last `runs` of each project and branch filter, by `runsKey` (9.32). */
  runs: Record<string, Runs>;
  /** The run whose jobs the Actions view shows, or null for the list. */
  openRun: OpenRun | null;
  jobLog: JobLog | null;
  runBusy: RunBusy | null;
  runError: RunError | null;
  /** Each worktree's git action of the Changes panel sent and not answered, or why it failed (27.6). */
  git: Record<string, GitState>;
  /** The commit message being written in each worktree (38.15), until its commit is made. */
  commitMessages: Record<string, string>;
  /** The last `push_target` of each worktree. */
  pushTargets: Record<string, PushTarget>;
  /** The "Run workflow…" dialog's workflows, once they arrive. */
  workflows: Workflows | null;
  workflowBusy: boolean;
  workflowError: string | null;
};

export const initialState: HiveState = {
  modal: null,
  menu: null,
  projectMenu: null,
  agentMenu: null,
  sessionMenu: null,
  fileMenu: null,
  fileDialog: null,
  newFolders: {},
  movedRow: null,
  question: null,
  notices: [],
  update: null,
  updateChecking: false,
  translocated: false,
  elementPicker: null,
  pointAsked: null,
  searchAsked: false,
  notificationPermission: "unknown",
  terminalPermissions: { screenRecording: "unknown", accessibility: "unknown" },
  rightPanel: "files",
  panelAside: false,
  sidebarShown: true,
  panelView: "files",
  panelViewOpened: null,
  sidebarWidth: 264,
  panelWidth: 380,
  splitPercent: 50,
  agentOrder: [],
  agentPlaces: {},
  agentVisits: [],
  tabOrder: [],
  tabHistory: {},
  lastRunHistory: {},
  quietTabs: [],
  restoring: false,
  resuming: null,
  placeAwaited: null,
  reattaching: null,
  panelViews: {},
  openFiles: [],
  openFile: null,
  fileShown: false,
  viewTabs: [],
  openView: null,
  prompts: [],
  pluginViews: {},
  pluginActionErrors: {},
  pluginStatusLast: {},
  selectedLines: null,
  comments: {},
  commenting: null,
  selection: null,
  spacePlaces: {},
  placesRestored: false,
  collapsed: {},
  tabs: [],
  activeTab: null,
  splits: [],
  pendingSplits: [],
  pinnedTabs: [],
  closed: [],
  terminalSearch: null,
  inbox: [],
  away: null,
  inboxSeen: 0,
  pendingSeen: {},
  callSeq: 0,
  agentCalls: {},
  jumps: null,
  focused: false,
  systemAppearance: "dark",
  themes: { themes: [], problems: [] },
  theme: null,
  plugins: NO_PLUGINS,
  grammarStops: [],
  layout: DEFAULT_LAYOUT,
  visible: true,
  host: null,
  stash: {},
  links: {},
  connection: { status: "connecting" },
  serviceLostAt: null,
  appMode: null,
  sessionUsage: null,
  weekUsage: null,
  usageLimits: { session: null, week: null },
  settings: DEFAULT_SETTINGS,
  settingsError: null,
  settingsProblems: [],
  settingsPending: false,
  diagnostics: null,
  shared: null,
  uninstallList: null,
  uninstallFailed: null,
  projects: null,
  addProjectError: null,
  projectCreated: null,
  newDir: null,
  spaces: null,
  currentSpace: null,
  spaceAsked: [],
  notAllowed: null,
  silences: {},
  spaceError: null,
  silencing: null,
  ghAccounts: {},
  ghIdentity: null,
  claudeLogins: null,
  hostClaude: null,
  sharing: {},
  mentions: {},
  notes: {},
  noteDialog: null,
  usageHistory: null,
  timeline: null,
  resources: null,
  resumeCards: {},
  modalProject: null,
  settingsSection: null,
  modalWorktree: null,
  commandOutput: null,
  worktreeDialog: {
    branches: null,
    nameChecks: {},
    created: null,
    createFailure: null,
    failure: null,
    removeFailures: {},
    plan: null,
    bringFailure: null,
  },
  terminals: {},
  agents: {},
  agentStates: {},
  agentTitles: {},
  agentUsage: {},
  agentCaches: {},
  subagentWorktrees: [],
  worktreeFiles: null,
  changes: {},
  commits: {},
  turns: {},
  restoreAsked: null,
  archiving: { list: null, asked: null, back: null, failure: null, uses: {} },
  undoRestore: null,
  conflicts: {},
  scripts: {},
  scriptRuns: {},
  changesSeen: {},
  moved: {},
  diffBases: {},
  unseenOnly: false,
  fileOrder: "reading",
  alertEvery: false,
  file: null,
  table: null,
  tableAsks: [],
  tableSentFrom: null,
  saveAfterAsks: null,
  editing: false,
  edit: null,
  editorNotice: null,
  searchResults: null,
  codeStatus: {},
  codeFiles: {},
  codeDiagnostics: {},
  codeLanguages: null,
  installing: [],
  installAsked: null,
  codeLog: null,
  occurrences: null,
  references: null,
  symbols: null,
  codeServers: null,
  dirs: null,
  sharedTerminals: [],
  sessions: null,
  sessionsError: null,
  sessionsTruncated: false,
  lineMenu: null,
  provenance: null,
  hunks: {},
  discards: {},
  restores: [],
  sessionFocus: null,
  openSessionFiles: [],
  sessionFiles: {},
  gotoLine: null,
  movedSaid: null,
  presence: [],
  following: null,
  viewLine: null,
  followTop: null,
  pulls: {},
  openPull: null,
  pullBusy: null,
  pullError: null,
  runs: {},
  openRun: null,
  jobLog: null,
  runBusy: null,
  runError: null,
  git: {},
  commitMessages: {},
  pushTargets: {},
  workflows: null,
  workflowBusy: false,
  workflowError: null,
};

/**
 * What each host's service tells of itself (26.18, Q1): its spaces and projects, their agents,
 * sessions, files and answers. The store holds the shown host's (`host`) in these fields and
 * every other host's in `stash`, so a host's paths and ids never meet another's. The settings,
 * the connection, the terminals, the tabs and the inbox are the app's, one for every host.
 */
export const HOST_FIELDS = [
  "projects",
  "spaces",
  "currentSpace",
  "spaceAsked",
  "silences",
  "agents",
  "agentStates",
  "agentTitles",
  "agentUsage",
  "agentCaches",
  "subagentWorktrees",
  "sharedTerminals",
  "sessions",
  "sessionsError",
  "usageHistory",
  "sessionsTruncated",
  "sessionFiles",
  "sessionFocus",
  "openSessionFiles",
  "provenance",
  "hunks",
  "lineMenu",
  "sessionUsage",
  "weekUsage",
  "usageLimits",
  "worktreeFiles",
  "changes",
  "changesSeen",
  "moved",
  "commits",
  "turns",
  "restoreAsked",
  "archiving",
  "conflicts",
  "scripts",
  "file",
  "table",
  "searchResults",
  // The References view's list (30.3): of the host's paths.
  "references",
  "codeStatus",
  "codeFiles",
  "codeDiagnostics",
  "codeLog",
  "symbols",
  "dirs",
  "pulls",
  "openPull",
  "pullBusy",
  "pullError",
  "runs",
  "openRun",
  "jobLog",
  "runBusy",
  "runError",
  "git",
  "commitMessages",
  "pushTargets",
  "workflows",
  "workflowBusy",
  "workflowError",
  "worktreeDialog",
  "addProjectError",
  "projectCreated",
  "newDir",
  "spaceError",
  "hostClaude",
  "ghAccounts",
  "ghIdentity",
  // Who else is on its shared service (29.15).
  "presence",
  // The host's open files (26.18 review): their tabs, edit buffers, table asks and pending
  // saves, the review comments and the trees' folders, by its paths. A file's requests go to
  // the host shown, so only the shown host's files are ever open or saved, and another host's
  // answer or deletion naming the same path never reaches them.
  "openFiles",
  "openFile",
  "editing",
  "edit",
  "editorNotice",
  "selectedLines",
  "comments",
  "commenting",
  "newFolders",
  "movedRow",
  "gotoLine",
  "movedSaid",
  "tableAsks",
  "tableSentFrom",
  "saveAfterAsks",
  "diffBases",
  "collapsed",
  "splits",
  "pendingSplits",
  "pinnedTabs",
  "fileDialog",
  "fileMenu",
] as const satisfies readonly (keyof HiveState)[];

export type HostData = Pick<HiveState, (typeof HOST_FIELDS)[number]>;

/** A remote host's link (`host_link`) and when it took that state (ms since the epoch). */
export type LinkState = HostLinkOf & { since: number };

/** A host's Settings → Sharing in the store (29.12): its `sharing`, and a refused save's why. */
export type SharingView = SharingState & { failed: string | null };

const HOST_KEYS = new Set<string>(HOST_FIELDS);

/**
 * `s`'s fields of `HOST_FIELDS`: the shown host's service data, whole. A `HiveState` is a
 * `HostData` (a `Pick` of it), so the copy is whole by its type, not by a cast (R32.4.16); the
 * app's own fields then go.
 */
export function hostData(s: HiveState): HostData {
  const data: HostData = { ...s };
  for (const key of Object.keys(data)) if (!HOST_KEYS.has(key)) Reflect.deleteProperty(data, key);
  return data;
}

/** The fields of `HOST_FIELDS` that `patch` changes. */
export function hostPatch(patch: Partial<HiveState>): Partial<HostData> {
  const data: Partial<HostData> = {};
  for (const field of HOST_FIELDS) if (field in patch) copyField(data, patch, field);
  return data;
}

function copyField<K extends keyof HostData>(
  to: Partial<HostData>,
  from: Partial<HiveState>,
  key: K,
): void {
  to[key] = from[key];
}

/** A host's data before its service told anything. */
export const NO_HOST_DATA = hostData(initialState);

/** The key of `host` in `stash` and the like: "" for the local service. */
export const hostKey = (host: string | null | undefined): string => host ?? "";

/**
 * A host's data as its places of the last run reopen it (28.27): its files' tabs (without their
 * edits), its diff bases and trees, its pairs of files (a pair with a chat waits for it while
 * the launch restore is on, `waiting`; it is dropped once it ended).
 */
export function restoredHost(
  places: HostPlaces = NO_HOST_PLACES,
  waiting = true,
): Partial<HostData> {
  const openFiles: FileTab[] = places.files.map((f) => ({
    ...f,
    editing: false,
    edit: null,
    view: null,
  }));
  const open = new Set(openFiles.map(fileKey));
  const paired = new Set<string>();
  const splits: Split[] = [];
  const pendingSplits: [string, string][] = [];
  for (const [left, right] of places.pairs) {
    const files = [left, right].filter((k) => k.startsWith("file:"));
    // A tab is in one pair at most; a file not reopened ends its pair.
    if (left === right || paired.has(left) || paired.has(right)) continue;
    if (!files.every((k) => open.has(k))) continue;
    paired.add(left).add(right);
    if (files.length === 2) splits.push({ left, right });
    else if (waiting) pendingSplits.push([left, right]);
  }
  return {
    openFiles,
    diffBases: places.diffBases,
    collapsed: places.collapsed,
    splits,
    pendingSplits,
    // A file not reopened is no longer pinned; a chat stays pinned until it is resumed (29.2).
    pinnedTabs: places.pins.filter((k) => !k.startsWith("file:") || open.has(k)),
  };
}

/** Each host's places of the last run (28.27), by `hostKey`, until that host's data is made. */
const lastRun: Record<string, HostPlaces> = {};
/** Each host's first data, made once (`hostStart`). */
const starts = new Map<string, HostData>();
/** The launch restore ended (`endRestore`): a host made from now on has no waiting pairs. */
let launchOver = false;

/**
 * Starts the hosts from `hosts`, their places of the last run (28.27): at launch the saved ones,
 * and in the tests a run of their own. Returns this Mac's host data.
 */
export function startHosts(hosts: Record<string, HostPlaces> = savedHostPlaces()) {
  for (const key of Object.keys(lastRun)) delete lastRun[key];
  Object.assign(lastRun, hosts);
  starts.clear();
  launchOver = false;
  const local = restoredHost(lastRun[""]);
  // As `saveHosts` would save them now, so an unchanged launch writes nothing.
  const view = { ...initialState, ...local };
  hostPlacesSaved({ ...lastRun, "": placesOf(view) });
  return local;
}

/** A host's data before its service told anything: its places of the last run (28.27). */
export function hostStart(key: string): HostData {
  const kept = starts.get(key);
  if (kept) return kept;
  const data: HostData = { ...NO_HOST_DATA, ...restoredHost(lastRun[key], !launchOver) };
  starts.set(key, data);
  return data;
}

/** Forgets host `key`'s places of the last run: the host was removed (28.27). */
export function forgetHostPlaces(key: string): void {
  delete lastRun[key];
  starts.delete(key);
}

/**
 * `s` as `host` sees it: its service data, the shown host's or kept in `stash`, with the app's
 * own state (`host` set to it).
 */
export function hostView(s: HiveState, host: string | null): HiveState {
  if (host === s.host) return s;
  return { ...s, ...(s.stash[hostKey(host)] ?? hostStart(hostKey(host))), host };
}

/**
 * `change` made to `host`'s data only (26.18 review): the store's while it is shown, else the one
 * kept in `stash`, so a late failure never reaches the tabs of the host shown since.
 */
export function onHost(
  s: HiveState,
  host: string | null,
  change: (view: HiveState) => Partial<HiveState>,
): Partial<HiveState> {
  if (host === s.host) return change(s);
  // A host removed meanwhile is gone with its data: a late failure brings none of it back.
  if (host !== null && !(hostKey(host) in s.stash) && !(host in s.links)) return {};
  const view = hostView(s, host);
  const data: HostData = { ...hostData(view), ...hostPatch(change(view)) };
  return { stash: { ...s.stash, [hostKey(host)]: data } };
}

/** Every host the store knows (the local service first, then the remotes as they came). */
export function knownHosts(s: HiveState): (string | null)[] {
  const remotes = new Set([...Object.keys(s.links), ...Object.keys(s.stash).filter(Boolean)]);
  if (s.host !== null) remotes.add(s.host);
  return [null, ...remotes];
}

/**
 * The agents of every host in one state (26.18): the bell, F8, the Dock, the menu bar icon and
 * quitting count them all. Their keys never clash (`agentKey`); the shown host's tree orders
 * them, the others' follow.
 */
export function everyHost(s: HiveState): HiveState {
  const views = knownHosts(s).map((host) => hostView(s, host));
  const all = <K extends "agents" | "agentStates" | "agentTitles" | "agentUsage">(key: K) =>
    Object.assign({}, ...views.map((v) => v[key])) as HiveState[K];
  return {
    ...s,
    agents: all("agents"),
    agentStates: all("agentStates"),
    agentTitles: all("agentTitles"),
    agentUsage: all("agentUsage"),
  };
}

/** `agents` in the user's order (8.2): ordered ones first, the rest as they came (a stable sort). */
export function inAgentOrder(agents: Agent[], order: string[]): Agent[] {
  const rank = (a: Agent) => {
    const i = order.indexOf(a.id);
    return i < 0 ? order.length : i;
  };
  return [...agents].sort((a, b) => rank(a) - rank(b));
}

/**
 * Moves agent `id` next to agent `target` (after it when `after`), and remembers the order. Only
 * within one worktree: the service places an agent by its cwd, so another worktree refuses it.
 */
export function moveAgent(id: string, target: string, after: boolean): void {
  const s = useHive.getState();
  const agent = s.agents[id];
  if (!agent || id === target || s.agents[target]?.worktree !== agent.worktree) return;
  const siblings = inAgentOrder(
    Object.values(s.agents).filter((a) => a.worktree === agent.worktree),
    s.agentOrder,
  ).map((a) => a.id);
  const moved = moveNextTo(siblings, id, target, after);
  const agentOrder = [...moved, ...s.agentOrder.filter((o) => !moved.includes(o))].slice(
    0,
    ORDER_LIMIT,
  );
  useHive.setState({ agentOrder });
}

/** Moves agent `id` one place up (`-1`) or down (`1`) among its worktree's agents (Alt+↑/↓). */
export function stepAgent(id: string, step: -1 | 1): void {
  const s = useHive.getState();
  const agent = s.agents[id];
  if (!agent) return;
  const siblings = inAgentOrder(
    Object.values(s.agents).filter((a) => a.worktree === agent.worktree),
    s.agentOrder,
  );
  const target = siblings[siblings.findIndex((a) => a.id === id) + step];
  if (target) moveAgent(id, target.id, step > 0);
}

export const useHive = create<HiveState>()(() => ({
  ...initialState,
  ...savedWidths(),
  ...savedLayout(),
  unseenOnly: savedUnseenOnly(),
  fileOrder: savedFileOrder(),
  alertEvery: savedAlertEvery(),
  agentOrder: savedAgentOrder(),
  ...savedAgentPlaces(),
  tabOrder: savedTabOrder(),
  ...savedPlaces(),
  lastRunHistory: savedPlaces().tabHistory,
  restoring: true,
  spacePlaces: savedSpacePlaces(),
  ...startHosts(),
}));
useHive.subscribe(saveTabOrder);
useHive.subscribe(savePlaces);
useHive.subscribe(followPlaces);
useHive.subscribe(saveAgentOrder);
useHive.subscribe(saveAgentPlaces);
useHive.subscribe(saveLayout);
useHive.subscribe(saveUnseenOnly);
useHive.subscribe(saveFileOrder);
useHive.subscribe(saveAlertEvery);
useHive.subscribe(followSpacePlaces);
useHive.subscribe(saveHosts);
useHive.subscribe(followPairs);
useHive.subscribe(followPins);
useHive.subscribe(followQuietTabs);
useHive.subscribe(followRestore);
useHive.subscribe((s) => bringBack(s));
window.addEventListener("resize", () => bringBack());

/** What `followPlaces` reads: any other change leaves the places as they are. */
const PLACE_FIELDS = [
  "selection",
  "activeTab",
  "fileShown",
  "openFile",
  "tabs",
  "agents",
  "terminals",
  "projects",
  "host",
  "panelView",
  "panelViews",
  "tabHistory",
] as const satisfies readonly (keyof HiveState)[];

/** The `placeKey` of the worktree the right panel shows, null when none. */
const panelPlace = (s: HiveState): string | null => {
  const shown = panelWorktree(s);
  return shown ? placeKey(s, shown.worktree.id) : null;
};

/**
 * Keeps where each worktree was left (28.19), on every change of the store: the tab shown goes
 * last in its worktree's history; the right panel's view is remembered for the worktree it
 * shows, and coming to another worktree shows the view that one showed last (the view picked
 * with the move wins).
 */
export function followPlaces(s: HiveState, prev: HiveState): void {
  if (PLACE_FIELDS.every((field) => s[field] === prev[field])) return;
  const tabHistory = withShown(s);
  const change: Partial<HiveState> = tabHistory === s.tabHistory ? {} : { tabHistory };
  const place = panelPlace(s);
  const kept = place === null ? s.panelView : s.panelViews[place];
  const came = place !== panelPlace(prev) && s.panelView === prev.panelView;
  if (came && kept) {
    if (kept !== s.panelView) change.panelView = kept;
  } else if (place !== null && kept !== s.panelView) {
    change.panelViews = remembered(s.panelViews, place, s.panelView);
  }
  if (Object.keys(change).length > 0) useHive.setState(change);
}

/**
 * The spaces' places between runs (28.27, rows 1 and 2 of `docs/review/last-place.md`): once the
 * projects and the spaces are there, the launch selects the place the current space was left on
 * (nothing when it was left with none); from then on every space's place is saved, the current
 * one's as `leaveSpace` would keep it.
 */
export function followSpacePlaces(s: HiveState, prev: HiveState): void {
  if (!s.placesRestored) {
    if (s.projects === null || s.spaces === null || s.currentSpace === null) return;
    // Only the launch restore selects the place: after the user's move, nothing is.
    const kept = s.selection === null && s.restoring ? s.spacePlaces[spaceKey(s)] : null;
    // An agent not known yet: its project for now, the agent once it comes (while restoring).
    const unknown = !!kept && !owner(s.projects, kept.place) && !s.agents[kept.place];
    const awaited = unknown && s.restoring ? { placeAwaited: kept?.place ?? null } : {};
    autoSet({ placesRestored: true, ...awaited, ...(kept ? selected(s, spacePlace(s)) : {}) });
    return;
  }
  if (s.placeAwaited && s.agents !== prev.agents && s.agents[s.placeAwaited]) {
    if (useHive.getState().restoring) {
      autoSet({ ...selected(s, spacePlace(s)), placeAwaited: null });
    }
    return;
  }
  const fields = ["spacePlaces", "selection", "currentSpace", "host", "placesRestored"] as const;
  if (fields.every((field) => s[field] === prev[field])) return;
  // While its agent is awaited, the place saved stays the agent, not its project shown meanwhile.
  saveSpacePlaces(s.placeAwaited ? s.spacePlaces : (leaveSpace(s).spacePlaces ?? s.spacePlaces));
}

/** What `saveHosts` reads: any other change leaves the saved places as they are. */
const HOST_PLACE_FIELDS = [
  "openFiles",
  "splits",
  "pendingSplits",
  "diffBases",
  "changes",
  "collapsed",
  "pinnedTabs",
  "agents",
  "stash",
  "host",
] as const satisfies readonly (keyof HiveState)[];

/**
 * Host `view`'s places to keep (28.27): its open files, its pairs by their bar keys (a plain
 * terminal's channel is one run's, so its pair is not kept), and the pairs still waiting, its
 * diff bases but those the service could not use (a turn or a commit no longer there, which
 * falls back), and its trees.
 */
export function placesOf(view: HiveState): HostPlaces {
  const failed = (path: string, base: DiffBase) => {
    const answer = view.changes[path];
    return !!answer?.base_error && baseKey(answer.base) !== baseKey(base);
  };
  const pairs = view.splits.map((p): [string, string] => [
    paneKey(view, p.left),
    paneKey(view, p.right),
  ]);
  return {
    files: view.openFiles.map(({ worktree, path, preview, rendered, asText }) => ({
      worktree,
      path,
      preview,
      rendered,
      asText,
    })),
    pairs: [...pairs, ...view.pendingSplits],
    diffBases: Object.fromEntries(
      Object.entries(view.diffBases).filter(([path, base]) => !failed(path, base)),
    ),
    // A node as it is by default is not kept (28.27).
    collapsed: Object.fromEntries(
      Object.entries(view.collapsed).filter(([key, value]) => !byDefault(key, value)),
    ),
    // A plain terminal's channel is one run's (29.2).
    pins: view.pinnedTabs.filter((k) => !k.startsWith("tab:")),
  };
}

/**
 * Remembers each host's places (28.27) whenever one may have changed: the shown host's, those
 * kept in `stash`, and those of hosts not linked yet in this run, as the last run left them.
 */
export function saveHosts(s: HiveState, prev: HiveState): void {
  if (HOST_PLACE_FIELDS.every((field) => s[field] === prev[field])) return;
  const known = new Set(knownHosts(s).map(hostKey));
  const keys = new Set([...Object.keys(lastRun), ...known]);
  // A host not linked in this run keeps what the last run saved, untouched.
  const places = (key: string) =>
    known.has(key) ? placesOf(hostView(s, key === "" ? null : key)) : (lastRun[key] as HostPlaces);
  saveHostPlaces(Object.fromEntries([...keys].map((key) => [key, places(key)])));
}

/**
 * Makes the shown host's waiting pairs (28.27) once both their tabs are open: a chat resumed
 * and named by its session, a file still open. A pair whose file closed, or one of whose tabs
 * is in another pair or another worktree, is dropped.
 */
export function followPairs(s: HiveState, prev: HiveState): void {
  if (s.pendingSplits.length === 0) return;
  const fields = ["pendingSplits", "tabs", "agents", "openFiles", "splits", "host"] as const;
  if (fields.every((field) => s[field] === prev[field])) return;
  const items: BarItem[] = [...s.tabs.filter((t) => onShownHost(s, t)), ...s.openFiles];
  const find = (key: string) => items.find((t) => barKey(s, t) === key);
  const splits = [...s.splits];
  const pendingSplits = s.pendingSplits.filter(([left, right]) => {
    const [l, r] = [find(left), find(right)];
    const closed = [left, right].some((k) => k.startsWith("file:") && !find(k));
    if (closed) return false;
    if (!l || !r) return true;
    const ids = [paneIdOf(l), paneIdOf(r)];
    const free = ids.every((id) => !splits.some((p) => p.left === id || p.right === id));
    if (free && itemWorktree(s, l) === itemWorktree(s, r)) {
      splits.push({ left: ids[0] as PaneId, right: ids[1] as PaneId });
    }
    return false;
  });
  if (pendingSplits.length < s.pendingSplits.length) useHive.setState({ pendingSplits, splits });
}

/**
 * The tabs reopened for this run (28.27, row 3 of `docs/review/last-place.md`) come one by one,
 * a chat named by its session only once Hive knows it: as each comes, the tab the shown
 * worktree showed last in the last run takes over, if it is one of them and what shows is only
 * a stand-in (nothing, a reopened tab, or the last run's pick before this one came). A tab the
 * user went to stays.
 */
export function followQuietTabs(s: HiveState, prev: HiveState): void {
  if (s.quietTabs.length === 0 || (s.tabs === prev.tabs && s.agents === prev.agents)) return;
  // The user's own move ends the restore (`followRestore`, after this): nothing is picked then.
  if (!useHive.getState().restoring || userMoved(s, prev)) return;
  const place = tabsPlace(s);
  if (place === null) return;
  const now = lastShown(s, place, barItems(s), s.lastRunHistory);
  if (!now || !("id" in now) || !s.quietTabs.includes(now.id) || now.id === shownPane(s)) return;
  autoSet({ activeTab: now.id, fileShown: false, openView: null });
}

/** Whether a change the launch restore makes itself (`autoSet`) is being set. */
let auto = false;
/** The tab shown and the place selected after the restore's last own change. */
let autoShown: [PaneId | null, string | null] | null = null;

/** `change` set as the launch restore's own: it is no move of the user's (`userMoved`). */
function autoSet(change: Partial<HiveState> | ((s: HiveState) => Partial<HiveState>)): void {
  const was = auto;
  auto = true;
  try {
    useHive.setState(change);
  } finally {
    auto = was;
    const s = useHive.getState();
    autoShown = [shownPane(s), s.selection];
  }
}

/**
 * Whether the change from `prev` to `s` shows another tab or place, and the user made it: not
 * the restore's own (a listener of an outer change gets the state its own changes left).
 */
function userMoved(s: HiveState, prev: HiveState): boolean {
  if (auto) return false;
  const shown = [shownPane(s), s.selection] as const;
  if (shown[0] === shownPane(prev) && shown[1] === prev.selection) return false;
  return !autoShown || shown[0] !== autoShown[0] || shown[1] !== autoShown[1];
}

/** Whether the service's link, or a remote host's, dropped from `prev` to `s`. */
const linkDropped = (s: HiveState, prev: HiveState): boolean =>
  (prev.connection.status === "connected" && s.connection.status !== "connected") ||
  Object.entries(prev.links).some(
    ([host, link]) => link.state === "connected" && s.links[host]?.state !== "connected",
  );

/**
 * Ends the launch restore (28.27) at the user's first move, once every chat it resumes is
 * named, or when a link drops: from then on nothing reopened takes the focus by the last run's
 * history, and the last run's pairs still waiting are dropped (not saved again).
 */
export function followRestore(s: HiveState, prev: HiveState): void {
  if (!useHive.getState().restoring) return;
  // Bounded in any case: at most `RESTORE_LIMIT_MS` after the service's connection.
  const connected = s.connection.status === "connected";
  if (connected && prev.connection.status !== "connected" && restoreTimer === null) {
    restoreTimer = setTimeout(endRestore, RESTORE_LIMIT_MS);
  }
  const named = s.resuming?.every((id) => id in s.agents);
  // No chat resumed (the service sends none then): done once the kept terminals are reattached.
  const reattached = s.reattaching === 0 && s.resuming === null;
  if (named || reattached || userMoved(s, prev) || linkDropped(s, prev)) endRestore();
}

/** The longest the launch restore lasts after the service's connection (28.27). */
export const RESTORE_LIMIT_MS = 30_000;
/** The timer that ends the launch restore at `RESTORE_LIMIT_MS`, once started. */
let restoreTimer: ReturnType<typeof setTimeout> | null = null;

/** Ends the launch restore for good (`followRestore`). */
export function endRestore(): void {
  if (restoreTimer !== null) clearTimeout(restoreTimer);
  restoreTimer = null;
  if (!useHive.getState().restoring) return;
  launchOver = true;
  starts.clear();
  useHive.setState((s) => ({
    restoring: false,
    quietTabs: [],
    lastRunHistory: {},
    resuming: null,
    placeAwaited: null,
    reattaching: null,
    pendingSplits: [],
    stash: Object.fromEntries(
      Object.entries(s.stash).map(([host, data]) => [host, { ...data, pendingSplits: [] }]),
    ),
  }));
}

/** The launch resumes chats `ids` (`restore_sessions`): the restore lasts until they are named. */
export const resumeAtLaunch = (ids: string[]) =>
  useHive.setState((s) => (s.restoring ? { resuming: [...(s.resuming ?? []), ...ids] } : {}));

/** A kept terminal of the launch is being reattached (`terminal_kept`). */
export const reattachStarted = () =>
  useHive.setState((s) => (s.restoring ? { reattaching: (s.reattaching ?? 0) + 1 } : {}));

/** A kept terminal of the launch is reattached, or could not be. */
export const reattachDone = () =>
  useHive.setState((s) => (s.restoring && s.reattaching ? { reattaching: s.reattaching - 1 } : {}));

/** Chat `id` could not be resumed: the restore waits for it no more. */
export const resumeFailed = (id: string) =>
  useHive.setState((s) => (s.resuming ? { resuming: s.resuming.filter((r) => r !== id) } : {}));

/**
 * Sets a side's width (kept within its limits) and, unless `persist` is false (a drag in
 * progress, saved once on release by `saveWidths`), remembers them all.
 */
export function setWidth(side: Side, width: number, persist = true): void {
  useHive.setState({ [widthKey(side)]: clampWidth(side, width) });
  if (persist) saveWidths(useHive.getState());
}

/** The project that is `id` or holds the worktree `id`. */
export const owner = (projects: HiveState["projects"], id: string | null): Project | undefined =>
  Object.values(projects ?? {}).find((p) => p.id === id || p.worktrees.some((w) => w.id === id));

/** The worktree `id` of any project. */
export const findWorktree = (projects: HiveState["projects"], id: string | null) =>
  owner(projects, id)?.worktrees.find((w) => w.id === id);

/**
 * "Claude account: <name>" of terminal `id` (21.7), for its tooltips and menus: only with more
 * than one account in use (the spaces' accounts, 22.5), and once the service named it.
 */
export const accountLine = (s: HiveState, id: number | undefined): string | null => {
  const name = id === undefined ? null : s.terminals[id]?.account;
  const used = new Set((s.spaces ?? []).map((space) => spaceAccount(s, space)));
  return name && used.size > 1 ? `Claude account: ${name}` : null;
};

/** Whether `path` is `folder` or inside it. */
export const within = (path: string, folder: string) =>
  path === folder || path.startsWith(`${folder}/`);

export const openModal = (
  modal: Modal,
  modalProject: string | null = null,
  modalWorktree: string | null = null,
) =>
  useHive.setState({
    modal,
    modalProject,
    settingsSection: null,
    modalWorktree,
    addProjectError: null,
    projectCreated: null,
    newDir: null,
    spaceError: null,
    silencing: null,
    worktreeDialog: initialState.worktreeDialog,
    timeline: null,
    commandOutput: null,
  });
/** The timeline of the agent keyed `agent` (37.8), its newest turn first. */
export function openTimeline(agent: string): void {
  openModal("timeline");
  useHive.setState((s) => {
    const name = everyHost(s).agentTitles[agent] ?? "Claude";
    return { timeline: { agent, name, turn: null, sent: null, at: 0, ended: null } };
  });
}
/** The key of a note's target in a host's `notes` (36.12). */
export const noteKey = (target: NoteTarget): string =>
  target.kind === "session" ? `session:${target.id}` : `worktree:${target.path}`;
/** The user's note on `target` of `host` (36.12), if any. */
export const noteOn = (
  s: Pick<HiveState, "notes">,
  host: string | null,
  target: NoteTarget,
): string | undefined => s.notes[hostKey(host)]?.[noteKey(target)];
/** The dialog that writes the note on `target` of the shown host, named `name` (36.12). */
export function openNote(target: NoteTarget, name: string): void {
  useHive.setState((s) => ({ noteDialog: { target, host: s.host, name } }));
  openModal("note");
}
export const openMenu = (menu: WorktreeMenu | null) => useHive.setState({ menu });
export const openProjectMenu = (projectMenu: ProjectMenu | null) =>
  useHive.setState({ projectMenu });
export const openAgentMenu = (agentMenu: AgentMenuAt | null) => useHive.setState({ agentMenu });
export const openSessionMenu = (sessionMenu: SessionMenu | null) =>
  useHive.setState({ sessionMenu });
export const openFileMenu = (fileMenu: HiveState["fileMenu"]) => useHive.setState({ fileMenu });
/** The "New file" or "New folder" dialog for `target`, or "Rename file" for its `path`. */
export const openFileDialog = (target: FileTarget, kind: FileDialogKind = "file") =>
  useHive.setState({
    modal: "file-name",
    fileDialog: { ...target, kind, error: null },
  });
/** Asks `question` in the confirm dialog (`ConfirmDialog`). */
export const ask = (question: Question) =>
  useHive.setState((s) => ({ modal: "confirm", question: { ...question, host: s.host } }));
/** Keeps an alert in the inbox, the newest first. */
export const addToInbox = (item: Alerted) =>
  useHive.setState((s) => ({
    inbox: [{ ...item, id: (s.inbox[0]?.id ?? 0) + 1 }, ...s.inbox].slice(0, INBOX_LIMIT),
  }));
/**
 * Opening the inbox marks every alert read and the pending agents seen (8.5), but the ones the
 * user keeps pending: they count until their state changes (36.9).
 */
export const markInboxRead = () =>
  useHive.setState((s) => {
    const states = everyHost(s).agentStates;
    const seen = pendingAgents(s).flatMap((a): [string, AgentState][] => {
      const status = states[a.id];
      return status && !status.kept ? [[a.id, status.state]] : [];
    });
    return { inboxSeen: s.inbox[0]?.id ?? 0, pendingSeen: Object.fromEntries(seen) };
  });
/** At most this many toasts show; a new one drops the oldest (10.3). */
export const NOTICE_LIMIT = 3;
let lastNotice = 0;
/** `s`'s toasts with `notice` added as the newest (for `reduce`). */
export const withNotice = (
  s: Pick<HiveState, "notices">,
  kind: Notice["kind"],
  text: string,
  detail?: string,
) => ({
  notices: [...s.notices, { id: ++lastNotice, kind, text, ...(detail && { detail }) }].slice(
    -NOTICE_LIMIT,
  ),
});
/**
 * Shows `what` as a toast, then its `detail`, if any, set apart as a literal: an error ("Cannot
 * copy the path: denied") stays until dismissed, a confirmation ("Copied /w") fades.
 */
export const showNotice = (kind: Notice["kind"], what: string, detail?: string) => {
  const text = detail ? `${what}${kind === "error" ? ":" : ""} ${detail}` : what;
  useHive.setState((s) => withNotice(s, kind, text, detail));
};
/** A plugin grammar the app stopped (31.2b): which one (`stopKey`), and why, in words. */
export type GrammarStop = { key: string; plugin: string; file: string; message: string };
/** What a stop names: the grammar as it was sent, so a changed one is on again. */
export const stopKey = (grammar: PluginGrammar) => JSON.stringify(grammar);
/** Stops `grammar` (31.2b) with `message`: its files show plain text until it changes. */
export const stopGrammar = (grammar: PluginGrammar, message: string) =>
  useHive.setState((s) => {
    const key = stopKey(grammar);
    if (s.grammarStops.some((stop) => stop.key === key)) return {};
    const stop = { key, plugin: grammar.plugin, file: grammar.file, message };
    return { grammarStops: [...s.grammarStops, stop] };
  });
export const dismissNotice = (id: number) =>
  useHive.setState((s) => ({ notices: s.notices.filter((n) => n.id !== id) }));
/**
 * Shows why `action` failed as an error toast (9.21), after `what` ("Cannot open a terminal"),
 * so a failed request is never swallowed. Returns `action` with the failure handled.
 */
export const showFailure = <T>(action: Promise<T>, what = ""): Promise<T> => {
  action.catch((error: unknown) =>
    what ? showNotice("error", what, String(error)) : showNotice("error", String(error)),
  );
  return action;
};
export const clearAddProjectError = () => useHive.setState({ addProjectError: null });
/** Opens or closes the side panel's view, as the user asked: it is no longer put aside. */
export const setRightPanel = (rightPanel: RightPanel) =>
  useHive.setState({ rightPanel, panelAside: false });
/** Whether the side panel's view is on screen: open, and not put aside. */
export const panelOpen = (s: Pick<HiveState, "rightPanel" | "panelAside">) =>
  s.rightPanel === "files" && !s.panelAside;
/** The least width of the terminal area something can be read in (px), about 20 columns. */
export const LEAST_ROOM = 200;
/** Whether the terminal area has that beside the side panel's view, open or put aside. */
const hasRoom = (s: HiveState) =>
  window.innerWidth - (s.sidebarShown ? s.sidebarWidth : 0) - s.panelWidth >= LEAST_ROOM;
/**
 * The one place that puts the side panel's view aside (38.15): in a window with no room for the
 * terminal area beside it, what the user asks to show there would open unseen. Every way the user
 * shows a tab, a file or an agent adds this. Its icon in the rail opens the view again; more room
 * brings it back (`bringBack`). Not while a person is followed: the moves are theirs, and the
 * user's own click or key ends that first (`stopOnInput`).
 */
export const makeRoom = (s: HiveState): Partial<HiveState> =>
  panelOpen(s) && !s.following && !hasRoom(s) ? { panelAside: true } : {};
/** Shows the view put aside again once there is room: the window or a side changed. */
export function bringBack(s: HiveState = useHive.getState()): void {
  if (s.panelAside && hasRoom(s)) useHive.setState({ panelAside: false });
}
export const toggleSidebar = () => useHive.setState((s) => ({ sidebarShown: !s.sidebarShown }));
/** Has the Scripts tab of `pointAsked` point at an element of its page (38.14); null: it does. */
export const askToPoint = (pointAsked: string | null) => useHive.setState({ pointAsked });
/**
 * "Search in files" (39.14): the Files view, on its Contents search with the keyboard in the field
 * (`searchAsked`, which the view takes).
 */
export function searchFiles(): void {
  showPanelView("files");
  useHive.setState({ searchAsked: true });
}

export const setPanelView = (panelView: PanelView) =>
  useHive.setState({ panelView, panelViewOpened: panelView });
/** A rail's icon (26.12): shows `panelView`, opening the panel's view when it is closed. */
export const showPanelView = (panelView: PanelView) =>
  useHive.setState({
    panelView,
    panelViewOpened: panelView,
    rightPanel: "files",
    panelAside: false,
  });
/**
 * Opens a file in its own tab (8.21), the preview tab (11.1), and shows it, as editable text
 * when `editing`; a file already open shows its tab as it was left. The file shown before keeps
 * its state in its tab. Null closes the open file's tab, without asking (`closeFile` asks).
 */
export const setOpenFile = (openFile: OpenFile | null, editing = false, line?: number) => {
  // The user's move, even to the file already shown: the launch restore ends (28.27).
  endRestore();
  useHive.setState((s) =>
    openFile
      ? { ...opened(s, openFile, editing, line), ...makeRoom(s) }
      : s.openFile
        ? dropFile(s, s.openFile)
        : {},
  );
};

/** Keeps file `f`'s view (its selection and scroll) in its tab, for when it shows again. */
export const saveFileView = (f: OpenFile, view: unknown) =>
  useHive.setState((s) => ({
    openFiles: s.openFiles.map((t) => (isFor(t, f) ? { ...t, view } : t)),
  }));

/** Keeps the rendered view's scroll in the file's tab (21.3). */
export const saveRenderedScroll = (f: OpenFile, renderedScroll: number) =>
  useHive.setState((s) => ({
    openFiles: s.openFiles.map((t) => (isFor(t, f) ? { ...t, renderedScroll } : t)),
  }));

/**
 * A view of `f` is left (21.3) at line `top`: when that is because the open file switched to
 * the other view (`rendered` now), that view starts at `top`.
 */
export const leaveView = (f: OpenFile, rendered: boolean, top: number) =>
  useHive.setState((s) => ({
    openFiles: s.openFiles.map((t) =>
      isFor(t, f) && s.openFile && isFor(s.openFile, f) && !!t.rendered === rendered
        ? { ...t, place: top }
        : t,
    ),
  }));

/** The line `f` was asked to show at its top (`FileTab.place`), now taken: undefined if none. */
export function takePlace(f: OpenFile): number | undefined {
  const place = useHive.getState().openFiles.find((t) => isFor(t, f))?.place;
  if (place !== undefined)
    useHive.setState((s) => ({
      openFiles: s.openFiles.map((t) => (isFor(t, f) ? { ...t, place: undefined } : t)),
    }));
  return place;
}

/** A Markdown file (11.2): by its name, as the eye button and Ctrl+Shift+V offer it. */
export const isMarkdown = (path: string) => path.toLowerCase().endsWith(".md");

/** An SVG (38.22): by its name too, so its preview stays while its text is not a valid one. */
export const isSvg = (path: string) => path.toLowerCase().endsWith(".svg");

/** The open file is an SVG with no text to draw: it shows its image from the disk, or why not. */
const svgWithoutText = (s: HiveState) =>
  !!s.openFile &&
  isSvg(s.openFile.path) &&
  !s.edit &&
  !!s.file &&
  isFor(s.file, s.openFile) &&
  !hasText(s.file);

/** What the preview button (the eye, `toggle-markdown`) shows the open file as; null: no button. */
export const previewOf = (s: HiveState): "markdown" | "svg" | null => {
  if (!s.openFile) return null;
  if (isMarkdown(s.openFile.path)) return "markdown";
  return isSvg(s.openFile.path) && !svgWithoutText(s) ? "svg" : null;
};

/** The open file shows rendered (11.2), or as its image (38.22). */
export const renderedShown = (s: HiveState) =>
  !!s.openFile &&
  !!s.openFiles.find((t) => s.openFile && isFor(t, s.openFile))?.rendered &&
  !svgWithoutText(s);

/** Shows the open file rendered or as text again (11.2), in its tab. */
export const setRendered = (rendered: boolean) =>
  useHive.setState((s) => ({
    openFiles: s.openFiles.map((t) =>
      s.openFile && isFor(t, s.openFile) ? { ...t, rendered } : t,
    ),
  }));

/** The open file's diff is "Since I saw it" (37.12); its text being edited keeps the base's. */
export const sinceSeenShown = (s: HiveState) => !!s.openFile && sinceSeenOf(s, s.openFile);

/** Compares the open file with its text when it was marked seen, or with the base again (37.12). */
export const setSinceSeen = (sinceSeen: boolean) =>
  useHive.setState((s) => ({
    openFiles: s.openFiles.map((t) =>
      s.openFile && isFor(t, s.openFile) ? { ...t, sinceSeen } : t,
    ),
    movedSaid: null,
  }));

/** `files` with "Since I saw it" left in those `leaves` says; `files` itself when none is in it. */
export const leaveSinceSeen = (files: FileTab[], leaves: (f: FileTab) => boolean): FileTab[] =>
  files.some((f) => f.sinceSeen && leaves(f))
    ? files.map((f) => (f.sinceSeen && leaves(f) ? { ...f, sinceSeen: false } : f))
    : files;

/** Whether file `f`'s diff is shown "Since I saw it" (37.12), in whichever pane it is. */
export const sinceSeenOf = (s: HiveState, f: OpenFile): boolean => {
  const tab = s.openFiles.find((t) => isFor(t, f));
  const editing = s.openFile && isFor(f, s.openFile) ? s.editing : tab?.editing;
  return !editing && !!tab?.sinceSeen;
};

/** A table's buffer asked of the service (25.4): after `edit`, or with none as it is. */
export type TableAsk = OpenFile & { edit: TableEdit | null };

/**
 * A table file (23.6), by its name: the service reads it as a table (`hive::table`): CSV and
 * TSV, and the workbooks of 23.7.
 */
export const isTable = (path: string) => /\.(csv|tsv|xlsx|xls|ods)$/i.test(path);

/** A workbook (23.7): binary, so it has no text to show and always shows as its table. */
export const isWorkbook = (path: string) => /\.(xlsx|xls|ods)$/i.test(path);

/** The open file is a table file shown as its table (23.6), as it opens; a workbook always. */
export const tableShown = (s: HiveState) =>
  !!s.openFile &&
  isTable(s.openFile.path) &&
  (isWorkbook(s.openFile.path) ||
    !s.openFiles.find((t) => s.openFile && isFor(t, s.openFile))?.asText);

/** Shows the open table file as its table or as text (23.6), in its tab. */
export const setTableShown = (shown: boolean) =>
  useHive.setState((s) => ({
    openFiles: s.openFiles.map((t) =>
      s.openFile && isFor(t, s.openFile) ? { ...t, asText: !shown } : t,
    ),
  }));

/** The table of a file's buffer as it is asked of the service (25.4), once. */
export const askBufferTable = (f: OpenFile) =>
  useHive.setState((s) =>
    s.tableAsks.some((a) => isFor(a, f) && !a.edit)
      ? {}
      : { tableAsks: [...s.tableAsks, { worktree: f.worktree, path: f.path, edit: null }] },
  );

/**
 * Drops what is asked of `f`'s table, which nothing will answer, and a save waiting on it: it
 * would write the text without them. `error` says why, under the header, until the next save.
 * They are `host`'s (the host shown when not given).
 */
export const dropTableAsks = (f: OpenFile, error?: string, host?: string | null) =>
  useHive.setState((state) =>
    onHost(state, host === undefined ? state.host : host, (s) => ({
      tableAsks: s.tableAsks.filter((a) => !isFor(a, f)),
      tableSentFrom: s.tableAsks[0] && isFor(s.tableAsks[0], f) ? null : s.tableSentFrom,
      saveAfterAsks: s.saveAfterAsks && isFor(s.saveAfterAsks, f) ? null : s.saveAfterAsks,
      ...(error ? patchEdits(s, f, (b) => ({ ...b, error })) : {}),
    })),
  );

/** Nothing more will answer: the connection is gone. */
export const clearTableAsks = () =>
  useHive.setState({ tableAsks: [], tableSentFrom: null, saveAfterAsks: null });

/** The first of `tableAsks` goes to the service with the text `from`. */
export const setTableSentFrom = (tableSentFrom: Text) => useHive.setState({ tableSentFrom });

/** File `f`'s save waits for its table's edits (`tableAsks`), or none does. */
export const setSaveAfterAsks = (saveAfterAsks: OpenFile | null) =>
  useHive.setState({ saveAfterAsks });

/**
 * An edit of the open file's table (25.4), starting its buffer on the first one: the buffer
 * takes the new text from the answer, and saves as any edit.
 */
export const editOpenTable = (edit: TableEdit) =>
  useHive.setState((s) => {
    // A buffer there is newer than the last answer: a save may not have been answered by one yet.
    const buffer = s.edit ?? editFor({ ...s, editing: true }, s.file);
    if (!s.openFile || !buffer) return {};
    const ask = { worktree: s.openFile.worktree, path: s.openFile.path, edit };
    return { editing: true, edit: buffer, tableAsks: [...s.tableAsks, ask] };
  });

/** Ctrl+Shift+V (11.2): only while the shown tab has the preview button (Markdown, an SVG). */
export const markdownShown = (s: HiveState) => s.fileShown && previewOf(s) !== null;

/** The line asked for was shown. */
export const clearGotoLine = () => useHive.setState({ gotoLine: null });
/** Shows the open file as editable text (its buffer starts from the last answer) or not. */
export const setEditing = (editing: boolean) =>
  useHive.setState((s) => ({ editing, edit: editing ? editFor({ ...s, editing }, s.file) : null }));
/** Sets the open file's edit buffer; with unsaved edits, its tab is kept (11.1). */
export const setEdit = (edit: EditBuffer | null) =>
  useHive.setState((s) => ({
    edit,
    openFiles: edit && isDirty(edit) ? kept(s.openFiles, edit) : s.openFiles,
  }));
/** Pins tab `item`, or unpins it when it is pinned (29.2). */
export const togglePin = (item: BarItem) => useHive.setState((s) => withPin(s, item));

/** Keeps every key of a pinned terminal pinned (29.2, `pinsFollowed`) as its sessions come and go. */
export function followPins(s: HiveState, prev: HiveState): void {
  const fields = ["tabs", "agents", "pinnedTabs", "host"] as const;
  if (fields.every((field) => s[field] === prev[field])) return;
  const pinnedTabs = pinsFollowed(s);
  if (pinnedTabs !== s.pinnedTabs) useHive.setState({ pinnedTabs });
}

/**
 * Whether the user's close of tab `item` (⌘W, the palette, its menu) is refused because it is
 * pinned (29.2): a toast then says how to close it.
 */
export function closeRefused(item: BarItem): boolean {
  const s = useHive.getState();
  if (!isPinned(s, item)) return false;
  showNotice("info", `${itemLabel(s, item)} is pinned. Unpin it to close it.`);
  return true;
}

/** Keeps file `f`'s tab: it stops being the preview tab (11.1, a double click). */
export const keepFile = (f: OpenFile) =>
  useHive.setState((s) => ({ openFiles: kept(s.openFiles, f) }));
export const setEditorNotice = (editorNotice: string | null) => useHive.setState({ editorNotice });
export const setSelectedLines = (selectedLines: Lines | null) =>
  useHive.setState({ selectedLines });
/** What tells the selection in the view of file `f`: only the open file's counts (25.1). */
export const selectIn = (f: OpenFile) => (lines: Lines | null) => {
  const { openFile } = useHive.getState();
  if (!openFile || isFor(openFile, f)) setSelectedLines(lines);
};
/**
 * Selects a project, worktree or agent. The tab bar then shows that place's tabs: the shown
 * tab stays when it is one of them, else the one that place showed last (28.19), else the last
 * terminal of them is shown (none when it has none), and the open file stays shown only when
 * it belongs there.
 */
export const select = (selection: string | null) => {
  endRestore();
  useHive.setState((s) => selected(s, selection));
};

/** `select`'s change of state. */
export function selected(s: HiveState, selection: string | null): Partial<HiveState> {
  const next = { ...s, selection };
  const tabs = visibleTabs(next);
  // Coming to a place whose bar lacks the tab shown: the tab it showed last (28.19), in its pair.
  const items = barItems(next);
  const place = tabsPlace(next);
  const pane = shownPane(s);
  const back =
    place && !items.some((t) => paneIdOf(t) === pane) ? lastShown(next, place, items) : undefined;
  if (back) return { selection, fileShown: false, openView: null, ...shownInstead(next, back) };
  const keep = tabs.some((t) => t.id === s.activeTab);
  const shown = {
    selection,
    activeTab: keep ? s.activeTab : (tabs.at(-1)?.id ?? null),
    fileShown: s.fileShown && fileVisible(next),
  };
  if (shown.fileShown || tabs.length > 0) return shown;
  // A place with files but no terminal shows its last file.
  return { ...shown, ...shownInstead(next, barItems(next).at(-1)) };
}
export const setFocused = (focused: boolean) => useHive.setState({ focused });
export const setSystemAppearance = (systemAppearance: "dark" | "light") =>
  useHive.setState({ systemAppearance });
export const setVisible = (visible: boolean) => useHive.setState({ visible });
export const toggleCollapsed = (id: string) =>
  useHive.setState((s) => ({ collapsed: withCollapsed(s.collapsed, { [id]: !s.collapsed[id] }) }));

/**
 * Whether tree node `key` is `value` by default: a folder collapsed, and a group of the Diff with
 * nothing to read (37.14), anything else open.
 */
// A declaration, not a const: the launch reads it (`startHosts`) before this line runs.
function byDefault(key: string, value: boolean): boolean {
  return value === (key.startsWith("files:") || key.startsWith("changes:") || startsFolded(key));
}

/**
 * `collapsed` with `changes` (28.27): each node changed moves last, so the least recently
 * changed are the first a cap forgets.
 */
export function withCollapsed(
  collapsed: HiveState["collapsed"],
  changes: HiveState["collapsed"],
): HiveState["collapsed"] {
  const rest = Object.entries(collapsed).filter(([key]) => !(key in changes));
  return Object.fromEntries([...rest, ...Object.entries(changes)]);
}

/**
 * A terminal just opened in `cwd`: its tab is shown and its worktree selected. One reopened for
 * this run (`focus` false, 28.27: reattached, or a chat resumed) takes no focus: it shows only
 * when its place shows nothing, and the worktree's history picks (`followQuietTabs`).
 */
export const addTab = (id: number, cwd: string, host?: string, focus = true) =>
  (focus ? useHive.setState : autoSet)((s) => {
    const tab: Tab = host === undefined ? { id, cwd } : { id, cwd, host };
    const added = { tabs: [...s.tabs, tab], tabOrder: withKey(s.tabOrder, `tab:${id}`) };
    // Picked by the last run's history only while the launch restore is on.
    const quiet = !focus && s.restoring ? { quietTabs: [...s.quietTabs, id] } : {};
    // Another host's (a remote's kept terminal, 26.18) waits under its worktree there.
    if ((host ?? null) !== s.host) return { ...added, ...quiet };
    if (focus)
      return {
        ...added,
        ...makeRoom(s),
        activeTab: id,
        fileShown: false,
        openView: null,
        selection: tabWorktree(s, tab),
      };
    const next = { ...s, ...added };
    const items = barItems(next);
    const pane = shownPane(next);
    const blank = !items.some((t) => paneIdOf(t) === pane);
    const shown = blank && items.some((t) => "id" in t && t.id === id);
    return {
      ...added,
      ...quiet,
      ...(shown ? { activeTab: id, fileShown: false, openView: null } : {}),
    };
  });
/** Shows `tab`, and its host's spaces when it runs on another host (26.18). */
export const activateTab = (tab: Tab) => {
  // The user's move, even to the tab already shown: the launch restore ends (28.27).
  endRestore();
  useHive.setState((s) => {
    const shown = switchedHost(s, tab.host ?? null);
    const selection = tabWorktree({ ...s, ...shown }, tab);
    const area = { activeTab: tab.id, fileShown: false, openView: null, selection };
    return { ...shown, ...makeRoom(s), ...area };
  });
};

/**
 * Shows `host`'s spaces (26.18): the shown host's service data goes to `stash` and `host`'s
 * comes out of it; its current space shows the place last selected there (11.5). Nothing
 * changes for the host shown.
 */
export function switchedHost(s: HiveState, host: string | null): Partial<HiveState> {
  if (host === s.host) return {};
  const left = leaveSpace(s);
  const all = { ...s.stash, [hostKey(s.host)]: hostData(s) };
  const { [hostKey(host)]: data = hostStart(hostKey(host)), ...stash } = all;
  // A dialog, a question or a menu asked on the host left would act on the one shown now: they
  // close (26.18 review).
  const closed = {
    modal: null,
    question: null,
    menu: null,
    projectMenu: null,
    agentMenu: null,
    sessionMenu: null,
  };
  const shown = { ...left, ...data, host, stash, ...closed };
  return { ...shown, ...selected({ ...s, ...shown }, spacePlace({ ...s, ...shown })) };
}

/**
 * The shown space is a remote host's (26.18): its paths are not on this Mac, so nothing opens
 * or reveals one, and no dev server of it is previewed.
 */
export const onRemote = (s: Pick<HiveState, "host">): boolean => s.host !== null;

/**
 * Who the user is on the shown host (29.13c): its owner, but on a joined Hive the role its
 * service named in `welcome.you`, and a Viewer's until it did (the least, while the link is not
 * up). The service refuses whatever the role may not do; this only hides it.
 */
export function shownRole(s: Pick<HiveState, "host" | "links">): "owner" | ShareRole {
  const link = s.host === null ? undefined : s.links[s.host];
  if (!link?.owner) return "owner";
  return (link.state === "connected" && link.you?.role) || "viewer";
}

/** A role as the UI names it. */
export const ROLE_NAME: Record<ShareRole, string> = {
  viewer: "Viewer",
  collaborator: "Collaborator",
};

/**
 * Whether the shown host lets the user change things (spike §3's role table, rows 3 to 6):
 * type in and open terminals and chats, save, create, rename, move and delete files, make,
 * rename and remove worktrees, run scripts, commit. Not a Viewer.
 */
export const mayChange = (s: Pick<HiveState, "host" | "links">): boolean =>
  shownRole(s) !== "viewer";

/**
 * Whether the shown host is the user's own (spike §3, rows 7 and 8): push, pull requests, runs
 * and workflows, its spaces and projects, deleting and moving sessions. A teammate never.
 */
export const mayOwn = (s: Pick<HiveState, "host" | "links">): boolean => shownRole(s) === "owner";

/** Shows `host`'s spaces (26.18). */
export const showHost = (host: string | null) => useHive.setState((s) => switchedHost(s, host));

/**
 * Whether `host`'s link is down (26.18): a remote's terminal then takes no input and shows
 * "Reconnecting to <host>…". Never for the local service's (`undefined`).
 */
export const linkDown = (s: Pick<HiveState, "links">, host: string | null | undefined) =>
  !!host && s.links[host]?.state !== "connected";

/**
 * Removes the tab; when it was shown, the other pane of its split is, else the tab of its
 * worktree shown most recently (28.19), else its right neighbour in the bar (the left one when
 * it was last), which may be a file. Closing either pane ends its pair only.
 */
export const removeTab = (id: number) =>
  useHive.setState((s) => {
    const shown = visibleTabs(s);
    const i = shown.findIndex((t) => t.id === id);
    const rest = shown.filter((t) => t.id !== id);
    const tab = s.tabs.find((t) => t.id === id);
    const recent = <T extends BarItem>(list: T[]) =>
      tab ? lastShown(s, tabWorktree(s, tab), list) : undefined;
    const split = splitOf(s, id);
    const other = split && (split.left === id ? split.right : split.left);
    const terminal = typeof other === "number" ? other : null;
    const next = terminal ?? (recent(rest) ?? rest[Math.min(i, rest.length - 1)])?.id ?? null;
    const items = barItems(s);
    const at = items.findIndex((t) => "id" in t && t.id === id);
    const others = items.filter((_, j) => j !== at);
    const beside = recent(others) ?? others[Math.min(at, items.length - 2)];
    const gone = [barKey(s, { id, cwd: "" }), `tab:${id}`];
    const { [id]: _, ...scriptRuns } = s.scriptRuns;
    const removed = {
      scriptRuns,
      tabs: s.tabs.filter((t) => t.id !== id),
      tabOrder: s.tabOrder.filter((k) => !gone.includes(k)),
      pinnedTabs: s.pinnedTabs.filter((k) => !gone.includes(k)),
      activeTab: s.activeTab === id ? next : s.activeTab,
      splits: s.splits.filter((p) => p !== split),
    };
    // What takes over from the terminal shown: the other pane of its pair, else the tab shown
    // before it, else the tab beside it.
    const instead = other === null ? beside : items.find((t) => paneIdOf(t) === other);
    return s.activeTab === id && terminalShown(s) && instead
      ? { ...removed, ...shownInstead({ ...s, ...removed }, instead) }
      : removed;
  });

/**
 * Makes `left` and `right` a pair, shown side by side with `focus` focused: each leaves the pair
 * it was in, and the right tab moves next to the left one in the bar (20.5). Any two tabs of a
 * worktree (25.1), as `paneIdOf` names them; a preview tab is kept (11.1), so opening another file
 * does not replace a pane.
 */
export const setSplit = (split: Split, focus = split.right) =>
  useHive.setState((s) => {
    if (split.left === split.right) return {};
    const ids = [split.left, split.right];
    const rest = s.splits.filter((p) => !ids.includes(p.left) && !ids.includes(p.right));
    const splits = [...rest, split];
    const keys = barItems(s).map((item) => barKey(s, item));
    const tabOrder = inPlaces(s, keys, paired({ ...s, splits }, keys));
    const openFiles = s.openFiles.map((f) =>
      ids.includes(fileKey(f)) ? { ...f, preview: false } : f,
    );
    const pair = { splits, tabOrder, openFiles };
    const file = paneFile({ ...s, ...pair }, focus);
    if (file) return { ...pair, ...opened({ ...s, ...pair }, file, false) };
    return typeof focus === "number"
      ? { ...pair, activeTab: focus, fileShown: false, openView: null }
      : pair;
  });

/** Ends the pair tab `id` is in; the other tab stays, alone. */
export const unsplit = (id: PaneId) =>
  useHive.setState((s) => ({ splits: s.splits.filter((p) => p.left !== id && p.right !== id) }));

/** Swaps the panes of tab `id`'s pair; its focused pane stays focused (else `id` is). */
export function swapSides(id: PaneId): void {
  const s = useHive.getState();
  const split = splitOf(s, id);
  if (!split) return;
  const focus = split === shownSplit(s) ? (shownPane(s) as PaneId) : id;
  setSplit({ left: split.right, right: split.left }, focus);
}

/**
 * Puts tab `by` in tab `id`'s pane, focused: `id` stays in the bar alone, `by` leaves its own
 * pair; `by` already the other pane swaps the sides (20.5).
 */
export function replacePane(id: PaneId, by: PaneId): void {
  const split = splitOf(useHive.getState(), id);
  if (!split || by === id) return;
  if (by === split.left || by === split.right) swapSides(id);
  else
    setSplit(
      split.left === id ? { left: by, right: split.right } : { left: split.left, right: by },
      by,
    );
}

/**
 * Bar tab `key` dropped on the panes shown, on its `side` (20.5, 25.1): onto a pane it takes that
 * pane; onto a tab alone it makes a pair with it, on that side. Other worktrees' tabs do nothing.
 */
export function dropOnPane(key: string, side: "left" | "right"): void {
  const s = useHive.getState();
  const pane = droppable(s, key);
  if (pane === null) return;
  const split = shownSplit(s);
  const shown = shownPane(s) as PaneId;
  if (split) replacePane(split[side], pane);
  else if (pane !== shown)
    setSplit(side === "left" ? { left: pane, right: shown } : { left: shown, right: pane }, pane);
}

/** Opens the search bar over the terminal shown (its active tab), when one is. */
export const openTerminalSearch = () =>
  useHive.setState((s) => (terminalShown(s) ? { terminalSearch: s.activeTab } : {}));

/** Closes the terminal search bar. */
export const closeTerminalSearch = () => useHive.setState({ terminalSearch: null });

/** Whether a terminal is shown: an active tab, and no file's tab over it. */
export const terminalShown = (s: HiveState) =>
  s.activeTab !== null && !s.fileShown && !shownOver(s);

/** A click in a shown pane focuses it: it becomes the active tab, the one "in view". */
export const focusPane = (id: number) =>
  useHive.setState((s) => {
    const split = shownSplit(s);
    return split && (split.left === id || split.right === id)
      ? { activeTab: id, fileShown: false, openView: null }
      : {};
  });

/**
 * A click or the keyboard's focus in the pane of file `f` (25.1) focuses it: it becomes the open
 * file, so the store's edit buffer, Save and the keys act on it.
 */
export const focusFilePane = (f: OpenFile) =>
  useHive.setState((s) =>
    s.fileShown && s.openFile && isFor(f, s.openFile)
      ? {}
      : { ...opened(s, f, false), selectedLines: null },
  );

/**
 * Moves the bar's tab `id` next to its tab `target` (after it when `after`), both `barKey`s:
 * the bar's keys take the places they held in `tabOrder`, in the new order.
 */
export function moveTab(id: string, target: string, after: boolean): void {
  useHive.setState((s) => {
    const keys = barItems(s).map((item) => barKey(s, item));
    const moved = moveNextTo(keys, id, target, after);
    if (moved === keys) return {};
    return { tabOrder: inPlaces(s, keys, paired(s, moved, id)) };
  });
}

/** `tabOrder` with the bar's `keys` taking the places they held, in `moved`'s order. */
export function inPlaces(s: HiveState, keys: string[], moved: string[]): string[] {
  const order = keys.reduce(withKey, s.tabOrder);
  const slots = order.flatMap((k, i) => (keys.includes(k) ? [i] : []));
  const tabOrder = [...order];
  slots.forEach((slot, i) => {
    tabOrder[slot] = moved[i] as string;
  });
  return tabOrder;
}

/**
 * The bar's `keys` with each pair's tabs side by side, left first (20.5): the right tab follows
 * the left one, except when it is the one `dragged`, which the left one then follows.
 */
function paired(s: HiveState, keys: string[], dragged?: string): string[] {
  return s.splits.reduce((list, { left, right }) => {
    const [l, r] = [paneKey(s, left), paneKey(s, right)];
    return r === dragged ? moveNextTo(list, l, r, false) : moveNextTo(list, r, l, true);
  }, keys);
}

/**
 * The selected project or worktree id (a path). A selected agent (F8) stands for the worktree
 * the service placed it in, null when none.
 */
export function selectedPlace(s: HiveState): string | null {
  const agent = s.agents[s.selection ?? ""];
  return agent ? agent.worktree : s.selection;
}

/**
 * The worktree the files panel shows: the selected worktree (a selected project is its main
 * worktree, which shares its id) or the selected agent's; else the shown terminal's.
 */
export function panelWorktree(s: HiveState): { project: Project; worktree: Worktree } | null {
  // A group's folder is no repository (14.1): it has no files or changes panel. A folder
  // project's folder (23.1) has a files panel (`panelViews`).
  const repos = Object.values(s.projects ?? {}).filter((p) => !p.group || p.folder);
  const all = repos.flatMap((project) =>
    project.worktrees.map((worktree) => ({ project, worktree })),
  );
  const find = (id: string | null | undefined) => all.find((e) => e.worktree.id === id);
  const tab = s.tabs.find((t) => t.id === s.activeTab);
  return find(selectedPlace(s)) ?? find(tab && tabWorktree(s, tab)) ?? null;
}

/**
 * The base the worktree at `path` is compared with: the one picked, else the merge-base with the
 * main branch in a Claude worktree and HEAD anywhere else (9.11).
 */
export function diffBase(s: HiveState, path: string): DiffBase {
  const worktrees = Object.values(s.projects ?? {}).flatMap((p) => p.worktrees);
  const claude = worktrees.find((w) => w.path === path)?.claude;
  return s.diffBases[path] ?? (claude ? "branch" : "head");
}

/**
 * A base as one string, for comparing and as a key: "head", "branch", "turn:<session>",
 * "turn:<session>:<n>", "commit:<id>".
 */
export function baseKey(base: DiffBase): string {
  if (typeof base === "string") return base;
  if ("past_turn" in base) return `turn:${base.past_turn.session}:${base.past_turn.n}`;
  return "turn" in base ? `turn:${base.turn.session}` : `commit:${base.commit.id}`;
}

/** Picks the base the worktree at `path` is compared with, its files' diffs included (37.12). */
export function setDiffBase(path: string, base: DiffBase): void {
  // Moved last: the least recently picked are the first a cap forgets (28.27).
  useHive.setState((s) => {
    const { [path]: _, ...rest } = s.diffBases;
    const openFiles = leaveSinceSeen(s.openFiles, (f) => f.worktree === path);
    return { diffBases: { ...rest, [path]: base }, openFiles };
  });
}

/** The project a space lists for the project `id`: its group (14.1), else itself. */
const listedAs = (s: HiveState, project: string | null): string =>
  s.projects?.[project ?? ""]?.parent ?? project ?? "";

/** The space holding the project `id` (a group's repository is in its group's). */
export const spaceOf = (s: HiveState, project: string | null): Space | undefined =>
  s.spaces?.find((space) => space.projects.includes(listedAs(s, project)));

/** The current space. */
export const currentSpace = (s: HiveState): Space | undefined =>
  s.spaces?.find((space) => space.id === s.currentSpace);

/** The Claude accounts of a host (12.2): the default one's name, and the others. */
export type HostAccounts = {
  default_name: string;
  accounts: { name: string; config_dir: string }[];
};

/** A remote's `HostAccounts`, by the `hostClaude` answer they were made of. */
const remoteAccounts = new WeakMap<object, HostAccounts>();

/**
 * The Claude accounts of the shown host (27.11): this Mac's settings', or a remote's own as its
 * service last told them (`hostClaude`), null until it did. A remote's never are this Mac's
 * (#45: each host keeps its own).
 */
export const hostAccounts = (s: HiveState): HostAccounts | null => {
  if (s.host === null) return s.settings.claude;
  if (s.hostClaude === null) return null;
  // One object per answer, so a selector of it stays the same until the next one.
  const kept = remoteAccounts.get(s.hostClaude);
  if (kept) return kept;
  const [first, ...rest] = s.hostClaude.logins;
  const accounts = rest.flatMap((l) =>
    l.config_dir === null ? [] : [{ name: l.name, config_dir: l.config_dir }],
  );
  const known = { default_name: first?.name ?? DEFAULT_SETTINGS.claude.default_name, accounts };
  remoteAccounts.set(s.hostClaude, known);
  return known;
};

/**
 * The Claude account of `space` (22.5) on the shown host: its folder, or null for the default
 * account (also for a folder no account has, as the service takes it); a remote's, until it
 * told its accounts, as saved.
 */
export const spaceAccount = (s: HiveState, space: Space | undefined): string | null => {
  const dir = space?.env.claude_account ?? null;
  const known = hostAccounts(s);
  if (known === null) return dir;
  return known.accounts.some((a) => a.config_dir === dir) ? dir : null;
};

/**
 * The current space's account on its remote host (27.11), as that host told it: its login, or
 * "no-claude" when the host has no `claude`; null for this Mac, and until the host told.
 */
export const remoteAccount = (s: HiveState): ClaudeLogin | "no-claude" | null => {
  if (s.host === null || s.hostClaude === null) return null;
  if (!s.hostClaude.claude) return "no-claude";
  const dir = spaceAccount(s, currentSpace(s));
  const { logins } = s.hostClaude;
  return logins.find((l) => l.config_dir === dir) ?? logins[0] ?? null;
};

/** A space's remembered place (11.5): a project, worktree or agent id, and its project. */
export type SpacePlace = { place: string; project: string | null };

/** The project of place `id`: a project, a worktree or an agent. */
export const placeProject = (s: HiveState, id: string | null): string | null =>
  s.agents[id ?? ""]?.project ?? owner(s.projects, id)?.id ?? null;

/** Whether place `id` is in the current space. */
export const inCurrentSpace = (s: HiveState, id: string | null): boolean =>
  !!currentSpace(s)?.projects.includes(listedAs(s, placeProject(s, id)));

/** Remembers the selection as the current space's place, as the user leaves that space. */
export function leaveSpace(s: HiveState): Partial<HiveState> {
  if (s.currentSpace === null) return {};
  const place =
    s.selection === null ? null : { place: s.selection, project: placeProject(s, s.selection) };
  // Moved last: the least recently left are the first a cap forgets (28.27).
  return { spacePlaces: remembered(s.spacePlaces, spaceKey(s), place) };
}

/**
 * The current space's key in `spacePlaces`: its id, qualified by its host for a remote's (two
 * hosts may each have a "default", 26.18).
 */
export const spaceKey = (s: HiveState): string =>
  s.host === null ? (s.currentSpace ?? "") : `${s.host}\n${s.currentSpace ?? ""}`;

/**
 * The place to select in the current space: the one remembered, else (gone) its project, else
 * (gone or never selected) the space's first project; null in an empty space.
 */
export function spacePlace(s: HiveState): string | null {
  const shown = spaceProjects(s).map((p) => p.id);
  const kept = s.spacePlaces[spaceKey(s)];
  if (kept?.project && shown.includes(kept.project)) {
    return placeProject(s, kept.place) === kept.project ? kept.place : kept.project;
  }
  return shown[0] ?? null;
}

/**
 * The projects the sidebar shows: the current space's, its groups' repositories too (14.1;
 * every one until the spaces arrive).
 */
export function spaceProjects(s: HiveState): Project[] {
  const all = Object.values(s.projects ?? {});
  const space = currentSpace(s);
  return space ? all.filter((p) => inSpace(space, p)) : all;
}

/** Whether `space` lists project `p`, itself or through its group (14.1). */
export const inSpace = (space: Space, p: Project): boolean =>
  space.projects.includes(p.parent ?? p.id);

/**
 * Agents in the sidebar's order (project, worktree, then the user's order within it, 8.2);
 * those outside the tree last.
 */
export function treeAgents(s: HiveState): Agent[] {
  const worktrees = Object.values(s.projects ?? {}).flatMap((p) => p.worktrees.map((w) => w.id));
  const place = (a: Agent) => {
    const i = worktrees.indexOf(a.worktree ?? "");
    return i < 0 ? worktrees.length : i;
  };
  return inAgentOrder(Object.values(s.agents), s.agentOrder).sort((a, b) => place(a) - place(b));
}

/**
 * Since when `status` has waited for the user (ms since the epoch): the dialog shown opened
 * (36.10), else the state began. The bell's row counts from it and F8's order compares it.
 */
export const waitingSince = (status: AgentStatus): number =>
  status.asks_since_ms ?? status.since_ms;

/**
 * Agents that need the user, the most urgent first (`rankOf`), then the one waiting longest
 * (`waitingSince`), then in tree order (36.14): the bell's list, the menu bar's and F8's.
 */
export function pendingAgents(s: HiveState): Agent[] {
  // Every host's (26.18): the bell, F8 and the menu bar icon go to any of them.
  const all = everyHost(s);
  const waiting = treeAgents(all).flatMap((agent) => {
    const status = all.agentStates[agent.id];
    return status?.pending ? [{ agent, rank: rankOf(status), since: waitingSince(status) }] : [];
  });
  return waiting.sort((a, b) => b.rank - a.rank || a.since - b.since).map((w) => w.agent);
}

/** Every host's mentions of the user (29.17), the newest first, each with its host. */
export function everyMention(
  s: Pick<HiveState, "mentions">,
): { host: string | null; mention: Mention }[] {
  const all = Object.entries(s.mentions).flatMap(([key, items]) =>
    items.map((mention) => ({ host: key === "" ? null : key, mention })),
  );
  return all.sort((a, b) => b.mention.ms - a.mention.ms);
}

/** How many mentions of the user are unread (29.17): the bell counts them. */
export const unreadMentions = (s: HiveState): number =>
  Object.values(s.mentions).reduce((n, items) => n + items.filter((m) => !m.read).length, 0);

/** Pending agents not seen since the bell was last opened: the bell's count (8.5). */
export function unseenPending(s: HiveState): number {
  const states = everyHost(s).agentStates;
  return pendingAgents(s).filter((a) => s.pendingSeen[a.id] !== states[a.id]?.state).length;
}

/** `AgentState::urgency` of waiting for you: the least of a state that needs the user. */
const WAITING_URGENCY = 4;

/**
 * How much `status` needs the user, the highest first: by the service's `urgency` (rule 1), a
 * pending one first at equal urgency (a seen 🟠 propagates as not pending, 15.6). As the user
 * asked (36.9): one with a reminder last whatever its state (it is put off), and one pending
 * while idle as one that waits for them.
 */
function rankOf(status: AgentStatus): number {
  if (status.remind_at !== undefined) return -1;
  const { pending, urgency } = status;
  return pending ? Math.max(urgency, WAITING_URGENCY) * 2 + 1 : urgency * 2;
}

/** The status of highest rank (`rankOf`) among `agents` (a collapsed node's), or null. */
export function mostUrgent(s: HiveState, agents: Agent[]): AgentStatus | null {
  let top: AgentStatus | undefined;
  for (const a of agents) {
    const status = s.agentStates[a.id];
    if (status && (!top || rankOf(status) > rankOf(top))) top = status;
  }
  return top ?? null;
}

/**
 * Waiting for you yet not pending (seen, interrupted, 13.3's quiet 🟠), or in any state with a
 * reminder set (36.9): drawn muted (15.6).
 */
export const muted = (status: AgentStatus | null | undefined): boolean =>
  !!status && !status.pending && (status.state === "waiting_you" || status.remind_at !== undefined);

/**
 * What outlines terminal `id`'s pane in a split (17.26): its agent's state while the service
 * says it is pending on a dialog or an error (🟡, 🔴); a pending 🟠 only finished its turn, so
 * its pane stays plain. Null otherwise.
 */
export function paneAttention(s: HiveState, id: number): AgentState | null {
  const status = mostUrgent(
    s,
    Object.values(s.agents).filter((a) => a.terminal === id),
  );
  return status?.pending && status.state !== "waiting_you" ? status.state : null;
}

export const useTerminal = (id: number) => useHive((s) => s.terminals[id]);

/** The store's key of a worktree's language or file (30.2a). */
export const codeKey = (worktree: string, name: string) => `${worktree}\n${name}`;

/**
 * The state of the server for the file `path` of `worktree` (30.2a), as the service last said:
 * undefined until it answered the file's `code_open`, or when no server is known for its type.
 */
export function codeStatusOf(s: HiveState, worktree: string, path: string): CodeStatus | undefined {
  const language = s.codeFiles[codeKey(worktree, path)];
  return language ? s.codeStatus[codeKey(worktree, language)] : undefined;
}

/**
 * The editor no longer shows the file `path` of `worktree` (30.2a): its language and its
 * diagnostics (30.4b) are forgotten.
 */
export function forgetCodeFile(worktree: string, path: string): void {
  const key = codeKey(worktree, path);
  useHive.setState((s) => {
    const { [key]: _, ...rest } = s.codeFiles;
    const { [key]: _gone, ...left } = s.codeDiagnostics;
    return { codeFiles: rest, codeDiagnostics: left };
  });
}

/**
 * The editor sends the file `path` of `worktree` to its server (30.4b): until it is forgotten,
 * its diagnostics are kept (its language unknown, null, until the service answers).
 */
export function openCodeFile(worktree: string, path: string): void {
  const key = codeKey(worktree, path);
  useHive.setState((s) =>
    key in s.codeFiles ? {} : { codeFiles: { ...s.codeFiles, [key]: null } },
  );
}

/** The diagnostics of the open file `path` of `worktree` (30.4b), as the service last said. */
export const diagnosticsOf = (s: HiveState, worktree: string, path: string) =>
  s.codeDiagnostics[codeKey(worktree, path)];

/** Closes the server log ("Show log", 30.2a). */
export const closeCodeLog = () => useHive.setState({ codeLog: null });

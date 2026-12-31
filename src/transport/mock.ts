import { keymapProblems, platform } from "../keymap";
import { DEFAULT_LAYOUT } from "../layout";
import type {
  AccountInstructions,
  AgentState,
  Alert,
  AppMode,
  BackgroundCommand,
  BackgroundStatus,
  ChangedFile,
  CommitInfo,
  DiffBase,
  Dirs,
  FileClass,
  FileMedia,
  FileStatus,
  FileText,
  GhLogin,
  LineOrigin,
  LineSide,
  PluginGrammar,
  PluginInfo,
  ProgressState,
  Project,
  ReviewComment,
  ReviewCommit,
  SaveError,
  Script,
  SeenBy,
  ServiceMessage,
  Session,
  SessionFile,
  Settings,
  SharedTerminal,
  Sharing,
  Silence,
  Space,
  SpaceEnv,
  Stop,
  StopReason,
  Stuck,
  Subagent,
  TableEdit,
  TableText,
  TurnBase,
  UninstallList,
  Worktree,
} from "../protocol";
import { DEFAULT_SETTINGS, NO_SCRIPTS, scriptsOf } from "../store";
import type { Tray } from "../tray";
import type { Transport } from ".";
import { mockArchives } from "./mockArchives";
import { createMockCode, MOCK_LIBRARY, MOCK_LIBRARY_TEXT, wholeWords } from "./mockCode";
import { mockPage } from "./mockElement";
import { createMockGit } from "./mockGit";
import grammarsFixture from "./mockGrammars.json";
import { createMockHunks } from "./mockHunks";
import { mockList } from "./mockList";
import { MOCK_MOVED, movedBlocks, movedTexts } from "./mockMoved";
import { MOCK_EXAMPLE, mockPlugins } from "./mockPlugins";
import { createMockPulls } from "./mockPulls";
import { mockPaste } from "./mockQuote";
import { mockResources } from "./mockResources";
import { mockResume } from "./mockResume";
import { refusedRule, ruleProblems } from "./mockRules";
import { createMockRuns } from "./mockRuns";
import { mockServers } from "./mockServers";
import { MOCK_SHARED_TERMINALS, mockSharedOutput } from "./mockShared";
import { mockThemes } from "./mockThemes";
import { mockTimeline } from "./mockTimeline";
import { MOCK_HISTORY, mockTurns } from "./mockTurns";
import { midTurn, mockUpdates } from "./mockUpdate";
import { mockUsage } from "./mockUsage";
import { mockViews } from "./mockViews";
import { loadReplay, type ReplayEvent } from "./replay";

/**
 * The plugin grammars of the mock service (31.2b): `dusk-lang`'s Dusk for `*.dusk`, as the
 * service checks and sends it (`mockGrammars.json`, written by `hive::plugins`' tests).
 */
export const MOCK_GRAMMARS = grammarsFixture.grammars as PluginGrammar[];

type AgentStateMessage = Extract<ServiceMessage, { type: "agent_state" }>;

/** The mock shell's prompt, marked as fish 4 marks it (OSC 133 `A`, 17.25). */
const PROMPT = "\x1b]133;A\x07mock$ ";
/** With `?mock=load`, sent after every echo so the load test can time it; xterm ignores it. */
export const ECHO_MARK = "\x1b]7777;echo\x07";

/** What the fake service answers on `connect`, picked with `?mock=<scenario>`. */
const HANDSHAKE: Record<string, ServiceMessage> = {
  mismatch: {
    type: "version_mismatch",
    protocol: 1,
    version: "0.0.0-mock",
    app_protocol: 1,
    app_version: "mock",
    bundled: true,
  },
  disconnected: { type: "disconnected", reason: "mock: the hive bridge exited", bundled: true },
};
/**
 * What each fake terminal was sent, write by write, by its id (29.7): the e2e specs check that
 * every key typed reaches its terminal once.
 */
export const MOCK_INPUT = new Map<number, string[]>();
/** The bytes typed that a terminal holds unread before more is refused (Q17), as the service's. */
export const INPUT_CAP = 4 * 1024 * 1024;
/** What the service says of input refused past `INPUT_CAP`. */
const REFUSED =
  "Not sent to the terminal: its program has not read the 4 MiB of input already waiting for it";
/** What the app side says of a paste bigger than `INPUT_CAP`, refused whole (32.8p). */
const TOO_BIG = "Not sent to the terminal: more than 4 MiB at once, more than its input holds";

/** `?mock=load`: when the first terminal's replay starts, and how much later each next one does. */
export const LOAD_START_MS = 500;
export const LOAD_STAGGER_MS = 100;
export const MOCK_DIAGNOSTICS = {
  settings_file: "/home/mock/.hive/settings.json",
  wrapper: "/home/mock/.hive/bin/claude",
  claude: "/home/mock/.local/bin/claude",
  git_error: null,
};

export const MOCK_SHARED = {
  folder: "/home/mock/.hive/shared",
  plugin: "hive-shared",
  skills: ["review"],
  agents: ["tester"],
  commands: [],
  mcp_servers: ["db"],
  error: null,
  instructions: [] as AccountInstructions[],
};

const WELCOME: ServiceMessage = { type: "welcome", version: "mock", distro: "Ubuntu" };

/** What the mock's services were last told this app is alerted for (29.16's `alert_for`). */
export const mockAlertFor = { every: false };

const sub = (
  id: string,
  agent_type: string | null,
  state: AgentState,
  worktree: string | null = null,
  activity: string | null = null,
  teammate_name: string | null = null,
): Subagent => ({
  id,
  agent_type,
  teammate_name,
  state,
  worktree,
  activity,
  since_ms: Date.now() - 42_000,
});
/** A stand-in for `AgentState::urgency`/`pending`, least urgent first; the real rule lives in Rust. */
const URGENCY: AgentState[] = [
  "ended",
  "idle",
  "working",
  "with_subagents",
  "waiting_you",
  "error",
  "waiting_answer",
  "waiting_plan",
  "waiting_permission",
];
export const agentStatus = (
  state: AgentState,
  activity: string | null = null,
  since_ms = 0,
  alert: Alert | null = null,
) => {
  const urgency = URGENCY.indexOf(state);
  const pending = urgency >= URGENCY.indexOf("waiting_you");
  // Mock agents have no view: every alert notifies.
  const notify = alert !== null;
  return {
    state,
    urgency,
    pending,
    interrupted: false,
    alert,
    notify,
    activity,
    since_ms,
  };
};

/**
 * A stand-in for the alert `states::Agent` decides when the state goes from `before` to
 * `after`: finished (working or with subagents → waiting for you), else an action for a state
 * more urgent than waiting for you, else waiting when the user is needed; none for the first
 * state or no change.
 */
export function mockAlert(before: AgentState | undefined, after: AgentState): Alert | null {
  if (before === undefined || before === after) return null;
  if (after === "waiting_you" && (before === "working" || before === "with_subagents")) {
    return "finished";
  }
  if (URGENCY.indexOf(after) > URGENCY.indexOf("waiting_you")) return "action";
  return agentStatus(after).pending ? "waiting" : null;
}

/** `?mock=states`: shop's worktree that subagent a3 works in; no row, a3's tooltip (9.35). */
export const MOCK_OWN_WORKTREE = "/home/user/projects/shop/.claude/worktrees/tests-login";

/**
 * `?mock=states`: agents without a terminal in every state, by worktree path (relative to
 * `/home/user/projects`), as the service would resolve them ("the most urgent wins"), with
 * what they are doing.
 */
export const MOCK_STATES: [string, AgentState, Subagent[], string | null][] = [
  [
    "shop",
    "with_subagents",
    [
      {
        ...sub("a1", "Explore", "working", null, "Searching useSession"),
        model: "claude-haiku-4-5",
        effort: "low",
      },
      sub("a2", null, "working", null, "Reading src/auth/session.ts"),
    ],
    "Find where sessions expire",
  ],
  [
    "shop/.claude/worktrees/fix-login",
    "waiting_permission",
    [
      sub("a3", "general-purpose", "waiting_permission", MOCK_OWN_WORKTREE, "bun test src/auth"),
      sub("a4", "Explore", "waiting_answer", null, "Asking a question"),
    ],
    "Editing src/auth/login.ts",
  ],
  [
    "shop/.claude/worktrees/feat-checkout",
    "waiting_you",
    [sub("t1", "general-purpose", "idle", null, null, "researcher")],
    null,
  ],
  ["api", "error", [], null],
  ["api", "ended", [], null],
  ["api/.claude/worktrees/refactor-auth", "working", [], "Run the API tests"],
  ["api/.claude/worktrees/refactor-auth", "idle", [], null],
];

/**
 * `?mock=states`: the prompt caches (36.17) of the agents that wait for you, by state: how long
 * each still lasts (ms; null: cold), and the context to read again (the cold one's is large).
 */
export const MOCK_CACHES: Partial<Record<AgentState, { left: number | null; context: number }>> = {
  waiting_permission: { left: 8.5 * 60_000, context: 46_000 },
  waiting_you: { left: null, context: 124_000 },
};

function mockStates(): ServiceMessage[] {
  return MOCK_STATES.flatMap(([dir, state, subagents, activity], i) => {
    const path = `/home/user/projects/${dir}`;
    const id = `mock-state-${i + 1}`;
    const project = `/home/user/projects/${dir.split("/")[0]}`;
    const place = { project, worktree: path, cwd: path };
    const cached = MOCK_CACHES[state];
    const cache = cached && {
      expires_at: cached.left === null ? null : Math.floor((Date.now() + cached.left) / 1000),
      recache_tokens: cached.context,
    };
    const caches: ServiceMessage[] = cache ? [{ type: "agent_cache", id, cache }] : [];
    return [
      { type: "agent_detected", channel: 1000 + i, id, ...place },
      {
        type: "agent_state",
        id,
        ...agentStatus(state, activity, Date.now() - (i + 1) * 97_000),
        subagents,
      },
      {
        type: "agent_usage",
        id,
        context_tokens: cached?.context ?? (i + 1) * 23_000,
        context_limit: 200_000,
        output_tokens: (i + 1) * 4_100,
        model: "claude-opus-5-5",
        effort: "high",
      },
      ...caches,
    ];
  });
}

const change = (
  path: string,
  status: FileStatus,
  added: number | null,
  removed: number | null,
  old_path: string | null = null,
  // The real rules live in Rust (`hive::class`, 37.14).
  kind: FileClass = "code",
): ChangedFile => ({
  path,
  status,
  old_path,
  added,
  removed,
  // What `git add` and `git mv` staged (27.6): new and renamed files.
  staged: status === "added" || status === "renamed" ? "yes" : "no",
  ...(kind !== "code" && { class: kind }),
});

/** What differs from HEAD in the fake worktrees, by path (after the prototype's screen 1g). */
export const MOCK_CHANGES: Record<string, ChangedFile[]> = {
  "/home/user/projects/shop/.claude/worktrees/fix-login": [
    change("src/auth/constants.ts", "modified", 1, 0),
    change("src/auth/session.ts", "modified", 3, 1),
  ],
  "/home/user/projects/shop/.claude/worktrees/feat-checkout": [
    change("src/checkout/CheckoutSummary.tsx", "modified", 6, 2),
    change("src/checkout/shipping.ts", "untracked", 42, 0),
  ],
  "/home/user/projects/api": [
    change("docs/api.md", "modified", 4, 2, null, "docs"),
    change("src/routes/orders.ts", "modified", 18, 5),
    change("test/routes/orders.test.ts", "added", 22, 0, null, "tests"),
  ],
  "/home/user/projects/api/.claude/worktrees/refactor-auth": [
    change("assets/logo.png", "modified", null, null),
    change("package.json", "modified", 1, 1, null, "docs"),
    change("src/auth/token.ts", "renamed", 2, 1, "src/auth/jwt-token.ts"),
    change("src/legacy/jwt.ts", "deleted", 0, 30),
    change("src/middleware/auth.ts", "modified", 21, 17),
  ],
};

/** feat-checkout's changes with `?mock=noise`: a file or more of each class (37.14). */
export const MOCK_NOISE: ChangedFile[] = [
  change("bun.lock", "modified", 412, 380, null, "generated"),
  change("docs/checkout.md", "modified", 12, 3, null, "docs"),
  change("package.json", "modified", 2, 1, null, "docs"),
  change("src/api/client.ts", "modified", 96, 14, null, "generated"),
  change("src/checkout/CheckoutSummary.tsx", "modified", 6, 2),
  change("src/checkout/money.ts", "renamed", 0, 0, "src/money.ts", "renamed"),
  change("src/checkout/shipping.test.ts", "added", 30, 0, null, "tests"),
  change("src/checkout/shipping.ts", "untracked", 42, 0),
];
const SHOP_PATH = "/home/user/projects/shop";
const inShop = (name: string) => `${SHOP_PATH}/.claude/worktrees/${name}`;

/**
 * What `?mock=conflicts` says of shop (37.11): fix-login would conflict with the main branch and
 * with feat-checkout, which was not compared with one more; both changed a large lockfile; the
 * main branch changed since.
 */
export const MOCK_CONFLICTS: Extract<ServiceMessage, { type: "conflicts" }> = {
  type: "conflicts",
  project: SHOP_PATH,
  worktrees: [
    {
      path: inShop("fix-login"),
      with: [
        { worktree: SHOP_PATH, name: "main", files: ["src/auth/constants.ts"], old: true },
        {
          worktree: inShop("feat-checkout"),
          name: "feat-checkout",
          files: ["src/auth/constants.ts", "src/auth/session.ts"],
        },
      ],
      large: [
        {
          worktree: inShop("feat-checkout"),
          name: "feat-checkout",
          files: ["package-lock.json"],
        },
      ],
    },
    {
      path: inShop("feat-checkout"),
      with: [
        {
          worktree: inShop("fix-login"),
          name: "fix-login",
          files: ["src/auth/constants.ts", "src/auth/session.ts"],
        },
      ],
      unchecked: [{ why: "size", others: 1 }],
    },
  ],
};

/**
 * Another person's counts of seen files (29.17), by worktree: a teammate saw one of
 * feat-checkout's changes against any base.
 */
export const MOCK_SEEN_BY: Record<string, SeenBy[]> = {
  "/home/user/projects/shop/.claude/worktrees/feat-checkout": [{ name: "bob", count: 1 }],
};

/** The lines `files` add or remove, as the service totals them (a binary file adds none). */
const sum = (files: ChangedFile[], key: "added" | "removed") =>
  files.reduce((n, f) => n + (f[key] ?? 0), 0);

/**
 * A stand-in for `hive::health`: `[ahead, behind]` of a linked worktree, by name; its changes
 * are its `MOCK_CHANGES`, as the service counts them against HEAD.
 */
const HEALTH: Record<string, [number, number]> = {
  "fix-login": [3, 1],
  "feat-checkout": [1, 0],
  "refactor-auth": [0, 2],
};
/** The mock's last commits: 2026-09-20. */
const LAST_COMMIT_MS = Date.UTC(2026, 8, 20);

const worktree = (root: string, name: string, main = false): Worktree => {
  const path = main ? root : `${root}/.claude/worktrees/${name}`;
  const [ahead, behind] = HEALTH[name] ?? [0, 0];
  const files = MOCK_CHANGES[path] ?? [];
  const changes = {
    changes: files.length,
    added: sum(files, "added"),
    removed: sum(files, "removed"),
  };
  const status = main
    ? { ...changes, ahead: null, behind: null, merged: false, last_commit_ms: LAST_COMMIT_MS }
    : { ...changes, ahead, behind, merged: ahead === 0, last_commit_ms: LAST_COMMIT_MS };
  const branch = main ? name : `worktree-${name}`;
  return { id: path, name, path, branch, main, claude: !main, status };
};
export const mockProject = (path: string, name: string, worktrees: string[]): Project => ({
  id: path,
  name,
  path,
  worktrees: [worktree(path, "main", true), ...worktrees.map((w) => worktree(path, w))],
  error: null,
});

/** The fake service's git repositories; the first two are followed from the start. */
export const MOCK_REPOS = [
  mockProject("/home/user/projects/shop", "shop", ["fix-login", "feat-checkout"]),
  mockProject("/home/user/projects/api", "api", ["refactor-auth"]),
  mockProject("/home/user/dotfiles", "dotfiles", []),
  // On the Windows side (C:), which WSL sees under /mnt/c.
  mockProject("/mnt/c/Users/user/source/site", "site", []),
];

/**
 * A folder outside git holding two repositories (14.1): "Add project" follows it as a group, its
 * folder its one worktree, as `projects::group` lists it.
 */
const MOCK_GROUP_PATH = "/home/user/work";
export const MOCK_GROUP: Project[] = [
  {
    id: MOCK_GROUP_PATH,
    name: "work",
    path: MOCK_GROUP_PATH,
    worktrees: [
      {
        id: MOCK_GROUP_PATH,
        name: "work",
        path: MOCK_GROUP_PATH,
        branch: null,
        main: true,
        claude: false,
        status: null,
      },
    ],
    error: null,
    group: true,
    parent: null,
  },
  ...["backend", "frontend"].map((name) => ({
    ...mockProject(`${MOCK_GROUP_PATH}/${name}`, name, []),
    parent: MOCK_GROUP_PATH,
  })),
];

/**
 * A folder in no repository holding none (23.1): "Add project" follows it as a folder project,
 * a group of no repository, as `projects::group` lists it.
 */
export const MOCK_FOLDER_PATH = "/home/user/projects/notes";
export const MOCK_FOLDER: Project = {
  ...structuredClone(MOCK_GROUP[0] as Project),
  id: MOCK_FOLDER_PATH,
  name: "notes",
  path: MOCK_FOLDER_PATH,
  worktrees: [
    {
      id: MOCK_FOLDER_PATH,
      name: "notes",
      path: MOCK_FOLDER_PATH,
      branch: null,
      main: true,
      claude: false,
      status: null,
    },
  ],
  folder: true,
};
/** What the fake folder project holds. */
export const MOCK_FOLDER_FILES = ["ideas.md", "todo.md"];
/** The fake home folder, never followed as a folder project (23.1). */
const MOCK_HOME = "/home/user";

/**
 * The fake machine's folders for "Add project", besides the repositories (every folder above
 * one exists too): WSL's home and Windows' user folder (`C:\Users\user`, `/mnt/c/...`).
 */
/** A folder on the fake machine's network volume. */
export const MOCK_SHARE = "/mnt/share/wiki";
/** What the service says of a folder on a network volume (`hive::macos::remote`). */
export const MOCK_SHARE_WARNING =
  "This folder is on a network volume (smbfs): Hive may miss changes made elsewhere, and git may be slow.";
/** A Claude config folder on the fake machine: it holds a `.claude.json`. */
export const MOCK_CLAUDE_DIR = "/home/user/.claude-work";
/** Where the mock service makes the Claude account folders (22.3). */
export const MOCK_ACCOUNTS_DIR = "/home/mock/.hive/accounts";

/** The account folders Hive made in the mock (23.5). */
export const MOCK_ACCOUNT_FOLDERS = [`${MOCK_ACCOUNTS_DIR}/work`];

/** What the mock's uninstall would remove, as the service lists it on macOS (23.5). */
export function mockUninstall(keepData: boolean, accounts: boolean): UninstallList {
  const home = "/home/mock";
  const data: UninstallList["items"] = keepData
    ? []
    : [
        { path: `${home}/.hive/settings.json`, kind: "data" },
        { path: `${home}/.hive/spaces.json`, kind: "data" },
        { path: `${home}/.hive/archives`, kind: "data" },
        { path: `${home}/Library/WebKit/com.lucas.hive`, kind: "data" },
        ...(accounts
          ? MOCK_ACCOUNT_FOLDERS.map((path) => ({ path, kind: "account" as const }))
          : []),
      ];
  return {
    keep_data: keepData,
    accounts,
    items: [
      ...data,
      { path: `${home}/.hive/bin`, kind: "program" },
      { path: `${home}/.local/bin/hive`, kind: "program" },
      { path: `${home}/Library/Caches/com.lucas.hive`, kind: "cache" },
      { path: `${home}/Library/Logs/Hive`, kind: "cache" },
      { path: "/Applications/Hive.app", kind: "app" },
    ],
    account_folders: MOCK_ACCOUNT_FOLDERS,
  };
}

export const MOCK_FOLDERS = [
  ...MOCK_REPOS.map((p) => p.path),
  ...MOCK_GROUP.map((p) => p.path),
  "/home/user/Downloads",
  MOCK_FOLDER_PATH,
  "/mnt/c/Users/user/Documents",
  // On a network volume: answered with the service's warning (D18.9).
  MOCK_SHARE,
  // Hidden: listed only when asked (22.2). The first is a Claude config folder.
  MOCK_CLAUDE_DIR,
  "/home/user/.config/gh-work",
];

/** As `hive::dirs::check_name` (23.2): why `name` is not one plain folder name, or null. */
export const mockNameError = (name: string) =>
  name === "" ? "Type a name" : /^\.|[/\\:*?"<>|\p{Cc}]/u.test(name) ? MOCK_NAME_RULE : null;
/** `hive::dirs::check_name`'s refusal of a name. */
export const MOCK_NAME_RULE =
  'A name is one folder: no leading dot, no control characters, none of / \\ : * ? " < > |';

/** The folder part of `path`: up to its last separator (`\` too on Windows), else empty. */
const folderPart = (path: string, windows: boolean) =>
  path.slice(0, Math.max(path.lastIndexOf("/"), windows ? path.lastIndexOf("\\") : -1) + 1);

/**
 * A stand-in for `hive::dirs::answer` over `MOCK_FOLDERS`. The service on Windows itself
 * (`native`) takes every path as a Windows one, answers it as it is, and lists the drives for a
 * name without a separator.
 */
export function mockDirs(
  asked: string,
  windows: boolean,
  native = false,
  hidden = false,
  extra: string[] = [],
): Dirs {
  const win = windows || native;
  const path = asked || (win ? "C:\\Users\\user\\" : "/home/user/");
  if (native && !/[\\/]/.test(path)) {
    const dirs = [{ name: "C:", git: false }];
    const answer = { path, windows, linux_path: null, parent: null, dirs, claude: false };
    return { ...answer, error: null, warning: null };
  }
  const unix = win
    ? path
        .replace(/^([A-Za-z]):/, (_, drive: string) => `/mnt/${drive.toLowerCase()}`)
        .replaceAll("\\", "/")
    : path;
  const answer = {
    path,
    windows,
    linux_path: null,
    parent: null,
    dirs: [],
    warning: null,
    claude: false,
  };
  if (!unix.startsWith("/")) return { ...answer, error: "type a full path" };
  const folder = unix.slice(0, unix.lastIndexOf("/") + 1);
  const inside = [...MOCK_FOLDERS, ...extra].filter((f) => `${f}/`.startsWith(folder));
  if (inside.length === 0) {
    const error = `cannot open ${folder}: No such file or directory (os error 2)`;
    return { ...answer, error };
  }
  const dotted = hidden || unix.slice(folder.length).startsWith(".");
  const names = new Set(
    inside
      .map((f) => f.slice(folder.length).split("/")[0])
      .filter((name) => name && (dotted || !name.startsWith("."))),
  );
  const dirs = [...names]
    .sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase()))
    .map((name) => ({ name, git: MOCK_REPOS.some((p) => p.path === folder + name) }));
  const above = folderPart(path, win).replace(win ? /[\\/]+$/ : /\/+$/, "");
  const parent = folderPart(above, win) || null;
  const warning = unix.startsWith("/mnt/share/") ? MOCK_SHARE_WARNING : null;
  const claude = unix.replace(/\/+$/, "") === MOCK_CLAUDE_DIR;
  const linux_path = native ? path : unix;
  return { ...answer, linux_path, parent, dirs, error: null, warning, claude };
}

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const SHOP = "/home/user/projects/shop";
const FIX_LOGIN = `${SHOP}/.claude/worktrees/fix-login`;

/** The files Hive recorded each fake session changing (27.5), the most recent first. */
export function mockSessionFiles(id: string): SessionFile[] {
  const file = (worktree: string, path: string, edits: number, lines: number, hours: number) => ({
    worktree,
    path,
    edits,
    lines_now: lines,
    first_line: lines > 0 ? 39 : null,
    last_ms: Date.now() - hours * HOUR,
  });
  if (id.endsWith("0001")) {
    return [
      file(FIX_LOGIN, "src/auth/session.ts", 3, 3, 3),
      file(SHOP, "src/auth/login.ts", 1, 0, 4),
      // A file at the root and one deep in folders (28.22): the row cuts the folder in the middle.
      file(FIX_LOGIN, "README.md", 1, 2, 3),
      // Another worktree's file, its name before the numbers at the narrowest panel.
      file(`${SHOP}/.claude/worktrees/feat-checkout`, "src/checkout/Cart.tsx", 3, 128, 3),
      file(
        FIX_LOGIN,
        "src/checkout/payments/providers/stripe/webhooks/handlers/intent.ts",
        2,
        69,
        3,
      ),
    ];
  }
  if (id.endsWith("0004")) {
    return [
      file(
        "/home/user/projects/api/.claude/worktrees/refactor-auth",
        "src/auth/session.ts",
        2,
        3,
        200,
      ),
    ];
  }
  return [];
}

const session = (
  id: string,
  cwd: string,
  title: string | null,
  last: [Session["last_role"], string] | null,
  messages: number,
  ago: number,
  state: Session["state"] = "ended",
  running = false,
): Session => {
  const place = [...MOCK_REPOS.flatMap((p) => p.worktrees.map((w) => ({ p, w })))]
    .filter(({ w }) => cwd === w.path || cwd.startsWith(`${w.path}/`))
    .sort((a, b) => b.w.path.length - a.w.path.length)[0] as {
    p: Project;
    w: Worktree;
  };
  return {
    id,
    project: place.p.id,
    worktree: place.w.id,
    cwd,
    title,
    last_role: last?.[0] ?? null,
    last_text: last?.[1] ?? null,
    messages,
    model: "claude-opus-5-5",
    // Made up: a bigger context for a longer session.
    context_tokens: messages * 2_000,
    output_tokens: messages * 300,
    branch: place.w.branch,
    updated_ms: Date.now() - ago * MINUTE,
    state,
    running,
    config_dir: null,
    resume_command: `cd '${cwd}' && claude --resume ${id}`,
    files_changed: mockSessionFiles(id).length,
    log: `/home/user/.claude/projects/${cwd.replaceAll(/[^A-Za-z0-9]/g, "-")}/${id}.jsonl`,
  };
};

/** The fake service's Claude sessions, the most recent first (`?mock` sessions view). */
export const MOCK_SESSIONS: Session[] = [
  session(
    "0b1d2c3e-1111-4a4a-9b9b-000000000001",
    "/home/user/projects/shop/.claude/worktrees/fix-login",
    "Fix the login redirect",
    ["assistant", "The redirect now keeps the original URL; tests pass."],
    42,
    2,
    // Running in a terminal outside Hive, done with its turn.
    "waiting_you",
    true,
  ),
  session(
    "0b1d2c3e-1111-4a4a-9b9b-000000000002",
    "/home/user/projects/shop",
    "Checkout totals",
    ["user", "[Request interrupted by user]"],
    7,
    55,
    "waiting_you",
  ),
  session(
    "0b1d2c3e-1111-4a4a-9b9b-000000000003",
    "/home/user/projects/shop/src",
    null,
    null,
    0,
    60 * 26,
  ),
  session(
    "0b1d2c3e-1111-4a4a-9b9b-000000000004",
    "/home/user/projects/api/.claude/worktrees/refactor-auth",
    "Refactor auth middleware",
    ["assistant", "Moved the token check into its own middleware."],
    118,
    60 * 24 * 9,
    "error",
  ),
];

/** The commit `git blame` gives the fake service for a line it has no live record of. */
export const MOCK_BLAME = {
  id: "4f2a9c1e8b7d6a5f4e3d2c1b0a9f8e7d6c5b4a39",
  author: "Ada Lovelace",
  ms: Date.now() - 2 * 24 * HOUR,
  summary: "Keep sessions in the store",
};

/**
 * Who wrote a line, as the fake service recorded it (27.5), in `src/auth/session.ts` only: the
 * `rememberMe` lines (39–41) by a session of the worktree (else the first session, in
 * fix-login), line 2 in Hive's editor, line 1 probably by a subagent, the diff's old side
 * probably by "Checkout totals"; any other line through its commit alone.
 */
export function mockAuthor(
  sessions: Session[],
  worktree: string,
  path: string,
  line: number,
  side: LineSide,
): LineOrigin {
  if (path !== "src/auth/session.ts") return { kind: "unknown", commit: null };
  const edit = (x: Session, ms: number, start: number, len: number) => ({
    session: x.id,
    title: x.title,
    deleted: false,
    project: x.project,
    worktree,
    agent: null,
    agent_type: null,
    tool: "Edit",
    tool_use_id: "toolu_mock",
    ms,
    user_modified: false,
    start,
    len,
  });
  const [first, checkout, , auth] = MOCK_SESSIONS;
  if (side === "base") {
    return { kind: "session", edit: edit(checkout, MOCK_BLAME.ms, line, 1), commit: MOCK_BLAME };
  }
  if (line >= 39 && line <= 41) {
    const own = sessions.find((x) => x.worktree === worktree) ?? first;
    const live = { ...edit(own, Date.now() - 3 * HOUR, 39, 3), user_modified: true };
    return { kind: "session", edit: live, commit: null };
  }
  if (line === 2) return { kind: "editor", ms: Date.now() - 10 * MINUTE };
  if (line === 1) {
    const sub = { ...edit(auth, MOCK_BLAME.ms, 1, 1), agent: "a1", agent_type: "general-purpose" };
    return { kind: "session", edit: sub, commit: MOCK_BLAME };
  }
  return { kind: "unknown", commit: MOCK_BLAME };
}

/** The fake GitHub issues, by number: the worktree (and branch) the service names for each. */
export const MOCK_ISSUES: Record<number, string> = {
  42: "42-fix-the-login-crash",
  57: "57-coupon-codes-at-checkout",
};

/** The fake repositories' branches; shop has enough remote ones to need scrolling. */
export const MOCK_BRANCHES: Record<string, { local: string[]; remote: string[] }> = {
  "/home/user/projects/shop": {
    local: ["main", "develop", "fix-login", "feat-checkout"],
    remote: [
      "origin/main",
      "origin/develop",
      "origin/release/2.4",
      "origin/feat-coupon",
      "origin/fix-shipping",
      ...Array.from({ length: 200 }, (_, i) => `origin/renovate/dependency-${i + 1}`),
    ],
  },
  "/home/user/projects/api": {
    local: ["main", "refactor-auth"],
    remote: ["origin/main", "origin/v2-legacy", "origin/feat-webhooks"],
  },
  "/home/user/dotfiles": { local: ["main"], remote: ["origin/main"] },
};

/** The fake service's repository scripts of shop's worktrees (23.4), as the service reads them. */
export const MOCK_REPO_SCRIPTS: Script[] = [
  { name: "dev", command: "pnpm run dev", source: "package_json" as const },
  { name: "build", command: "pnpm run build", source: "package_json" as const },
  { name: "test", command: "pnpm run test", source: "package_json" as const },
  { name: "lint", command: "pnpm run lint", source: "package_json" as const },
  { name: "db:up", command: "task db:up", source: "taskfile" as const },
  { name: "db:seed", command: "task db:seed", source: "taskfile" as const },
  { name: "docker", command: "make docker", source: "makefile" as const },
];
/** What the fake service finds wrong in shop's script files. */
export const MOCK_SCRIPT_PROBLEMS = [
  "Makefile: 1 script left out (a name Hive cannot type as one word)",
];

/**
 * What the fake service lists in every worktree: a small web app, plus enough generated
 * files in a project's main worktree to need scrolling.
 */
export const MOCK_FILES = [
  ".gitignore",
  "README.md",
  "config/shipping.json",
  "data/orders.csv",
  "docs/api.md",
  "package.json",
  "src/App.tsx",
  "src/auth/login.ts",
  "src/auth/session.ts",
  "src/checkout/Cart.tsx",
  "src/checkout/CheckoutSummary.tsx",
  "src/checkout/validators.ts",
  "src/components/Button.tsx",
  "src/components/Header.tsx",
  "src/server.ts",
  "tests/checkout.test.ts",
  "tsconfig.json",
];
/** What the fake service lists as ignored in every worktree, closed (14.2). */
export const MOCK_IGNORED = [".env", "node_modules/"];
/** One level of each ignored folder of the fake worktrees, listed while it is open. */
const MOCK_IGNORED_LEVELS: Record<string, string[]> = {
  node_modules: ["node_modules/.package-lock.json", "node_modules/react/"],
  "node_modules/react": ["node_modules/react/index.js", "node_modules/react/package.json"],
};
const mockFiles = (worktree: Worktree) =>
  [
    ...MOCK_FILES,
    ...(worktree.main ? Array.from({ length: 400 }, (_, i) => `src/icons/icon-${i}.tsx`) : []),
  ].sort();

/** The service's reason a branch base falls back to HEAD without a branch to compare with. */
const NO_BRANCH = "No branch to compare with: this is the main worktree, or it is detached";
/** The service's reasons a turn or a commit base falls back to HEAD (27.2). */
const NO_TURN = "No snapshot of this agent's last turn in this worktree";
const NO_COMMIT = "This commit is not in the repository";
const NOT_KEPT = "This turn's snapshot is no longer kept";

/** The agents with a snapshot of their last turn in every fake worktree (27.2), latest first. */
export const MOCK_TURNS: TurnBase[] = [
  {
    session: "mock-turn-1",
    title: "fix login redirect",
    started_ms: 1_700_000_300_000,
    late: false,
  },
  { session: "mock-turn-2", title: "write the tests", started_ms: 1_700_000_100_000, late: true },
];

/** A fake worktree's last commits (27.2): two of its branch, then older ones. */
export const MOCK_COMMITS: CommitInfo[] = [
  ["a1b2c3d", "Fix the login redirect", true],
  ["b2c3d4e", "Add the session store", true],
  ["c3d4e5f", "Bump the dependencies", false],
  ["d4e5f60", "Initial commit", false],
].map(([short, subject, on_branch], i) => ({
  id: `${short}${"0".repeat(33)}`,
  short: short as string,
  author: i % 2 ? "Ana Souza" : "Lucas",
  time_ms: 1_700_000_000_000 - i * 86_400_000,
  subject: subject as string,
  on_branch: on_branch as boolean,
}));

/** What changed in a fake worktree since a turn: its last changed file. */
const sinceTurn = (all: Record<string, ChangedFile[]>, path: string) => (all[path] ?? []).slice(-1);

/**
 * A stand-in for `hive::changes::answer`: the fake worktree's changes (`all`, as staging and
 * commits left them), or why not.
 */
function changes(
  projects: Project[],
  path: string,
  asked: DiffBase,
  all: Record<string, ChangedFile[]> = MOCK_CHANGES,
): Extract<ServiceMessage, { type: "changes" }> {
  const project = projects.find((p) => p.worktrees.some((w) => w.path === path));
  if (!project) {
    const error = `${path} is not a worktree of a followed project`;
    const none = { base: "head", branch: null, base_error: null } as const;
    return { type: "changes", path, ...none, files: [], added: 0, removed: 0, error, turns: [] };
  }
  // The same files against HEAD, the branch or a commit: only the answer's base changes.
  const main = project.worktrees.find((w) => w.main);
  const branch = main && main.path !== path ? main.branch : null;
  const turn = typeof asked === "object" && "turn" in asked ? asked.turn.session : null;
  const past = typeof asked === "object" && "past_turn" in asked ? asked.past_turn : null;
  const commit = typeof asked === "object" && "commit" in asked ? asked.commit.id : null;
  const why =
    asked === "branch" && !branch
      ? NO_BRANCH
      : turn !== null && !MOCK_TURNS.some((t) => t.session === turn)
        ? NO_TURN
        : past && !MOCK_HISTORY.some((t) => t.session === past.session && t.n === past.n)
          ? NOT_KEPT
          : commit !== null && !MOCK_COMMITS.some((c) => c.id === commit)
            ? NO_COMMIT
            : null;
  const files = (turn !== null || past) && !why ? sinceTurn(all, path) : (all[path] ?? []);
  return {
    type: "changes",
    path,
    base: why ? "head" : asked,
    branch,
    base_error: why,
    files,
    added: sum(files, "added"),
    removed: sum(files, "removed"),
    error: null,
    turns: MOCK_TURNS,
  };
}

const SESSION_BASE = [
  'import type { User } from "../types";',
  'import { SESSION_TTL } from "./constants";',
  'import { store } from "./store";',
  "",
  ...Array.from({ length: 31 }, (_, i) => `// session helper ${i + 1}`),
  "",
  "// Creates the session and saves it in the store",
  "export function createSession(user: User, opts: SessionOptions) {",
  "  const ttl = SESSION_TTL;",
  "  return store.set(user.id, { ttl, createdAt: Date.now() });",
  "}",
  "",
].join("\n");

/** Texts of the fake files by path (after the prototype's screen 1g): `[content, base]`. */
export const MOCK_TEXTS: Record<string, [string, string]> = {
  "src/auth/session.ts": [
    SESSION_BASE.replace(
      "  const ttl = SESSION_TTL;",
      [
        "  const ttl = opts.rememberMe",
        "    ? REMEMBER_ME_TTL // 30 days",
        "    : SESSION_TTL;",
      ].join("\n"),
    ).replace("import { SESSION_TTL }", "import { REMEMBER_ME_TTL, SESSION_TTL }"),
    SESSION_BASE,
  ],
  // Long enough to scroll far (15.4); unchanged.
  "src/server.ts": Array(2).fill(
    Array.from({ length: 400 }, (_, i) => `// server line ${i + 1}`).join("\n"),
  ) as [string, string],
  // Wider than any panel: a table, an inline path and a code line that must wrap (13.1).
  "docs/api.md": Array(2).fill(
    [
      "# API",
      "",
      "| Endpoint | Method | Handler | Description |",
      "|---|---|---|---|",
      `| /api/v2/orders/{orderId}/shipments/{shipmentId}/tracking | GET | src/routes/orders/shipments/tracking/handler.ts | ${"Returns the tracking events of one shipment of an order, newest first. ".repeat(3)}|`,
      "",
      `Handlers live under \`/home/user/projects/api/src/routes/orders/shipments/tracking/events/${"nested/".repeat(8)}handler.ts\`.`,
      "",
      "```ts",
      `export const TRACKING_URL = "https://tracking.example.com/v2/shipments/${"0123456789".repeat(12)}";`,
      "```",
      "",
    ].join("\n"),
  ) as [string, string],
  // A table file (23.6), one row short of its header's columns.
  "data/orders.csv": Array(2).fill(
    [
      "id,customer,total,status",
      ...Array.from(
        { length: 40 },
        (_, i) => `${1001 + i},Customer ${i + 1},${(i * 7.5).toFixed(2)},paid`,
      ),
      "1041,Late",
      "",
    ].join("\n"),
  ) as [string, string],
};

/** Most rows the fake service sends of a sheet, as `hive::table::TABLE_ROWS`. */
const TABLE_ROWS = 10_000;

/**
 * A stand-in for `hive::table::answer`: the fake file's lines split on commas (tabs in a TSV),
 * without the quoting the `csv` crate reads; the real reader lives in Rust.
 */
function table(text: FileText): TableText {
  const { worktree, path, content, error } = text;
  if (error || content === null) {
    return { worktree, path, sheets: [], error: error ?? `${path} does not exist` };
  }
  const split = path.toLowerCase().endsWith(".tsv") ? "\t" : ",";
  const rows = content
    .split("\n")
    .filter(Boolean)
    .map((line) => line.split(split));
  const sheet = { name: "", rows: rows.slice(0, TABLE_ROWS), total: rows.length, partial: false };
  return { worktree, path, sheets: [sheet], error: null };
}

/** A cell as the service writes one: in quotes only when it needs them (`hive::table_edit`). */
const encoded = (cell: string, split: string) =>
  cell.includes(split) || /["\r\n]/.test(cell) ? `"${cell.replaceAll('"', '""')}"` : cell;

/** `edit` on `rows`, each row a new array; a stand-in for `hive::table_edit::apply`. */
function editedRows(rows: string[][], edit: TableEdit): string[][] {
  const width = Math.max(1, ...rows.map((row) => row.length));
  const blank = () => Array.from({ length: width }, () => "");
  switch (edit.op) {
    case "set_cell":
      return rows.map((row, r) =>
        r !== edit.row
          ? row
          : Array.from(
              { length: Math.max(row.length, edit.column + 1) },
              (_, c) => (c === edit.column ? edit.value : (row[c] ?? "")) as string,
            ),
      );
    case "insert_row":
      return [...rows.slice(0, edit.at), blank(), ...rows.slice(edit.at)];
    case "remove_row":
      return rows.filter((_, r) => r !== edit.at);
    case "insert_column":
      return rows.map((row) => [...row.slice(0, edit.at), "", ...row.slice(edit.at)]);
    case "remove_column":
      return rows.map((row) => row.filter((_, c) => c !== edit.at));
  }
}

/**
 * A stand-in for `hive::table_edit::answer`: `content` split as `table` does, written back with
 * the service's quoting, its blank lines and needless quotes lost; the real writer lives in Rust.
 */
function tableEdited(worktree: string, path: string, content: string, edit: TableEdit | null) {
  const split = path.toLowerCase().endsWith(".tsv") ? "\t" : ",";
  const read = content
    .split("\n")
    .filter(Boolean)
    .map((line) => (line === '""' ? [""] : line.split(split)));
  const rows = edit ? editedRows(read, edit) : read;
  // A row of one empty cell in quotes, as the service writes it: bare, it would be a blank line.
  const row = (cells: string[]) =>
    cells.length === 1 && !cells[0] ? '""' : cells.map((cell) => encoded(cell, split)).join(split);
  const lines = rows.map(row);
  const end = !content || content.endsWith("\n") ? "\n" : "";
  const sheet = { name: "", rows, total: rows.length, partial: false };
  const text = edit ? lines.join("\n") + end : content;
  return { type: "table_edited", worktree, path, content: text, sheet, error: null } as const;
}

/** A 24×16 orange PNG and a one-page PDF, as `data:` URLs (the browser has no `hive-file:`). */
const MOCK_PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABgAAAAQCAIAAACDRijCAAAAGklEQVR42mN4ViFHFcQwatCoQaMGjRpEGQIAzMs6HwzT2GQAAAAASUVORK5CYII=";
const MOCK_PDF = `data:application/pdf;base64,${[
  "JVBERi0xLjQKMSAwIG9iago8PCAvVHlwZSAvQ2F0YWxvZyAvUGFnZXMgMiAwIFIgPj4KZW5kb2JqCjIgMCBvYmoKPD",
  "wgL1R5cGUgL1BhZ2VzIC9LaWRzIFszIDAgUl0gL0NvdW50IDEgPj4KZW5kb2JqCjMgMCBvYmoKPDwgL1R5cGUgL1Bh",
  "Z2UgL1BhcmVudCAyIDAgUiAvTWVkaWFCb3ggWzAgMCA2MTIgNzkyXSAvQ29udGVudHMgNCAwIFIgL1Jlc291cmNlcy",
  "A8PCAvRm9udCA8PCAvRjEgNSAwIFIgPj4gPj4gPj4KZW5kb2JqCjQgMCBvYmoKPDwgL0xlbmd0aCAzOSA+PgpzdHJl",
  "YW0KQlQgL0YxIDI0IFRmIDQwIDcwMCBUZCAoTW9jayBQREYpIFRqIEVUCmVuZHN0cmVhbQplbmRvYmoKNSAwIG9iag",
  "o8PCAvVHlwZSAvRm9udCAvU3VidHlwZSAvVHlwZTEgL0Jhc2VGb250IC9IZWx2ZXRpY2EgPj4KZW5kb2JqCnhyZWYK",
  "MCA2CjAwMDAwMDAwMDAgNjU1MzUgZiAKMDAwMDAwMDAwOSAwMDAwMCBuIAowMDAwMDAwMDU4IDAwMDAwIG4gCjAwMD",
  "AwMDAxMTUgMDAwMDAgbiAKMDAwMDAwMDI0MSAwMDAwMCBuIAowMDAwMDAwMzMwIDAwMDAwIG4gCnRyYWlsZXIKPDwg",
  "L1NpemUgNiAvUm9vdCAxIDAgUiA+PgpzdGFydHhyZWYKNDAwCiUlRU9GCg==",
].join("")}`;

/** What every `.svg` of the fake worktrees holds (38.22): a dark drawing on nothing, 96×64. */
export const MOCK_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="96" height="64" viewBox="0 0 24 16">
  <path d="M4 12 12 3l8 9z" fill="none" stroke="#111" stroke-width="2" stroke-linejoin="round"/>
</svg>
`;

/**
 * A stand-in for `hive::file::media_type` (24.2, 24.3), by the name: the real one reads the
 * bytes. A `.png` or a `.pdf` shows from a `data:` URL; a `.html` page (24.4) keeps its text
 * and previews from its Windows scheme URL, which nothing serves in a browser but a test's
 * route (`e2e/html-preview.e2e.ts`); a `.svg` (38.22) keeps its text, `content`, which must start
 * as one to have an image too.
 */
function mockMedia(path: string, content: string | null): FileMedia | null {
  if (path.endsWith(".html")) {
    const page = { mime: "text/html; charset=utf-8", token: "mock", version: "1-0" };
    return { ...page, url: `http://hive-file.localhost/mock/${encodeURI(path)}?v=1-0` };
  }
  if (path.endsWith(".svg")) {
    if (!content?.trimStart().startsWith("<svg")) return null;
    const url = `data:image/svg+xml,${encodeURIComponent(content)}`;
    return { mime: "image/svg+xml", token: "mock", version: "1-0", url };
  }
  const png = path.endsWith(".png");
  if (!png && !path.endsWith(".pdf")) return null;
  const mime = png ? "image/png" : "application/pdf";
  return { mime, token: "mock", version: "1-0", url: png ? MOCK_PNG : MOCK_PDF };
}

/**
 * A stand-in for `hive::file`: the fake worktree's file as its status in `MOCK_CHANGES` says
 * (a new file has no base, a deleted one no content, a `.png` or a `.pdf` is binary and has its
 * `media`), or why not.
 */
function file(
  worktrees: string[],
  worktree: string,
  path: string,
  written: Map<string, string>,
): FileText {
  const answer = { worktree, path, binary: false, too_large: false };
  const none = { content: null, base: null, version: null };
  if (!worktrees.includes(worktree)) {
    const error = `${worktree} is not a worktree of a followed project`;
    return { ...answer, ...none, error };
  }
  const status = MOCK_CHANGES[worktree]?.find((f) => f.path === path)?.status;
  const sample = path.endsWith(".svg") ? MOCK_SVG : `// ${path}\nexport const value = 1;\n`;
  const [text, original] = MOCK_TEXTS[path] ?? [sample.replace("1", "2"), sample];
  const content =
    written.get(`${worktree}/${path}`) ?? (status === "deleted" ? null : status ? text : original);
  const media = mockMedia(path, content);
  if (media && /\.(png|pdf)$/.test(path))
    return { ...answer, ...none, binary: true, error: null, media };
  const base = status === "added" || status === "untracked" ? null : original;
  const version = content && mockVersion(content);
  return { ...answer, content, base, version, error: null, ...(media && { media }) };
}

/** A stand-in for `hive::file::version`: the length and a 32-bit hash of the text. */
export const mockVersion = (text: string) =>
  `${text.length}-${[...text].reduce((h, c) => (h * 31 + (c.codePointAt(0) ?? 0)) | 0, 0)}`;

/**
 * The commits a new review's reviewer made in the fake service (27.4): there is no git to make
 * them, so every review starts with these.
 */
export const MOCK_REVIEW_COMMITS: ReviewCommit[] = [
  { id: "9f1c2ab", summary: "Keep the redirect after a login" },
  { id: "4d7e013", summary: "Test the expired session" },
];

/** The reviewed branch's commit in every fake plan. */
export const MOCK_REVIEW_BASE = "77aa000";

/** A stand-in for `hive::review::review_name`: `review-<name>`, any other character a `-`. */
export const mockReviewName = (name: string) =>
  `review-${name.toLowerCase().replace(/[^a-z0-9_]+/g, "-")}`.replace(/-+$/, "");

// A stand-in for `hive::worktree::check_name` and its CLI wording; the real rule lives in Rust.
function nameError(project: Project, name: string): string | null {
  if (!/^[a-z0-9][a-z0-9._-]*$/.test(name)) {
    return `invalid worktree name ${JSON.stringify(name)}: use lowercase letters, digits, '.', '_' and '-', starting with a letter or digit`;
  }
  const taken = project.worktrees.find((w) => w.claude && w.name === name);
  return taken ? `worktree ${JSON.stringify(name)} already exists at ${taken.path}` : null;
}

/**
 * A fake service for the browser (`bun run dev`, Playwright): it welcomes the UI, and each
 * terminal shows a prompt, echoes what is typed, repeats the line on Enter and exits on `exit`;
 * `cd <dir>` moves it and `claude` detects an idle agent there (removed when the terminal
 * exits); every later line sets that agent working, and `state <state>` then sets that state;
 * `worktree-remove <name>` removes that Claude worktree as a `WorktreeRemove` hook would.
 * Projects come from `MOCK_REPOS`; any other path is refused as not found. Branches come from
 * `MOCK_BRANCHES`, and new worktrees are added to the fake project. A watched worktree lists
 * `MOCK_FILES`; `touch <name>` in a terminal there adds a file and sends the list (and the
 * changes) again. `write <path> <text>` there replaces that file's text, as an agent would;
 * a save checks the version as the service does and keeps the text.
 * Service messages arrive asynchronously, as they do from the real service.
 * `scenario` ("mismatch" or "disconnected") answers `connect` with that failure instead;
 * "choose" asks where the service runs first (`app_mode`, 12.5.4) and connects on `setMode`;
 * "shared" (29.14a) lists `mockShared.ts`' terminals as the service's, in the first project's
 * worktrees, to watch; "empty" starts with no projects; "update" offers version 9.9.9 (`mockUpdate.ts`: its download, the wait for the agents, a restart that reloads the page as 9.9.9); "states" adds `MOCK_STATES`' agents and the worktree one of their subagents owns. "load" (1.11) replays a recording into every terminal right
 * after its prompt, at recorded timing, each terminal starting `LOAD_STAGGER_MS` later than
 * the previous one; `cast` is the URL of an asciinema recording to replay instead of the
 * generated one.
 */
/** The most closed terminals held at once, as the service's `MAX_HELD` (36.20). */
const MAX_HELD = 10;

/** How a fake service differs from the default one (26.18: a remote host's, `mockHosts.ts`). */
export type MockOptions = {
  /** The repositories followed from the start. */
  repos?: Project[];
  /** The settings it starts with. */
  settings?: Settings;
  /** The last terminal id given, shared by every fake service of the app (26.17). */
  ids?: { last: number };
  /** How long it holds a closed terminal (36.20), in ms; 8 s when left out. */
  hold?: number;
  /** Called with each line typed in one of its terminals. */
  onLine?: (line: string) => void;
  /** Whether it finds a `claude` (27.11); true when left out. */
  claude?: boolean;
  /** Whether it may be shared (29.12): a remote Linux host's; false when left out. */
  shareable?: boolean;
  /** Whether the app reaches it through a remote link (26.18): its sessions keep their accounts. */
  remote?: boolean;
  /**
   * Its plugins (31.2a), sent after the themes as the service sends them; when left out, it sends
   * no `plugins` (as a remote service).
   */
  plugins?: PluginInfo[];
  /**
   * Whether the plugin "Tidy bar" (`MOCK_TIDY`) is in use too (31.2e, `?layout=tidy`): it hides
   * the notifications bell and moves the version first in the status bar's left.
   */
  tidy?: boolean;
  /**
   * Whether the layout holds the plugin `docker`'s panel view and status item (31.2h, `?views=on`),
   * as the service puts a plugin in use's elements after Hive's.
   */
  views?: boolean;
  /** Runs each step of a server's download after its time (38.21a); a timer when left out. */
  wait?: (step: () => void, ms: number) => unknown;
  /** The restart of `?mock=update`'s update (33.17); reloads the page when left out. */
  restart?: () => void;
};

/** The fake plugin of `?layout=tidy` (31.2e). */
export const MOCK_TIDY: PluginInfo = {
  id: "tidy-bar",
  name: "Tidy bar",
  version: "1.0.0",
  description: "Hides the notifications bell and moves the version",
  source: { kind: "folder", path: "/home/mock/tidy-bar" },
  enabled: true,
  usable: true,
  permissions: { files: false, network: [], process: [], agents: false, notify: false },
  granted: { files: false, network: [], process: [], agents: false, notify: false },
  contributes: {
    grammars: 0,
    themes: 0,
    servers: 0,
    commands: 0,
    views: 0,
    status: 0,
    layout: 2,
    settings: 0,
    code: false,
  },
  adds: "2 layout changes",
  asks: [],
  commands: [],
  stopped: null,
  withdrawn: null,
  listed: false,
  views: [],
  status: [],
};

/**
 * The `layout` the fake service sends, as the service resolves it (31.2e): every element in its
 * own slot, or with "Tidy bar" in use, the notifications bell hidden and the version moved first in
 * the status bar's left.
 */
export function mockLayout(tidy: boolean, views = false): ServiceMessage {
  if (views) {
    // Docker's panel view and status item (31.2h) after Hive's in their slots.
    const { slots } = DEFAULT_LAYOUT;
    const after = (slot: string, id: string) => [...(slots[slot] ?? []), id];
    const added = {
      "panel.rail": after("panel.rail", "docker.containers"),
      "statusbar.right": after("statusbar.right", "docker.running"),
    };
    return { type: "layout", ...DEFAULT_LAYOUT, slots: { ...slots, ...added } };
  }
  const { slots } = DEFAULT_LAYOUT;
  if (!tidy) return { type: "layout", ...DEFAULT_LAYOUT };
  const without = (slot: string, id: string) => (slots[slot] ?? []).filter((x) => x !== id);
  return {
    type: "layout",
    slots: {
      ...slots,
      "titlebar.right": without("titlebar.right", "titlebar.pending"),
      "statusbar.left": ["statusbar.version", ...(slots["statusbar.left"] ?? [])],
      "statusbar.right": without("statusbar.right", "statusbar.version"),
    },
    changes: [
      { id: "titlebar.pending", by: MOCK_TIDY.id, to: null, order: 0 },
      { id: "statusbar.version", by: MOCK_TIDY.id, to: "statusbar.left", order: 0 },
    ],
    problems: [],
  };
}

/** Why the fake service cannot be shared (29.12): the service's own words. */
export const MOCK_UNSHAREABLE = "Only the Hive of a remote Linux host can be shared";

/** The fake owner's login name and groups (29.12). */
export const MOCK_OWNER = "dev";
export const MOCK_GROUPS = ["dev", "team"];

/** Why the fake service refuses a Sharing list (29.12), as `hive::sharing::check` would. */
export function mockSharingError(sharing: Sharing): string | null {
  if (sharing.on && !sharing.group) return "Pick the Unix group your teammates are in";
  if (sharing.group && !MOCK_GROUPS.includes(sharing.group)) {
    return `You are not in the group "${sharing.group}"`;
  }
  for (const p of sharing.people) {
    if (!/^[a-z_][a-z0-9_-]{0,31}$/.test(p.login)) {
      return `The login name "${p.login}" may hold only a-z, 0-9, _ and -, and starts with a letter or _`;
    }
    if (p.login === MOCK_OWNER) return `${p.login} is you: this Hive is yours`;
  }
  return null;
}

/**
 * `MOCK_SHARED_TERMINALS` as the fake service lists them (29.14a): each in a worktree of the
 * first project, in turn, so the sidebar shows them where the mock's projects are.
 */
export function sharedHere(projects: Project[]): SharedTerminal[] {
  const worktrees = projects[0]?.worktrees ?? [];
  return MOCK_SHARED_TERMINALS.map((t, i) => {
    const worktree = worktrees[i % Math.max(worktrees.length, 1)]?.path ?? t.worktree;
    return { ...t, worktree, cwd: worktree ?? t.cwd };
  });
}

export function createMockTransport(
  scenario: string | null = null,
  cast: string | null = null,
  options: MockOptions = {},
): Transport {
  let send: (message: ServiceMessage) => void = () => {};
  const projects = scenario === "empty" ? [] : (options.repos ?? MOCK_REPOS.slice(0, 2));
  if (scenario === "states") {
    const shop = projects[0] as Project;
    projects[0] = { ...shop, worktrees: [...shop.worktrees, worktree(shop.path, "tests-login")] };
  }
  const find = (id: string) => projects.find((p) => p.id === id);
  // Spaces as `hive::spaces` keeps them: every project starts in "Default".
  const noEnv = {
    git_name: null,
    git_email: null,
    gh_account: null,
    claude_account: null,
  };
  // Two accounts logged in to `gh`, as the human has (9.30); "mock-work" is active.
  const ghLogins: GhLogin[] = ["mock-personal", "mock-work"].map((login) => ({
    host: "github.com",
    login,
    active: login === "mock-work",
    logged_in: true,
  }));
  // Each other gh config folder (24.13) has one account, named after it: `mock-gh-work`.
  const folderLogins = new Map<string, GhLogin[]>();
  const loginsIn = (dir: string | null) => {
    if (dir === null) return ghLogins;
    const login = `mock-${dir
      .split("/")
      .pop()
      ?.replace(/[^\w-]/g, "")}`;
    const logins = folderLogins.get(dir) ?? [
      { host: "github.com", login, active: true, logged_in: true },
    ];
    folderLogins.set(dir, logins);
    return logins;
  };
  const sendGhAccounts = (gh_config_dir: string | null) =>
    later({
      type: "gh_accounts",
      gh_config_dir,
      accounts: structuredClone(loginsIn(gh_config_dir)),
      problem: null,
    });
  let spaces: Space[] = [
    { id: "default", name: "Default", projects: projects.map((p) => p.id), env: noEnv },
  ];
  let current = "default";
  let made = 0;
  // The folders made by `create_dir` and `create_project` (23.2), listed with the fake ones.
  const madeDirs: string[] = [];
  const isDir = (path: string) =>
    [...MOCK_FOLDERS, ...madeDirs].some((f) => f === path || f.startsWith(`${path}/`));
  /** Where `name` goes in `parent`, or why not, as `hive::dirs::target` and `make` say. */
  const newDir = (parent: string, name: string) => {
    const base = parent.replace(/\/+$/, "");
    const path = `${base}/${name}`;
    const nameError = mockNameError(name);
    if (nameError) return { path, error: "invalid_name" as const, message: nameError };
    if (!isDir(base)) {
      const message = `cannot open ${base}: No such file or directory (os error 2)`;
      return { path, error: "not_found" as const, message };
    }
    if (isDir(path))
      return { path, error: "name_taken" as const, message: `${path} already exists` };
    return { path, error: null, message: "" };
  };
  const space = (id: string) => spaces.find((x) => x.id === id);
  const sendSpaces = () => later({ type: "spaces", spaces: structuredClone(spaces), current });
  // As the service: a space's Claude account is one of the accounts, or the default one (22.5).
  const unknownAccount = ({ claude_account: dir, gh_account }: SpaceEnv) => {
    const gh = gh_account?.config_dir;
    if (dir && !settings.claude.accounts.some((a) => a.config_dir === dir)) {
      return `No Claude account has the folder ${dir}`;
    }
    // As the service (24.13): only a gh config folder of the settings'.
    return gh && !settings.gh.config_dirs.includes(gh)
      ? `${gh} is not a gh config folder of Settings → Accounts: add it there first`
      : null;
  };
  // As the service: a refusal changes nothing; otherwise the spaces are sent.
  const changeSpaces = (change: () => string | null) => {
    const message = change();
    if (message) return later({ type: "space_failed", message });
    sendSpaces();
    sendUsage();
  };
  const ids = options.ids ?? { last: 0 };
  type MockTerminal = {
    onData: (bytes: Uint8Array) => void;
    line: string;
    cwd: string;
    agent: string | null;
    /** Its `CLAUDE_CONFIG_DIR` (12.2): the account asked for, else the current one. */
    claude: string | null;
    /**
     * The bytes typed that its program has not read, once `sleep` runs (it reads none): past
     * `INPUT_CAP` input is refused, as the service does (Q17). Absent while the shell reads.
     */
    unread?: number;
  };
  const terminals = new Map<number, MockTerminal>();
  /** The shared terminals this app watches (29.14a), by the id it knows each by. */
  const watching = new Map<number, SharedTerminal>();
  /** Tells the UI who drives terminal `id` now (29.14b). */
  const drove = (id: number, driver: string, name: string, you: boolean) => {
    const shared = watching.get(id);
    const [terminal, cols, rows] = shared ? [shared.id, shared.cols, shared.rows] : [id, 80, 24];
    later({ type: "driving", channel: id, terminal, driver, driver_name: name, you, cols, rows });
  };
  const encoder = new TextEncoder();
  /** Each agent's last `agent_state`, which `markAgent` (36.9) sends again. */
  const lastStates = new Map<string, AgentStateMessage>();
  /** Each agent's title, as last sent. */
  const titles = new Map<string, ServiceMessage>();
  /** The silenced spaces (36.15), and each agent's project, whose space's it is. */
  let silences: Record<string, Silence> = {};
  const agentProjects = new Map<string, string | null>();
  /** As the service: `message` with its alert held back while its agent's space is silenced. */
  const heldBack = (message: AgentStateMessage): AgentStateMessage => {
    const project = agentProjects.get(message.id);
    const silence = silences[spaces.find((x) => project && x.projects.includes(project))?.id ?? ""];
    const asks = URGENCY.indexOf(message.state) > URGENCY.indexOf("waiting_you");
    if (!silence || (silence.except_actions && asks)) return message;
    return { ...message, notify: false, quiet: true };
  };
  const later = (message: ServiceMessage) => {
    if (message.type === "agent_detected") agentProjects.set(message.id, message.project);
    if (message.type === "agent_title") titles.set(message.id, message);
    if (message.type !== "agent_state") return setTimeout(() => send(message), 0);
    lastStates.set(message.id, message);
    return setTimeout(() => send(heldBack(message)), 0);
  };
  // The app side's updates (33.17): `?mock=update` offers 9.9.9.
  const updates = mockUpdates(scenario === "update", later, () => midTurn(states.values()), {
    ...(options.restart ? { restart: options.restart } : {}),
  });
  /** Its Sharing settings (29.12). */
  let sharing: Sharing = { on: false, group: "", spaces: [], people: [] };
  const sendSharing = () =>
    later({
      type: "sharing",
      sharing,
      owner: MOCK_OWNER,
      groups: MOCK_GROUPS,
      spaces: spaces.map((space) => ({ id: space.id, name: space.name })),
      unavailable: options.shareable ? null : MOCK_UNSHAREABLE,
      error: null,
    });
  /** The worktree whose scripts the app last asked for (23.4), and each worktree's first port. */
  let scriptsAsked: string | null = null;
  const ports = new Map<string, number>();
  /** As the service: the project's run scripts first, then shop's repository's not replaced. */
  const scriptsOfWorktree = (path: string): ServiceMessage => {
    const project = holder(path);
    if (!project) {
      return { type: "error", message: `${path} is not a worktree of a followed project` };
    }
    const run = scriptsOf(settings, project.id).run;
    const names = new Set(run.map((r) => r.name));
    const repo = project.name === "shop" ? MOCK_REPO_SCRIPTS : [];
    const scripts: Script[] = [
      ...run.map((r) => ({ ...r, source: "settings" as const })),
      ...repo.filter((s) => !names.has(s.name)),
    ];
    const problems = repo.length ? MOCK_SCRIPT_PROBLEMS : [];
    const port = ports.get(path) ?? 20_000 + 10 * ports.size;
    ports.set(path, port);
    return { type: "scripts", path, scripts, problems, port };
  };
  const print = (id: number, text: string) => terminals.get(id)?.onData(encoder.encode(text));
  /**
   * Stand-ins for what the service reads from a terminal's OSC sequences (17.25), typed in a
   * terminal: `progress <state> <value>`, `long-command <exit> <secs>` (a long command ended)
   * and `osc-notify <title>;<body>` (a program's notification, out of view).
   */
  const shellMarks = (channel: number, line: string) => {
    const [word, ...rest] = line.split(" ");
    const args = rest.join(" ");
    const [first = "", second = ""] = args.split(word === "osc-notify" ? ";" : " ");
    if (word === "progress") {
      const state = first as ProgressState;
      later({ type: "terminal_progress", channel, state, value: Number(second) || 0 });
    } else if (word === "long-command") {
      later({ type: "command_finished", channel, exit: Number(first), secs: Number(second) });
    } else if (word === "osc-notify") {
      later({ type: "terminal_notification", channel, title: first, body: second, notify: true });
    }
  };
  let recording: Promise<ReplayEvent[]> | undefined;
  const replay = async (id: number) => {
    recording ??= loadReplay(cast);
    const events = await recording;
    const start = performance.now() + LOAD_START_MS + (id % 20) * LOAD_STAGGER_MS;
    let next = 0;
    const step = () => {
      const now = performance.now() - start;
      while (next < events.length && (events[next] as ReplayEvent).at <= now) {
        print(id, (events[next++] as ReplayEvent).data);
      }
      if (next < events.length && terminals.has(id)) {
        setTimeout(step, (events[next] as ReplayEvent).at - now);
      }
    };
    setTimeout(step, start - performance.now());
  };
  /** The closed terminals held for their Undo (36.20), each with its end's timer. */
  const held = new Map<number, ReturnType<typeof setTimeout>>();
  /** The held terminal `id` is over: it ends as a closed one. */
  const endHeld = (id: number) => {
    later({ type: "terminal_held", channel: id, held: false });
    exit(id, null);
  };
  /** Claude's prompts open in the app (38.11), by id: its Ctrl+G waits for each. */
  const prompts = new Map<string, { terminal: number; original: string; content: string }>();
  let promptsMade = 0;
  /** Nothing waits for terminal `id`'s prompts any more; prints the text each one's file has. */
  const endPrompts = (id: number) => {
    for (const [prompt, { terminal, content }] of prompts) {
      if (terminal !== id) continue;
      prompts.delete(prompt);
      print(id, `\r\nthe file has: ${content}`);
      later({ type: "prompt_ended", prompt });
    }
  };
  const exit = (id: number, code: number | null) => {
    endPrompts(id);
    clearTimeout(held.get(id));
    held.delete(id);
    const agent = terminals.get(id)?.agent;
    if (agent) {
      lastStates.delete(agent);
      later({ type: "agent_removed", channel: id, id: agent });
    }
    if (terminals.delete(id)) later({ type: "terminal_exited", channel: id, code });
  };
  // A stand-in for a `SessionStart` placed by `projects::place`: only an exact worktree path.
  const announce = (id: number, terminal: MockTerminal, session: string) => {
    const cwd = terminal.cwd;
    const project = projects.find((p) => p.worktrees.some((w) => w.path === cwd));
    const worktree = project ? cwd : null;
    terminal.agent = session;
    const placed = { project: project?.id ?? null, worktree, cwd };
    later({ type: "agent_detected", channel: id, id: terminal.agent, ...placed });
  };
  const detect = (id: number, terminal: MockTerminal, session = `mock-session-${id}`) => {
    announce(id, terminal, session);
    setState(session, "idle");
  };
  // A stand-in for a `WorktreeRemove` hook: the Claude worktree `name` goes, and the service
  // sends the new list.
  const removeWorktree = (name: string) => {
    projects.forEach((p, i) => {
      projects[i] = { ...p, worktrees: p.worktrees.filter((w) => !w.claude || w.name !== name) };
    });
    later({ type: "projects", projects });
  };
  const holder = (path: string) => projects.find((p) => p.worktrees.some((w) => w.path === path));
  // Each review's commits not brought back yet, by its path (27.4).
  const reviews = new Map<string, ReviewCommit[]>();
  const pulls = createMockPulls(later, (path) => holder(path)?.id ?? null);
  const runs = createMockRuns(later);
  /** The fake worktrees' changes as staging and commits leave them (27.6), and each one's base. */
  const changed = structuredClone(MOCK_CHANGES);
  if (scenario === "noise") {
    changed["/home/user/projects/shop/.claude/worktrees/feat-checkout"] =
      structuredClone(MOCK_NOISE);
  }
  if (scenario === "moved") Object.assign(changed, structuredClone(MOCK_MOVED));
  const bases = new Map<string, DiffBase>();
  const resend = (path: string) => later(markedChanges(path, bases.get(path) ?? "head"));
  const git = createMockGit(later, holder, changed, resend, runs);
  // The restores of the turn history (37.13) and a discard (37.15), refused while an agent works
  // there.
  const noRestore = (path: string) => {
    if (!holder(path)) return `${path} is not a worktree of a followed project`;
    const agents = [...terminals.values()].filter((t) => inside(t, path)).map((t) => t.agent);
    const states = agents.flatMap((id) => lastStates.get(id ?? "")?.state ?? []);
    return midTurn(states) > 0 ? "An agent works in this worktree: wait until its turn ends" : null;
  };
  const hunks = createMockHunks(later, (w, path) => fileAt(w, path), changed, resend, {
    why: noRestore,
    write: (w, path, text) => written.set(`${w}/${path}`, text),
  });
  const turns = mockTurns(later, changed, (path) => sinceTurn(changed, path), resend, noRestore);
  // As `Projects::linked`: only a linked worktree of a followed project.
  const linkedRefusal = (path: string) => {
    if (!holder(path)) return `${path} is not a worktree of a followed project`;
    return worktreeAt(path)?.main ? `${path} is the project's main worktree` : null;
  };
  // A terminal's shell standing in a worktree, as the service finds it in `/proc`.
  const inside = (t: MockTerminal | undefined, path: string) => `${t?.cwd}/`.startsWith(`${path}/`);
  const inUse = (path: string) => {
    const ids = [...terminals].filter(([, t]) => inside(t, path));
    if (ids.length === 0) return null;
    return `in use by ${ids.map(([id]) => `fish (${id})`).join(", ")}: close its terminals first`;
  };
  // As the service (36.20): what goes, or moves, ends the held terminals in it first.
  const endHeldIn = (path: string) => {
    for (const id of held.keys()) if (inside(terminals.get(id), path)) endHeld(id);
  };
  // As `Projects::remove_worktree`: 4.4's checks unless `force`; a worktree a review reviews
  // leaves it an ordinary worktree (its link goes).
  const removeWorktreeAt = (path: string, force: boolean) => {
    const failed = (message: string) =>
      void later({ type: "remove_worktree_failed", path, message });
    const refused = linkedRefusal(path);
    if (refused) return failed(refused);
    endHeldIn(path);
    if (!force && inUse(path)) return failed(inUse(path) as string);
    if (!force && MOCK_CHANGES[path]?.length) {
      return failed(
        `git worktree remove ${path} failed: fatal: '${path}' contains modified or untracked files, use --force to delete it`,
      );
    }
    goneAt(path);
  };
  const goneAt = (path: string) => {
    const project = holder(path) as Project;
    const worktrees = project.worktrees
      .filter((w) => w.path !== path)
      .map((w) => (w.review_of === path ? { ...w, review_of: null } : w));
    const updated = { ...project, worktrees };
    projects[projects.indexOf(project)] = updated;
    resume.moved(path, null);
    later({ type: "worktree_removed", project: updated, path });
  };
  let sessions = MOCK_SESSIONS;
  // Notes on what the fake service follows or runs (36.12).
  const usage = mockUsage(later);
  const timeline = mockTimeline(later);
  const resume = mockResume(later, (target) => {
    if (target.kind === "worktree") {
      return worktreeAt(target.path)
        ? null
        : `${target.path} is not a worktree of a followed project`;
    }
    const known =
      sessions.some((x) => x.id === target.id) ||
      [...terminals.values()].some((t) => t.agent === target.id);
    return known ? null : `no session ${target.id} in the followed projects`;
  });
  // The archived worktrees (38.13).
  const archives = mockArchives(later, {
    refused: (path) =>
      linkedRefusal(path) ??
      (worktreeAt(path)?.review_of
        ? "This is a review: bring back its changes or discard it"
        : null),
    inUse,
    worktree: (path) => worktreeAt(path),
    project: find,
    owner: (path) => holder(path)?.id ?? "",
    session: (path) => sessions.find((x) => x.worktree === path),
    remove: (path) => {
      endHeldIn(path);
      goneAt(path);
      // What ran there ended with it.
      sessions = sessions.map((x) => (x.worktree === path ? { ...x, running: false } : x));
    },
    add: (id, made) => {
      const project = find(id) as Project;
      const updated = { ...project, worktrees: [...project.worktrees, made] };
      projects[projects.indexOf(project)] = updated;
      later({ type: "worktree_created", project: updated, path: made.path, notes: [] });
    },
  });
  // What the open terminals take of the machine (37.7).
  const resources = mockResources(later, () =>
    [...terminals].map(([id, { cwd, agent }]) => {
      const titleOf = (agent: string) => {
        const sent = titles.get(agent);
        return sent?.type === "agent_title" ? sent.title : null;
      };
      return {
        id,
        cwd,
        worktree: place(cwd),
        agent: agent === null ? null : { id: agent, title: titleOf(agent) },
      };
    }),
  );
  /** Sends the current space's sessions, as the service does when asked or when they change. */
  /** The account of the space of the project holding `cwd` (22.5); one no account has is the default one. */
  const spaceAccountOf = (cwd: string) => {
    const worktree = place(cwd);
    const project = projects.find((p) => p.worktrees.some((w) => w.id === worktree));
    const top = project && (project.parent ?? project.id);
    const own = spaces.find((x) => top && x.projects.includes(top))?.env.claude_account;
    const known = settings.claude.accounts.some((a) => a.config_dir === own);
    return known ? (own ?? null) : null;
  };
  const listSessions = () => {
    const shown = sessions.filter((x) => space(current)?.projects.includes(x.project));
    later({ type: "sessions", sessions: shown, error: null, truncated: false });
  };
  /** The agent of the last OS notification (13.5). */
  let notified: string | null = null;
  /** The last menu bar icon sent (17.22). */
  let tray: Tray | null = null;
  /** The files copied in Finder, as the app side reads them (18.3): `copy-files <text>`. */
  let copied = "";
  // Kept in memory; the real service checks the ranges and saves them.
  let settings: Settings = options.settings ?? DEFAULT_SETTINGS;
  /** The account folders whose `CLAUDE.md` imports `~/.claude/CLAUDE.md` (33.22). */
  const imported = new Set<string>();
  /**
   * Each account's `CLAUDE.md` (33.22), as the service sends it: one imported has the import; a
   * folder Hive made has none yet; a folder the user chose has its own without it.
   */
  const instructionsOf = (): AccountInstructions[] =>
    settings.claude.accounts.map((a) => {
      const made = imported.has(a.config_dir);
      const state = made ? "imported" : a.hive_folder ? "missing" : "without";
      return { config_dir: a.config_dir, state, error: null };
    });
  /** As the service while the switch is on (33.22): a folder Hive made gets the import. */
  const importIntoMade = () => {
    if (!settings.claude.share_instructions) return;
    for (const a of settings.claude.accounts) if (a.hive_folder) imported.add(a.config_dir);
  };
  /** The plugins in use (31.2d): enabled, usable and not stopped (31.2f), as the service's
   * `Catalog::enabled`. */
  const pluginsInUse = (options.plugins ?? []).filter(
    (p) => p.enabled && p.usable && p.stopped === null && p.withdrawn === null,
  );
  /** Their commands as the keymap names them, `<plugin>.<id>`. */
  const pluginCommands = pluginsInUse.flatMap((p) => p.commands.map((c) => `${p.id}.${c.id}`));
  /** The settings with the keymap's problems (28.7) and the alert rules' (37.9), as sent. */
  const settingsMessage = (): ServiceMessage => ({
    type: "settings",
    settings,
    problems: [
      ...keymapProblems(settings.keymap, platform(), pluginCommands),
      ...ruleProblems(settings.agents.alert_rules),
    ],
  });
  /** Its themes folder (30.5): the built-ins, a fine theme and a broken one. */
  const themes = mockThemes();
  /**
   * The settings, then the themes and the theme shown (30.5c), then its plugins (31.2a, "Tidy
   * bar" last when in use), the plugins' grammars (31.2b) and the layout (31.2e), as the
   * service sends them.
   */
  /** Its plugins (31.2i): sent after the themes, as the service does (31.2a). */
  const plugins = mockPlugins(options.plugins);
  /**
   * The plugin `docker`'s views (31.2h), rendered while it is in use: the mock's own `docker`,
   * not one a test gave (`options.plugins`).
   */
  const dockerViews = () => !options.plugins && plugins.inUse("docker");
  const views = mockViews(later, dockerViews);
  const servers = mockServers((message) => {
    later(message);
    // The open files' line and servers follow (38.21d).
    if (message.type === "stored_server") code.storeChanged(message.server.plugin);
  }, options.wait);
  /** Hive's signed list of plugins (39.12f). */
  const list = mockList(later, options.wait);
  /** Whether the example plugin (31.2k) is in use, as last sent. */
  let example = false;
  /** The plugins' grammars: Dusk's, then the example's while it is in use. */
  const grammars = (): ServiceMessage => ({
    type: "plugin_grammars",
    grammars: example ? [...MOCK_GRAMMARS, ...MOCK_EXAMPLE.grammars] : MOCK_GRAMMARS,
  });
  /** The layout: the example's while it is in use, else the default or "Tidy bar"'s. */
  const layout = (): ServiceMessage =>
    example
      ? { type: "layout", ...MOCK_EXAMPLE.layout }
      : mockLayout(options.tidy === true, options.views === true);
  const settingsAndThemes = () => {
    later(settingsMessage());
    later(themes.themes());
    later(themes.theme(settings.appearance));
    const plugins = options.tidy ? [...(options.plugins ?? []), MOCK_TIDY] : options.plugins;
    if (plugins) later({ type: "plugins", plugins });
    later(grammars());
    later(layout());
  };
  const answer = (messages: ServiceMessage[]) => {
    for (const message of messages) later(message);
  };
  /**
   * A plugin request's answer; then, when it put the example plugin in use or out of it (31.2k),
   * what the service's read of the plugins sends again: the themes and the theme shown, the
   * grammars and the layout.
   */
  const pluginsChanged = (messages: ServiceMessage[]) => {
    answer(messages);
    const now = plugins.inUse(MOCK_EXAMPLE.plugin.id);
    if (now === example) return;
    example = now;
    themes.plugin(MOCK_EXAMPLE.theme, now);
    later(themes.themes());
    later(themes.theme(settings.appearance));
    later(grammars());
    later(layout());
  };
  // The language servers (30.2a): `trust_project` is kept in the settings, as the service does.
  const code = createMockCode(
    later,
    (path) => holder(path)?.id ?? null,
    () => settings,
    (project, change) => {
      const kept = settings.projects[project] ?? { scripts: NO_SCRIPTS };
      settings = {
        ...settings,
        projects: { ...settings.projects, [project]: { ...kept, ...change } },
      };
      later(settingsMessage());
    },
    (plugin) => servers.of(plugin),
    () => projects.filter((p) => !p.group || p.folder),
    options.remote,
  );
  // The typed line stands in for the tool call it is doing.
  const states = new Map<string, AgentState>();
  /** Each agent's background commands (28.8), as the service lists them. */
  const backgrounds = new Map<string, BackgroundCommand[]>();
  /** The agents stopped by each reason (36.11): one group each, whatever the time between them. */
  const stops = new Map<StopReason, string[]>();
  /** As the service says it: the first alerts, the others are quiet. */
  const stopOf = (id: string, reason: StopReason) => {
    const agents = [...(stops.get(reason) ?? []).filter((other) => other !== id), id];
    stops.set(reason, agents);
    const stop: Stop = { reason, group: [...stops.keys()].indexOf(reason) + 1, account: "Work" };
    return agents.length > 1 ? { stop, notify: false, quiet: true } : { stop };
  };
  /** Whether an agent of an open terminal, but `id`, is still stopped in the group of `stop`. */
  const stoppedWith = (id: string, stop: Stop) =>
    [...terminals].some(([channel, { agent }]) => {
      if (!agent || agent === id || held.has(channel)) return false;
      return lastStates.get(agent)?.stop?.group === stop.group;
    });
  const setState = (
    id: string,
    state: AgentState,
    activity: string | null = null,
    asks?: string,
  ) => {
    const alert = mockAlert(states.get(id), state);
    states.set(id, state);
    const status = agentStatus(state, activity, Date.now(), alert);
    const background = backgrounds.get(id) ?? [];
    const listed = background.length ? { background } : {};
    const asked = asks && state !== "error" ? { asks, asks_since_ms: Date.now() } : {};
    const stopped = state === "error" && asks ? stopOf(id, asks as StopReason) : {};
    later({ type: "agent_state", id, ...status, subagents: [], ...asked, ...listed, ...stopped });
    // An update waiting for the agents mid-turn looks again (33.17).
    setTimeout(updates.changed, 0);
  };
  /** The agent's state again, its background commands changed or it looks `stuck` (no alert). */
  const resendState = (id: string, stuck?: Stuck) => {
    const state = states.get(id) ?? "idle";
    const background = backgrounds.get(id) ?? [];
    const listed = background.length ? { background } : {};
    // A stuck agent is doing something, longer than its row is wide.
    const activity = "Run every test of the workspace again, then build it";
    const sign = stuck ? { stuck, activity, since_ms: Date.now() } : {};
    later({ type: "agent_state", id, ...agentStatus(state), subagents: [], ...listed, ...sign });
  };
  /**
   * Stand-ins for an agent's background commands (28.8), typed in its terminal: `bg-start <id>
   * <command>` (a `run_in_background` launch), `bg-end <id> <status> [exit]` (its end, which
   * stays listed 10 s, as the service keeps it).
   */
  const backgroundMarks = (channel: number, agent: string, line: string) => {
    const [word, id = "", ...rest] = line.split(" ");
    const listed = backgrounds.get(agent) ?? [];
    if (word === "bg-start" && id) {
      const command = rest.join(" ");
      const started: BackgroundCommand = {
        id,
        kind: "shell",
        command,
        description: null,
        by: null,
        since_ms: Date.now(),
      };
      backgrounds.set(agent, [...listed.filter((c) => c.id !== id), started]);
      resendState(agent);
    }
    const ended = listed.find((c) => c.id === id && !c.ended);
    if (word !== "bg-end" || !ended) return;
    const status = (rest[0] ?? "unknown") as BackgroundStatus;
    const exit = rest[1] === undefined ? null : Number(rest[1]);
    // As `BackgroundAlert::of`: failed, or a non-zero exit of a completed one.
    const failed = status === "failed" || (status === "completed" && !!exit);
    const alert = failed ? ("failed" as const) : ("quiet" as const);
    const end = { status, exit, ms: Date.now(), alert };
    backgrounds.set(
      agent,
      listed.map((c) => (c === ended ? { ...c, ended: end } : c)),
    );
    resendState(agent);
    const secs = Math.floor((end.ms - ended.since_ms) / 1000);
    const { since_ms: _, ...command } = ended;
    const notify = failed;
    later({
      type: "background_finished",
      channel,
      agent,
      ...command,
      status,
      exit,
      secs,
      alert,
      notify,
    });
    setTimeout(() => {
      backgrounds.set(
        agent,
        (backgrounds.get(agent) ?? []).filter((c) => c.id !== id),
      );
      resendState(agent);
    }, 10_000);
  };
  // A stand-in for `projects::place` (without resolving links): the deepest worktree holding it.
  const place = (cwd: string) =>
    projects
      .flatMap((p) => p.worktrees)
      .filter((w) => cwd === w.path || cwd.startsWith(`${w.path}/`))
      .sort((a, b) => b.path.length - a.path.length)[0]?.id ?? null;
  // Files by worktree path, and the one watched.
  const files = new Map<string, string[]>();
  let watched: string | null = null;
  let watchedBase: DiffBase = "head";
  const worktreeAt = (path: string) =>
    projects.flatMap((p) => p.worktrees).find((w) => w.path === path);
  // The ignored folders open in the watched worktree's tree (`expandIgnored`).
  let expanded: string[] = [];
  // As the service does after every refresh of the watched worktree: its files, then its changes.
  const sendFiles = (path: string) => {
    const ignored = [...MOCK_IGNORED];
    // Parents first: a folder inside counts once the one holding it is listed.
    for (const folder of [...expanded].sort()) {
      if (ignored.includes(`${folder}/`)) ignored.push(...(MOCK_IGNORED_LEVELS[folder] ?? []));
    }
    const listed = files.get(path) as string[];
    later({ type: "files", path, files: listed, ignored: ignored.sort(), truncated: false });
    // Its comments move with their code (27.3).
    if (comments.get(path)?.length) later(anchored(path));
    // A folder project's folder has no changes (23.1).
    if (!holder(path)?.folder) later(markedChanges(path, watchedBase));
  };
  // A stand-in for `hive::seen` (27.1): by `<worktree>\n<base>`, each marked file's text when
  // marked (its diff's identity here); a file written since is changed since seen.
  const seenMarks = new Map<string, Map<string, string>>();
  // Their texts then (`hive::seen_texts`, 37.12), by the same keys and the file.
  const seenTexts = new Map<string, string | null>();
  const textOf = (worktree: string, path: string) => written.get(`${worktree}/${path}`) ?? "";
  const markedChanges = (path: string, asked: DiffBase) => {
    const listed = changes(projects, path, asked, changed);
    const marks = seenMarks.get(`${path}\n${listed.base}`) ?? new Map<string, string>();
    const files = listed.files.map((f): ChangedFile => {
      const mark = marks.get(f.path);
      if (mark === undefined) return f;
      if (mark === textOf(path, f.path)) return { ...f, seen: "seen" };
      const kept = seenTexts.get(`${path}\n${listed.base}\n${f.path}`) != null;
      return { ...f, seen: "changed", ...(kept && { since_seen: true }) };
    });
    const seenBy = MOCK_SEEN_BY[path];
    return { ...listed, files, ...(seenBy && listed.files.length > 0 && { seen_by: seenBy }) };
  };
  // A stand-in for `hive::comments` (27.3): by worktree, its comments; each listing looks for a
  // comment's lines in the file's text now, nearest to where they were, else it is outdated.
  const comments = new Map<string, ReviewComment[]>();
  const linesOf = (worktree: string, path: string) => {
    const content = fileAt(worktree, path).content;
    return content == null ? null : content.replace(/\n$/, "").split("\n");
  };
  const anchored = (worktree: string) => {
    const kept = (comments.get(worktree) ?? []).map((c) => {
      const lines = linesOf(worktree, c.file) ?? [];
      const n = c.to - c.from + 1;
      const at = lines
        .map((_, i) => i)
        .filter((i) => lines.slice(i, i + n).join("\n") === c.code.join("\n"))
        .sort((a, b) => Math.abs(a + 1 - c.from) - Math.abs(b + 1 - c.from))[0];
      if (at === undefined) return { ...c, outdated: true };
      return { ...c, from: at + 1, to: at + n, outdated: false };
    });
    comments.set(worktree, kept);
    // The user is the owner here (29.17): theirs to edit, anyone's to delete.
    const sent = kept.map((c) => ({ ...c, can_edit: c.author === "you", can_delete: true }));
    return { type: "comments" as const, path: worktree, comments: sent };
  };
  const reviewOp = (worktree: string, change: (kept: ReviewComment[]) => ReviewComment[]) => {
    if (!holder(worktree)) {
      const message = `Cannot change the comment: ${worktree} is not a worktree of a followed project`;
      return void later({ type: "error", message });
    }
    anchored(worktree);
    comments.set(worktree, change(comments.get(worktree) ?? []));
    later(anchored(worktree));
  };
  // A stand-in for an agent writing a file: `touch <name>` in a worktree's terminal.
  const touch = (cwd: string, name: string) => {
    const worktree = worktreeAt(cwd);
    if (!worktree) return;
    const listed = files.get(cwd) ?? mockFiles(worktree);
    files.set(cwd, [...new Set([...listed, name])].sort());
    if (watched === cwd) sendFiles(cwd);
  };
  // Texts saved, or written by `write`, by `<worktree>/<path>`.
  const written = new Map<string, string>();
  /** The texts of `?mock=moved`'s changes (37.16), theirs alone. */
  const movedAt = (worktree: string, path: string) =>
    scenario === "moved" && worktree in MOCK_MOVED ? movedTexts(path) : null;
  const fileAt = (worktree: string, path: string): FileText => {
    const read = file(
      projects.flatMap((p) => p.worktrees.map((w) => w.path)),
      worktree,
      path,
      written,
    );
    const moved = movedAt(worktree, path);
    if (!moved) return read;
    const content = written.get(`${worktree}/${path}`) ?? moved.content;
    return { ...read, base: moved.base, content, version: content && mockVersion(content) };
  };
  /** `answer` with its base's version, as the service names it (37.16). */
  const withBaseVersion = (answer: FileText): FileText =>
    answer.base === null ? answer : { ...answer, base_version: mockVersion(answer.base) };
  /** `symbol`'s whole words in the worktree's fake files (30.3), or why it has none. */
  const referencesIn = (worktree: string, symbol: string) => {
    const shown = worktreeAt(worktree);
    if (!shown) return { files: [], error: `${worktree} is not a worktree of a followed project` };
    const found = (files.get(worktree) ?? mockFiles(shown)).map((path) => ({
      path,
      matches: wholeWords(fileAt(worktree, path).content ?? "", symbol),
    }));
    return { files: found.filter((f) => f.matches.length > 0), error: null };
  };
  // Folders created by `createFolder`, by `<worktree>/<path>` (git lists no empty folder).
  const folders = new Set<string>();
  // Moves the listed file or folder `from` (null: none) to `to` (a new folder when `folder`),
  // with what it holds and their texts, answering `done()`, or why not.
  const fileOp = (
    worktree: string,
    from: string | null,
    to: string,
    name: string,
    done: () => ServiceMessage,
    folder = false,
  ) => {
    const shown = worktreeAt(worktree);
    const listed = shown ? (files.get(worktree) ?? mockFiles(shown)) : [];
    const under = (at: string) => (p: string) => p === at || p.startsWith(`${at}/`);
    const taken = listed.some(under(to)) || folders.has(`${worktree}/${to}`);
    const known = from !== null && (listed.some(under(from)) || folders.has(`${worktree}/${from}`));
    const message = !shown
      ? `${worktree} is not a worktree of a followed project`
      : ["", ".", ".."].includes(name) || name.includes("/")
        ? "not a valid file name"
        : taken
          ? `${name} already exists`
          : from !== null && !known
            ? `${from} does not exist`
            : from !== null && under(from)(to)
              ? "a folder cannot go into itself"
              : null;
    if (message) return void later({ type: "file_op_failed", worktree, message });
    later(done());
    if (folder) return void folders.add(`${worktree}/${to}`);
    const moved = (p: string) => (from !== null && under(from)(p) ? to + p.slice(from.length) : p);
    for (const p of listed.filter((p) => moved(p) !== p)) {
      written.set(`${worktree}/${moved(p)}`, fileAt(worktree, p).content ?? "");
    }
    for (const f of [...folders].filter((f) => f.startsWith(`${worktree}/`))) {
      const path = f.slice(worktree.length + 1);
      if (moved(path) === path) continue;
      folders.delete(f);
      folders.add(`${worktree}/${moved(path)}`);
    }
    const created = from === null ? [to] : [];
    files.set(worktree, [...listed.map(moved), ...created].sort());
    if (watched === worktree) sendFiles(worktree);
  };
  // A stand-in for an agent editing a file: `write <path> <text>` in a worktree's terminal.
  const write = (cwd: string, args: string) => {
    const [path = "", ...words] = args.split(" ");
    written.set(`${cwd}/${path}`, `${words.join(" ")}\n`);
    if (watched === cwd) sendFiles(cwd);
  };

  // `?mock=choose` plays the first run on Windows with WSL (12.5.4): asked where the service
  // runs, it starts only once a mode is chosen, a native one without a distribution.
  let mode: AppMode | null = null;
  const handshake = () => {
    const failure = HANDSHAKE[scenario ?? ""];
    const welcome = { ...WELCOME, version: updates.version };
    later(failure ?? (mode === "native" ? { ...welcome, distro: null } : welcome));
    if (failure) return;
    updates.connected();
    settingsAndThemes();
    // The plugins after the themes (31.2a); a reloaded UI keeps the ones it has, and "Tidy bar"
    // (31.2e) is sent with them by `settingsAndThemes`.
    if (!options.plugins && !options.tidy) answer(plugins.messages());
    later({ type: "element_picker", ready: true });
    sendSpaces();
    later({ type: "projects", projects });
    resume.welcome();
    if (scenario === "states") {
      for (const m of mockStates()) later(m);
      later({ type: "subagent_worktrees", worktrees: [MOCK_OWN_WORKTREE] });
    }
    if (scenario === "conflicts") later(MOCK_CONFLICTS);
    if (scenario === "shared") later({ type: "terminals", terminals: sharedHere(projects) });
    sendUsage(true);
  };
  // The current space's account's windows (12.1, 22.5), when they changed: the default
  // account's session window resets in 2 hours and its weekly one (15.3) in 3 days; another
  // account has none yet.
  let usageOther = false;
  function sendUsage(always = false) {
    const now = Math.floor(Date.now() / 1000);
    const own = space(current)?.env.claude_account;
    const other = settings.claude.accounts.some((a) => a.config_dir === own);
    if (!always && other === usageOther) return;
    usageOther = other;
    const usage = other ? null : { used_percentage: 42, resets_at: now + 2 * 3600 };
    const week = other ? null : { used_percentage: 41, resets_at: now + 3 * 86400 };
    later({ type: "session_usage", usage, week });
  }

  const askPage = mockPage();
  return {
    async connect(onMessage) {
      send = onMessage;
      // What the session before it held ended with it (36.20).
      for (const [id, timer] of held) {
        clearTimeout(timer);
        terminals.delete(id);
      }
      held.clear();
      if (scenario === "choose") later({ type: "app_mode", mode, wsl: true });
      if (scenario !== "choose" || mode) handshake();
    },
    // The fake service links to no host; `?mock=remote` adds one (`mockHosts.ts`).
    async reconnectHost() {},
    async restartRemote() {},
    async byeHosts() {},
    async setMode(next) {
      mode = next;
      later({ type: "app_mode", mode, wsl: true });
      handshake();
    },
    async listProjects() {
      sendSpaces();
      later({ type: "projects", projects });
    },
    async createSpace(name, env) {
      changeSpaces(() => {
        if (!name.trim()) return "Enter a name for the space";
        if (unknownAccount(env)) return unknownAccount(env);
        current = `space-${++made}`;
        spaces = [...spaces, { id: current, name: name.trim(), projects: [], env }];
        return null;
      });
    },
    async updateSpace(id, name, env) {
      changeSpaces(() => {
        const found = space(id);
        if (!found) return `no space "${id}"`;
        if (!name.trim()) return "Enter a name for the space";
        if (unknownAccount(env)) return unknownAccount(env);
        Object.assign(found, { name: name.trim(), env });
        return null;
      });
    },
    async deleteSpace(id) {
      changeSpaces(() => {
        const found = space(id);
        if (!found) return `no space "${id}"`;
        if (found.projects.length > 0) {
          return `${found.name} has projects: only an empty space can be deleted`;
        }
        if (spaces.length === 1) return "the last space cannot be deleted";
        spaces = spaces.filter((x) => x !== found);
        if (current === id) current = (spaces[0] as Space).id;
        return null;
      });
    },
    async listClaudeLogins() {
      // The default account has logged in; an account added in the mock never has.
      const accounts = settings.claude.accounts.map((a) => ({
        config_dir: a.config_dir,
        name: a.name,
        logged_in: false,
      }));
      const main = { config_dir: null, name: settings.claude.default_name, logged_in: true };
      // It has a `claude` unless told otherwise (27.11).
      later({ type: "claude_logins", logins: [main, ...accounts], claude: options.claude ?? true });
    },
    async listGhAccounts(ghConfigDir) {
      sendGhAccounts(ghConfigDir);
    },
    async getSharing() {
      sendSharing();
    },
    async setSharing(_host, next) {
      const message = options.shareable ? mockSharingError(next) : MOCK_UNSHAREABLE;
      if (message !== null) {
        later({ type: "sharing_failed", message });
        return;
      }
      sharing = next;
      sendSharing();
    },
    async switchGhAccount(ghConfigDir, account) {
      for (const l of loginsIn(ghConfigDir)) {
        l.active = l.login === account.login && l.host === account.host;
      }
      sendGhAccounts(ghConfigDir);
    },
    async getGhIdentity(ghConfigDir, account) {
      // As GitHub answers `gh api user`: a logged-in account's login and its noreply email.
      const logins = loginsIn(ghConfigDir);
      const at = logins.findIndex((l) => l.login === account.login && l.host === account.host);
      if (at < 0) {
        const message = `Could not get the identity of ${account.login} on ${account.host}: gh gave no usable token for ${account.login} on ${account.host}`;
        later({ type: "gh_identity_failed", account, message });
      } else {
        const email = `${1001 + at}+${account.login}@users.noreply.${account.host}`;
        later({ type: "gh_identity", account, name: account.login, email });
      }
    },
    listPulls: pulls.listPulls,
    openPull: pulls.openPull,
    pickElement: async (port, ask) => askPage(port, ask),
    sincePress: async () => null,
    async quoteForAgent(id, quote) {
      later({ type: "quoted", id, paste: mockPaste(quote), error: null });
    },
    async showQuote(id, quote) {
      later({ type: "quote_shown", id, text: mockPaste(quote) });
    },
    async actOnPull(project, number, action) {
      // A checkout is a new worktree `pr-<number>`, as the service makes it.
      if (action.kind === "checkout") return this.createWorktree(project, `pr-${number}`, null);
      pulls.act(project, number, action);
    },
    createPull: pulls.createPull,
    listRuns: runs.listRuns,
    openRun: runs.openRun,
    openJobLog: runs.openJobLog,
    actOnRun: runs.actOnRun,
    async selectSpace(id) {
      changeSpaces(() => {
        if (!space(id)) return `no space "${id}"`;
        current = id;
        return null;
      });
    },
    // As the service (36.15): its silences sent at each change, also when one's time comes.
    async silenceSpace(id, silence) {
      if (!space(id)) {
        return void later({ type: "space_failed", message: "That space is no longer there" });
      }
      const change = (next: Silence | null) => {
        const { [id]: _, ...others } = silences;
        silences = next ? { ...others, [id]: next } : others;
        later({ type: "silences", spaces: silences });
      };
      change(silence);
      if (!silence?.until_ms) return;
      setTimeout(() => silences[id] === silence && change(null), silence.until_ms - Date.now());
    },
    async getSettings() {
      settingsAndThemes();
    },
    async setSettings(next) {
      // As the service (30.5c): a theme key changed to an id with no theme is refused.
      const keys = ["theme", "dark_theme", "light_theme"] as const;
      const changed = keys.filter((k) => next.appearance[k] !== settings.appearance[k]);
      const missing = changed.map((k) => next.appearance[k]).find((id) => !themes.has(id));
      if (missing && missing !== "system") {
        later({ type: "settings_failed", message: `No theme ${missing} in ~/.hive/themes` });
        return;
      }
      const refused = refusedRule(next.agents.alert_rules, settings.agents.alert_rules);
      if (refused) {
        later({ type: "settings_failed", message: refused });
        return;
      }
      // As the service: an account a space uses is not removed (22.5), and an empty default
      // account name is "Default".
      const { accounts, default_name } = next.claude;
      const gone = settings.claude.accounts.filter(
        (a) => !accounts.some((b) => b.config_dir === a.config_dir),
      );
      for (const a of gone) {
        const user = spaces.find((x) => x.env.claude_account === a.config_dir);
        if (user) {
          const message = `${a.name} is the Claude account of the space ${user.name}: choose another one for it first`;
          later({ type: "settings_failed", message });
          return;
        }
      }
      // So with a gh config folder a space's account is in (24.13).
      const dirs = next.gh.config_dirs.map((d) => d.replace(/(.)\/+$/, "$1"));
      for (const dir of settings.gh.config_dirs.filter((d) => !dirs.includes(d))) {
        const user = spaces.find((x) => x.env.gh_account?.config_dir === dir);
        if (user) {
          const message = `The GitHub account of the space ${user.name} is in ${dir}: choose another one for it first`;
          later({ type: "settings_failed", message });
          return;
        }
      }
      // A folder's trailing `/` goes, a root stays (22.2).
      const kept = accounts.map((a) => ({
        ...a,
        config_dir: a.config_dir.replace(/(.)\/+$/, "$1"),
      }));
      const claude = { ...next.claude, accounts: kept, default_name: default_name || "Default" };
      const before = settings;
      settings = { ...next, claude, gh: { config_dirs: dirs } };
      importIntoMade();
      later(settingsMessage());
      if (changed.length > 0) later(themes.theme(settings.appearance));
      // As the service: diagnostics turned off are taken away (30.4b).
      code.settingsChanged(before);
      // As the service: the scripts the app has follow the settings (23.4).
      if (scriptsAsked) later(scriptsOfWorktree(scriptsAsked));
    },
    async createAccount(name) {
      // As the service: its letters and digits, lowercase, `-` between them (22.3).
      const slug = name
        .toLowerCase()
        .replace(/[^\p{L}\p{N}]+/gu, "-")
        .replace(/^-|-$/g, "");
      const config_dir = `${MOCK_ACCOUNTS_DIR}/${slug}`;
      const { accounts, default_name } = settings.claude;
      const message = !slug
        ? `"${name}" cannot name a folder: give the account a letter or a digit`
        : name === default_name || accounts.some((a) => a.name === name)
          ? `Another account is named ${name}`
          : accounts.some((a) => a.config_dir === config_dir)
            ? `${config_dir} exists already: give the account another name`
            : null;
      if (message) {
        later({ type: "settings_failed", message });
        return;
      }
      const account = { name, config_dir, hive_folder: true };
      settings = { ...settings, claude: { ...settings.claude, accounts: [...accounts, account] } };
      importIntoMade();
      later(settingsMessage());
    },
    async removeAccount(configDir, deleteFolder) {
      const { accounts } = settings.claude;
      const account = accounts.find((a) => a.config_dir === configDir);
      if (!account || (deleteFolder && !account.hive_folder)) {
        const message = account
          ? `Hive did not make ${configDir}: it is never deleted`
          : `No Claude account has the folder ${configDir}`;
        later({ type: "settings_failed", message });
        return;
      }
      // As `set_settings`: refused for an account a space uses (22.5), before any delete.
      const kept = accounts.filter((a) => a !== account);
      return this.setSettings({ ...settings, claude: { ...settings.claude, accounts: kept } });
    },
    async openSettingsFile() {
      const windows_path = "\\\\wsl.localhost\\Ubuntu\\home\\mock\\.config\\hive\\settings.json";
      later({
        type: "editor_target",
        worktree: "",
        path: "",
        reveal: false,
        windows_path,
        error: null,
      });
    },
    async listThemes() {
      later(themes.themes());
    },
    async createTheme(id, name, extends_) {
      const path = `themes/${id}.json`;
      const error = themes.has(id) ? `${id}.json already exists` : null;
      if (!error) {
        themes.create(id, name, extends_);
        later(themes.themes());
      }
      const windows_path = error ? null : `/home/mock/.hive/${path}`;
      later({ type: "editor_target", worktree: "", path, reveal: false, windows_path, error });
    },
    async openTheme(id) {
      const path = `themes/${id}.json`;
      const error = themes.builtin(id)
        ? `${id} is a built-in theme: make a new theme that extends it`
        : themes.has(id)
          ? null
          : `No theme ${id} in ~/.hive/themes`;
      const windows_path = error ? null : `/home/mock/.hive/${path}`;
      later({ type: "editor_target", worktree: "", path, reveal: false, windows_path, error });
    },
    async showPluginViews(shown) {
      views.show(shown);
    },
    async pluginAction(plugin, view, action) {
      views.act(plugin, view, action);
    },
    async runPluginCommand(plugin, command) {
      // Docker's `restart` runs (31.2h: its status item's click); any other, as the service
      // before 31.2f ran plugins' code: never run, and why.
      if (plugin === "docker" && command === "restart" && dockerViews()) return views.restart();
      const owner = pluginsInUse.find((p) => p.id === plugin);
      const found = owner?.commands.find((c) => c.id === command);
      const message =
        owner && found
          ? `${owner.name}: ${found.label}: the plugin is not running`
          : `No plugin in use has the command ${JSON.stringify(`${plugin}.${command}`)}`;
      later({ type: "plugin_command_failed", plugin, command, message });
    },
    async openThemesFolder() {
      const windows_path = "/home/mock/.hive/themes";
      later({
        type: "editor_target",
        worktree: "",
        path: "themes",
        reveal: false,
        windows_path,
        error: null,
      });
    },
    async installPlugin(from) {
      answer(plugins.install(from));
    },
    async confirmPlugin(review) {
      pluginsChanged(plugins.confirm(review));
    },
    async cancelPlugin(review) {
      plugins.cancel(review);
    },
    async removePlugin(id) {
      pluginsChanged(plugins.remove(id));
    },
    async enablePlugin(id, enabled) {
      pluginsChanged(plugins.enable(id, enabled));
    },
    async grantPlugin(id, permission, granted) {
      answer(plugins.grant(id, permission, granted));
    },
    async checkPluginUpdates() {
      answer(plugins.updates());
    },
    async getPluginLog(id) {
      answer(plugins.log(id));
    },
    async listStoredServers() {
      later({ type: "stored_servers", servers: servers.all() });
    },
    async installServer(plugin) {
      servers.install(plugin);
    },
    async cancelServer(plugin) {
      servers.cancel(plugin);
    },
    async removeServer(plugin) {
      servers.remove(plugin);
    },
    async readPluginList(why) {
      list.read(why);
    },
    async installListed(id, shown) {
      list.install(id, shown);
    },
    async cancelListed(id) {
      list.cancel(id);
    },
    async getDiagnostics() {
      later({ type: "diagnostics", ...MOCK_DIAGNOSTICS });
    },
    async getShared() {
      later({ type: "shared", ...MOCK_SHARED, instructions: instructionsOf() });
    },
    async importInstructions(configDir) {
      // As the service (33.22): only an account's, whatever the switch says; another folder
      // gets an entry saying why, for the row clicked.
      const known = settings.claude.accounts.some((a) => a.config_dir === configDir);
      if (known) imported.add(configDir);
      const error = `No Claude account has the folder ${configDir}`;
      const refused: AccountInstructions[] = known
        ? []
        : [{ config_dir: configDir, state: "unreadable", error }];
      const instructions = [...instructionsOf(), ...refused];
      later({ type: "shared", ...MOCK_SHARED, instructions });
    },
    async listUninstall(keepData, accounts) {
      later({ type: "uninstall_list", ...mockUninstall(keepData, accounts) });
    },
    async uninstall() {
      // The mock removes nothing (23.5).
      later({ type: "uninstalled", failed: [] });
    },
    async openShared() {
      const windows_path = "\\\\wsl.localhost\\Ubuntu\\home\\mock\\.local\\share\\hive\\shared";
      later({
        type: "editor_target",
        worktree: "",
        path: "shared",
        reveal: false,
        windows_path,
        error: null,
      });
    },
    async checkUpdate(manual) {
      updates.check(manual === true);
    },
    async installUpdate(whenIdle) {
      updates.install(whenIdle === true);
    },
    async cancelUpdate() {
      updates.cancel();
    },
    async unsavedEdits(count) {
      updates.unsaved(count);
    },
    // The browser shows none; `notification-click` typed in a terminal stands in for a click on
    // the last one.
    async showNotification(_title, _body, agent) {
      notified = agent;
    },
    // `?mock=denied`: notifications are turned off, as macOS's settings can say.
    async checkNotifications() {
      const permission = scenario === "denied" ? "denied" : "granted";
      later({ type: "notification_permission", permission });
    },
    async openNotificationSettings() {},
    // `?mock=denied`: Screen Recording not granted, as in the report that asked for this (25.5).
    async checkTerminalPermissions() {
      later({
        type: "terminal_permissions",
        screen_recording: scenario === "denied" ? "denied" : "granted",
        accessibility: "granted",
      });
    },
    async openPrivacySettings() {},
    // The browser plays the tone itself.
    async playTone() {
      throw new Error("mock: no app to play the tone");
    },
    // The browser has no menu bar; `tray-click` typed in a terminal stands in for choosing the
    // first pending agent in the last tray's menu.
    async setTray(shown) {
      tray = shown;
    },
    async pastedFiles() {
      return copied;
    },
    async addProject(asked) {
      // As the service, which reads the folder, a path that ends in its separator too.
      const path = asked.replace(/(.)\/$/, "$1");
      if (path === MOCK_HOME) {
        const message = `${path} is the home folder: Hive does not follow it; choose a folder in it`;
        return void later({ type: "add_project_failed", path, error: "protected_folder", message });
      }
      // The group (14.1), and the folder project (23.1): the list comes before it.
      if (path === MOCK_GROUP_PATH || path === MOCK_FOLDER_PATH) {
        const owner = spaces.find((x) => x.projects.includes(path));
        if (owner && owner.id !== current) {
          const message = `${path} is already in the space ${owner.name}`;
          return void later({ type: "add_project_failed", path, error: "in_other_space", message });
        }
        if (!owner) {
          projects.push(...(path === MOCK_GROUP_PATH ? MOCK_GROUP : [MOCK_FOLDER]));
          const here = space(current) as Space;
          here.projects.push(path);
          here.groups = [...(here.groups ?? []), path];
        }
        sendSpaces();
        later({ type: "projects", projects: structuredClone(projects) });
        return void later({ type: "project_added", project: find(path) as Project });
      }
      const repo = MOCK_REPOS.find((p) => p.path === path);
      if (!repo) {
        const message = `cannot open ${path}: No such file or directory (os error 2)`;
        return void later({ type: "add_project_failed", path, error: "not_found", message });
      }
      const owner = spaces.find((x) => x.projects.includes(path));
      if (owner && owner.id !== current) {
        const message = `${path} is already in the space ${owner.name}`;
        return void later({ type: "add_project_failed", path, error: "in_other_space", message });
      }
      if (!owner) {
        projects.push(repo);
        space(current)?.projects.push(path);
      }
      sendSpaces();
      later({ type: "project_added", project: find(path) as Project });
    },
    async removeProject(id) {
      const project = find(id);
      const inGroup =
        project?.parent &&
        `${id} is in the group ${project.parent}: remove the group to stop following it`;
      // As `Projects::leaving`: a group goes with its repositories; one of a group does not go,
      // and its closed terminals stay held.
      if (!inGroup)
        for (const p of projects.filter((p) => p.id === id || p.parent === id))
          for (const w of p.worktrees) endHeldIn(w.path);
      const busy = project?.worktrees.map((w) => inUse(w.path)).find((m) => m !== null);
      const refused = project ? inGroup || busy : `${id} is not a followed project`;
      if (refused) return void later({ type: "remove_project_failed", id, message: refused });
      // A group goes with its repositories, removed before it (14.1).
      const removed = projects.filter((p) => p.parent === id).concat(project as Project);
      for (const p of removed) projects.splice(projects.indexOf(p), 1);
      for (const x of spaces) {
        x.projects = x.projects.filter((p) => p !== id);
        x.groups = x.groups?.filter((p) => p !== id);
      }
      sendSpaces();
      if (settings.projects[id]) {
        const { [id]: _, ...rest } = settings.projects;
        settings = { ...settings, projects: rest };
        later(settingsMessage());
      }
      for (const p of removed) later({ type: "project_removed", id: p.id });
    },
    // A stand-in for `git init` and the watch of the folder that sees it (23.1).
    async initGit(id) {
      const at = projects.findIndex((p) => p.id === id && p.folder);
      if (at < 0) return void later({ type: "error", message: `${id} is not a folder project` });
      projects[at] = mockProject(id, (projects[at] as Project).name, []);
      for (const x of spaces) x.groups = x.groups?.filter((p) => p !== id);
      later({ type: "projects", projects: structuredClone(projects) });
    },
    async listDirs(path, windows, hidden) {
      later({ type: "dirs", ...mockDirs(path, windows, mode === "native", hidden, madeDirs) });
    },
    async createDir(parent, name) {
      const { path, error, message } = newDir(parent, name);
      if (error) return void later({ type: "create_dir_failed", parent, name, message });
      madeDirs.push(path);
      later({ type: "dir_created", parent, name });
    },
    // As the service: the folder made, `git init` in it when asked, then followed (23.2).
    async createProject(parent, name, git) {
      const made = newDir(parent, name);
      const { path } = made;
      if (path.startsWith(`${MOCK_CLAUDE_DIR}/`)) {
        const message = `${path} is in Claude's folder: Hive does not follow it; choose a folder in it`;
        return void later({ type: "add_project_failed", path, error: "protected_folder", message });
      }
      if (made.error) {
        const { error, message } = made;
        return void later({ type: "add_project_failed", path, error, message });
      }
      madeDirs.push(path);
      const folder = structuredClone(MOCK_FOLDER);
      const worktree = { ...(folder.worktrees[0] as Worktree), id: path, name, path };
      const created = git
        ? mockProject(path, name, [])
        : { ...folder, id: path, name, path, worktrees: [worktree] };
      projects.push(created);
      const here = space(current) as Space;
      here.projects.push(path);
      if (!git) here.groups = [...(here.groups ?? []), path];
      sendSpaces();
      if (!git) later({ type: "projects", projects: structuredClone(projects) });
      later({ type: "project_created", project: structuredClone(created), path });
    },
    async listBranches(project) {
      // A project added since, or another host's, has its main branch only.
      const branches = MOCK_BRANCHES[project] ?? { local: ["main"], remote: [] };
      const answer = find(project)
        ? { ...branches, current: "main", error: null }
        : { local: [], remote: [], current: null, error: `${project} is not a followed project` };
      later({ type: "branches", project, ...answer });
    },
    async validateWorktreeName(project, name) {
      const shown = name || "<name>";
      const folder = `.claude/worktrees/${shown}/`;
      const error = nameError(find(project) as Project, name);
      later({
        type: "worktree_name_validated",
        project,
        name,
        folder,
        branch: `worktree-${shown}`,
        error,
      });
    },
    async createWorktree(id, name) {
      const project = find(id) as Project;
      const message = nameError(project, name);
      if (message)
        return void later({ type: "create_worktree_failed", project: id, name, message });
      const updated = { ...project, worktrees: [...project.worktrees, worktree(id, name)] };
      projects[projects.indexOf(project)] = updated;
      const path = worktree(id, name).path;
      later({ type: "worktree_created", project: updated, path, notes: [] });
    },
    async createIssueWorktree(id, number) {
      const name = MOCK_ISSUES[number];
      const project = find(id) as Project;
      const message = name
        ? nameError(project, name)
        : `gh issue view failed: GraphQL: Could not resolve to an issue with the number of ${number}. (repository.issue)`;
      if (message) {
        return void later({
          type: "create_worktree_failed",
          project: id,
          name: `#${number}`,
          message,
        });
      }
      const made = { ...worktree(id, name), branch: name };
      const updated = { ...project, worktrees: [...project.worktrees, made] };
      projects[projects.indexOf(project)] = updated;
      later({ type: "worktree_created", project: updated, path: made.path, notes: [] });
    },
    async removeWorktree(path, force) {
      removeWorktreeAt(path, force);
    },
    ...archives,
    // As `hive::review` (27.4): a review on `review-<name>`, its commits `MOCK_REVIEW_COMMITS`;
    // a fast-forward into a linked worktree's branch, a merge commit into the main one's.
    async createReview(path) {
      const reviewed = worktreeAt(path);
      const project = holder(path);
      if (!reviewed || !project) {
        const message = `${path} is not a worktree of a followed project`;
        return void later({ type: "create_worktree_failed", project: "", name: path, message });
      }
      if (!reviewed.branch) {
        const message = `${reviewed.name} is detached: there is no branch to review`;
        return void later({
          type: "create_worktree_failed",
          project: project.id,
          name: path,
          message,
        });
      }
      const base = mockReviewName(reviewed.name);
      const taken = (n: string) => project.worktrees.some((w) => w.name === n);
      let name = base;
      for (let i = 2; taken(name); i++) name = `${base}-${i}`;
      // Its reviewer's two commits, not on the main worktree's branch.
      const fresh = worktree(project.id, name);
      const status = fresh.status && { ...fresh.status, ahead: 2, merged: false };
      const made: Worktree = { ...fresh, branch: name, review_of: path, status };
      reviews.set(made.path, [...MOCK_REVIEW_COMMITS]);
      const updated = { ...project, worktrees: [...project.worktrees, made] };
      projects[projects.indexOf(project)] = updated;
      later({ type: "worktree_created", project: updated, path: made.path, notes: [] });
    },
    async planBringBack(path) {
      const review = worktreeAt(path);
      const reviewed = review?.review_of ? worktreeAt(review.review_of) : undefined;
      if (!review || !reviewed) {
        const error = `${review?.name ?? path} is not a review`;
        return void later({ type: "bring_back_plan", path, plan: null, error });
      }
      const commits = reviews.get(path) ?? [];
      const plan = {
        reviewed: reviewed.path,
        into: reviewed.branch ?? "",
        base: MOCK_REVIEW_BASE,
        branch: review.branch ?? "",
        tip: commits[0]?.id ?? "0000000",
        commits,
        total: commits.length,
        fast_forward: !reviewed.main,
      };
      later({ type: "bring_back_plan", path, plan, error: null });
    },
    async bringBack(path, into, base, tip) {
      const failed = (message: string) => void later({ type: "bring_back_failed", path, message });
      const review = worktreeAt(path);
      const reviewed = review?.review_of ? worktreeAt(review.review_of) : undefined;
      if (!review || !reviewed) return failed(`${review?.name ?? path} is not a review`);
      // Untracked files are no changes (`hive::review::clean`).
      for (const w of [review, reviewed]) {
        if (MOCK_CHANGES[w.path]?.some((f) => f.status !== "untracked")) {
          return failed(`${w.name} has uncommitted changes: commit or discard them first`);
        }
      }
      const commits = reviews.get(path) ?? [];
      if (commits.length === 0) {
        return failed(
          `nothing to bring back: every commit of ${review.branch} is on ${reviewed.branch}`,
        );
      }
      if (into !== reviewed.branch || base !== MOCK_REVIEW_BASE || commits[0]?.id !== tip) {
        return failed(`${review.branch} changed since the commits were shown: look again`);
      }
      reviews.set(path, []);
      const project = holder(path) as Project;
      const fast_forward = !reviewed.main;
      later({ type: "brought_back", project, path, commits: commits.length, fast_forward });
    },
    async discardReview(path, force) {
      if (!worktreeAt(path)?.review_of) {
        const message = `${worktreeAt(path)?.name ?? path} is not a review`;
        return void later({ type: "remove_worktree_failed", path, message });
      }
      removeWorktreeAt(path, force);
      reviews.delete(path);
    },
    async renameWorktree(path, name) {
      const failed = (message: string) =>
        void later({ type: "rename_worktree_failed", path, name, message });
      const refused = linkedRefusal(path);
      if (refused) return failed(refused);
      const project = holder(path) as Project;
      const taken = nameError(project, name);
      // Refused whatever works in it (`Projects::renamable`): its closed terminals stay held.
      if (!taken) endHeldIn(path);
      if (inUse(path)) return failed(inUse(path) as string);
      if (taken) return failed(taken);
      const renamed = worktree(project.id, name);
      const updated = {
        ...project,
        worktrees: project.worktrees.map((w) => (w.path === path ? renamed : w)),
      };
      projects[projects.indexOf(project)] = updated;
      resume.moved(path, renamed.path);
      later({ type: "worktree_renamed", project: updated, from: path, path: renamed.path });
    },
    async listChanges(path, base) {
      bases.set(path, base);
      later(markedChanges(path, base));
    },
    async markSeen(path, base, paths, seen, shown) {
      const listed = changes(projects, path, base, changed);
      // Changed since it was shown: not marked, and said (37.12).
      const at = (f: ChangedFile) => fileAt(path, f.path).version ?? "";
      const moved =
        seen && shown !== undefined
          ? listed.files.find((f) => paths.includes(f.path) && at(f) !== shown)
          : undefined;
      if (moved) {
        return void later({ ...markedChanges(path, base), not_marked: moved.path });
      }
      const key = `${path}\n${listed.base}`;
      const marks = seenMarks.get(key) ?? new Map<string, string>();
      for (const f of listed.files.filter((f) => paths.includes(f.path))) {
        if (seen) marks.set(f.path, textOf(path, f.path));
        else marks.delete(f.path);
        seenTexts.set(`${key}\n${f.path}`, fileAt(path, f.path).content);
      }
      seenMarks.set(key, marks);
      later(markedChanges(path, base));
    },
    async listComments(path) {
      reviewOp(path, (kept) => kept);
    },
    async addComment(path, file, from, to, body) {
      // Not followed: refused by `reviewOp`.
      const lines = (holder(path) && linesOf(path, file)) || [];
      if (holder(path) && (to > lines.length || from < 1 || to < from)) {
        const message = `Cannot add the comment: ${file} has no line ${to} (it has ${lines.length})`;
        return void later({ type: "error", message });
      }
      reviewOp(path, (kept) => {
        const id = Math.max(0, ...kept.map((c) => c.id)) + 1;
        const code = lines.slice(from - 1, to);
        const [before, after] = [
          lines.slice(Math.max(0, from - 4), from - 1),
          lines.slice(to, to + 3),
        ];
        const comment = { id, file, from, to, body, code, before, after, author: "you" };
        return [...kept, { ...comment, ms: Date.now(), resolved: false, outdated: false }];
      });
    },
    async resolveComment(path, id, resolved) {
      reviewOp(path, (kept) => kept.map((c) => (c.id === id ? { ...c, resolved } : c)));
    },
    async deleteComment(path, id) {
      reviewOp(path, (kept) => kept.filter((c) => c.id !== id));
    },
    // This Mac's service is the user's own: no one mentions them (29.17's are a joined Hive's).
    async readMention() {},
    async alertFor(every) {
      mockAlertFor.every = every;
    },
    // As the service does (36.9): one kept or reminded of until it says another state; a
    // reminder that comes alerts as a new pending agent.
    async markAgent(id, mark) {
      const was = lastStates.get(id);
      if (!was) return void later({ type: "error", message: "That agent is no longer running" });
      const { remind_at: _, kept: __, ...status } = was;
      const quiet = { ...status, alert: null, notify: false };
      if (mark.kind !== "remind") {
        if (mark.kind === "keep") return void later({ ...quiet, pending: true, kept: true });
        return void later({ ...quiet, pending: agentStatus(was.state).pending });
      }
      const waits: AgentStateMessage = { ...quiet, pending: false, remind_at: mark.at_ms };
      later(waits);
      const come = () => {
        if (lastStates.get(id) !== waits) return;
        // Its tab closed (36.20): it waits for the Undo, or goes with it.
        const closed = [...held.keys()].some((t) => terminals.get(t)?.agent === id);
        if (closed) return void setTimeout(come, 50);
        // Never held back in a silenced space (36.15): the user set it for this time.
        const came: AgentStateMessage = { ...quiet, pending: true, alert: "waiting", notify: true };
        lastStates.set(id, came);
        setTimeout(() => send(came), 0);
      };
      setTimeout(come, mark.at_ms - Date.now());
    },
    async editComment(path, id, body) {
      const text = body.trim();
      if (!text)
        return void later({
          type: "error",
          message: "Cannot edit the comment: a comment needs some text",
        });
      reviewOp(path, (kept) =>
        kept.map((c) =>
          c.id === id && c.author === "you" ? { ...c, body: text, edited: Date.now() } : c,
        ),
      );
    },
    async listCommits(path) {
      const followed = worktreeAt(path);
      const error = followed ? null : `${path} is not a worktree of a followed project`;
      const commits = followed ? MOCK_COMMITS : [];
      later({ type: "commits", path, commits, truncated: false, error });
    },
    listTurns: turns.listTurns,
    planRestore: turns.planRestore,
    restore: turns.restore,
    undoRestore: async (path, save) => {
      if (!hunks.undo(path, save)) await turns.undoRestore(path, save);
    },
    async stageFiles(worktree, paths, staged) {
      hunks.forget(worktree, paths);
      await git.stageFiles(worktree, paths, staged);
    },
    listHunks: hunks.listHunks,
    applyHunk: hunks.applyHunk,
    commit: git.commit,
    getPushTarget: git.getPushTarget,
    push: git.push,
    listWorkflows: git.listWorkflows,
    runWorkflow: git.runWorkflow,
    async listScripts(path) {
      scriptsAsked = holder(path) ? path : null;
      later(scriptsOfWorktree(path));
    },
    async listSessions() {
      listSessions();
    },
    async locateSession(id, target) {
      const found = sessions.find((x) => x.id === id);
      const path = found && (target === "log" ? found.log : found.cwd);
      const windows_path = path ? `\\\\wsl.localhost\\Ubuntu${path.replaceAll("/", "\\")}` : null;
      const error = found ? null : `no session ${id} in the followed projects`;
      later({ type: "session_located", id, target, windows_path, error });
    },
    async deleteSession(id) {
      const running = [...terminals.values()].some((t) => t.agent === id);
      if (running) {
        const message = "the session is running: end it first";
        return void later({ type: "delete_session_failed", id, message });
      }
      sessions = sessions.filter((x) => x.id !== id);
      later({ type: "session_deleted", id });
      // As the service does when a log goes (D19.4).
      listSessions();
    },
    async whoWrote(worktree, path, line, side) {
      const origin = mockAuthor(sessions, worktree, path, line, side);
      later({ type: "line_author", worktree, path, line, side, origin });
    },
    async getMoved(worktree, path, base) {
      const { version, base_version = null } = withBaseVersion(fileAt(worktree, path));
      const blocks = movedAt(worktree, path) ? movedBlocks(path) : [];
      later({
        type: "moved",
        worktree,
        path,
        base,
        version,
        base_version,
        blocks,
        too_large: 0,
        error: null,
      });
    },
    async listSessionFiles(id) {
      later({ type: "session_files", id, files: mockSessionFiles(id), truncated: false });
    },
    async getUsageHistory(days, allAccounts) {
      const { accounts, default_name } = settings.claude;
      const dir = spaces.find((space) => space.id === current)?.env.claude_account;
      usage(days, allAccounts, {
        projects,
        account: accounts.find((a) => a.config_dir === dir)?.name ?? default_name,
        accounts: accounts.length + 1,
      });
    },
    getResumeCard: resume.transport.getResumeCard,
    setNote: resume.transport.setNote,
    async setPrompt(prompt, content) {
      const open = prompts.get(prompt);
      if (!open) return void later({ type: "prompt_ended", prompt });
      open.content = content;
    },
    async closePrompt(prompt, content) {
      const open = prompts.get(prompt);
      if (!open) return void later({ type: "prompt_ended", prompt });
      prompts.delete(prompt);
      const text = content ?? open.original;
      print(open.terminal, `\r\nclaude got: ${text.replaceAll("\n", "\r\n")}\r\n${PROMPT}`);
      later({ type: "prompt_closed", prompt });
    },
    ...timeline,
    ...resources,
    async moveSession(id, config_dir) {
      const found = sessions.find((x) => x.id === id);
      const running = [...terminals.values()].some((t) => t.agent === id);
      if (!found || running) {
        const message = running ? "the session is running: end it first" : `no session ${id}`;
        return void later({ type: "move_session_failed", id, message });
      }
      sessions = sessions.map((x) => (x.id === id ? { ...x, config_dir } : x));
      later({ type: "session_moved", id, config_dir });
      listSessions();
    },
    async searchFiles(worktree, query) {
      const answer = { worktree, query, truncated: false };
      const shown = worktreeAt(worktree);
      if (!shown) {
        const error = `${worktree} is not a worktree of a followed project`;
        return void later({ type: "search_results", ...answer, matches: [], error });
      }
      // As `git grep -i -F`: every line of the fake texts holding the query, in any case.
      const q = query.toLowerCase();
      const matches = (files.get(worktree) ?? mockFiles(shown)).flatMap((path) =>
        (fileAt(worktree, path).content ?? "")
          .split("\n")
          .map((text, i) => ({ path, line: i + 1, text }))
          .filter((m) => m.text.toLowerCase().includes(q)),
      );
      later({ type: "search_results", ...answer, matches, error: null });
    },
    async openFile(worktree, path, base, sinceSeen) {
      // A definition's file outside the worktree (30.3, Q5): read-only, only once one named it.
      if (path.startsWith("/")) {
        const named = code.named.has(path);
        const none = { content: null, base: null, version: null, binary: false, too_large: false };
        const read = named
          ? { ...none, content: MOCK_LIBRARY_TEXT, error: null }
          : { ...none, error: "not a definition a language server named in this app" };
        return void later({ type: "file", worktree, path, ...read, external: true });
      }
      // A folder project's file has no base (23.1).
      const folder = holder(worktree)?.folder;
      const read = fileAt(worktree, path);
      // Since an agent's turn, a file it did not change is as it was then (27.2).
      const turn = typeof base === "object" && ("turn" in base || "past_turn" in base);
      const same = turn && !sinceTurn(changed, worktree).some((f) => f.path === path);
      const at = folder ? { base: null } : same ? { base: read.content } : {};
      // Its text when it was marked seen (37.12), while it is kept.
      const marked = seenTexts.get(`${worktree}\n${base}\n${path}`);
      const since = marked == null ? { since_seen: false } : { base: marked, since_seen: true };
      const answer = withBaseVersion({ ...read, ...at, ...(sinceSeen && since) });
      later({ type: "file", ...answer });
    },
    async openTable(worktree, path) {
      later({ type: "table", ...table(fileAt(worktree, path)) });
    },
    async editTable(worktree, path, content, edit) {
      later(tableEdited(worktree, path, content, edit));
    },
    async saveFile(worktree, path, content, version) {
      const now = fileAt(worktree, path);
      const failure = (error: SaveError, message: string) =>
        later({ type: "save_failed", worktree, path, error, message });
      if (now.error) return void failure("invalid_path", now.error);
      if (now.version !== version) return void failure("conflict", `${path} changed on disk`);
      written.set(`${worktree}/${path}`, content);
      later({ type: "file_saved", worktree, path, version: mockVersion(content) });
    },
    // Stand-ins for `hive::file::{create, rename, move_to, create_folder}`: the real name rules
    // live in Rust.
    async createFile(worktree, folder, name) {
      const path = folder ? `${folder}/${name}` : name;
      fileOp(worktree, null, path, name, () => {
        written.set(`${worktree}/${path}`, "");
        return { type: "file_created", worktree, path };
      });
    },
    async renameFile(worktree, path, name) {
      const to = path.replace(/[^/]*$/, name);
      fileOp(worktree, path, to, name, () => ({ type: "file_renamed", worktree, path, to }));
    },
    async moveFile(worktree, path, folder) {
      const name = path.slice(path.lastIndexOf("/") + 1);
      const to = folder ? `${folder}/${name}` : name;
      // Its own folder: nothing moves.
      if (to === path) return void later({ type: "file_renamed", worktree, path, to });
      fileOp(worktree, path, to, name, () => ({ type: "file_renamed", worktree, path, to }));
    },
    // A stand-in for `hive::file::delete`: the file or folder, with what it holds, goes.
    async deleteFile(worktree, path) {
      const shown = worktreeAt(worktree);
      const listed = shown ? (files.get(worktree) ?? mockFiles(shown)) : [];
      const under = (p: string) => p === path || p.startsWith(`${path}/`);
      const empty = [...folders].filter((f) => under(f.slice(worktree.length + 1)));
      const message = !shown
        ? `${worktree} is not a worktree of a followed project`
        : !listed.some(under) && empty.length === 0
          ? `${path} does not exist`
          : null;
      if (message) return void later({ type: "file_op_failed", worktree, message });
      later({ type: "file_deleted", worktree, path });
      for (const f of empty) folders.delete(f);
      for (const p of listed.filter(under)) written.delete(`${worktree}/${p}`);
      files.set(
        worktree,
        listed.filter((p) => !under(p)),
      );
      if (watched === worktree) sendFiles(worktree);
    },
    async createFolder(worktree, folder, name) {
      const path = folder ? `${folder}/${name}` : name;
      fileOp(worktree, null, path, name, () => ({ type: "folder_created", worktree, path }), true);
    },
    async codeOpen(worktree, path, text) {
      code.codeOpen(worktree, path, text);
    },
    async codeEdit(worktree, path, seq, changes) {
      code.codeEdit(worktree, path, seq, changes);
    },
    async codeClose(worktree, path) {
      code.codeClose(worktree, path);
    },
    async restartCodeServer(worktree, language) {
      code.restartCodeServer(worktree, language);
    },
    async showCodeErrors(worktree, language) {
      code.showCodeErrors(worktree, language);
    },
    async trustProject(project, language, allowed) {
      code.trustProject(project, language, allowed);
    },
    async dismissCodeOffer(language) {
      code.dismissCodeOffer(language);
    },
    async listCodeLanguages() {
      code.listCodeLanguages();
    },
    async getCodeLog(worktree, language) {
      code.getCodeLog(worktree, language);
    },
    async listCodeServers() {
      code.listCodeServers();
    },
    async findOccurrences(id, worktree, path, _seq, at) {
      code.findOccurrences(id, worktree, path, at);
    },
    async cancelQuery() {},
    async hover(id, worktree, path) {
      code.hover(id, worktree, path);
    },
    async complete(id, worktree, path, _seq, at, explicit) {
      code.complete(id, worktree, path, at, explicit);
    },
    async resolveCompletion(id, worktree, path, seq, completion, index) {
      code.resolveCompletion(id, worktree, path, seq, completion, index);
    },
    async outline(id, worktree, path) {
      code.outline(id, worktree, path);
    },
    async findReferences(id, worktree, path, _seq, _at, symbol) {
      // A ready server's, else `git grep`'s: here both are the worktree's whole words.
      const source = code.ready(worktree, path) ? "server" : "text";
      const listed = referencesIn(worktree, symbol);
      later({ type: "references", id, symbol, source, truncated: false, ...listed });
    },
    async findDefinition(id, worktree, path, _seq, at) {
      // A ready server's: the fake library's, then the first files holding the name.
      const word = code.ready(worktree, path) ? code.wordAt(worktree, path, at) : "";
      if (!word) return void later({ type: "definition", id, locations: [] });
      code.named.add(MOCK_LIBRARY);
      const library = { path: MOCK_LIBRARY, line: 2, character: 10, external: true };
      const here = referencesIn(worktree, word)
        .files.slice(0, 2)
        .map(({ path, matches: [m] }) => ({
          path,
          line: m?.line ?? 0,
          character: m?.character ?? 0,
          external: false,
        }));
      later({ type: "definition", id, locations: [library, ...here] });
    },
    async openInEditor(worktree, path, reveal) {
      // An empty path is the worktree's folder.
      const { error } = path ? fileAt(worktree, path) : { error: null };
      const unc = `\\\\wsl.localhost\\Ubuntu${`${worktree}/${path}`.replaceAll("/", "\\")}`;
      const windows_path = error ? null : unc;
      later({ type: "editor_target", worktree, path, reveal, error, windows_path });
    },
    async openTerminal(cwd, _cols, _rows, onData, account) {
      const id = ++ids.last;
      // The account asked for, else its project's space's (22.5).
      const claude = account ? account.config_dir : spaceAccountOf(cwd);
      terminals.set(id, { onData, line: "", cwd, agent: null, claude });
      // Named as `Store::account_name` names it.
      const named = settings.claude.accounts.find((a) => a.config_dir === claude);
      const name = named?.name ?? settings.claude.default_name;
      later({ type: "terminal_opened", channel: id, worktree: place(cwd), account: name });
      setTimeout(() => print(id, PROMPT), 0);
      if (scenario === "load") void replay(id);
      return id;
    },
    // As the service resumes a session (32.8q): the account it picks, the log moved there, the
    // terminal opened and its resume command typed; or why not, on the terminal's channel.
    async resumeSession({ id, fork, typed, account }, cols, rows, onData) {
      const found = sessions.find((x) => x.id === id);
      const running = [...terminals.values()].some((t) => t.agent === id) || !!found?.running;
      const refused = !found
        ? `Cannot resume the session: no session ${id}`
        : running && !fork
          ? "Cannot resume the session: it is running; fork it instead"
          : null;
      if (!found || refused) {
        const channel = ++ids.last;
        const message = refused as string;
        later({ type: "resume_session_failed", channel, id, message });
        return channel;
      }
      const own = found.config_dir;
      // A running one, or a remote app's (26.18), stays its own.
      const stays = running || options.remote;
      const shared = settings.claude.share_sessions ? spaceAccountOf(found.cwd) : own;
      const dir = stays ? own : account ? account.config_dir : shared;
      if (dir !== own) {
        sessions = sessions.map((x) => (x.id === id ? { ...x, config_dir: dir } : x));
        listSessions();
      }
      const channel = await this.openTerminal(found.cwd, cols, rows, onData, { config_dir: dir });
      // Only `claude` and the id: the terminal opens in its folder, as that account.
      const line = `claude --resume ${id}${fork ? " --fork-session" : ""}`;
      // After its prompt, as a shell reads what was typed before it started.
      setTimeout(() => void this.writeTerminal(channel, typed ? line : `${line}\r`), 0);
      return channel;
    },
    async attachTerminal(id, onData) {
      const terminal = terminals.get(id);
      if (!terminal) throw new Error("no such terminal");
      terminal.onData = onData;
    },
    // A shared service's terminal (29.14a, `mockShared.ts`): read-only, what it printed.
    async watchTerminal(shared, cwd, onData) {
      const watched = sharedHere(projects).find((t) => t.id === shared);
      if (!watched) throw new Error(`terminal ${shared} is not open`);
      const id = ++ids.last;
      terminals.set(id, { onData, line: "", cwd, agent: null, claude: null });
      later({
        type: "terminal_opened",
        channel: id,
        worktree: watched.worktree,
        account: watched.account,
      });
      setTimeout(() => print(id, mockSharedOutput(watched)), 0);
      watching.set(id, watched);
      drove(id, watched.driver, watched.driver_name, false);
      return id;
    },
    async unwatchTerminal(id) {
      terminals.delete(id);
      watching.delete(id);
    },
    // Who drives (29.14b): a watched terminal's driver hands it over when asked; this app gives
    // it back; one of its own goes to whoever it hands it to, and comes back when taken.
    async handOver(id, to) {
      if (terminals.has(id)) drove(id, to, to, false);
    },
    async takeBack(id) {
      const watched = watching.get(id);
      if (watched) drove(id, watched.driver, watched.driver_name, false);
      else if (terminals.has(id)) drove(id, MOCK_OWNER, "Dev", true);
    },
    async askToDrive(id) {
      if (!watching.has(id)) return;
      drove(id, MOCK_OWNER, "Dev", true);
      // Then Bob, watching it too, asks this app, its driver now.
      const asked = { terminal: watching.get(id)?.id ?? id, by: "bob", by_name: "Bob" };
      setTimeout(() => later({ type: "drive_asked", channel: id, ...asked, app: "bobs-mac" }), 50);
    },
    // The files of its worktree, as the service resolves them (36.19); its folder never moves.
    async findPaths(id, query, texts) {
      const worktree = worktreeAt(terminals.get(id)?.cwd ?? "");
      const listed = worktree ? (files.get(worktree.path) ?? mockFiles(worktree)) : [];
      const paths = texts.map((text) => {
        const [named, line] = text.split(":");
        const path = named.replace(`${worktree?.path}/`, "").replace(/^\.\//, "");
        return listed.includes(path) ? { path, line: Number(line) || null } : null;
      });
      later({
        type: "terminal_paths",
        channel: id,
        query,
        worktree: worktree?.path ?? null,
        paths,
      });
    },
    async writeTerminal(id, data) {
      const terminal = terminals.get(id);
      if (!terminal) return;
      // More than a terminal's input holds at once: refused whole, as the app side does (32.8p).
      const bytes = new TextEncoder().encode(data).length;
      if (bytes > INPUT_CAP) return void later({ type: "error", channel: id, message: TOO_BIG });
      // A program that reads nothing (`sleep`): what is typed waits, up to the cap (Q17).
      if (terminal.unread !== undefined) {
        const unread = terminal.unread + bytes;
        if (unread > INPUT_CAP) return void later({ type: "error", channel: id, message: REFUSED });
        terminal.unread = unread;
        return void MOCK_INPUT.set(id, [...(MOCK_INPUT.get(id) ?? []), data]);
      }
      MOCK_INPUT.set(id, [...(MOCK_INPUT.get(id) ?? []), data]);
      for (const char of data) {
        if (char !== "\r") {
          terminal.line += char;
          print(id, char);
          continue;
        }
        const line = terminal.line;
        terminal.line = "";
        options.onLine?.(line);
        if (line === "exit") return exit(id, 0);
        // A program that never reads its input: what is typed after it waits unread.
        if (line === "sleep") {
          terminal.unread = 0;
          return print(id, "\r\n");
        }
        // A stand-in for `UserPromptSubmit`: any line typed to a running agent sets it working.
        if (terminal.agent && line) setState(terminal.agent, "working", line);
        if (line === "claude") detect(id, terminal);
        // `/clear` (20.3): Claude ends its session (`SessionEnd` "clear"), clears the screen and
        // its scrollback, and starts a new session in the same process (`SessionStart` "clear").
        if (terminal.agent && line === "/clear") {
          later({ type: "agent_removed", channel: id, id: terminal.agent });
          print(id, "\x1b[2J\x1b[3J\x1b[H");
          detect(id, terminal, `${terminal.agent}-clear`);
        }
        // `state <state> [what it asks]` then moves it there, as a hook would (the inbox's
        // alerts, 6.5; the bell's question, 36.10); `state error <reason>` stops it with the others
        // of that reason (36.11).
        const [word, to, ...asks] = line.split(" ");
        const next = to as AgentState;
        if (terminal.agent && word === "state" && URGENCY.includes(next)) {
          setState(terminal.agent, next, null, asks.join(" "));
        }
        if (terminal.agent && line.startsWith("bg-")) backgroundMarks(id, terminal.agent, line);
        // `stuck repeating <times>` and `stuck long <minutes>` make it look stuck (37.6), until it is
        // sent another state.
        const [, kind, count] = line.match(/^stuck (repeating|long) (\d+)$/) ?? [];
        if (terminal.agent && kind) {
          const since_ms = Date.now() - Number(count) * 60_000;
          const long = { kind: "long" as const, tool: "Bash", since_ms };
          const again = { kind: "repeating" as const, tool: "Bash", secs: 180 };
          resendState(terminal.agent, kind === "long" ? long : { ...again, times: Number(count) });
        }
        // `rule <name>` has it meet an alert rule of that name (37.9), told as that rule asks.
        if (terminal.agent && line.startsWith("rule ")) {
          const rule = line.slice(5);
          const { tone = false, notify = false } =
            settings.agents.alert_rules.find((r) => r.name === rule) ?? {};
          later({ type: "rule_alert", channel: id, id: terminal.agent, rule, tone, notify });
        }
        // `title <name>` names its session, as Claude Code's own title would (`agent_title`).
        if (terminal.agent && line.startsWith("title ")) {
          later({ type: "agent_title", channel: id, id: terminal.agent, title: line.slice(6) });
        }
        if (line.startsWith("touch ")) touch(terminal.cwd, line.slice(6));
        if (line.startsWith("write ")) write(terminal.cwd, line.slice(6));
        if (line.startsWith("worktree-remove ")) removeWorktree(line.slice(16));
        // Stands in for an edit of `dusk.json` in an editor: the watch sends the new theme (30.5c).
        if (line === "theme-edit") {
          themes.edit();
          later(themes.theme(settings.appearance));
        }
        // Stands in for ⌘Q, which the app side passes on only while agents would end (D17.3).
        if (line === "quit-app") later({ type: "quit_requested" });
        // Stands in for a click on the app menu's item (17.13), e.g. `menu settings`.
        if (line.startsWith("menu ")) later({ type: "menu", item: line.slice(5) });
        if (line === "notification-click" && notified) {
          later({ type: "notification_clicked", agent: notified });
        }
        // Stands in for files dropped from Finder (18.1): `drop-files <x> <y> <text>`, the text
        // as the app side sends it (already quoted).
        const drop = /^drop-files (\S+) (\S+) (.+)$/.exec(line);
        if (drop) {
          const [, x, y, text] = drop as unknown as [string, string, string, string];
          later({ type: "files_dropped", text, x: Number(x), y: Number(y) });
        }
        // Stands in for files copied in Finder (18.3): `copy-files <text>`, the text as the app
        // side reads it (already quoted); `copy-files` alone empties the clipboard of files.
        if (line === "copy-files" || line.startsWith("copy-files ")) copied = line.slice(11);
        const chosen = tray?.agents[0]?.[0];
        if (line === "tray-click" && chosen) later({ type: "tray_clicked", agent: chosen });
        if (line.startsWith("hive badge ")) {
          const text = line.slice(11).trim();
          later({ type: "badge", channel: id, text: text === "--clear" ? "" : text });
        }
        // Stands in for Claude Code's Ctrl+G (38.11): `edit-prompt <text>`; `end-prompt` for its
        // end while the prompt is open.
        if (line.startsWith("edit-prompt ")) {
          const prompt = `prompt-${++promptsMade}`;
          const content = line.slice(12);
          prompts.set(prompt, { terminal: id, original: content, content });
          later({ type: "prompt_opened", channel: id, prompt, content });
        }
        if (line === "end-prompt") endPrompts(id);
        if (line === "echo $CLAUDE_CONFIG_DIR") print(id, `\r\n${terminal.claude ?? ""}`);
        if (line.startsWith("cd ")) {
          const dir = line.slice(3);
          terminal.cwd = dir.startsWith("/") ? dir : `${terminal.cwd}/${dir}`;
        }
        shellMarks(id, line);
        // A command runs between OSC 133 `C` and `D;<exit>`; `false` fails; `clear` erases the
        // screen and the scrollback, its own prompt too (21.1), as `clear` in fish does.
        const output = line === "clear" ? "\x1b[H\x1b[2J\x1b[3J" : `${line}\r\n`;
        const ran = line ? `\x1b]133;C\x07${output}\x1b]133;D;${line === "false" ? 1 : 0}\x07` : "";
        print(id, `\r\n${ran}${PROMPT}`);
      }
      if (scenario === "load") print(id, ECHO_MARK);
    },
    async watchWorktree(path, base) {
      const worktree = worktreeAt(path);
      watched = worktree ? path : null;
      watchedBase = base;
      expanded = [];
      if (!worktree) {
        const message = `${path} is not a worktree of a followed project`;
        return void later({ type: "error", message });
      }
      const folder = holder(path)?.folder;
      if (!files.has(path)) files.set(path, folder ? MOCK_FOLDER_FILES : mockFiles(worktree));
      sendFiles(path);
    },
    async unwatchWorktree() {
      watched = null;
    },
    async expandIgnored(path, folders) {
      if (path !== watched) return;
      expanded = folders;
      sendFiles(path);
    },
    // Mock agents never finish, so nothing depends on the view.
    async setView() {},
    async resizeTerminal() {},
    // Its terminals print little, at the pace they are typed or replayed: no flow control.
    async ackTerminal() {},
    async closeTerminal(id) {
      exit(id, null);
    },
    async holdTerminal(id) {
      const terminal = terminals.get(id);
      later({ type: "terminal_held", channel: id, held: !!terminal });
      if (!terminal) return;
      if (terminal.agent) later({ type: "agent_removed", channel: id, id: terminal.agent });
      held.set(id, setTimeout(endHeld, options.hold ?? 8000, id));
      const [oldest] = held.keys();
      if (held.size > MAX_HELD) endHeld(oldest as number);
    },
    async undoClose(id) {
      clearTimeout(held.get(id));
      const terminal = terminals.get(id);
      if (!held.delete(id) || !terminal?.agent) return;
      // Its agent again, as it was: what it asks, its reminder, its stop while another of its
      // group is stopped (else that group is over); without an alert.
      announce(id, terminal, terminal.agent);
      const was = lastStates.get(terminal.agent);
      if (was) {
        const { stop, ...plain } = was;
        const again = stop && stoppedWith(was.id, stop) ? was : plain;
        // Not `later`: its reminder is of the state kept.
        setTimeout(() => send(heldBack({ ...again, alert: null, notify: false })), 0);
      }
      const title = titles.get(terminal.agent);
      if (title) later(title);
    },
  };
}

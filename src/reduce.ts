import { ofRules } from "./alertRules";
import {
  archivedNow,
  archiveFailed,
  archivePlanned,
  archivesListed,
  archivingUnanswered,
  backPlanned,
  measured,
  notArchived,
} from "./archiveAnswers";
import { installEnded } from "./codeInstall";
import { agentHost } from "./hosts";
import { discardsUnanswered, hunksTold } from "./hunks";
import { withMoved } from "./moved";
import { actionFailed, viewRendered } from "./pluginViews";
import {
  hostReached,
  hostRemoved,
  isPromptMessage,
  type PromptMessage,
  prompted,
  serviceGone,
} from "./prompts";
import type {
  ChangedFile,
  Changes,
  FileText,
  HostMessage,
  Project,
  RestorePlan,
  ServiceMessage,
  Worktree,
  WorktreeFiles,
} from "./protocol";
import { authorAnswered } from "./provenance";
import { READING_GROUPS, treeKey } from "./reading";
import { processKey } from "./resources";
import { offered, offerNames, onHostKey, restoreAnswered } from "./restore";
import {
  codeKey,
  type FileTab,
  forgetHostPlaces,
  type HiveState,
  type HostData,
  hostData,
  hostKey,
  hostPatch,
  hostView,
  inCurrentSpace,
  leaveSinceSeen,
  leaveSpace,
  makeRoom,
  noteKey,
  type OpenFile,
  onHost,
  owner,
  type PaneId,
  type Question,
  type RestoreAsked,
  ROLE_NAME,
  runsKey,
  selected,
  sinceSeenOf,
  spacePlace,
  stopKey,
  switchedHost,
  type Terminal,
  type UpdateSlot,
  useHive,
  type WorktreeDialog,
  withCollapsed,
  within,
  withNotice,
} from "./store";
import {
  asksPending,
  closedAnswered,
  dropFile,
  editFor,
  fileKey,
  fileTabState,
  itemLabel,
  kept,
  opened,
  patchEdits,
  sessionLeft,
  splitOf,
  tabsPlace,
} from "./tabs";
import {
  type EditBuffer,
  failed,
  fromDisk,
  isDirty,
  isFor,
  saved,
  startEdit,
  toText,
} from "./viewer/buffer";

/**
 * The start of the keymap's problems toast (28.7), and of the alert rules' (37.9): a new list
 * replaces it, none removes it.
 */
const KEYMAP_NOTICE = "The keymap has";
const RULES_NOTICE = "The alert rules have";

/** The notices once `problems` took the place of `before`: `start`'s says how many there are. */
function problemNotices(
  s: Pick<HiveState, "notices">,
  [problems, before]: [string[], string[]],
  start: string,
  where: string,
): Pick<HiveState, "notices"> {
  if (problems.join("\n") === before.join("\n")) return { notices: s.notices };
  const notices = s.notices.filter((x) => !x.text.startsWith(start));
  const n = problems.length;
  if (n === 0) return { notices };
  const many = n === 1 ? "a problem" : `${n} problems`;
  return withNotice({ notices }, "error", `${start} ${many}: see Settings → ${where}`);
}

/**
 * The slot of `update_waiting` (33.17): waiting for agents and unsaved edits (33.18), counting
 * down, or restarting at 0.
 */
function waitingSlot(m: Extract<ServiceMessage, { type: "update_waiting" }>): UpdateSlot {
  const { version, agents, unsaved, seconds } = m;
  if (seconds === null) return { phase: "waiting", version, agents, unsaved };
  return seconds > 0 ? { phase: "countdown", version, seconds } : { phase: "restarting", version };
}

// How service data enters the store: `apply` stores what the service sent without deriving
// anything (#37).

function patchTerminal(s: HiveState, id: number, patch: Partial<Terminal>): Partial<HiveState> {
  const current = s.terminals[id] ?? {
    id,
    exited: false,
    code: null,
    unhooked: false,
    worktree: null,
    account: null,
  };
  return { terminals: { ...s.terminals, [id]: { ...current, ...patch } } };
}

/** Whether `a` and `b` hold the same fields with the same (`===`) values. */
function sameFields(a: object, b: object): boolean {
  const x = a as Record<string, unknown>;
  const y = b as Record<string, unknown>;
  const keys = Object.keys(x);
  return keys.length === Object.keys(y).length && keys.every((k) => x[k] === y[k]);
}

/** `old` when it equals `changes` field for field, so the tree built from it is kept (19.13). */
function keptChanges(old: Changes | undefined, changes: Changes): Changes {
  if (!old || !sameFields({ ...old, files: null }, { ...changes, files: null })) return changes;
  const same =
    old.files.length === changes.files.length &&
    old.files.every((f, i) => sameFields(f, changes.files[i] as ChangedFile));
  return same ? old : changes;
}

/** `files`, each told whether its last "Seen" did not mark it; `files` itself when none changes. */
function notMarked(files: FileTab[], is: (f: FileTab) => boolean): FileTab[] {
  if (files.every((f) => !!f.notMarked === is(f))) return files;
  return files.map((f) => (!!f.notMarked === is(f) ? f : { ...f, notMarked: is(f) }));
}

/** Whether `a` and `b` hold the same items (`===`) in the same order. */
const sameItems = <T>(a: readonly T[], b: readonly T[]): boolean =>
  a.length === b.length && a.every((x, i) => x === b[i]);

/** `old` when `w` equals it field for field, its status too, so its row is kept (R32.4.6). */
function keptWorktree(old: Worktree | undefined, w: Worktree): Worktree {
  if (!old || !sameFields({ ...old, status: null }, { ...w, status: null })) return w;
  const same = old.status && w.status ? sameFields(old.status, w.status) : old.status === w.status;
  return same ? old : w;
}

/**
 * `old` when `p` equals it, its worktrees too; otherwise `p` holding the old object of each
 * worktree that did not change (R32.4.6).
 */
function keptProject(old: Project | undefined, p: Project): Project {
  const before = new Map(old?.worktrees.map((w) => [w.id, w]));
  const worktrees = p.worktrees.map((w) => keptWorktree(before.get(w.id), w));
  const own = (x: Project) => ({ ...x, worktrees: null });
  if (old && sameFields(own(old), own(p)) && sameItems(old.worktrees, worktrees)) return old;
  return sameItems(p.worktrees, worktrees) ? p : { ...p, worktrees };
}

/** The projects of a `projects` message, `old` itself when every one was kept in its place. */
function keptProjects(old: HiveState["projects"], list: Project[]): Record<string, Project> {
  const projects = list.map((p) => keptProject(old?.[p.id], p));
  if (old && sameItems(Object.values(old), projects)) return old;
  return Object.fromEntries(projects.map((p) => [p.id, p]));
}

function patchDialog(s: HiveState, patch: Partial<WorktreeDialog>): Partial<HiveState> {
  return { worktreeDialog: { ...s.worktreeDialog, ...patch } };
}

/**
 * What goes with a project the service stopped following (9.28): its rows and sessions, its
 * file tabs (their unsaved edits too: the question said so), the panel state of its worktrees,
 * and the places its worktrees and sessions held in the agents' and the tab bar's orders and
 * among the pinned tabs.
 */
function removedProject(s: HiveState, id: string): Partial<HiveState> {
  const project = s.projects?.[id];
  if (!project) return {};
  const places = [id, ...project.worktrees.map((w) => w.id)];
  const inside = (path: string | null) => places.includes(path as string);
  const files: Partial<HiveState> = {};
  for (const f of s.openFiles.filter((f) => inside(f.worktree))) {
    Object.assign(files, dropFile({ ...s, ...files }, f));
  }
  const gone = (s.sessions ?? []).filter((x) => x.project === id).map((x) => x.id);
  gone.push(...Object.values(s.agents).flatMap((a) => (inside(a.worktree) ? [a.id] : [])));
  const own = (key: string) =>
    key === id ||
    gone.some((g) => key === `session:${g}`) ||
    places.some(
      (p) =>
        key === `worktree:${p}` ||
        [`files:${p}/`, `changes:${p}/`, `group:${p}/`, `file:${p}\n`].some((start) =>
          key.startsWith(start),
        ),
    );
  const keep = <T>(record: Record<string, T>) =>
    Object.fromEntries(Object.entries(record).filter(([key]) => !inside(key)));
  const { [id]: _, ...projects } = s.projects ?? {};
  return {
    ...files,
    projects,
    selection: inside(s.selection) || gone.includes(s.selection ?? "") ? null : s.selection,
    collapsed: Object.fromEntries(Object.entries(s.collapsed).filter(([key]) => !own(key))),
    tabOrder: (files.tabOrder ?? s.tabOrder).filter((key) => !own(key)),
    pinnedTabs: (files.pinnedTabs ?? s.pinnedTabs).filter((key) => !own(key)),
    agentOrder: s.agentOrder.filter((a) => !gone.includes(a)),
    sessions: s.sessions?.filter((x) => x.project !== id) ?? null,
    worktreeFiles: inside(s.worktreeFiles?.path ?? null) ? null : s.worktreeFiles,
    changes: keep(s.changes),
    comments: keep(s.comments),
    commenting: inside(s.commenting?.worktree ?? null) ? null : s.commenting,
    newFolders: keep(s.newFolders),
    searchResults: inside(s.searchResults?.worktree ?? null) ? null : s.searchResults,
  };
}

function reduce(s: HiveState, m: Exclude<HostMessage, PromptMessage>): Partial<HiveState> {
  switch (m.type) {
    case "welcome":
      return {
        // A new service's list of the user's mentions comes after, when it has some (29.17).
        mentions: withoutHost(s.mentions, m.host),
        // So do its silenced spaces (36.15).
        silences: {},
        // So do its worktrees' conflicts (37.11).
        conflicts: {},
        // So does its list of the user's notes (36.12).
        notes: withoutHost(s.notes, m.host),
        connection: {
          status: "connected",
          version: m.version,
          distro: m.distro,
          warning: m.warning,
        },
        serviceLostAt: null,
        ...undoUnanswered(s, m.host ?? null),
        ...discardsUnanswered(s, m.host ?? null),
        ...restoresUnanswered(s, m.host ?? null),
        ...restoreUnanswered(s),
        ...archivingUnanswered(s),
      };
    case "app_mode":
      // First on every connect (12.5.4): a new connection is on its way, once there is a mode.
      return { appMode: { mode: m.mode, wsl: m.wsl }, connection: { status: "connecting" } };
    case "settings": {
      // A new list of problems says so once (a hand edit of the file is otherwise silent).
      const problems = m.problems ?? [];
      const both = (of: (p: string) => boolean): [string[], string[]] => [
        problems.filter(of),
        s.settingsProblems.filter(of),
      ];
      const keymap = both((p) => !ofRules(p));
      const told = problemNotices(s, keymap, KEYMAP_NOTICE, "Keyboard");
      return {
        settings: m.settings,
        settingsProblems: problems,
        settingsError: null,
        settingsPending: false,
        ...problemNotices(told, both(ofRules), RULES_NOTICE, "Agents"),
      };
    }
    case "settings_failed":
      return {
        settingsError: m.message,
        ...withNotice(s, "error", m.message),
        settingsPending: false,
      };
    case "diagnostics": {
      const { type: _, ...diagnostics } = m;
      return { diagnostics };
    }
    case "shared": {
      const { type: _, ...shared } = m;
      return { shared };
    }
    case "uninstall_list": {
      const { type: _, ...uninstallList } = m;
      return { uninstallList };
    }
    case "uninstalled":
      return { uninstallFailed: m.failed };
    case "notification_permission":
      return { notificationPermission: m.permission };
    case "terminal_permissions":
      return {
        terminalPermissions: {
          screenRecording: m.screen_recording,
          accessibility: m.accessibility,
        },
      };
    case "update_downloading":
      return {
        update: { phase: "downloading", version: m.version, percent: m.percent },
        updateChecking: false,
      };
    case "update_ready":
      return { update: { phase: "ready", version: m.version }, updateChecking: false };
    case "update_waiting":
      return { update: waitingSlot(m), updateChecking: false };
    case "update_cleared":
      return { update: null };
    case "update_installed":
      // The app side restarted on the update it installed (33.17).
      return withNotice(s, "info", `Hive updated to v${m.version}`);
    case "translocated":
      return { translocated: true, ...(m.notice ? { modal: "translocated" as const } : {}) };
    case "element_picker":
      return { elementPicker: m.ready };
    case "update_failed":
      return {
        update: s.update && { phase: "ready", version: s.update.version },
        ...withNotice(s, "error", `Update failed: ${m.error}`, m.error),
      };
    case "update_checked":
      return {
        updateChecking: false,
        ...(m.error === null
          ? withNotice(s, "info", "Hive is up to date")
          : withNotice(s, "error", `Cannot check for updates: ${m.error}`, m.error)),
      };
    case "version_mismatch": {
      const { type: _, ...versions } = m;
      return { connection: { status: "version_mismatch", ...versions } };
    }
    // A kept terminal (18.21) is open again for this page; its tab comes with `reattachTerminal`.
    case "terminal_kept":
    case "terminal_opened": {
      const { worktree, account } = m;
      // A remote's (26.18): its worktree is a path of its host's (`tabWorktree`).
      const host = m.host === undefined ? {} : { host: m.host };
      const opened = { exited: false, code: null, unhooked: false, worktree, account, ...host };
      // Its tab selected its cwd; the place is the worktree holding it (a subfolder, a link).
      const tab = s.tabs.find((t) => t.id === m.channel);
      const moved = tab && s.selection === tab.cwd ? { selection: m.worktree ?? tab.cwd } : {};
      return { ...patchTerminal(s, m.channel, opened), ...moved };
    }
    case "terminal_exited":
      return patchTerminal(s, m.channel, {
        exited: true,
        code: m.code,
        badge: "",
        progress: undefined,
      });
    case "terminal_progress": {
      const progress = m.state === "none" ? undefined : { state: m.state, value: m.value };
      return patchTerminal(s, m.channel, { progress });
    }
    case "unhooked_agent":
      return patchTerminal(s, m.channel, { unhooked: true });
    case "badge":
      return patchTerminal(s, m.channel, { badge: m.text });
    case "agent_detected": {
      const { type: _, channel, ...agent } = m;
      // A session detected again has no cache until its own `agent_cache` (36.17).
      const { [m.id]: __, ...agentCaches } = s.agentCaches;
      return { agents: { ...s.agents, [m.id]: { ...agent, terminal: channel } }, agentCaches };
    }
    case "agent_removed": {
      const { [m.id]: _, ...agents } = s.agents;
      const { [m.id]: __, ...agentStates } = s.agentStates;
      const { [m.id]: ___, ...agentTitles } = s.agentTitles;
      const { [m.id]: ____, ...agentUsage } = s.agentUsage;
      const { [m.id]: _____, ...pendingSeen } = s.pendingSeen;
      const { [m.id]: ______, ...agentCalls } = s.agentCalls;
      const { [m.id]: _______, ...resumeCards } = s.resumeCards;
      const { [m.id]: ________, ...agentCaches } = s.agentCaches;
      // A selected agent (the inbox, the palette) that ends, e.g. on `/clear` (20.3), leaves the
      // place it showed selected, so its terminal stays shown.
      const selection = s.selection === m.id ? tabsPlace(s) : s.selection;
      // A pinned chat stays pinned by its channel for the run, not by its ended session (29.2).
      const pinnedTabs = sessionLeft(s.pinnedTabs, m.id, m.channel);
      return {
        agents,
        agentStates,
        agentTitles,
        agentUsage,
        agentCaches,
        pendingSeen,
        agentCalls,
        resumeCards,
        selection,
        pinnedTabs,
        ...(s.timeline?.agent === m.id && { timeline: { ...s.timeline, ended: Date.now() } }),
      };
    }
    case "agent_title":
      return { agentTitles: { ...s.agentTitles, [m.id]: m.title } };
    case "session_usage":
      return {
        sessionUsage: m.usage,
        weekUsage: m.week ?? null,
        usageLimits: { session: m.limit_at ?? null, week: m.week_limit_at ?? null },
      };
    case "agent_usage": {
      const { type: _, id, ...usage } = m;
      return { agentUsage: { ...s.agentUsage, [id]: usage } };
    }
    case "agent_cache": {
      const { [m.id]: _, ...others } = s.agentCaches;
      return { agentCaches: m.cache ? { ...others, [m.id]: m.cache } : others };
    }
    case "subagent_worktrees":
      return { subagentWorktrees: m.worktrees };
    case "agent_state": {
      const { type: _, id, ...status } = m;
      const agentStates = { ...s.agentStates, [id]: status };
      // The service's call (33.23): the next number, so a state cell arrives once for it.
      const call = status.alert
        ? { callSeq: s.callSeq + 1, agentCalls: { ...s.agentCalls, [id]: s.callSeq + 1 } }
        : {};
      // No longer kept pending (36.9), and nothing new: the user saw it, so it stops counting.
      const was = s.agentStates[id];
      const letGo = was?.kept && !status.kept && was.state === status.state && !status.alert;
      const seen = letGo || s.pendingSeen[id] === status.state;
      const { [id]: __, ...pendingSeen } = s.pendingSeen;
      // One kept counts until its state changes, so it is never among the seen (8.5).
      if (status.pending && !status.kept && seen) pendingSeen[id] = status.state;
      return { agentStates, pendingSeen, ...call };
    }
    case "projects": {
      // What did not change keeps its object, so only the changed rows render (R32.4.6).
      const projects = keptProjects(s.projects, m.projects);
      const ids = new Set(m.projects.flatMap((p) => [p.id, ...p.worktrees.map((w) => w.id)]));
      // A selected worktree that went away (e.g. `WorktreeRemove`) leaves its project selected.
      const was = owner(s.projects, s.selection);
      const gone = was && !ids.has(s.selection as string);
      const selection = gone ? (projects[was.id] ? was.id : null) : s.selection;
      // So does a terminal's: its tab shows under the project (its main worktree's id). Only
      // this host's terminals (26.18): another's paths are not its.
      const moved = Object.values(s.terminals).map((t) => {
        const left = (t.host ?? null) === s.host && t.worktree !== null && !ids.has(t.worktree);
        const project = left ? owner(s.projects, t.worktree)?.id : undefined;
        return project && projects[project] ? { ...t, worktree: project } : t;
      });
      const terminals = sameItems(Object.values(s.terminals), moved)
        ? s.terminals
        : Object.fromEntries(moved.map((t) => [t.id, t]));
      const listed = Object.entries(s.collapsed).filter(
        ([key]) => !key.startsWith("worktree:") || ids.has(key.slice("worktree:".length)),
      );
      const collapsed =
        listed.length === Object.keys(s.collapsed).length
          ? s.collapsed
          : Object.fromEntries(listed);
      return {
        projects,
        selection,
        terminals,
        collapsed,
      };
    }
    case "project_added": {
      // Only the add-project dialog asks for this, so it has done its job, and what was added is
      // shown (38.15): the window would have nothing of it but a row of the tree.
      const projects = { ...s.projects, [m.project.id]: m.project };
      const asked = s.modal === "add-project";
      return {
        projects,
        addProjectError: null,
        ...(asked && { modal: null, ...selected({ ...s, projects }, m.project.id) }),
      };
    }
    case "add_project_failed":
      return { addProjectError: m.message };
    case "project_created":
      // The add-project dialog opens its terminal, then closes (23.2).
      return {
        projects: { ...s.projects, [m.project.id]: m.project },
        addProjectError: null,
        projectCreated: { project: m.project, path: m.path },
      };
    case "dir_created":
      return { newDir: { parent: m.parent, name: m.name, error: null } };
    case "create_dir_failed":
      return { newDir: { parent: m.parent, name: m.name, error: m.message } };
    case "project_removed":
      return removedProject(s, m.id);
    case "remove_project_failed": {
      const name = s.projects?.[m.id]?.name ?? "the project";
      return withNotice(s, "error", `Cannot remove ${name}: ${m.message}`, m.message);
    }
    case "spaces": {
      // The selection moved with the request (36.14): its answer keeps it, and so does one to an
      // earlier request, as the last one's is still coming.
      const moved = s.spaceAsked.at(-1)?.moved ?? false;
      // The answer to the space dialog's request: it has done its job.
      const spaces = {
        spaces: m.spaces,
        currentSpace: m.current,
        spaceAsked: m.current === s.spaceAsked[0]?.id ? s.spaceAsked.slice(1) : s.spaceAsked,
        spaceError: null,
        modal: s.modal === "new-space" || s.modal === "edit-space" ? null : s.modal,
      };
      // Another space shows the place last selected there (11.5), unless the selection is
      // already in it: going to an agent there switched the space, and its agent stays.
      const next = { ...s, ...spaces };
      const switched = s.currentSpace !== null && m.current !== s.currentSpace;
      if (moved || !switched || inCurrentSpace(next, s.selection)) return spaces;
      const left = { ...next, ...leaveSpace(s) };
      return { ...spaces, spacePlaces: left.spacePlaces, ...selected(left, spacePlace(left)) };
    }
    case "silences": {
      // The answer to the silence dialog's request closes it (36.15); one of another change (a
      // silence that ends, another app's) leaves it open.
      const { id, silence } = s.silencing ?? {};
      const now = id === undefined ? undefined : m.spaces[id];
      const answered =
        now?.until_ms === silence?.until_ms && now?.except_actions === silence?.except_actions;
      if (!s.silencing || !answered) return { silences: m.spaces };
      const modal = s.modal === "silence-space" ? null : s.modal;
      return { silences: m.spaces, silencing: null, spaceError: null, modal };
    }
    case "space_failed":
      return { spaceError: m.message, spaceAsked: s.spaceAsked.slice(1) };
    case "notice":
      // A warning (a terminal opened without its space's GitHub account): it stays.
      return withNotice(s, "error", m.message);
    case "pulls": {
      const { type: _, ...pulls } = m;
      return { pulls: { ...s.pulls, [m.project]: pulls } };
    }
    case "pull": {
      const shown = s.openPull;
      if (shown?.project !== m.project || shown.number !== m.number) return {};
      return { openPull: { ...shown, detail: m.pull, error: m.error } };
    }
    case "pull_threads": {
      const shown = s.openPull;
      if (shown?.project !== m.project || shown.number !== m.number) return {};
      const { threads, more, error } = m;
      return { openPull: { ...shown, threads: { threads, more, error } } };
    }
    case "pull_done":
      return {
        pullBusy: null,
        pullError: null,
        ...withNotice(s, "info", m.message),
        modal: s.modal === "new-pull" ? null : s.modal,
      };
    case "pull_failed": {
      const { type: _, ...pullError } = m;
      return { pullBusy: null, pullError };
    }
    case "runs": {
      const { type: _, ...runs } = m;
      return { runs: { ...s.runs, [runsKey(m.project, m.branch)]: runs } };
    }
    case "run": {
      const shown = s.openRun;
      if (shown?.project !== m.project || shown.run !== m.run) return {};
      return { openRun: { ...shown, detail: m.detail, error: m.error } };
    }
    case "job_log": {
      const shown = s.jobLog;
      if (shown?.project !== m.project || shown.job !== m.job) return {};
      return { jobLog: { ...shown, log: m.log, error: m.error } };
    }
    case "run_done":
      return { runBusy: null, runError: null, ...withNotice(s, "info", m.message) };
    case "run_failed": {
      const { type: _, ...runError } = m;
      return { runBusy: null, runError };
    }
    case "workflows": {
      const { type: _, ...workflows } = m;
      return { workflows };
    }
    case "workflow_started": {
      // The dialog has done its job; the Actions view follows the new run, once found.
      const run =
        m.run === null
          ? {}
          : { openRun: { project: m.project, run: m.run, detail: null, error: null } };
      return {
        workflowBusy: false,
        workflowError: null,
        ...run,
        ...withNotice(s, "info", m.message),
        modal: s.modal === "run-workflow" ? null : s.modal,
      };
    }
    case "workflow_failed":
      return { workflowBusy: false, workflowError: m.message };
    case "push_target": {
      const { type: _, ...target } = m;
      return { pushTargets: { ...s.pushTargets, [m.worktree]: target } };
    }
    case "git_done": {
      const git = { ...s.git, [m.worktree]: { busy: null, error: null } };
      // Staging shows in the list itself; a commit or a push says so.
      if (m.action === "stage" || m.action === "unstage") return { git };
      const pushed = m.action === "push" && s.modal === "push";
      // The commit is made: its message is no longer one being written.
      const { [m.worktree]: _, ...others } = s.commitMessages;
      const commitMessages = m.action === "commit" ? others : s.commitMessages;
      const modal = pushed ? null : s.modal;
      return { git, commitMessages, ...withNotice(s, "info", m.message), modal };
    }
    case "file_hunks": {
      const { type: _, ...told } = m;
      return hunksTold(s, told);
    }
    case "git_failed": {
      const error = { action: m.action, message: m.message };
      return { git: { ...s.git, [m.worktree]: { busy: null, error } } };
    }
    // A remote's (27.11) are its host's own, for the status bar of its spaces: the settings'
    // accounts, and so `claudeLogins`, are this Mac's.
    case "claude_logins":
      return m.host === undefined
        ? { claudeLogins: m.logins }
        : { hostClaude: { logins: m.logins, claude: m.claude } };
    // A shared service's terminals this app may watch (29.14a).
    case "terminals":
      return { sharedTerminals: m.terminals };
    // A host's own Settings → Sharing (29.12), kept by host whichever host is shown.
    case "mentions":
      return { mentions: { ...s.mentions, [hostKey(m.host)]: m.items } };
    case "sharing": {
      const { type: _, host, ...state } = m;
      const sharing = { ...s.sharing, [hostKey(host)]: { ...state, failed: null } };
      // Whether its socket is open now (29.13c), as `welcome.shared` said it when it linked.
      const link = host === undefined ? undefined : s.links[host];
      if (host === undefined || link?.state !== "connected") return { sharing };
      const shared = state.sharing.on && state.error === null && state.unavailable === null;
      return { sharing, links: { ...s.links, [host]: { ...link, shared } } };
    }
    case "sharing_failed": {
      const known = s.sharing[hostKey(m.host)];
      if (!known) return {};
      return { sharing: { ...s.sharing, [hostKey(m.host)]: { ...known, failed: m.message } } };
    }
    case "gh_accounts": {
      const { type: _, ...accounts } = m;
      return { ghAccounts: { ...s.ghAccounts, [accounts.gh_config_dir ?? ""]: accounts } };
    }
    case "gh_identity":
    case "gh_identity_failed": {
      const { type: _, ...ghIdentity } = m;
      return { ghIdentity };
    }
    case "branches": {
      const { type: _, ...branches } = m;
      return patchDialog(s, { branches });
    }
    case "worktree_name_validated": {
      const { type: _, ...check } = m;
      return patchDialog(s, { nameChecks: { ...s.worktreeDialog.nameChecks, [m.name]: check } });
    }
    case "create_worktree_failed": {
      const { type: _, ...createFailure } = m;
      return patchDialog(s, { createFailure });
    }
    case "worktree_created": {
      const { project, path, notes } = m;
      return {
        projects: { ...s.projects, [project.id]: project },
        ...patchDialog(s, { created: { project: project.id, path, notes } }),
      };
    }
    case "bring_back_plan": {
      const { type: _, ...plan } = m;
      return patchDialog(s, { plan });
    }
    case "bring_back_failed":
      return patchDialog(s, { bringFailure: { path: m.path, message: m.message } });
    case "brought_back": {
      const list = Object.values(s.projects ?? {}).map((p) =>
        p.id === m.project.id ? m.project : p,
      );
      const plan = s.worktreeDialog.plan?.path === m.path ? s.worktreeDialog.plan.plan : null;
      const into = plan ? ` into ${plan.into}` : "";
      const how = m.fast_forward ? "fast-forward" : "merge commit";
      const done = s.modal === "bring-back" && s.modalWorktree === m.path;
      return {
        ...reduce(s, { type: "projects", projects: list }),
        modal: done ? null : s.modal,
        ...withNotice(
          s,
          "info",
          `Brought ${m.commits} commit${m.commits === 1 ? "" : "s"} back${into} (${how})`,
        ),
      };
    }
    case "worktree_removed":
    case "worktree_renamed": {
      // As a new list: a worktree that went away is dropped as `projects` drops it.
      const list = Object.values(s.projects ?? {}).map((p) =>
        p.id === m.project.id ? m.project : p,
      );
      const next = reduce(s, { type: "projects", projects: list });
      const renamed = m.type === "worktree_renamed" && s.selection === m.from;
      const dialogs =
        m.type === "worktree_removed"
          ? ["remove-worktree", "discard-review", "archive-worktree"]
          : ["rename-worktree"];
      const gone = m.type === "worktree_removed" ? m.path : m.from;
      const archived = archivedNow(s, gone);
      return {
        ...next,
        ...(archived !== null && {
          archiving: { ...s.archiving, asked: null },
          ...withNotice(
            s,
            "info",
            `Archived ${archived}. “Archived worktrees…” in the project's menu brings it back.`,
          ),
        }),
        selection: renamed ? m.path : next.selection,
        // Only the dialog opened for that worktree has done its job.
        modal: dialogs.includes(s.modal ?? "") && s.modalWorktree === gone ? null : s.modal,
      };
    }
    case "remove_worktree_failed":
      return patchDialog(s, {
        failure: { path: m.path, name: null, message: m.message },
        removeFailures: { ...s.worktreeDialog.removeFailures, [m.path]: m.message },
      });
    case "worktree_status": {
      // Only the project that owns the path changes: every other row keeps its objects (9.23).
      const p = Object.values(s.projects ?? {}).find((p) =>
        p.worktrees.some((w) => w.path === m.path),
      );
      if (!p) return {};
      const worktrees = p.worktrees.map((w) =>
        w.path === m.path ? { ...w, status: m.status } : w,
      );
      return { projects: { ...s.projects, [p.id]: { ...p, worktrees } } };
    }
    case "conflicts": {
      const others = Object.entries(s.conflicts).filter(([, w]) => w.project !== m.project);
      const found = m.worktrees.map((w) => [w.path, { ...w, project: m.project }] as const);
      return { conflicts: Object.fromEntries([...others, ...found]) };
    }
    case "rename_worktree_failed": {
      const { type: _, ...failure } = m;
      return patchDialog(s, { failure });
    }
    case "files": {
      const { type: _, ...worktreeFiles } = m;
      return deletedFiles({ ...s, worktreeFiles }, s.worktreeFiles);
    }
    case "changes": {
      // An equal list keeps its object; `changesSeen` still tells the open file to re-ask.
      const { type: _, not_marked, ...changes } = m;
      const kept = keptChanges(s.changes[m.path], changes);
      const seen = { ...s.changesSeen, [m.path]: (s.changesSeen[m.path] ?? 0) + 1 };
      // "Since I saw it" ends once the file is seen as it is, or has no mark (37.12). While it is
      // changed it stays, though its text may be gone: the file's answer says so. A list git could
      // not make tells nothing.
      const marks = new Map(kept.files.map((f) => [f.path, f.seen]));
      const here = (f: OpenFile) => f.worktree === m.path && !m.error;
      const left = leaveSinceSeen(s.openFiles, (f) => here(f) && marks.get(f.path) !== "changed");
      const openFiles = notMarked(left, (f) => {
        if (f.worktree === m.path && f.path === not_marked) return true;
        const done = here(f) && (!marks.has(f.path) || marks.get(f.path) === "seen");
        return !!f.notMarked && !done;
      });
      return { changes: { ...s.changes, [m.path]: kept }, changesSeen: seen, openFiles };
    }
    case "comments":
      return { comments: { ...s.comments, [m.path]: m.comments } };
    case "commits": {
      const { type: _, ...commits } = m;
      return { commits: { ...s.commits, [m.path]: commits } };
    }
    case "scripts": {
      const { type: _, ...scripts } = m;
      return { scripts: { ...s.scripts, [m.path]: scripts } };
    }
    case "sessions":
      return { sessions: m.sessions, sessionsError: m.error, sessionsTruncated: m.truncated };
    case "session_deleted":
      return { sessions: s.sessions?.filter((x) => x.id !== m.id) ?? null };
    case "delete_session_failed":
      return withNotice(s, "error", `Cannot delete the session: ${m.message}`, m.message);
    case "line_author":
      return authorAnswered(s, m);
    case "moved": {
      const { type: _, ...moved } = m;
      return { moved: withMoved(s, moved) };
    }
    case "session_files":
      return {
        sessionFiles: { ...s.sessionFiles, [m.id]: { files: m.files, truncated: m.truncated } },
      };
    case "resume_card": {
      // Closed meanwhile: nothing to show it in.
      const card = s.resumeCards[m.id];
      if (!card) return {};
      const turn = { prompt: m.prompt, answer: m.answer, files: m.files };
      return { resumeCards: { ...s.resumeCards, [m.id]: { ...card, turn } } };
    }
    case "usage_history": {
      const { type: _, ...usageHistory } = m;
      return { usageHistory };
    }
    case "notes": {
      const notes = Object.fromEntries(m.items.map((n) => [noteKey(n.target), n.text]));
      return { notes: { ...s.notes, [hostKey(m.host)]: notes } };
    }
    case "note_failed":
      return withNotice(s, "error", m.message);
    case "turns": {
      const { type: _, ...turns } = m;
      return { turns: { ...s.turns, [m.path]: turns } };
    }
    case "restore_plan": {
      // The dialog closed meanwhile, or asks about another restore.
      const { restoreAsked } = s;
      if (!restoreAsked || !plans(restoreAsked, m)) return {};
      const { type: _, ...plan } = m;
      return { restoreAsked: { ...restoreAsked, plan } };
    }
    case "restored":
      return restored(s, m);
    // The archived worktrees (38.13).
    case "archive_plan": {
      const { type: _, ...plan } = m;
      return archivePlanned(s, plan);
    }
    case "archives":
      return archivesListed(s, { archives: m.archives, error: m.error });
    case "archive_restore_plan": {
      const { type: _, ...plan } = m;
      return backPlanned(s, plan);
    }
    case "archive_worktree_failed":
      return notArchived(s, m.path, m.message, m.risk);
    case "archive_failed":
      return archiveFailed(s, m.id, m.message);
    case "worktree_use": {
      const { type: _, ...use } = m;
      return measured(s, use);
    }
    // For the open dialog's agent only (37.8): one that comes late is of no one's.
    case "timeline": {
      const { timeline } = s;
      if (timeline?.agent !== m.id || timeline.ended !== null) return {};
      return { timeline: { ...timeline, sent: m.timeline, at: Date.now() } };
    }
    // The CPU and memory dialog's host only (37.7): one that comes late is of no one's.
    case "resources": {
      const { resources } = s;
      if (!resources || hostKey(resources.host) !== hostKey(m.host)) return {};
      const { available, memory, terminals, left, left_more } = m;
      const listed = new Set(left.map(processKey));
      const ending = Object.entries(resources.ending).filter(([key]) => listed.has(key));
      const sent = { available, memory, terminals, left, left_more };
      return { resources: { ...resources, sent, ending: Object.fromEntries(ending) } };
    }
    case "process_ended": {
      const { resources } = s;
      if (!resources?.sent || hostKey(resources.host) !== hostKey(m.host)) return {};
      const { sent, ending } = resources;
      const key = processKey(m);
      if (m.error !== null) {
        return { resources: { ...resources, ending: { ...ending, [key]: m.error } } };
      }
      const left = sent.left.filter((p) => processKey(p) !== key);
      return { resources: { ...resources, sent: { ...sent, left } } };
    }
    case "search_results": {
      const { type: _, ...searchResults } = m;
      return { searchResults };
    }
    case "dirs": {
      const { type: _, ...dirs } = m;
      return { dirs };
    }
    case "file": {
      // An equal answer keeps its object, so the view is not rebuilt (19.12).
      const { type: _, ...file } = m;
      // An answer to what is no longer asked ("Since I saw it" turned on or off since, 37.12): the
      // one to what is asked now is on its way.
      if ((file.since_seen !== undefined) !== sinceSeenOf(s, file)) return {};
      // A pair's file that is not the open one (25.1): its tab keeps it, as its pane shows it.
      if (aside(s, file)) {
        return { openFiles: s.openFiles.map((t) => (isFor(t, file) ? withText(s, t, file) : t)) };
      }
      const kept = s.file && sameFields(s.file, file) ? s.file : file;
      return { file: kept, edit: editFor(s, file) };
    }
    case "table": {
      const { type: _, ...table } = m;
      // What is on disk: a table with unsaved edits (25.4) shows those.
      const { edit } = fileTabState(s, table);
      if (edit && isDirty(edit)) return {};
      if (aside(s, table)) {
        return { openFiles: s.openFiles.map((t) => (isFor(t, table) ? { ...t, table } : t)) };
      }
      return { table };
    }
    case "table_edited":
      return tableEdited(s, m);
    case "file_saved":
      return answered(s, m, (b) => saved(b, m.version));
    case "save_failed":
      return answered(s, m, (b) => failed(b, m.error, m.message));
    case "file_created":
      // The new file opens in its own tab as editable text.
      return {
        ...opened(s, { worktree: m.worktree, path: m.path }, true),
        ...makeRoom(s),
        ...fileDialogDone(s, m.worktree),
      };
    case "file_renamed": {
      // Its tab, its place in the bar, its text and its edits follow the rename (or move); a
      // folder's `to` moves every path under it, with its folders' open state.
      const to = (path: string) => (within(path, m.path) ? m.to + path.slice(m.path.length) : null);
      const moved = <T extends OpenFile>(f: T | null) => {
        const path = f?.worktree === m.worktree ? to(f.path) : null;
        return f && path !== null ? { ...f, path } : f;
      };
      // Keys that end in a path of the worktree: bar keys and the trees' folders.
      const prefixes = [fileKey({ worktree: m.worktree, path: "" })].concat(
        READING_GROUPS.map((group) => `${treeKey(m.worktree, "changes", group.id)}/`),
        (["files", "changes"] as const).map((tree) => `${treeKey(m.worktree, tree)}/`),
      );
      const rekey = (key: string) => {
        const prefix = prefixes.find((p) => key.startsWith(p));
        const path = prefix === undefined ? null : to(key.slice(prefix.length));
        return path === null ? key : `${prefix}${path}`;
      };
      const rekeyed = <T>(id: T) => (typeof id === "string" ? rekey(id) : id);
      const tab = (f: FileTab) => ({ ...(moved(f) as FileTab), edit: moved(f.edit) });
      const pair = <P extends { left: PaneId; right: PaneId }>(p: P) => ({
        ...p,
        left: rekeyed(p.left),
        right: rekeyed(p.right),
      });
      // The closed ones Undo brings back (36.20): the file, and its place among the others.
      const closed = (c: HiveState["closed"][number]) => {
        const at = { ...c, bar: c.bar.map(rekeyed), split: c.split && pair(c.split) };
        if (!("file" in c.was)) return at;
        const file = tab(c.was.file);
        return { ...at, was: { file }, label: itemLabel(s, file) };
      };
      const shown = s.newFolders[m.worktree];
      return {
        openFile: moved(s.openFile),
        openFiles: s.openFiles.map(tab),
        closed: s.closed.map((c) => (c.host === s.host ? closed(c) : c)),
        tabOrder: s.tabOrder.map(rekey),
        pinnedTabs: s.pinnedTabs.map(rekey),
        splits: s.splits.map(pair),
        file: moved(s.file),
        edit: moved(s.edit),
        collapsed: Object.fromEntries(Object.entries(s.collapsed).map(([k, v]) => [rekey(k), v])),
        newFolders: shown
          ? { ...s.newFolders, [m.worktree]: shown.map((p) => to(p) ?? p) }
          : s.newFolders,
        movedRow: { worktree: m.worktree, path: m.to },
        ...fileDialogDone(s, m.worktree),
      };
    }
    case "folder_created": {
      // It shows at once, even empty, with the folders around it open.
      const open = m.path
        .split("/")
        .slice(0, -1)
        .map((_, i, parts) => [`files:${m.worktree}/${parts.slice(0, i + 1).join("/")}`, false]);
      const shown = s.newFolders[m.worktree] ?? [];
      return {
        newFolders: { ...s.newFolders, [m.worktree]: [...shown, m.path] },
        collapsed: withCollapsed(s.collapsed, Object.fromEntries(open)),
        ...fileDialogDone(s, m.worktree),
      };
    }
    case "file_deleted": {
      // The entry leaves the tree at once (the next listing confirms it), and the tabs of the
      // files it held close.
      const gone = (path: string) => within(path, m.path);
      const listing = s.worktreeFiles;
      const shown = s.newFolders[m.worktree];
      const tree = {
        ...s,
        worktreeFiles:
          listing?.path === m.worktree
            ? {
                ...listing,
                files: listing.files.filter((p) => !gone(p)),
                ignored: listing.ignored.filter((p) => !gone(p)),
              }
            : listing,
        newFolders: shown
          ? { ...s.newFolders, [m.worktree]: shown.filter((p) => !gone(p)) }
          : s.newFolders,
      };
      return closeDeleted(
        tree,
        s.openFiles.filter((f) => f.worktree === m.worktree && gone(f.path)),
      );
    }
    case "code_status": {
      // A file's answer names its language; a server's change, every file of it.
      const files = m.path
        ? { codeFiles: { ...s.codeFiles, [codeKey(m.worktree, m.path)]: m.language } }
        : {};
      if (!m.language) return files;
      const { worktree, project, language, state, message, progress, help } = m;
      const status = { worktree, project, path: null, language, state, message, progress, help };
      const key = codeKey(worktree, language);
      return { ...files, codeStatus: { ...s.codeStatus, [key]: status } };
    }
    case "code_log":
      return { codeLog: { worktree: m.worktree, language: m.language, text: m.text } };
    case "code_diagnostics": {
      // Only for a file the editor sent to its server and has not forgotten (a late one, or a
      // remote's for any path, is dropped).
      const key = codeKey(m.worktree, m.path);
      if (!(key in s.codeFiles)) return {};
      const shown = { seq: m.seq, items: m.items, hidden: m.hidden };
      return { codeDiagnostics: { ...s.codeDiagnostics, [key]: shown } };
    }
    case "code_servers":
      return { codeServers: m.servers };
    case "occurrences":
      return {
        occurrences: { id: m.id, ranges: m.ranges, source: m.source, host: m.host ?? null },
      };
    case "symbols": {
      const { id, items, truncated, error } = m;
      // Each outline is answered on its own, so a late answer may come after a newer one: ids
      // only grow (`nextQueryId`), so the newer stays.
      if (s.symbols && id < s.symbols.id) return {};
      return { symbols: { id, items, truncated, error } };
    }
    case "file_op_failed":
      // Under the dialog's field, else (a drag) as a toast.
      return s.fileDialog?.worktree === m.worktree
        ? { fileDialog: { ...s.fileDialog, error: m.message } }
        : withNotice(s, "error", m.message);
    case "disconnected":
      // The service is gone, and every agent and the watches with it.
      return {
        connection: { status: "disconnected", reason: m.reason, bundled: m.bundled },
        serviceLostAt: s.serviceLostAt ?? Date.now(),
        sessionUsage: null,
        weekUsage: null,
        usageLimits: { session: null, week: null },
        agents: {},
        agentStates: {},
        prompts: serviceGone(s),
        subagentWorktrees: [],
        conflicts: {},
        worktreeFiles: null,
        spaceAsked: [],
        // Its downloads end with it.
        installing: [],
        installAsked: null,
        // Their cards too (36.12); another host's agents still run.
        resumeCards: Object.fromEntries(
          Object.entries(s.resumeCards).filter(([key]) => agentHost(key) !== null),
        ),
      };
    // An error about a terminal (Q17: its input refused, its program not reading the 4 MiB
    // already waiting) is never silent: a toast says it, once while it shows.
    case "error":
      if (!m.channel || s.notices.some((n) => n.text === m.message)) return {};
      return withNotice(s, "error", m.message);
    case "session_located":
    case "session_moved":
    case "move_session_failed":
    // The waiting resume takes it (`src/sessions.ts`, 32.8q).
    case "resume_session_failed":
    case "restore_sessions":
    case "editor_target":
    case "hover_info":
    case "completions":
    case "completion_doc":
    // The answers to the editor's own queries (30.3): `src/viewer/references.ts` takes them.
    case "references":
    case "definition":
    // A terminal's own query (36.19): `src/terminalPaths.ts` takes it.
    case "terminal_paths":
    // Pasted into an agent's terminal (38.10): `quoteAnswered` takes it.
    case "quoted":
    // Shown before it is sent (38.14): `quoteShown` takes it.
    case "quote_shown":
    case "notification_clicked":
    case "quit_requested":
    case "menu":
    case "tray_clicked":
    case "files_dropped":
    // The `hive-file:` scheme's, kept by the Tauri side (24.2).
    case "file_range":
    // The reattach's (26.16): kept by the Tauri side, or a redraw (`connect`).
    case "terminals_kept":
    case "terminal_reset":
    // A closed terminal's Undo (36.20): `closedTerminal` takes it.
    case "terminal_held":
    // Taken before any host's data (`hostLinked`).
    case "host_link":
    case "terminal_reattached":
    // Kept in the inbox by `notify`.
    case "pull_ended":
    case "command_finished":
    case "terminal_notification":
    case "background_finished":
    case "rule_alert":
      // Answered where they were asked (see `ServiceMessage`), or presented by `notify`.
      return {};
    // A remote link's own (29.12): the app side retries it, the UI never sees one.
    case "busy":
    case "limit":
      return {};
    // 29.13: a request the role may not make, never silent (29.13c): a toast names it, and the
    // role its link was welcomed with while it still is (none once it left `connected`). The
    // same refusal of the same host while its toast shows adds none.
    case "not_allowed": {
      const link = m.host === undefined ? undefined : s.links[m.host];
      const role = link?.state === "connected" ? link.you?.role : undefined;
      const who = !link?.owner
        ? "This Hive"
        : role
          ? `Your role (${ROLE_NAME[role]})`
          : "Your role";
      // Its name on the wire ("save_file") in words; "a request" is the app side's own word for one
      // it does not know (`limits::refused`), no name to quote.
      const named = m.request === "a request" ? m.request : `“${m.request.replaceAll("_", " ")}”`;
      const text = `${who} does not allow ${named}`;
      const shown = m.host === undefined ? text : `${m.host}: ${text}`;
      const notice = s.notices.some((n) => n.text === shown) ? {} : withNotice(s, "error", text);
      // The answer to a space asked for (36.14): it is not awaited any more.
      const refused = m.request === "select_space";
      const notAllowed = { host: m.host ?? null, request: m.request };
      return { ...notice, notAllowed, ...(refused && { spaceAsked: s.spaceAsked.slice(1) }) };
    }
    // 29.15: who else is on the host's shared service, and where (the chips, Follow).
    case "presence":
      return { presence: m.people };
    case "usage_alert":
      // An inbox item and a notification (`notify`), nothing else.
      return {};
    // Who drives a shared terminal (29.14b); an ask goes once it is no longer this app's.
    case "driving": {
      const { driver, driver_name: name, you, cols, rows } = m;
      const driving = { driver, name, you, cols, rows };
      // Its id is how presence names it (29.14b), the opener's own terminal too.
      return patchTerminal(s, m.channel, { driving, asked: undefined, shared: m.terminal });
    }
    case "drive_asked": {
      const asked = { by: m.by, name: m.by_name, app: m.app };
      return patchTerminal(s, m.channel, { asked });
    }
    // Applied by `followTheme` (theme.ts) and listed in Settings → Appearance (30.5).
    case "themes":
      return { themes: { themes: m.themes, problems: m.problems } };
    case "theme": {
      const { type: _, ...theme } = m;
      return { theme };
    }
    // Settings → Plugins (31.2i): a new list means a change was made, so no failure stands.
    case "plugins":
      return { plugins: { ...s.plugins, plugins: m.plugins, error: null } };
    case "plugin_problems":
      return { plugins: { ...s.plugins, problems: m.problems } };
    // The install dialog opens over Settings or nothing; over another dialog it waits, and
    // Settings → Plugins offers it.
    // One more waits behind the one shown (a dev plugin's while the user answers another).
    case "plugin_review": {
      const reviews = [...s.plugins.reviews, m.review];
      const plugins = { ...s.plugins, reviews, waiting: null, error: null };
      const free = s.modal === null || s.modal === "settings";
      return { plugins, ...(free ? { modal: "plugin-install" as const } : {}) };
    }
    case "plugin_updates":
      return {
        plugins: { ...s.plugins, updates: m.updates, updateProblems: m.problems, waiting: null },
      };
    case "plugin_failed":
      return {
        plugins: { ...s.plugins, error: m.message, waiting: null },
        // An install asked for outside Settings is refused where it was asked for.
        ...(s.installAsked && { installAsked: null, ...withNotice(s, "error", m.message) }),
      };
    case "plugin_log":
      return { plugins: { ...s.plugins, logs: { ...s.plugins.logs, [m.id]: m.text } } };
    // The servers' store shows in the Plugins window (39.12); here only how an install ended.
    case "stored_servers":
      return { installing: m.servers.filter((server) => server.download).map((s) => s.plugin) };
    case "stored_server": {
      const { plugin, download } = m.server;
      const installAsked = s.installAsked === plugin ? null : s.installAsked;
      const others = s.installing.filter((other) => other !== plugin);
      if (download) return { installAsked, installing: [...others, plugin] };
      const ended = others.length < s.installing.length && installEnded(s, m.server);
      return {
        installAsked,
        installing: others,
        ...(ended && withNotice(s, ended.kind, ended.text)),
      };
    }
    // Hive's list of plugins (39.12f), for the Plugins window.
    case "plugin_list":
      return { pluginList: m.list };
    case "listed_plugin": {
      const list = s.pluginList;
      if (!list) return {};
      const others = list.plugins.filter((plugin) => plugin.id !== m.plugin.id);
      const plugins = [...others, m.plugin].sort((a, b) => (a.id < b.id ? -1 : 1));
      return { pluginList: { ...list, plugins } };
    }
    // For the remote hosts, told by the app side (39.12h): each plugin says its own already.
    case "plugin_withdrawals":
      return {};
    case "code_languages":
      return { codeLanguages: { available: m.available, projects: m.projects } };
    // The editor's plugin languages (31.2b); a stop is kept while its grammar is unchanged.
    case "plugin_grammars": {
      const keys = new Set(m.grammars.map(stopKey));
      const grammarStops = s.grammarStops.filter((stop) => keys.has(stop.key));
      return { plugins: { ...s.plugins, grammars: m.grammars }, grammarStops };
    }
    // The app's own layout (31.2e): this Mac's service's only, whichever host is shown; a
    // remote's would move this Mac's buttons, and a remote has no plugins (spike §4.7).
    case "layout": {
      if (m.host !== undefined) return {};
      const { type: _, host: __, ...layout } = m;
      return { layout };
    }
    // 31.2d: why a plugin's command did not run, the service's words.
    case "plugin_command_failed":
      return withNotice(s, "error", m.message);
    // 31.2h: a plugin view's or status item's content where it is shown, as the service checked
    // it.
    case "plugin_view":
      return viewRendered(s, m.place, m.content);
    case "plugin_action_failed":
      return actionFailed(s, m.plugin, m.view, m.message);
    default:
      // Every known type has its case: a new one fails the typecheck here, and a type the app
      // does not know (a newer service) changes nothing.
      m satisfies never;
      return {};
  }
}

/** Whether file `f` is a pane of a pair and not the open file (25.1). */
const aside = (s: HiveState, f: OpenFile) =>
  !!splitOf(s, fileKey(f)) && !(s.openFile && isFor(f, s.openFile));

/** Tab `t` with the service's answer `file` for its pane; an equal one keeps its object (19.12). */
function withText(s: HiveState, t: FileTab, file: FileText): FileTab {
  const text = t.text && sameFields(t.text, file) ? t.text : file;
  if (!t.editing) return { ...t, text };
  return {
    ...t,
    text,
    edit: t.edit ? fromDisk(t.edit, file, asksPending(s, file)) : startEdit(file),
  };
}

/**
 * The service's answer to the table edit on its way (25.4). It is applied only to the text it was
 * sent from: a buffer changed meanwhile (a reload, a keystroke) keeps what it has, since the answer
 * holds the old text, and the file's other edits go, their rows being the old table's. An answer
 * for nothing on its way is ignored. A refused or dropped edit takes the save waiting on it along.
 */
function tableEdited(
  s: HiveState,
  m: Extract<ServiceMessage, { type: "table_edited" }>,
): Partial<HiveState> {
  const at = { worktree: m.worktree, path: m.path };
  const [first, ...rest] = s.tableAsks;
  if (!first || !isFor(first, at)) return {};
  const from = s.tableSentFrom;
  const done = { tableAsks: rest, tableSentFrom: null };
  const dropped = {
    tableAsks: rest.filter((a) => !isFor(a, at)),
    tableSentFrom: null,
    saveAfterAsks: s.saveAfterAsks && isFor(s.saveAfterAsks, at) ? null : s.saveAfterAsks,
  };
  if (m.content === null || !m.sheet) {
    const error = m.error;
    return { ...dropped, ...patchEdits(s, at, (b) => ({ ...b, error })) };
  }
  const { edit } = fileTabState(s, at);
  // Its tab was closed meanwhile.
  if (!edit) return dropped;
  if (!from || !edit.doc.eq(from)) {
    return {
      ...dropped,
      ...withNotice(s, "error", `${m.path} changed: the table edit was dropped`),
    };
  }
  const doc = toText(m.content);
  const edits = patchEdits(s, at, (b) => ({
    ...b,
    doc: b.doc.eq(doc) ? b.doc : doc,
    error: null,
  }));
  const table = { ...at, sheets: [m.sheet], error: null };
  // A pair's file that is not the open one (25.1): its tab keeps it, as its pane shows it.
  if (aside(s, at)) {
    const openFiles = edits.openFiles.map((t) => (isFor(t, at) ? { ...t, table } : t));
    return { ...edits, ...done, openFiles };
  }
  const openFiles = edits.edit && isDirty(edits.edit) ? kept(edits.openFiles, at) : edits.openFiles;
  return { ...edits, ...done, table, openFiles };
}

/**
 * After a new listing of a worktree: the tabs of its files that the last listing held and this
 * one does not (deleted) close; one with unsaved edits asks first. A listing cut short proves
 * nothing, nor does one that lists an ignored folder holding the file: it may only be closed.
 */
function deletedFiles(s: HiveState, before: WorktreeFiles | null): HiveState {
  const now = s.worktreeFiles as WorktreeFiles;
  if (before?.path !== now.path || before.truncated || now.truncated) return s;
  const was = new Set([...before.files, ...before.ignored]);
  const is = new Set([...now.files, ...now.ignored]);
  const folders = now.ignored.filter((p) => p.endsWith("/"));
  const gone = s.openFiles.filter(
    (f) =>
      f.worktree === now.path &&
      was.has(f.path) &&
      !is.has(f.path) &&
      !folders.some((folder) => f.path.startsWith(folder)),
  );
  return closeDeleted(s, gone);
}

/**
 * The tabs of the deleted files `gone` close; those with unsaved edits once the user agrees,
 * in one question.
 */
function closeDeleted(s: HiveState, gone: OpenFile[]): HiveState {
  const dirty = gone.filter((f) => {
    const { edit } = fileTabState(s, f);
    return edit && isDirty(edit);
  });
  const next = dropAll(
    s,
    gone.filter((f) => !dirty.includes(f)),
  );
  if (dirty.length === 0) return next;
  // Files deleted earlier may still wait for their answer: one question names them all (9.24),
  // over the same dialog underneath.
  const open = s.modal === "confirm" ? s.question : null;
  const all = [...(open?.deleted ?? []), ...dirty];
  const [one] = all;
  const text =
    all.length === 1
      ? `${one?.path} was deleted. Your unsaved changes to it will be lost.`
      : `${all.map((f) => f.path).join(", ")} were deleted. Your unsaved changes to them will be lost.`;
  const question: Question = {
    title: "Discard changes?",
    text,
    action: "Discard",
    run: () => useHive.setState((s) => dropAll(s, all)),
    back: open ? open.back : s.modal,
    deleted: all,
    host: s.host,
  };
  return { ...next, modal: "confirm", question };
}

/** `s` with the tabs of `files` closed, one after the other. */
function dropAll(s: HiveState, files: OpenFile[]): HiveState {
  let next = s;
  for (const f of files) next = { ...next, ...dropFile(next, f) };
  return next;
}

/** The `answer` to a save of file `f`: to its tab, and to its closed one that waits (36.20). */
const answered = (s: HiveState, f: OpenFile, answer: (b: EditBuffer) => EditBuffer) => ({
  ...patchEdits(s, f, answer),
  closed: closedAnswered(s, f, answer),
});

/** Whether `plan` is of the restore `asked` about. */
const plans = (asked: RestoreAsked, plan: RestorePlan) =>
  asked.path === plan.path &&
  asked.file === plan.file &&
  JSON.stringify(asked.from) === JSON.stringify(plan.from);

const inFiles = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

const LOST_RESTORE =
  "The connection was lost meanwhile: what it changed, if anything, is in the turn history";

const LOST_UNDO = "The connection was lost before the undo was answered: it can be asked for again";

/** The restore the host shown in `s` was doing when its connection ended is never answered. */
function restoreUnanswered(s: HiveState): Partial<HiveState> {
  const asked = s.restoreAsked;
  if (!asked?.busy) return {};
  return { restoreAsked: { ...asked, plan: null, busy: false, refused: LOST_RESTORE } };
}

/** Nor is any other asked of `host`. */
const restoresUnanswered = (s: HiveState, host: string | null): Partial<HiveState> => ({
  restores: s.restores.filter((key) => !key.startsWith(onHostKey(host, ""))),
});

/** Nor is the undo `host` was doing: asked again, one that was done says so. */
function undoUnanswered(s: HiveState, host: string | null): Partial<HiveState> {
  const offer = s.undoRestore;
  if (!offer?.undoing || offer.host !== host) return {};
  return { undoRestore: { ...offer, undoing: false, failed: LOST_UNDO } };
}

/**
 * An undo ended (37.13), or found it was done already (no save, no error). It is offered again
 * unless it is whole: another try goes on.
 */
function undone(s: HiveState, m: Extract<HostMessage, { type: "restored" }>): Partial<HiveState> {
  const { path, files, save, error } = m;
  const offer = s.undoRestore;
  const of = offer?.undoing && offer.path === path && offer.host === (m.host ?? null);
  // A discard is named as its offer was (37.15).
  const what = of ? offerNames(offer).what : "the restore";
  if (!error) {
    const whole = of && offer.discarded ? what : `the restore of ${inFiles(files)}`;
    const said =
      save === null ? `${what.replace("the", "The")} was undone already` : `Undid ${whole}`;
    const notice = withNotice(s, "info", said);
    // The one before it can be undone now.
    return { ...notice, ...(of ? { undoRestore: offer.earlier ?? null } : {}) };
  }
  const failed = save === null ? `Cannot undo ${what}: ${error}` : `The undo stopped: ${error}`;
  if (of) return { undoRestore: { ...offer, undoing: false, failed } };
  return withNotice(s, "error", failed, error);
}

/** A restore ended (37.13): whatever it changed can be undone, though it stopped. */
function restored(s: HiveState, m: Extract<HostMessage, { type: "restored" }>): Partial<HiveState> {
  if (m.undone) return undone(s, m);
  const { path, files, save, error } = m;
  const host = m.host ?? null;
  // A remote's word alone offers no Undo, which would bury the others.
  if (!s.restores.includes(onHostKey(host, path))) return {};
  const restores = restoreAnswered(s.restores, host, path);
  const asked = s.restoreAsked?.path === path && s.restoreAsked.busy ? s.restoreAsked : null;
  if (save === null) {
    const why = error ?? "nothing changed";
    // Nothing changed: the dialog says why, and looks again.
    if (asked) {
      return { restores, restoreAsked: { ...asked, plan: null, busy: false, refused: why } };
    }
    return { restores, ...withNotice(s, "error", `Cannot restore: ${why}`, why) };
  }
  const done = asked && s.modal === "restore" ? { restoreAsked: null, modal: null } : {};
  const offer = { host, path, save, files, error };
  return { ...done, restores, undoRestore: offered(s, offer) };
}

/** Closes the file dialog when the answer is for its worktree. */
function fileDialogDone(s: HiveState, worktree: string): Partial<HiveState> {
  return s.fileDialog?.worktree === worktree ? { fileDialog: null, modal: null } : {};
}

/**
 * The app's own fields a message of a host not shown may change (26.18): its terminals, the
 * toasts, the bell's seen agents (keyed apart by host, `agentKey`), and this Mac's account
 * logins (27.11: only this Mac's `claude_logins` sets them), and every host's Settings → Sharing
 * (29.12, keyed by host) with whether its link's service is shared now (29.13c), and this Mac's
 * plugins (31.2d: a local message while a remote is shown). The rest of what
 * it changes is that host's data, kept in `stash`.
 */
const SHARED_FIELDS = [
  "terminals",
  "notices",
  // The closed tabs Undo brings back (36.20), each with its host.
  "closed",
  // The last restore's Undo (37.13), with its host.
  "undoRestore",
  // The discards asked for (37.15), by host.
  "discards",
  // The restores asked for (37.13), by host.
  "restores",
  "pendingSeen",
  // The calls (33.23): one sequence for every host, so a cell compares any host's calls.
  "callSeq",
  "agentCalls",
  "claudeLogins",
  "sharing",
  "mentions",
  // The user's notes, by host, and the open resume cards, their agents keyed by host (36.12).
  "notes",
  "resumeCards",
  // The timeline dialog (37.8), its agent keyed by host.
  "timeline",
  // The CPU and memory dialog (37.7), of the one host it names.
  "resources",
  "links",
  // A query's answer (30.2b): its editor takes it by its id, whichever host is shown.
  "occurrences",
  // The app's layout (31.2e): this Mac's, also while a remote host is shown.
  "layout",
  // This Mac's languages and the servers it downloads (38.21d), whichever host is shown.
  "codeLanguages",
  "installing",
  "installAsked",
  // This Mac's plugins (31.2a, 31.2d): only the local service sends them (a remote's are never
  // passed on, `REMOTE_TO_UI`), and their commands are the palette's and keymap's in any space.
  "plugins",
  // The plugin grammars this app stopped (31.2b): their languages colour any host's files.
  "grammarStops",
  // This Mac's plugins' views (31.2h): only the local service sends them, for any place.
  "pluginViews",
  "pluginActionErrors",
  "pluginStatusLast",
  // Claude's prompts (38.11), each with its host: this Mac's end with its service.
  "prompts",
] as const;

/**
 * `m` applied to the store: to its host's data (26.18), the shown one's or the one kept in
 * `stash`, so a host's paths and ids never meet another's. A remote's agents come keyed
 * (`keyed` in `hosts.ts`).
 */
export function applied(s: HiveState, m: HostMessage): Partial<HiveState> {
  if (m.type === "host_link") return hostLinked(s, m);
  if (isPromptMessage(m)) return prompted(s, m);
  if (hostKey(m.host) === hostKey(s.host)) return named(s, reduce(s, m), m.host);
  const view = hostView(s, m.host ?? null);
  const patch = named(s, reduce(view, m), m.host);
  const shared = Object.fromEntries(
    SHARED_FIELDS.flatMap((f) => (f in patch ? [[f, patch[f]]] : [])),
  );
  const data: HostData = { ...hostData(view), ...hostPatch(patch) };
  return { ...shared, stash: { ...s.stash, [hostKey(m.host)]: data } };
}

/**
 * `patch` with the toasts a remote's message raised naming its host (26.18 review): the toasts
 * are one for every host, so "gpu-box: <why>" says which host refused.
 */
function named(s: HiveState, patch: Partial<HiveState>, host?: string): Partial<HiveState> {
  if (host === undefined || !patch.notices) return patch;
  const old = new Set(s.notices.map((n) => n.id));
  const notices = patch.notices.map((n) =>
    old.has(n.id) ? n : { ...n, text: `${host}: ${n.text}` },
  );
  return { ...patch, notices };
}

/**
 * A remote host's link changed (26.17): its state, since now when it is a new one. A host
 * removed from the settings goes with its data; while shown, this Mac's spaces show instead.
 */
function hostLinked(
  s: HiveState,
  m: Extract<HostMessage, { type: "host_link" }>,
): Partial<HiveState> {
  const { type: _, host, ...link } = m;
  if (link.state === "removed") {
    // Its places of the last run go too (28.27): a host added again starts anew.
    forgetHostPlaces(host);
    const { [host]: __, ...links } = s.links;
    const shown = switchedHost(s, s.host === host ? null : s.host);
    const { [host]: ___, ...stash } = shown.stash ?? s.stash;
    const mentions = withoutHost(s.mentions, host);
    return {
      ...shown,
      links,
      stash,
      mentions,
      prompts: hostRemoved(s, host),
      notes: withoutHost(s.notes, host),
      ...withoutHostAgents(s, host),
    };
  }
  const was = s.links[host];
  const since = was?.state === link.state ? was.since : Date.now();
  const links = { ...s.links, [host]: { ...link, since } };
  const prompts = hostReached(s, host, link.state === "connected");
  // Linked again: its service sends the user's mentions (29.17) and notes (36.12) anew,
  // when it has some, and its silenced spaces (36.15), and answers nothing asked of the link
  // before (36.14).
  if (link.state === "connected" && was?.state !== "connected") {
    const anew = onHost(s, host, (view) => ({
      silences: {},
      spaceAsked: [],
      ...restoreUnanswered(view),
      ...archivingUnanswered(view),
    }));
    const mentions = withoutHost(s.mentions, host);
    const undo = {
      ...undoUnanswered(s, host),
      ...discardsUnanswered(s, host),
      ...restoresUnanswered(s, host),
    };
    return { ...anew, ...undo, links, prompts, mentions, notes: withoutHost(s.notes, host) };
  }
  // Its link down (29.15): who was there is no longer known, and nobody there is followed; a
  // new link is sent anew who is there.
  const left = was?.state === "connected" && link.state !== "connected";
  const gone = left ? forgotPresence(s, host) : {};
  // A shared service dropped this app past one of its caps (29.13c): never only a dot, a toast
  // says why while the link tries again.
  const dropped = link.state === "reconnecting" && link.kind === "limit";
  if (!dropped || was?.state === "reconnecting") return { links, prompts, ...gone };
  return {
    links,
    prompts,
    ...gone,
    ...withNotice(s, "error", `${host}: ${link.reason} Reconnecting…`),
  };
}

/** `host`'s presence and the space asked of it forgotten, and a follow there ended (29.15). */
function forgotPresence(s: HiveState, host: string): Partial<HiveState> {
  const following = s.following?.host === host ? null : s.following;
  return { ...onHost(s, host, () => ({ presence: [], spaceAsked: [] })), following };
}

/** The numbered places and the visits (36.16) without removed `host`'s agents. */
function withoutHostAgents(s: HiveState, host: string) {
  const places = Object.entries(s.agentPlaces).filter(([, p]) => agentHost(p.agent) !== host);
  return {
    agentPlaces: Object.fromEntries(places),
    agentVisits: s.agentVisits.filter((id) => agentHost(id) !== host),
  };
}

/** `mentions` without `host`'s (29.17). */
function withoutHost<T>(byHost: Record<string, T>, host: string | undefined): Record<string, T> {
  const { [hostKey(host)]: _, ...others } = byHost;
  return others;
}

/** The only way service data enters the store. */
export function apply(message: HostMessage): void {
  useHive.setState((s) => applied(s, message));
}

import { isTauri } from "@tauri-apps/api/core";
import type { PickAnswer, PickAsk } from "../elementPicker";
import type { PushAt, WorkflowValue } from "../git";
import type { HunkAsk } from "../hunks";
import type {
  AccountDir,
  AgentMark,
  AppMode,
  ArchiveRisk,
  CodeChange,
  DiffBase,
  GhAccount,
  LineSide,
  ListRead,
  NoteTarget,
  PluginFrom,
  PluginPermission,
  RestoreFrom,
  ServiceMessage,
  SessionTarget,
  Settings,
  Sharing,
  ShownView,
  Silence,
  SpaceEnv,
  TableEdit,
  ViewAt,
} from "../protocol";
import type { PullAction } from "../pulls";
import type { RunAction } from "../runs";
import type { Tray } from "../tray";
import type { Quote } from "../viewer/quote";
import { tauriTransport } from "./tauri";

/**
 * A session to resume (32.8q): its id, whether a new session starts from it (`fork`), the Claude
 * account asked ("Continue in", the launch's restore; left out: the service picks it), and the
 * folder its tab shows the terminal in (its `cwd`).
 */
export type SessionResume = {
  id: string;
  fork: boolean;
  /** Only typed: the user presses Enter (38.13). */
  typed?: boolean;
  account?: AccountDir;
  cwd: string;
};

/**
 * How the UI talks to the service. Control messages (service → UI) all arrive in the
 * `connect` handler; each terminal's output arrives in the `onData` given to `openTerminal`.
 */
export interface Transport {
  /** Starts (or, after a reload, re-attaches to) the service. Resolves once requested. */
  connect(onMessage: (message: ServiceMessage) => void): Promise<void>;
  /**
   * Runs the service in WSL or on Windows from now on (12.5.4), the first run's choice or the
   * settings' switch: the app keeps it and reconnects, answering `app_mode` then the new
   * connection's messages.
   */
  setMode(mode: AppMode): Promise<void>;
  /** Tries remote `host`'s link again now (26.17), whatever stopped it; answered by `host_link`. */
  reconnectHost(host: string): Promise<void>;
  /**
   * Restarts remote `host`'s service of another version (Q8), ending its terminals; answered by
   * `host_link`.
   */
  restartRemote(host: string): Promise<void>;
  /**
   * The app is quitting (26.18, Q2): each remote host of `byes` ends its terminals and agents
   * when its `end`, else keeps them for the keep time, as for a dropped link. Resolves once
   * they closed their links, or after 2 s.
   */
  byeHosts(byes: [host: string, end: boolean][]): Promise<void>;
  /**
   * Opens a terminal in `cwd` and resolves with its id (the frame channel). It gets the Claude
   * `account` (12.2), which must be one of the settings' accounts; without one, the current one.
   * It runs on `host` (26.18: null for this Mac), else on the host shown.
   */
  openTerminal(
    cwd: string,
    cols: number,
    rows: number,
    onData: (bytes: Uint8Array) => void,
    account?: AccountDir,
    host?: string | null,
  ): Promise<number>;
  /**
   * Resumes the listed session `resume.id` in a new terminal, or starts a new session from it
   * (32.8q): the service picks its Claude account, moves its log there and types its resume
   * command. Resolves with the terminal's id (the frame channel) once asked; the service answers
   * on it with `terminal_opened`, then the output in `onData`, or with `resume_session_failed`.
   * It runs on `host` (null: this Mac), else on the host shown.
   */
  resumeSession(
    resume: SessionResume,
    cols: number,
    rows: number,
    onData: (bytes: Uint8Array) => void,
    host?: string | null,
  ): Promise<number>;
  /**
   * The page takes the output of terminal `id`, one it does not have (`terminal_kept`), in
   * `onData`: kept by the app through a WebContent crash (18.21), or by a remote service while
   * the app was gone (26.16), whose ring then arrives first. Rejects for a terminal that is not
   * open.
   */
  attachTerminal(id: number, onData: (bytes: Uint8Array) => void): Promise<void>;
  /**
   * Watches a shared service's terminal `terminal` (29.14a, a `terminals` id) read-only, its
   * output in `onData`, and resolves with the id the page knows it by. It runs on `host` (the
   * shared service's link), else the host shown.
   */
  watchTerminal(
    terminal: number,
    cwd: string,
    onData: (bytes: Uint8Array) => void,
    host?: string | null,
  ): Promise<number>;
  /** Stops watching terminal `id` (29.14a): nothing more of it arrives. */
  unwatchTerminal(id: number): Promise<void>;
  /** Hands terminal `id` over to the teammate `to` (29.14b), their app `app` when they have two. */
  handOver(id: number, to: string, app?: string | null): Promise<void>;
  /** Takes terminal `id` back, or gives it back from its driver (29.14b). */
  takeBack(id: number): Promise<void>;
  /** Asks terminal `id`'s driver to hand it over (29.14b). */
  askToDrive(id: number): Promise<void>;
  /**
   * Asks which of `texts`, words of a line of terminal `id`, name a file of its worktree (36.19);
   * answered by `terminal_paths` with the same `query`.
   */
  findPaths(id: number, query: number, texts: string[]): Promise<void>;
  writeTerminal(id: number, data: string): Promise<void>;
  resizeTerminal(id: number, cols: number, rows: number): Promise<void>;
  closeTerminal(id: number): Promise<void>;
  /**
   * Closes terminal `id`'s tab with Undo (36.20): the service holds it for some seconds, its output
   * still coming, and says so (`terminal_held`); then it ends as `closeTerminal`'s.
   */
  holdTerminal(id: number): Promise<void>;
  /** Takes the held terminal `id` back: its output never stopped. */
  undoClose(id: number): Promise<void>;
  /**
   * `bytes` more of the terminal's output were written to its screen (9.19): the service stops
   * reading a terminal's PTY while too much of its output is unacknowledged.
   */
  ackTerminal(id: number, bytes: number): Promise<void>;
  /** Asks for every project with its worktrees again; they arrive as `projects`. */
  listProjects(): Promise<void>;
  /** Asks the service to follow `path`; answered by `project_added` or `add_project_failed`. */
  addProject(path: string): Promise<void>;
  /**
   * Stops following the project `id` (9.28); its files stay on disk. Answered by `spaces`,
   * `settings` (when it had settings) and `project_removed`, or by `remove_project_failed`.
   */
  removeProject(id: string): Promise<void>;
  /**
   * `git init` in the folder project `id` (23.1). Nothing answers it: `projects` comes once the
   * service sees the repository, an `error` when it failed.
   */
  initGit(id: string): Promise<void>;
  /**
   * A new project (23.2): the folder `name` made in `parent` (a Linux path, `dirs`'
   * `linux_path`), `git init` in it when `git`, then followed. Answered by `project_created` or
   * `add_project_failed`.
   */
  createProject(parent: string, name: string, git: boolean): Promise<void>;
  /** The folder `name` made in `parent` (23.2); answered by `dir_created` or `create_dir_failed`. */
  createDir(parent: string, name: string): Promise<void>;
  /**
   * A new, empty space (6.14), made the current one. Answered by `spaces` or `space_failed`,
   * as are the three below.
   */
  createSpace(name: string, env: SpaceEnv): Promise<void>;
  /** Renames a space and replaces its terminals' environment (new terminals only). */
  updateSpace(id: string, name: string, env: SpaceEnv): Promise<void>;
  /** Removes a space without projects (never the last one). */
  deleteSpace(id: string): Promise<void>;
  /** Makes `id` the current space: the sidebar and the Sessions panel show its projects. */
  selectSpace(id: string): Promise<void>;
  /**
   * Holds the space's alerts back, or (null) lets it alert again (36.15). Answered by `silences`
   * or `space_failed`.
   */
  silenceSpace(id: string, silence: Silence | null): Promise<void>;
  /**
   * Whether each Claude account has logged in (21.6), the default one first; answered by
   * `claude_logins`: this Mac's, or with `host` that remote host's own (27.11).
   */
  listClaudeLogins(host?: string): Promise<void>;
  /** Settings → Sharing of the remote host `host`'s own service (29.12); answered by `sharing`. */
  getSharing(host: string): Promise<void>;
  /** Saves `host`'s Sharing settings (29.12); answered by `sharing`, or `sharing_failed`. */
  setSharing(host: string, sharing: Sharing): Promise<void>;
  /**
   * The accounts logged in to `gh` (9.30), in `ghConfigDir` when set (else `gh`'s own config);
   * answered by `gh_accounts`, logins only.
   */
  listGhAccounts(ghConfigDir: string | null): Promise<void>;
  /**
   * Makes `account` `gh`'s own active account, for every shell on the machine (ask first);
   * answered by `gh_accounts`.
   */
  switchGhAccount(ghConfigDir: string | null, account: GhAccount): Promise<void>;
  /**
   * `account`'s git name and noreply email (21.5), from GitHub with its token; answered by
   * `gh_identity` or `gh_identity_failed`.
   */
  getGhIdentity(ghConfigDir: string | null, account: GhAccount): Promise<void>;
  /**
   * The project's pull requests (9.31); answered by `pulls`. Without `force` the service sends
   * a list under 2 minutes old again instead of asking GitHub.
   */
  listPulls(project: string, force: boolean): Promise<void>;
  /** One pull request's details; answered by `pull`, then its review threads, `pull_threads`. */
  openPull(project: string, number: number): Promise<void>;
  /**
   * The text to paste into `terminal`, an agent's, for someone else's words (38.10); answered by
   * `quoted`, with why not when no `claude` runs in it.
   */
  quoteForAgent(id: number, quote: Quote, terminal: number): Promise<void>;
  /** That text only to be shown before it is sent (38.14); answered by `quote_shown`. */
  showQuote(id: number, quote: Quote): Promise<void>;
  /**
   * What is at a point of the page previewed at `port`, or beside the last element answered
   * (38.14, macOS): answered within a second or two, by the app, never the service.
   */
  pickElement(port: number, ask: PickAsk): Promise<PickAnswer>;
  /**
   * How long ago a mouse button was pressed (ms, 38.25), wherever it was: the app is asked, as a
   * page's frame tells of none. Null where it cannot tell (anywhere but on macOS).
   */
  sincePress(): Promise<number | null>;
  /**
   * Answered by `pull_done` (then `pull` and `pulls` again) or `pull_failed`; a checkout by
   * `worktree_created`. Ask before merging or closing.
   */
  actOnPull(project: string, number: number, action: PullAction): Promise<void>;
  /**
   * A pull request from `worktree`'s branch, pushed first to `push` (the remote and ref the
   * user confirmed, 27.6) when not null; answered by `pull_done` or `pull_failed`.
   */
  createPull(
    worktree: string,
    title: string,
    body: string,
    base: string,
    draft: boolean,
    push: PushAt | null,
  ): Promise<void>;
  /**
   * The workflows of `project` that can be run by hand, as `worktree`'s `HEAD` has them
   * (27.6); answered by `workflows`.
   */
  listWorkflows(project: string, worktree: string): Promise<void>;
  /**
   * `gh workflow run`; answered by `workflow_started` (then `run` and the `branch` list) or
   * `workflow_failed`. Ask first.
   */
  runWorkflow(
    project: string,
    workflow: string,
    branch: string,
    inputs: WorkflowValue[],
  ): Promise<void>;
  /** Stages or unstages files of `worktree` (27.6); answered by `git_done` or `git_failed`. */
  stageFiles(worktree: string, paths: string[], staged: boolean): Promise<void>;
  /** The hunks of a file's diff with `HEAD` (37.15); answered by `file_hunks`. */
  listHunks(worktree: string, path: string): Promise<void>;
  /** Stages or unstages one hunk, as it was told; answered by `file_hunks`. */
  applyHunk(worktree: string, path: string, ask: HunkAsk): Promise<void>;
  /** Commits what is staged (ask first); answered by `git_done` or `git_failed`. */
  commit(worktree: string, message: string): Promise<void>;
  /** Where `push` would push `worktree`'s branch; answered by `push_target`. */
  getPushTarget(worktree: string): Promise<void>;
  /**
   * Pushes `worktree`'s branch, never forced, while it and its remote and ref are still
   * `branch` and `at` (as shown to the user); answered by `git_done` or `git_failed`.
   */
  push(worktree: string, branch: string, at: PushAt): Promise<void>;
  /**
   * The project's latest Actions runs (9.32), on `branch` only when not null; answered by
   * `runs`. Without `force` the service sends a list under 2 minutes old again.
   */
  listRuns(project: string, branch: string | null, force: boolean): Promise<void>;
  /** One run's jobs and steps; answered by `run`. */
  openRun(project: string, run: number): Promise<void>;
  /** The end of a job's log; answered by `job_log`. */
  openJobLog(project: string, job: number): Promise<void>;
  /**
   * Answered by `run_done` (then `run` and the `branch` list again) or `run_failed`. Ask
   * before cancelling.
   */
  actOnRun(project: string, run: number, action: RunAction, branch: string | null): Promise<void>;
  /**
   * The subfolders of the folder `path` ends in (Windows when `windows`; the home folder when
   * empty), hidden ones too when `hidden` or when its last name starts with `.`; answered by
   * `dirs`.
   */
  listDirs(path: string, windows: boolean, hidden: boolean): Promise<void>;
  /** Answered by `branches`. */
  listBranches(project: string): Promise<void>;
  /** Checks a new worktree name with the CLI's rule; answered by `worktree_name_validated`. */
  validateWorktreeName(project: string, name: string): Promise<void>;
  /** `hive worktree create`; answered by `worktree_created` or `create_worktree_failed`. */
  createWorktree(project: string, name: string, base: string | null): Promise<void>;
  /**
   * A worktree for issue `number` of the project's GitHub repository, on a branch the service
   * names from its number and title, from `base`; answered by `worktree_created` or
   * `create_worktree_failed` with the name `#<number>`.
   */
  createIssueWorktree(project: string, number: number, base: string | null): Promise<void>;
  /**
   * `git worktree remove` (with `--force` when `force`); the branch stays. Answered by
   * `worktree_removed` or `remove_worktree_failed`.
   */
  removeWorktree(path: string, force: boolean): Promise<void>;
  /** Renames a Claude worktree; answered by `worktree_renamed` or `rename_worktree_failed`. */
  renameWorktree(path: string, name: string): Promise<void>;
  /**
   * A review of the worktree `path` (27.4): a new worktree on a new branch `review-<name>` from
   * its branch's tip, shown under it. Answered by `worktree_created` or `create_worktree_failed`
   * (named `path`).
   */
  createReview(path: string): Promise<void>;
  /** What bringing the review `path`'s changes back would do; answered by `bring_back_plan`. */
  planBringBack(path: string): Promise<void>;
  /**
   * Brings the review `path`'s commits into the reviewed branch while the plan shown still holds
   * (the reviewed branch `into` at `base`, the review's at `tip`): only on the user's click
   * (#12). Answered by `brought_back` or `bring_back_failed`.
   */
  bringBack(path: string, into: string, base: string, tip: string): Promise<void>;
  /**
   * Removes the review `path` as `removeWorktree` does, and its branch when every commit of it
   * was brought back. Answered by `worktree_removed` or `remove_worktree_failed`.
   */
  discardReview(path: string, force: boolean): Promise<void>;
  /**
   * Watches one worktree instead of any other; its files arrive as `files`, again on every change,
   * each time with its `changes` against `base`.
   */
  watchWorktree(path: string, base: DiffBase): Promise<void>;
  /** Stops watching (the files panel closed). */
  unwatchWorktree(): Promise<void>;
  /**
   * The ignored folders open in the watched worktree's tree, replacing the last ones sent: the
   * service lists one level of each and watches it; answered by `files` when the list changes.
   */
  expandIgnored(path: string, folders: string[]): Promise<void>;
  /**
   * The terminal shown (null: none, or a file is), whether the window has the focus and is
   * visible; and where the UI is and whom it follows, for presence on a shared service (29.15).
   * To the shown host's service, or to `host`'s (null: this Mac's) when given.
   */
  setView(
    terminal: number | null,
    focused: boolean,
    visible: boolean,
    at: ViewAt,
    host?: string | null,
  ): Promise<void>;
  /** What differs from `base` in the worktree at `path`; answered by `changes`. */
  listChanges(path: string, base: DiffBase): Promise<void>;
  /** The commits of the worktree at `path` to compare with (27.2); answered by `commits`. */
  listCommits(path: string): Promise<void>;
  /** The turns kept of the worktree at `path` (37.13); answered by `turns`. The owner's only. */
  listTurns(path: string): Promise<void>;
  /**
   * What restoring the worktree at `path`, or its one `file`, to `from` would change (37.13):
   * nothing changes; answered by `restore_plan`. The owner's only.
   */
  planRestore(path: string, from: RestoreFrom, file: string | null): Promise<void>;
  /**
   * Restores as the plan with `token` said, unless anything in it changed since (37.13); answered
   * by `restored`. The owner's only.
   */
  restore(path: string, from: RestoreFrom, file: string | null, token: string): Promise<void>;
  /**
   * Puts back what the restore `save` replaced in the worktree at `path` of `host` (null: this
   * Mac's), unless it changed since (37.13); answered by `restored`. The owner's only.
   */
  undoRestore(path: string, save: number, host: string | null): Promise<void>;
  /**
   * What archiving the worktree at `path` keeps and what is lost (38.13): nothing changes;
   * answered by `archive_plan`. This and the archives' other requests are the owner's only.
   */
  planArchive(path: string): Promise<void>;
  /**
   * Archives the worktree at `path` as the plan with `token` said: saved, then its folder removed;
   * `accepted`: the `risk`s of earlier refusals the user goes past. Answered by
   * `worktree_removed` or `archive_worktree_failed`, then `archives`.
   */
  archiveWorktree(path: string, token: string, accepted: ArchiveRisk[]): Promise<void>;
  /** The archived worktrees (38.13); answered by `archives`. */
  listArchives(): Promise<void>;
  /** How the archive `id` comes back now (38.13); answered by `archive_restore_plan`. */
  planArchiveRestore(id: number): Promise<void>;
  /**
   * Makes the archived worktree `id` again at `path` on `branch`, as its plan said (38.13); it
   * stays archived too. Answered by `worktree_created` or `archive_failed`, then `archives`.
   */
  restoreArchive(id: number, path: string, branch: string | null): Promise<void>;
  /** Deletes the archive `id` for good (38.13); answered by `archives` or `archive_failed`. */
  deleteArchive(id: number): Promise<void>;
  /**
   * Measures the linked worktrees of `project` one after the other (38.13), each answered by a
   * `worktree_use`, until `stopMeasuring`.
   */
  measureWorktrees(project: string): Promise<void>;
  stopMeasuring(): Promise<void>;
  /**
   * Marks `files` of the worktree at `path` as seen in its diff against `base`, or not (27.1);
   * answered by `changes`, or `error` when the marks cannot be kept.
   */
  markSeen(
    path: string,
    base: DiffBase,
    files: string[],
    seen: boolean,
    shown?: string,
  ): Promise<void>;
  /** The review comments of the worktree at `path` (27.3); answered by `comments`. */
  listComments(path: string): Promise<void>;
  /**
   * A review comment `body` on lines `from`–`to` (1-based) of `file` in the worktree at `path`
   * (27.3); answered by `comments`, or `error` when it is refused.
   */
  addComment(path: string, file: string, from: number, to: number, body: string): Promise<void>;
  /** Resolves the comment `id`, or opens it again (27.3); answered by `comments`. */
  resolveComment(path: string, id: number, resolved: boolean): Promise<void>;
  /**
   * Deletes the comment `id` (27.3): the user's own, or anyone's for the owner (29.17); answered
   * by `comments`, or `error` when it is refused.
   */
  deleteComment(path: string, id: number): Promise<void>;
  /**
   * The comment `id`, the user's own, now says `body` (29.17); answered by `comments`, or `error`
   * when it is refused.
   */
  editComment(path: string, id: number, body: string): Promise<void>;
  /**
   * The user read their mention `id` on `host` (29.17, null: this Mac's); answered by `mentions`.
   */
  readMention(id: string, host: string | null): Promise<void>;
  /**
   * What this app is alerted for on `host`'s shared service (29.16): `every` shared agent, or
   * only the agents its user drives and those of the person followed. No answer.
   */
  alertFor(every: boolean, host: string): Promise<void>;
  /**
   * Keeps the agent `id` (its session id) of `host` (null: this Mac's) pending, or sets or cancels
   * its reminder (36.9); answered by its `agent_state`, or `error` when it cannot be done.
   */
  markAgent(id: string, mark: AgentMark, host: string | null): Promise<void>;
  /** The scripts of the worktree at `path` (23.4); answered by `scripts`. */
  listScripts(path: string): Promise<void>;
  /** Claude sessions of the followed projects; answered by `sessions`. */
  listSessions(): Promise<void>;
  /** Where Windows sees a session's log or folder; answered by `session_located`. */
  locateSession(id: string, target: SessionTarget): Promise<void>;
  /** Deletes a session's log; answered by `session_deleted` or `delete_session_failed`. */
  deleteSession(id: string): Promise<void>;
  /**
   * Who wrote `line` (1-based) of `path` in the worktree (27.5), on its `side`: the file as it
   * is, or the diff's old side at `base`; answered by `line_author`.
   */
  whoWrote(
    worktree: string,
    path: string,
    line: number,
    side: LineSide,
    base: DiffBase,
  ): Promise<void>;
  /** The lines of a file's diff against `base` that moved (37.16); answered by `moved`. */
  getMoved(worktree: string, path: string, base: DiffBase): Promise<void>;
  /** The files the session `id` changed, as Hive recorded (27.5); answered by `session_files`. */
  listSessionFiles(id: string): Promise<void>;
  /**
   * The last turn of the session `id` that a terminal of `host` runs (null: this Mac's), for its
   * resume card (36.12); answered by `resume_card`. The owner's only.
   */
  getResumeCard(id: string, host: string | null): Promise<void>;
  /**
   * The tokens used on each of `days` (their midnights in ms, then the last one's end) in the
   * shown host's projects (37.10), of its current space's account or of all; answered by
   * `usage_history`, more than once while logs are still to be counted. The owner's only.
   */
  getUsageHistory(days: number[], allAccounts: boolean): Promise<void>;
  /**
   * What the agent `id` of `host` (null: this Mac's) did in its turns, with its turn `turn`
   * (null: the newest) whole (37.8): `timeline` comes now, and again when it changed, until
   * `unwatchTimeline` or another turn is asked for. The owner's only.
   */
  watchTimeline(id: string, turn: number | null, host: string | null): Promise<void>;
  unwatchTimeline(host: string | null): Promise<void>;
  /**
   * What the terminals of `host` (null: this Mac's) take of it (37.7): `resources` comes every two
   * seconds, until `unwatchResources` or the end of its connection. The owner's only.
   */
  watchResources(host: string | null): Promise<void>;
  unwatchResources(host: string | null): Promise<void>;
  /**
   * Ends one process a closed terminal of `host` left behind (37.7), which the service checks
   * again; answered by `process_ended`. The owner's only.
   */
  endProcess(pid: number, started: number, host: string | null): Promise<void>;
  /**
   * The user's note on a session or a worktree of `host` (null: this Mac's) is now `text`, none
   * when empty (36.12); answered by `notes` or `note_failed`. The owner's only.
   */
  setNote(target: NoteTarget, text: string, host: string | null): Promise<void>;
  /**
   * The text of Claude's prompt `prompt` of `host` as typed so far (38.11), saved in Claude's file;
   * answered only by `prompt_failed` or `prompt_ended`. The owner's only.
   */
  setPrompt(prompt: string, content: string, host: string | null): Promise<void>;
  /**
   * The user is done with Claude's prompt: Claude gets `content` (null: the text it came with).
   * Answered by `prompt_closed`, `prompt_failed` or `prompt_ended`.
   */
  closePrompt(prompt: string, content: string | null, host: string | null): Promise<void>;
  /**
   * Moves a session's log into the Claude account `configDir`'s folder (null: the default
   * one); answered by `session_moved` or `move_session_failed`.
   */
  moveSession(id: string, configDir: string | null): Promise<void>;
  /** The lines of a followed worktree's files holding `query`; answered by `search_results`. */
  searchFiles(worktree: string, query: string): Promise<void>;
  /**
   * A file of a followed worktree on disk and at `base`, or, `sinceSeen` (37.12), as it was
   * when marked seen against `base`; answered by `file`.
   */
  openFile(worktree: string, path: string, base: DiffBase, sinceSeen?: boolean): Promise<void>;
  /** A CSV or TSV file of a followed worktree on disk as a table (23.6); answered by `table`. */
  openTable(worktree: string, path: string): Promise<void>;
  /**
   * `edit` on the table of `content`, the text of a CSV or TSV file being edited (25.4), or with
   * none that text's table; answered by `table_edited`. Nothing is written on disk.
   */
  editTable(worktree: string, path: string, content: string, edit: TableEdit | null): Promise<void>;
  /**
   * Writes `content` over the file if its bytes on disk still have `version` (null: the file
   * must not exist); answered by `file_saved` or `save_failed`.
   */
  saveFile(worktree: string, path: string, content: string, version: string | null): Promise<void>;
  /**
   * Creates the empty file `name` in `folder` ("" for the worktree's root), never over another;
   * answered by `file_created` (the file then opens) or `file_op_failed`.
   */
  createFile(worktree: string, folder: string, name: string): Promise<void>;
  /**
   * Renames the file `path` to `name` in its folder, never over another; answered by
   * `file_renamed` or `file_op_failed`.
   */
  renameFile(worktree: string, path: string, name: string): Promise<void>;
  /**
   * Moves the file `path` into `folder` ("" for the worktree's root), keeping its name, never
   * over another; answered by `file_renamed` or `file_op_failed`.
   */
  moveFile(worktree: string, path: string, folder: string): Promise<void>;
  /**
   * Deletes the file or folder `path` for good, a folder with what it holds; answered by
   * `file_deleted` or `file_op_failed`.
   */
  deleteFile(worktree: string, path: string): Promise<void>;
  /**
   * Creates the folder `name` in `folder` ("" for the worktree's root), never over an entry;
   * answered by `folder_created` or `file_op_failed`.
   */
  createFolder(worktree: string, folder: string, name: string): Promise<void>;
  /**
   * The file's Windows path for its default app (an empty `path`: the worktree's folder), or a
   * file's or folder's to show in the file manager (`reveal`); answered by `editor_target`.
   */
  openInEditor(worktree: string, path: string, reveal: boolean): Promise<void>;
  /**
   * The editor shows the file, its buffer's `text` (30.2a): its language server gets it;
   * answered by `code_status` with its `path`. `on` is the host the file is on (null: this
   * Mac), as it was when the editor opened it, for its edits and close too.
   */
  codeOpen(worktree: string, path: string, text: string, on: string | null): Promise<void>;
  /** The buffer's edits since the last ones (30.2a), applied in order; `seq` grows. */
  codeEdit(
    worktree: string,
    path: string,
    seq: number,
    changes: CodeChange[],
    on: string | null,
  ): Promise<void>;
  /** The editor no longer shows the file (30.2a). */
  codeClose(worktree: string, path: string, on: string | null): Promise<void>;
  /**
   * Starts the worktree's `language` server again (30.2a), or looks for one that is not there
   * ("Check again", 38.21d); answered by `code_status`.
   */
  restartCodeServer(worktree: string, language: string): Promise<void>;
  /**
   * "Show errors" (38.21c): the diagnostics of the worktree's `language` files hidden for the
   * project's older TypeScript are shown from now on; told by `code_diagnostics`.
   */
  showCodeErrors(worktree: string, language: string): Promise<void>;
  /**
   * Whether `language`'s server may run in the project (30.2a, Q4; 38.21d), or with null every
   * one: refused, or no longer refused at once. Answered by `settings`. `on` is the project's
   * host (null: this Mac).
   */
  trustProject(
    project: string,
    language: string | null,
    allowed: boolean,
    on: string | null,
  ): Promise<void>;
  /** "Not now" to the offer of `language`'s server on this Mac (38.21d): it goes. */
  dismissCodeOffer(language: string): Promise<void>;
  /**
   * The languages Hive can install a server for, and this Mac's projects' answers (38.21d);
   * answered by `code_languages`.
   */
  listCodeLanguages(): Promise<void>;
  /** The last of a server's error output (30.2a); answered by `code_log`. */
  getCodeLog(worktree: string, language: string): Promise<void>;
  /** The language servers this Mac's service finds (30.2a); answered by `code_servers`. */
  listCodeServers(): Promise<void>;
  /**
   * The server's type and docs for the name at `at` (a UTF-16 offset) of the open file, in its
   * text at edit `seq` (30.4a); answered by `hover_info` with `id`. `on` as for `codeOpen`.
   */
  hover(
    id: number,
    worktree: string,
    path: string,
    seq: number,
    at: number,
    on: string | null,
  ): Promise<void>;
  /**
   * The server's completions at `at` (a UTF-16 offset) of the open file, in its text at edit
   * `seq` (31.5), `explicit` when the keymap asked; answered by `completions` with `id` (none
   * when cancelled or the text moved on). `on` as for `codeOpen`.
   */
  complete(
    id: number,
    worktree: string,
    path: string,
    seq: number,
    at: number,
    explicit: boolean,
    on: string | null,
  ): Promise<void>;
  /**
   * The docs and imports of item `index` of the completion `completion` (31.5); answered by
   * `completion_doc` with `id`. `on` as for `codeOpen`.
   */
  resolveCompletion(
    id: number,
    worktree: string,
    path: string,
    seq: number,
    completion: number,
    index: number,
    on: string | null,
  ): Promise<void>;
  /**
   * The occurrences of the symbol at the UTF-16 offset `at` of the open file's text at its edit
   * `seq` (30.2b); answered by `occurrences` with `id` (one id space for every code query),
   * nothing when the text moved on. `on` as for `codeOpen`.
   */
  findOccurrences(
    id: number,
    worktree: string,
    path: string,
    seq: number,
    at: number,
    on: string | null,
  ): Promise<void>;
  /** The code query `id` asked of the host `on` is no longer wanted (30.2b). */
  cancelQuery(id: number, on: string | null): Promise<void>;
  /**
   * The symbols of an open file at its edit `seq` (30.4c), asked of the host it was opened on
   * (`on`); answered by `symbols` with `id`.
   */
  outline(
    id: number,
    worktree: string,
    path: string,
    seq: number,
    on: string | null,
  ): Promise<void>;
  /**
   * Every reference across the worktree to `symbol`, the word at the UTF-16 offset `at` of the
   * open file's text at edit `seq` (30.3); answered by `references` with `id`, from the server
   * or `git grep` (`symbol` is what it looks for). `on` as for `codeOpen`.
   */
  findReferences(
    id: number,
    worktree: string,
    path: string,
    seq: number,
    at: number,
    symbol: string,
    on: string | null,
  ): Promise<void>;
  /**
   * Where the symbol at the UTF-16 offset `at` of the open file's text at edit `seq` is defined
   * (30.3); answered by `definition` with `id`. `on` as for `codeOpen`.
   */
  findDefinition(
    id: number,
    worktree: string,
    path: string,
    seq: number,
    at: number,
    on: string | null,
  ): Promise<void>;
  /** Answered by `settings` (also sent after every `welcome`). */
  getSettings(): Promise<void>;
  /** Saves the whole settings; answered by `settings`, or `settings_failed` with nothing saved. */
  setSettings(settings: Settings): Promise<void>;
  /**
   * A new Claude account named `name` whose folder the service makes (22.3); answered by
   * `settings`, or `settings_failed` with nothing made.
   */
  createAccount(name: string): Promise<void>;
  /**
   * Removes the Claude account whose folder is `configDir`, deleting the folder too when
   * `deleteFolder` and Hive made it (22.3); answered by `settings` and, when the folder could
   * not be deleted, `settings_failed`; by `settings_failed` alone with nothing removed.
   */
  removeAccount(configDir: string, deleteFolder: boolean): Promise<void>;
  /**
   * The settings file's Windows path, the file written first when missing; answered by
   * `editor_target` with an empty `worktree`.
   */
  openSettingsFile(): Promise<void>;
  /** What the settings' About section shows; answered by `diagnostics`. */
  getDiagnostics(): Promise<void>;
  /** What the folder every Claude account shares holds (21.9); answered by `shared`. */
  getShared(): Promise<void>;
  /**
   * Adds `@~/.claude/CLAUDE.md` at the top of the `CLAUDE.md` of the account whose folder is
   * `configDir`, or makes it with that line (33.22, the user's click); answered by `shared`.
   */
  importInstructions(configDir: string): Promise<void>;
  /**
   * What uninstalling Hive would remove (23.5): `keepData` keeps the settings, spaces and
   * accounts, `accounts` also takes the account folders Hive made. Answered by `uninstall_list`.
   */
  listUninstall(keepData: boolean, accounts: boolean): Promise<void>;
  /**
   * Uninstalls Hive with these choices: the service ends every terminal, removes the list and
   * answers `uninstalled`; nothing else is answered after it.
   */
  uninstall(keepData: boolean, accounts: boolean): Promise<void>;
  /**
   * The shared folder's Windows path, the folder made first when missing; answered by
   * `editor_target` with an empty `worktree` and the `path` `shared`.
   */
  openShared(): Promise<void>;
  /** The themes (30.5); answered by `themes`. Refused for a remote host: themes are this Mac's. */
  listThemes(): Promise<void>;
  /**
   * "New theme…": writes `~/.hive/themes/<id>.json`, named `name`, extending `extends`, never
   * over a file; answered by `themes`, then `editor_target` with an empty `worktree` and the
   * `path` `themes/<id>.json` (its `error` saying why nothing was written).
   */
  createTheme(id: string, name: string, extends_: string): Promise<void>;
  /** "Edit theme": answered by `editor_target` with the `path` `themes/<id>.json`. */
  openTheme(id: string): Promise<void>;
  /** The themes folder, made when missing; answered by `editor_target` with the `path` `themes`. */
  openThemesFolder(): Promise<void>;
  /**
   * Fetches and checks a plugin (31.2i), nothing installed yet; answered by `plugin_review` (the
   * install dialog) or `plugin_failed`. Plugins are this Mac's: refused for a remote host.
   */
  installPlugin(from: PluginFrom): Promise<void>;
  /** Installs the plugin of `review` and grants what it asks; answered by `plugins` or `plugin_failed`. */
  confirmPlugin(review: number): Promise<void>;
  /** Drops the plugin of `review`, nothing installed; nothing answers it. */
  cancelPlugin(review: number): Promise<void>;
  /** Removes plugin `id`, its data and grants; answered by `plugins` or `plugin_failed`. */
  removePlugin(id: string): Promise<void>;
  /** Switches plugin `id` on or off; answered by `plugins` or `plugin_failed`. */
  enablePlugin(id: string, enabled: boolean): Promise<void>;
  /** Grants or revokes one permission of plugin `id`; answered by `plugins` or `plugin_failed`. */
  grantPlugin(id: string, permission: PluginPermission, granted: boolean): Promise<void>;
  /** Asks each plugin installed from Git for a newer tag; answered by `plugin_updates`. */
  checkPluginUpdates(): Promise<void>;
  /** The last of plugin `id`'s log (its code's output); answered by `plugin_log`. */
  getPluginLog(id: string): Promise<void>;
  /** The language servers Hive can download (38.21a); answered by `stored_servers`. */
  listStoredServers(): Promise<void>;
  /**
   * Downloads and installs plugin `plugin`'s server, or updates it; only for a user's click.
   * `stored_server` tells how it goes, `plugin_failed` why it did not start.
   */
  installServer(plugin: string): Promise<void>;
  /** Stops the download of plugin `plugin`'s server; told by `stored_server`. */
  cancelServer(plugin: string): Promise<void>;
  /** Removes plugin `plugin`'s server; told by `stored_server`, or `plugin_failed`. */
  removeServer(plugin: string): Promise<void>;
  /**
   * Hive's signed list of plugins (39.12f); answered by `plugin_list` as Hive has it, and again once
   * read from the network, when it is due (`opened`: at most once an hour; `again`: now).
   */
  readPluginList(why: ListRead): Promise<void>;
  /**
   * Installs, or updates, the plugin `id` of the list, whose page said `shown`; only for a user's
   * click. `listed_plugin` tells how it goes, `plugin_failed` why it did not start.
   */
  installListed(id: string, shown: string): Promise<void>;
  /**
   * Ends the install of the plugin `id` of the list, whatever it is doing; `listed_plugin` tells once
   * it has ended, with no failure.
   */
  cancelListed(id: string): Promise<void>;
  /**
   * Runs the command `command` of the plugin `plugin` (31.2d), the local service's (plugins are
   * this Mac's), with where the user is as its context: `host` the shown host (null: this Mac)
   * and `worktree` the selected worktree's path. Answered by `plugin_command_failed` when it
   * does not run.
   */
  runPluginCommand(
    plugin: string,
    command: string,
    host: string | null,
    worktree: string | null,
  ): Promise<void>;
  /**
   * The plugin views and status items shown now (31.2h), each where the user is: to the local
   * service (plugins are this Mac's), which renders each one newly shown (`plugin_view`).
   */
  showPluginViews(shown: ShownView[]): Promise<void>;
  /**
   * The user acted on `action` of the view `view` of `plugin` (31.2h), with where the user is;
   * the view comes again (`plugin_view`), or `plugin_action_failed` says why it failed.
   */
  pluginAction(
    plugin: string,
    view: string,
    action: string,
    host: string | null,
    worktree: string | null,
  ): Promise<void>;
  /**
   * Asks GitHub for a newer release and downloads it, its progress in `update_downloading`;
   * answered by `update_ready` once one is downloaded. `manual` (the menu's "Check for
   * Updates…") also answers "up to date" and a failed check (`update_checked`), and offers again
   * an update already downloaded.
   */
  checkUpdate(manual?: boolean): Promise<void>;
  /**
   * Installs the downloaded release and restarts the app, at once or (`whenIdle`, 33.17) once no
   * agent is mid-turn, after a countdown (`update_waiting`); answered by `update_failed` on a
   * failure.
   */
  installUpdate(whenIdle?: boolean): Promise<void>;
  /** "Not now" (33.17): an update waiting for the agents waits no more (`update_ready`). */
  cancelUpdate(): Promise<void>;
  /**
   * How many open files have unsaved edits (33.18), sent when it changes: quitting asks while any
   * has, and an update that waits (`update_waiting`) restarts only once none has.
   */
  unsavedEdits(count: number): Promise<void>;
  /**
   * An OS notification about `agent` (13.5), shown by the app side; a click on it brings the
   * window up and is answered by `notification_clicked`.
   */
  showNotification(title: string, body: string, agent: string): Promise<void>;
  /**
   * Whether the OS lets Hive show notifications (17.19); answered by `notification_permission`
   * (`unknown` where the app cannot ask).
   */
  checkNotifications(): Promise<void>;
  /** Opens macOS's notification settings, where the user lets Hive notify again (17.19). */
  openNotificationSettings(): Promise<void>;
  /**
   * What macOS lets programs in Hive's terminals do (25.5), read without prompting; answered by
   * `terminal_permissions` (`unknown` where the app cannot read them).
   */
  checkTerminalPermissions(): Promise<void>;
  /** Opens macOS's settings at this permission's pane, where the user allows Hive (25.5). */
  openPrivacySettings(pane: "screen_recording" | "accessibility"): Promise<void>;
  /**
   * Plays the alert tone from the app at `volume` percent (17.19: macOS, where a hidden
   * webview's audio can be throttled); rejects where the app plays none.
   */
  playTone(volume: number): Promise<void>;
  /**
   * The menu bar icon (17.22), built by the app side from `tray`; choosing a pending agent in
   * its menu is answered by `tray_clicked`.
   */
  setTray(tray: Tray): Promise<void>;
  /**
   * The files copied in Finder as pasting them types them (18.3, macOS): their paths, shell-quoted,
   * each followed by a space; empty when the clipboard holds none. Rejects where the app cannot
   * read the clipboard.
   */
  pastedFiles(): Promise<string>;
}

/**
 * The Tauri transport inside the app; the in-browser fake service otherwise or with `?mock`.
 * `?mock=mismatch` / `?mock=disconnected` make the fake service fail the connection;
 * `?mock=empty` starts it with no projects; `?mock=remote` links it to a second fake service, the
 * remote host `gpu-box` (26.18, `mockHosts.ts`), and `&hosts=<n>` adds fake hosts up to n in
 * every link state (27.8); `?mock=guest` also starts with alice's Hive on gpu-box joined, which
 * takes this user for a Viewer, or with `&role=collaborator` a Collaborator (29.13c, in
 * `?mock=remote` too once joined); `?mock=choose` first asks where the service runs (12.5.4); `?mock=update` offers an update whose restart reloads the page as the new version (33.17, `mockUpdate.ts`); `?mock=states` adds agents in every state; `?mock=noise` changes files of every class (37.14); `?mock=moved` moves lines between its files (37.16);
 * `?mock=load[&cast=<url>]` replays a recording into
 * every terminal (the load test, 1.11). `&layout=tidy` (with any of these but `remote` and
 * `guest`) has the plugin "Tidy bar" in use, which hides the notifications bell and moves the
 * version (31.2e); `&views=on` puts the plugin `docker`'s panel view and status item in the layout
 * (31.2h). The fake service is a chunk of its own, loaded only then (9.24): the app's
 * startup bundle does not carry it.
 */
export async function pickTransport(
  tauri = isTauri(),
  search = location.search,
): Promise<Transport> {
  const params = new URLSearchParams(search);
  const mock = params.get("mock");
  if (tauri && mock === null) return tauriTransport;
  if (mock === "remote" || mock === "guest") {
    const { createHostsTransport } = await import("./mockHosts");
    const role = params.get("role") === "collaborator" ? "collaborator" : "viewer";
    const hosts = Number(params.get("hosts") ?? 1);
    return createHostsTransport(params.get("cast"), hosts, role, mock === "guest");
  }
  const { createMockTransport } = await import("./mock");
  const tidy = params.get("layout") === "tidy";
  return createMockTransport(mock, params.get("cast"), {
    tidy,
    views: params.get("views") === "on",
  });
}

export const transport = await pickTransport();

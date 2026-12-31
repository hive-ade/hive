import { Channel, type InvokeArgs, invoke } from "@tauri-apps/api/core";
import type { PickAnswer } from "../elementPicker";
import type { ServiceMessage } from "../protocol";
import { showFailure, useHive } from "../store";
import type { Transport } from ".";

/**
 * A command whose answer (if any) comes later as a service message (9.21): a failure (e.g. the
 * link is down) is shown as an error toast, never swallowed. The promise still rejects, already
 * handled, so a caller that set a pending state ("Removing…") can end it.
 */
const send = (cmd: string, args?: InvokeArgs) => showFailure(invoke<void>(cmd, args));

/**
 * A code query (30.2b–30.4c), sent without the failure toast: it goes at every rest of the
 * cursor or pointer, and the editor falls back on its own when it cannot go (the promise
 * still rejects, already handled, as `send`'s).
 */
const quiet = (cmd: string, args?: InvokeArgs) => {
  const action = invoke<void>(cmd, args);
  action.catch(() => {});
  return action;
};

/**
 * The host the UI's requests about spaces, projects, worktrees, files and sessions go to (26.18):
 * the shown one's (`HiveState.host`), whose data the UI shows; absent for the local service.
 */
const shownHost = () => useHive.getState().host ?? undefined;

/** `send` to the shown host's service (`shownHost`). */
const hosted = (cmd: string, args?: Record<string, unknown>) =>
  send(cmd, { ...args, host: shownHost() });

// Commands live in src-tauri/src/lib.rs (`commands`); each terminal gets its own Channel (#24).
export const tauriTransport: Transport = {
  async connect(onMessage) {
    await invoke("connect", { onMessage: new Channel<ServiceMessage>(onMessage) });
  },
  setMode: (mode) => send("set_mode", { mode }),
  reconnectHost: (host) => send("reconnect_host", { host }),
  restartRemote: (host) => send("restart_remote", { host }),
  byeHosts: (byes) => send("bye_hosts", { byes }),
  openTerminal(cwd, cols, rows, onData, account, on) {
    const channel = new Channel<ArrayBuffer>((bytes) => onData(new Uint8Array(bytes)));
    const host = on === undefined ? shownHost() : (on ?? undefined);
    return invoke<number>("open_terminal", { host, cwd, cols, rows, account, onData: channel });
  },
  resumeSession(resume, cols, rows, onData, on) {
    const channel = new Channel<ArrayBuffer>((bytes) => onData(new Uint8Array(bytes)));
    const host = on === undefined ? shownHost() : (on ?? undefined);
    const ask = { ...resume, account: resume.account ?? null, cols, rows };
    return invoke<number>("resume_session", { host, resume: ask, onData: channel });
  },
  attachTerminal(id, onData) {
    const channel = new Channel<ArrayBuffer>((bytes) => onData(new Uint8Array(bytes)));
    return invoke<void>("attach_terminal", { id, onData: channel });
  },
  watchTerminal(terminal, cwd, onData, on) {
    const channel = new Channel<ArrayBuffer>((bytes) => onData(new Uint8Array(bytes)));
    const host = on === undefined ? shownHost() : (on ?? undefined);
    return invoke<number>("watch_terminal", { host, terminal, cwd, onData: channel });
  },
  unwatchTerminal: (id) => send("unwatch_terminal", { id }),
  handOver: (id, to, app) => send("hand_over", { id, to, app: app ?? null }),
  takeBack: (id) => send("take_back", { id }),
  askToDrive: (id) => send("ask_to_drive", { id }),
  findPaths: (id, query, texts) => send("find_paths", { id, query, texts }),
  quoteForAgent: (query, quote, id) => send("quote_for_agent", { id, query, quote }),
  writeTerminal: (id, data) => send("write_terminal", { id, data }),
  resizeTerminal: (id, cols, rows) => send("resize_terminal", { id, cols, rows }),
  closeTerminal: (id) => send("close_terminal", { id }),
  holdTerminal: (id) => send("hold_terminal", { id }),
  undoClose: (id) => send("undo_close", { id }),
  ackTerminal: (id, bytes) => send("ack_terminal", { id, bytes }),
  listProjects: () => hosted("list_projects"),
  addProject: (path) => hosted("add_project", { path }),
  removeProject: (id) => hosted("remove_project", { id }),
  initGit: (id) => hosted("init_git", { id }),
  createProject: (parent, name, git) => hosted("create_project", { parent, name, git }),
  createDir: (parent, name) => hosted("create_dir", { parent, name }),
  createSpace: (name, env) => hosted("create_space", { name, env }),
  updateSpace: (id, name, env) => hosted("update_space", { id, name, env }),
  deleteSpace: (id) => hosted("delete_space", { id }),
  selectSpace: (id) => hosted("select_space", { id }),
  silenceSpace: (id, silence) => hosted("silence_space", { id, silence }),
  listClaudeLogins: (host) => send("list_claude_logins", { host }),
  getSharing: (host) => send("get_sharing", { host }),
  setSharing: (host, sharing) => send("set_sharing", { host, sharing }),
  listGhAccounts: (ghConfigDir) => hosted("list_gh_accounts", { ghConfigDir }),
  switchGhAccount: (ghConfigDir, account) => hosted("switch_gh_account", { ghConfigDir, account }),
  getGhIdentity: (ghConfigDir, account) => hosted("get_gh_identity", { ghConfigDir, account }),
  listPulls: (project, force) => hosted("list_pulls", { project, force }),
  openPull: (project, number) => hosted("open_pull", { project, number }),
  showQuote: (id, quote) => hosted("show_quote", { id, quote }),
  pickElement: (port, ask) =>
    new Promise((resolve, reject) => {
      const onAnswer = new Channel<PickAnswer>(resolve);
      quiet("pick_element", { port, ask, onAnswer }).catch(reject);
    }),
  sincePress: () => invoke<number | null>("since_press"),
  actOnPull: (project, number, action) => hosted("act_on_pull", { project, number, action }),
  createPull: (worktree, title, body, base, draft, push) =>
    hosted("create_pull", { worktree, form: { title, body, base, draft, push } }),
  listWorkflows: (project, worktree) => hosted("list_workflows", { project, worktree }),
  runWorkflow: (project, workflow, branch, inputs) =>
    hosted("run_workflow", { project, workflow, branch, inputs }),
  stageFiles: (worktree, paths, staged) => hosted("stage_files", { worktree, paths, staged }),
  listHunks: (worktree, path) => hosted("list_hunks", { worktree, path }),
  applyHunk: (worktree, path, ask) => hosted("apply_hunk", { worktree, path, ask }),
  commit: (worktree, message) => hosted("commit", { worktree, message }),
  getPushTarget: (worktree) => hosted("get_push_target", { worktree }),
  push: (worktree, branch, at) => hosted("push", { worktree, branch, at }),
  listRuns: (project, branch, force) => hosted("list_runs", { project, branch, force }),
  openRun: (project, run) => hosted("open_run", { project, run }),
  openJobLog: (project, job) => hosted("open_job_log", { project, job }),
  actOnRun: (project, run, action, branch) =>
    hosted("act_on_run", { project, run, action, branch }),
  listDirs: (path, windows, hidden) => hosted("list_dirs", { path, windows, hidden }),
  listBranches: (project) => hosted("list_branches", { project }),
  validateWorktreeName: (project, name) => hosted("validate_worktree_name", { project, name }),
  createWorktree: (project, name, base) => hosted("create_worktree", { project, name, base }),
  createIssueWorktree: (project, number, base) =>
    hosted("create_issue_worktree", { project, number, base }),
  removeWorktree: (path, force) => hosted("remove_worktree", { path, force }),
  renameWorktree: (path, name) => hosted("rename_worktree", { path, name }),
  createReview: (path) => hosted("create_review", { path }),
  planBringBack: (path) => hosted("plan_bring_back", { path }),
  bringBack: (path, into, base, tip) => hosted("bring_back", { path, into, base, tip }),
  discardReview: (path, force) => hosted("discard_review", { path, force }),
  watchWorktree: (path, base) => hosted("watch_worktree", { path, base }),
  unwatchWorktree: () => hosted("unwatch_worktree"),
  expandIgnored: (path, folders) => hosted("expand_ignored", { path, folders }),
  setView: (terminal, focused, visible, at, on) => {
    const host = on === undefined ? shownHost() : (on ?? undefined);
    return send("set_view", { terminal, focused, visible, at, host });
  },
  listChanges: (path, base) => hosted("list_changes", { path, base }),
  listCommits: (path) => hosted("list_commits", { path }),
  listTurns: (path) => hosted("list_turns", { path }),
  planRestore: (path, from, file) => hosted("plan_restore", { path, from, file }),
  restore: (path, from, file, token) => hosted("restore", { path, from, file, token }),
  planArchive: (path) => hosted("plan_archive", { path }),
  archiveWorktree: (path, token, accepted) => hosted("archive_worktree", { path, token, accepted }),
  listArchives: () => hosted("list_archives"),
  planArchiveRestore: (id) => hosted("plan_archive_restore", { id }),
  restoreArchive: (id, path, branch) => hosted("restore_archive", { id, path, branch }),
  deleteArchive: (id) => hosted("delete_archive", { id }),
  measureWorktrees: (project) => hosted("measure_worktrees", { project }),
  stopMeasuring: () => hosted("stop_measuring"),
  undoRestore: (path, save, host) => send("undo_restore", { path, save, host: host ?? undefined }),
  markSeen: (path, base, files, seen, shown) =>
    hosted("mark_seen", { path, base, files, seen, shown }),
  listComments: (path) => hosted("list_comments", { path }),
  addComment: (path, file, from, to, body) => hosted("add_comment", { path, file, from, to, body }),
  resolveComment: (path, id, resolved) => hosted("resolve_comment", { path, id, resolved }),
  deleteComment: (path, id) => hosted("delete_comment", { path, id }),
  editComment: (path, id, body) => hosted("edit_comment", { path, id, body }),
  readMention: (id, host) => send("read_mention", { id, host: host ?? undefined }),
  alertFor: (every, host) => send("alert_for", { every, host }),
  markAgent: (id, mark, host) => send("mark_agent", { id, mark, host: host ?? undefined }),
  listScripts: (path) => hosted("list_scripts", { path }),
  listSessions: () => hosted("list_sessions"),
  locateSession: (id, target) => hosted("locate_session", { id, target }),
  deleteSession: (id) => hosted("delete_session", { id }),
  whoWrote: (worktree, path, line, side, base) =>
    hosted("who_wrote", { worktree, path, line, side, base }),
  getMoved: (worktree, path, base) => hosted("get_moved", { worktree, path, base }),
  listSessionFiles: (id) => hosted("list_session_files", { id }),
  getUsageHistory: (days, allAccounts) => hosted("get_usage_history", { days, allAccounts }),
  getResumeCard: (id, host) => send("get_resume_card", { id, host: host ?? undefined }),
  watchTimeline: (id, turn, host) => send("watch_timeline", { id, turn, host: host ?? undefined }),
  unwatchTimeline: (host) => send("unwatch_timeline", { host: host ?? undefined }),
  watchResources: (host) => send("watch_resources", { host: host ?? undefined }),
  unwatchResources: (host) => send("unwatch_resources", { host: host ?? undefined }),
  endProcess: (pid, started, host) =>
    send("end_process", { pid, started, host: host ?? undefined }),
  setNote: (target, text, host) => send("set_note", { target, text, host: host ?? undefined }),
  setPrompt: (prompt, content, host) =>
    send("set_prompt", { prompt, content, host: host ?? undefined }),
  closePrompt: (prompt, content, host) =>
    send("close_prompt", { prompt, content, host: host ?? undefined }),
  moveSession: (id, configDir) => hosted("move_session", { id, configDir }),
  searchFiles: (worktree, query) => hosted("search_files", { worktree, query }),
  openFile: (worktree, path, base, sinceSeen = false) =>
    hosted("open_file", { worktree, path, base, sinceSeen }),
  openTable: (worktree, path) => hosted("open_table", { worktree, path }),
  editTable: (worktree, path, content, edit) =>
    hosted("edit_table", { worktree, path, content, edit }),
  saveFile: (worktree, path, content, version) =>
    invoke("save_file", { host: shownHost(), worktree, path, content, version }),
  createFile: (worktree, folder, name) => hosted("create_file", { worktree, folder, name }),
  renameFile: (worktree, path, name) => hosted("rename_file", { worktree, path, name }),
  moveFile: (worktree, path, folder) => hosted("move_file", { worktree, path, folder }),
  deleteFile: (worktree, path) => hosted("delete_file", { worktree, path }),
  createFolder: (worktree, folder, name) => hosted("create_folder", { worktree, folder, name }),
  openInEditor: (worktree, path, reveal) => hosted("open_in_editor", { worktree, path, reveal }),
  codeOpen: (worktree, path, text, on) =>
    send("code_open", { worktree, path, text, host: on ?? undefined }),
  codeEdit: (worktree, path, seq, changes, on) =>
    send("code_edit", { worktree, path, seq, changes, host: on ?? undefined }),
  codeClose: (worktree, path, on) => send("code_close", { worktree, path, host: on ?? undefined }),
  restartCodeServer: (worktree, language) => hosted("restart_code_server", { worktree, language }),
  showCodeErrors: (worktree, language) => hosted("show_code_errors", { worktree, language }),
  trustProject: (project, language, allowed, on) =>
    send("trust_project", {
      project,
      language: language ?? undefined,
      allowed,
      host: on ?? undefined,
    }),
  dismissCodeOffer: (language) => send("dismiss_code_offer", { language }),
  listCodeLanguages: () => send("list_code_languages"),
  getCodeLog: (worktree, language) => hosted("get_code_log", { worktree, language }),
  listCodeServers: () => send("list_code_servers"),
  findOccurrences: (id, worktree, path, seq, at, on) =>
    quiet("find_occurrences", { id, worktree, path, seq, at, host: on ?? undefined }),
  cancelQuery: (id, on) => quiet("cancel_query", { id, host: on ?? undefined }),
  findReferences: (id, worktree, path, seq, at, symbol, on) =>
    quiet("find_references", {
      id,
      worktree,
      path,
      seq,
      word: [at, symbol],
      host: on ?? undefined,
    }),
  findDefinition: (id, worktree, path, seq, at, on) =>
    quiet("find_definition", { id, worktree, path, seq, at, host: on ?? undefined }),
  hover: (id, worktree, path, seq, at, on) =>
    quiet("hover", { id, worktree, path, seq, at, host: on ?? undefined }),
  complete: (id, worktree, path, seq, at, explicit, on) =>
    quiet("complete", { id, worktree, path, seq, cursor: [at, explicit], host: on ?? undefined }),
  resolveCompletion: (id, worktree, path, seq, completion, index, on) =>
    quiet("resolve_completion", {
      id,
      worktree,
      path,
      seq,
      item: [completion, index],
      host: on ?? undefined,
    }),
  outline: (id, worktree, path, seq, on) =>
    quiet("outline", { id, worktree, path, seq, host: on ?? undefined }),
  getSettings: () => send("get_settings"),
  setSettings: (settings) => send("set_settings", { settings }),
  createAccount: (name) => send("create_account", { name }),
  removeAccount: (configDir, deleteFolder) => send("remove_account", { configDir, deleteFolder }),
  openSettingsFile: () => send("open_settings_file"),
  getDiagnostics: () => send("get_diagnostics"),
  getShared: () => send("get_shared"),
  importInstructions: (configDir) => send("import_instructions", { configDir }),
  listUninstall: (keepData, accounts) => send("list_uninstall", { keepData, accounts }),
  uninstall: (keepData, accounts) => send("uninstall", { keepData, accounts }),
  openShared: () => send("open_shared"),
  listThemes: () => send("list_themes"),
  createTheme: (id, name, extends_) => send("create_theme", { id, name, extends: extends_ }),
  openTheme: (id) => send("open_theme", { id }),
  openThemesFolder: () => send("open_themes_folder"),
  installPlugin: (from) => send("plugin_install", { from }),
  confirmPlugin: (review) => send("plugin_confirm", { review }),
  cancelPlugin: (review) => send("plugin_cancel", { review }),
  removePlugin: (id) => send("plugin_remove", { id }),
  enablePlugin: (id, enabled) => send("plugin_enable", { id, enabled }),
  grantPlugin: (id, permission, granted) => send("plugin_grant", { id, permission, granted }),
  checkPluginUpdates: () => send("plugin_check_updates"),
  getPluginLog: (id) => send("get_plugin_log", { id }),
  listStoredServers: () => send("list_stored_servers"),
  installServer: (plugin) => send("install_server", { plugin }),
  cancelServer: (plugin) => send("cancel_server", { plugin }),
  removeServer: (plugin) => send("remove_server", { plugin }),
  readPluginList: (why) => send("read_plugin_list", { why }),
  installListed: (id, shown) => send("install_listed", { id, shown }),
  cancelListed: (id) => send("cancel_listed", { id }),
  runPluginCommand: (plugin, command, host, worktree) =>
    send("run_plugin_command", { plugin, command, shownHost: host, worktree }),
  showPluginViews: (shown) => send("show_plugin_views", { shown }),
  pluginAction: (plugin, view, action, host, worktree) =>
    send("plugin_action", { plugin, view, action, shownHost: host, worktree }),
  checkUpdate: (manual = false) => send("check_update", { manual }),
  installUpdate: (whenIdle = false) => send("install_update", { whenIdle }),
  cancelUpdate: () => send("cancel_update"),
  // No toast on a failure: the page sends it again at the next change (`followUnsaved`).
  unsavedEdits: (count) => invoke("unsaved_edits", { count }),
  showNotification: (title, body, agent) => send("show_notification", { title, body, agent }),
  checkNotifications: () => send("check_notifications"),
  openNotificationSettings: () => send("open_notification_settings"),
  checkTerminalPermissions: () => send("check_terminal_permissions"),
  openPrivacySettings: (pane) => send("open_privacy_settings", { pane }),
  // No toast: the caller falls back to the webview's tone.
  playTone: (volume) => invoke<void>("play_tone", { volume }),
  // No toast on a failure: the icon is a hint (`followTray` drops it).
  setTray: (tray) => invoke("set_tray", tray),
  // No toast: a paste with no files read pastes the clipboard's text (`terminals.ts`).
  pastedFiles: () => invoke<string>("pasted_files"),
};

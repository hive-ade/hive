import { afterEach, expect, test } from "bun:test";
import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { notice, noticeKind } from "../../test/notice";
import type { ServiceMessage } from "../protocol";
import { DEFAULT_SETTINGS, useHive } from "../store";
import { tauriTransport } from "./tauri";

type Args = Record<string, unknown>;

/** Where the UI is, for presence (29.15). */
const AT = {
  worktree: "/r",
  tab: { kind: "file", path: "a.rs" },
  line: 3,
  following: { name: "bob", app: "a1" },
} as const;

function record(result: unknown = null) {
  const calls: [string, Args][] = [];
  mockIPC((cmd, args) => {
    calls.push([cmd, args as Args]);
    return result;
  });
  return calls;
}

afterEach(clearMocks);

test("connect hands a channel to Rust and delivers its messages", async () => {
  const calls = record();
  const received: ServiceMessage[] = [];
  const welcome: ServiceMessage = { type: "welcome", version: "0.1.0", distro: "Ubuntu" };
  await tauriTransport.connect((m) => received.push(m));
  const [[cmd, args]] = calls;
  expect(cmd).toBe("connect");
  (args.onMessage as Channel<ServiceMessage>).onmessage(welcome);
  expect(received).toEqual([welcome]);
});

test("each terminal gets its own byte channel", async () => {
  const calls = record(7);
  const received: Uint8Array[] = [];
  expect(await tauriTransport.openTerminal("/w", 80, 24, (b) => received.push(b))).toBe(7);
  const [[cmd, { onData, ...args }]] = calls;
  expect([cmd, args]).toEqual(["open_terminal", { cwd: "/w", cols: 80, rows: 24 }]);
  (onData as Channel<ArrayBuffer>).onmessage(new Uint8Array([104, 105]).buffer);
  expect(received).toEqual([new Uint8Array([104, 105])]);
  // With a Claude account (12.2).
  await tauriTransport.openTerminal("/w", 80, 24, () => {}, { config_dir: "/c" });
  expect(calls[1]?.[1]).toMatchObject({ cwd: "/w", account: { config_dir: "/c" } });
});

test("a resumed session's terminal gets its own byte channel too (32.8q)", async () => {
  const calls = record(8);
  const received: Uint8Array[] = [];
  const resume = { id: "s", fork: true, cwd: "/w" };
  expect(await tauriTransport.resumeSession(resume, 80, 24, (b) => received.push(b))).toBe(8);
  const [[cmd, { onData, ...args }]] = calls;
  // No account asked: the service picks it.
  const asked = { ...resume, account: null, cols: 80, rows: 24 };
  expect([cmd, args]).toEqual(["resume_session", { resume: asked }]);
  (onData as Channel<ArrayBuffer>).onmessage(new Uint8Array([104]).buffer);
  expect(received).toEqual([new Uint8Array([104])]);
  // "Continue in" names one; on the host given, else the one shown (26.18).
  const account = { config_dir: "/c" };
  await tauriTransport.resumeSession({ ...resume, account }, 80, 24, () => {}, "gpu");
  expect(calls[1]?.[1]).toMatchObject({ host: "gpu", resume: { account } });
  useHive.setState({ host: "lab" });
  await tauriTransport.resumeSession(resume, 80, 24, () => {});
  await tauriTransport.resumeSession(resume, 80, 24, () => {}, null);
  expect(calls.slice(2).map(([, args]) => args.host)).toEqual(["lab", undefined]);
  useHive.setState({ host: null });
});

test("a shared terminal is watched on a channel of its own, and unwatched (29.14a)", async () => {
  const calls = record(7);
  const received: Uint8Array[] = [];
  expect(await tauriTransport.watchTerminal(7, "/w", (b) => received.push(b))).toBe(7);
  const [[cmd, { onData, ...args }]] = calls;
  expect([cmd, args]).toEqual(["watch_terminal", { terminal: 7, cwd: "/w" }]);
  (onData as Channel<ArrayBuffer>).onmessage(new Uint8Array([104]).buffer);
  expect(received).toEqual([new Uint8Array([104])]);
  await tauriTransport.watchTerminal(7, "/w", () => {}, "gpu");
  expect(calls[1]?.[1]).toMatchObject({ host: "gpu", terminal: 7 });
  await tauriTransport.unwatchTerminal(3);
  expect(calls[2]).toEqual(["unwatch_terminal", { id: 3 }]);
  // Who drives it (29.14b).
  await tauriTransport.handOver(3, "bob");
  await tauriTransport.handOver(3, "bob", "bobs-mac");
  await tauriTransport.takeBack(3);
  await tauriTransport.askToDrive(3);
  // The files its output names (36.19).
  await tauriTransport.findPaths(3, 8, ["a.ts:4"]);
  // Someone else's words for its agent (38.10).
  const run = { workflow: "CI", run: 1, branch: "b", event: "push", url: "" };
  const quote = { kind: "job_log" as const, job: "t", ...run, log: "x" };
  await tauriTransport.quoteForAgent(9, quote, 3);
  expect(calls.slice(3)).toEqual([
    ["hand_over", { id: 3, to: "bob", app: null }],
    ["hand_over", { id: 3, to: "bob", app: "bobs-mac" }],
    ["take_back", { id: 3 }],
    ["ask_to_drive", { id: 3 }],
    ["find_paths", { id: 3, query: 8, texts: ["a.ts:4"] }],
    ["quote_for_agent", { id: 3, query: 9, quote }],
  ]);
});

test("a page reloaded after a WebContent crash takes a kept terminal's bytes (18.21)", async () => {
  const calls = record();
  const received: Uint8Array[] = [];
  await tauriTransport.attachTerminal(7, (b) => received.push(b));
  const [[cmd, { onData, ...args }]] = calls;
  expect([cmd, args]).toEqual(["attach_terminal", { id: 7 }]);
  (onData as Channel<ArrayBuffer>).onmessage(new Uint8Array([33]).buffer);
  expect(received).toEqual([new Uint8Array([33])]);
});

test("terminal and project actions call their commands", async () => {
  const calls = record();
  await tauriTransport.writeTerminal(7, "ls\r");
  await tauriTransport.resizeTerminal(7, 100, 30);
  await tauriTransport.closeTerminal(7);
  await tauriTransport.holdTerminal(7);
  await tauriTransport.undoClose(7);
  await tauriTransport.ackTerminal(7, 65536);
  await tauriTransport.listProjects();
  await tauriTransport.addProject("/r");
  await tauriTransport.removeProject("/r");
  await tauriTransport.initGit("/f");
  await tauriTransport.createProject("/p", "n", true);
  await tauriTransport.createDir("/p", "d");
  const env = {
    git_name: "Me",
    git_email: null,
    gh_account: null,
    claude_account: null,
  };
  await tauriTransport.createSpace("Work", env);
  await tauriTransport.updateSpace("w", "Job", env);
  await tauriTransport.deleteSpace("w");
  await tauriTransport.selectSpace("w");
  await tauriTransport.silenceSpace("w", { until_ms: 9, except_actions: true });
  await tauriTransport.silenceSpace("w", null);
  await tauriTransport.listClaudeLogins();
  await tauriTransport.listClaudeLogins("gpu-box");
  await tauriTransport.listGhAccounts("/g");
  await tauriTransport.switchGhAccount(null, { host: "h", login: "me" });
  await tauriTransport.getGhIdentity("/g", { host: "h", login: "me" });
  await tauriTransport.listDirs("", true, true);
  await tauriTransport.listBranches("/r");
  await tauriTransport.validateWorktreeName("/r", "x");
  await tauriTransport.createWorktree("/r", "x", null);
  await tauriTransport.createIssueWorktree("/r", 42, "main");
  await tauriTransport.removeWorktree("/r/w", true);
  await tauriTransport.renameWorktree("/r/w", "y");
  await tauriTransport.getResumeCard("s", null);
  await tauriTransport.getResumeCard("s", "gpu");
  await tauriTransport.watchTimeline("s", null, null);
  await tauriTransport.watchTimeline("s", 3, "gpu");
  await tauriTransport.unwatchTimeline(null);
  await tauriTransport.unwatchTimeline("gpu");
  await tauriTransport.watchResources(null);
  await tauriTransport.watchResources("gpu");
  await tauriTransport.unwatchResources(null);
  await tauriTransport.unwatchResources("gpu");
  await tauriTransport.endProcess(7, 8, null);
  await tauriTransport.endProcess(7, 8, "gpu");
  await tauriTransport.setNote({ kind: "worktree", path: "/r/w" }, "n", null);
  await tauriTransport.setNote({ kind: "session", id: "s" }, "", "gpu");
  await tauriTransport.setPrompt("1", "a", null);
  await tauriTransport.closePrompt("1", null, "gpu");
  await tauriTransport.createReview("/r/w");
  await tauriTransport.planBringBack("/r/v");
  await tauriTransport.bringBack("/r/v", "b", "cd", "ab");
  await tauriTransport.discardReview("/r/v", false);
  await tauriTransport.watchWorktree("/r", "branch");
  await tauriTransport.unwatchWorktree();
  await tauriTransport.expandIgnored("/r", ["target"]);
  await tauriTransport.setView(3, true, false, AT);
  // To a host left (29.15), or this Mac's service, whichever is shown.
  await tauriTransport.setView(null, false, true, AT, "gpu");
  await tauriTransport.setView(null, false, true, AT, null);
  await tauriTransport.listChanges("/r", "head");
  await tauriTransport.markSeen("/r", "head", ["a"], true, "1-a");
  await tauriTransport.listComments("/r");
  await tauriTransport.addComment("/r", "a", 1, 2, "b");
  await tauriTransport.resolveComment("/r", 3, true);
  await tauriTransport.deleteComment("/r", 3);
  await tauriTransport.editComment("/r", 3, "b2");
  await tauriTransport.readMention("7", null);
  await tauriTransport.alertFor(true, "gpu");
  await tauriTransport.markAgent("s", { kind: "remind", at_ms: 9 }, "gpu");
  await tauriTransport.markAgent("s", { kind: "keep" }, null);
  await tauriTransport.listScripts("/r");
  await tauriTransport.listSessions();
  await tauriTransport.locateSession("s", "log");
  await tauriTransport.deleteSession("s");
  await tauriTransport.whoWrote("/r", "a.ts", 3, "base", "branch");
  await tauriTransport.getMoved("/r", "a.ts", "branch");
  await tauriTransport.listSessionFiles("s");
  await tauriTransport.getUsageHistory([1, 2], true);
  await tauriTransport.searchFiles("/r", "q");
  await tauriTransport.openFile("/r", "a.ts", "head");
  await tauriTransport.openFile("/r", "a.ts", "head", true);
  await tauriTransport.openTable("/r", "a.csv");
  await tauriTransport.editTable("/r", "a.csv", "a\n", { op: "remove_row", at: 0 });
  await tauriTransport.saveFile("/r", "a.ts", "x", "v");
  await tauriTransport.createFile("/r", "src", "b.ts");
  await tauriTransport.renameFile("/r", "a.ts", "c.ts");
  await tauriTransport.moveFile("/r", "a.ts", "src");
  await tauriTransport.deleteFile("/r", "src");
  await tauriTransport.createFolder("/r", "src", "lib");
  await tauriTransport.openInEditor("/r", "a.ts", true);
  await tauriTransport.codeOpen("/r", "a.ts", "fn", null);
  await tauriTransport.codeEdit("/r", "a.ts", 2, [{ from: 0, to: 1, text: "x" }], null);
  // A file of a remote space: its host, whichever is shown.
  await tauriTransport.codeClose("/r", "a.ts", "gpu-box");
  await tauriTransport.restartCodeServer("/r", "rust");
  await tauriTransport.showCodeErrors("/r", "typescript");
  await tauriTransport.trustProject("/r", "rust", true, null);
  await tauriTransport.trustProject("/r", null, false, "devbox");
  await tauriTransport.dismissCodeOffer("rust");
  await tauriTransport.listCodeLanguages();
  await tauriTransport.getCodeLog("/r", "rust");
  await tauriTransport.listCodeServers();
  await tauriTransport.findOccurrences(4, "/r", "a.ts", 2, 7, null);
  await tauriTransport.cancelQuery(4, "gpu-box");
  await tauriTransport.hover(3, "/r", "a.ts", 2, 5, null);
  await tauriTransport.hover(4, "/r", "a.ts", 0, 1, "gpu-box");
  await tauriTransport.complete(5, "/r", "a.ts", 2, 5, true, null);
  await tauriTransport.resolveCompletion(6, "/r", "a.ts", 2, 5, 1, "gpu-box");
  await tauriTransport.findReferences(5, "/r", "a.ts", 2, 7, "show", null);
  await tauriTransport.findDefinition(6, "/r", "a.ts", 2, 7, "gpu-box");
  await tauriTransport.outline(5, "/r", "a.ts", 3, "gpu-box");
  await tauriTransport.getSettings();
  await tauriTransport.setSettings(DEFAULT_SETTINGS);
  await tauriTransport.createAccount("Work");
  await tauriTransport.removeAccount("/w", true);
  await tauriTransport.openSettingsFile();
  await tauriTransport.getDiagnostics();
  await tauriTransport.getShared();
  await tauriTransport.importInstructions("/w");
  await tauriTransport.openShared();
  await tauriTransport.listThemes();
  await tauriTransport.createTheme("dawn", "Dawn", "one-light");
  await tauriTransport.openTheme("dusk");
  await tauriTransport.openThemesFolder();
  await tauriTransport.installPlugin({ kind: "git", url: "https://x.com/d", ref: null });
  await tauriTransport.confirmPlugin(2);
  await tauriTransport.cancelPlugin(3);
  await tauriTransport.removePlugin("dusk");
  await tauriTransport.enablePlugin("dusk", false);
  await tauriTransport.grantPlugin("dusk", "notify", true);
  await tauriTransport.checkPluginUpdates();
  await tauriTransport.getPluginLog("docker");
  await tauriTransport.readPluginList("opened");
  await tauriTransport.installListed("zig", "0f");
  await tauriTransport.cancelListed("zig");
  await tauriTransport.listStoredServers();
  await tauriTransport.installServer("rust");
  await tauriTransport.cancelServer("rust");
  await tauriTransport.removeServer("rust");
  await tauriTransport.runPluginCommand("docker", "restart", "gpu-box", "/r");
  const shown = { plugin: "docker", view: "list", host: null, worktree: "/r" };
  await tauriTransport.showPluginViews([shown]);
  await tauriTransport.pluginAction("docker", "list", "stop", "gpu-box", "/r");
  await tauriTransport.listUninstall(true, false);
  await tauriTransport.uninstall(false, true);
  await tauriTransport.checkUpdate();
  await tauriTransport.checkUpdate(true);
  await tauriTransport.installUpdate();
  await tauriTransport.installUpdate(true);
  await tauriTransport.cancelUpdate();
  await tauriTransport.unsavedEdits(2);
  await tauriTransport.showNotification("fix login finished", "shop", "a");
  await tauriTransport.checkNotifications();
  await tauriTransport.openNotificationSettings();
  await tauriTransport.checkTerminalPermissions();
  await tauriTransport.openPrivacySettings("accessibility");
  await tauriTransport.playTone(40);
  await tauriTransport.setMode("native");
  expect(calls).toEqual([
    ["write_terminal", { id: 7, data: "ls\r" }],
    ["resize_terminal", { id: 7, cols: 100, rows: 30 }],
    ["close_terminal", { id: 7 }],
    ["hold_terminal", { id: 7 }],
    ["undo_close", { id: 7 }],
    ["ack_terminal", { id: 7, bytes: 65536 }],
    ["list_projects", {}],
    ["add_project", { path: "/r" }],
    ["remove_project", { id: "/r" }],
    ["init_git", { id: "/f" }],
    ["create_project", { parent: "/p", name: "n", git: true }],
    ["create_dir", { parent: "/p", name: "d" }],
    ["create_space", { name: "Work", env }],
    ["update_space", { id: "w", name: "Job", env }],
    ["delete_space", { id: "w" }],
    ["select_space", { id: "w" }],
    ["silence_space", { id: "w", silence: { until_ms: 9, except_actions: true } }],
    ["silence_space", { id: "w", silence: null }],
    ["list_claude_logins", {}],
    // A remote host's own accounts (27.11).
    ["list_claude_logins", { host: "gpu-box" }],
    ["list_gh_accounts", { ghConfigDir: "/g" }],
    ["switch_gh_account", { ghConfigDir: null, account: { host: "h", login: "me" } }],
    ["get_gh_identity", { ghConfigDir: "/g", account: { host: "h", login: "me" } }],
    ["list_dirs", { path: "", windows: true, hidden: true }],
    ["list_branches", { project: "/r" }],
    ["validate_worktree_name", { project: "/r", name: "x" }],
    ["create_worktree", { project: "/r", name: "x", base: null }],
    ["create_issue_worktree", { project: "/r", number: 42, base: "main" }],
    ["remove_worktree", { path: "/r/w", force: true }],
    ["rename_worktree", { path: "/r/w", name: "y" }],
    ["get_resume_card", { id: "s", host: undefined }],
    ["get_resume_card", { id: "s", host: "gpu" }],
    ["watch_timeline", { id: "s", turn: null, host: undefined }],
    ["watch_timeline", { id: "s", turn: 3, host: "gpu" }],
    ["unwatch_timeline", { host: undefined }],
    ["unwatch_timeline", { host: "gpu" }],
    ["watch_resources", { host: undefined }],
    ["watch_resources", { host: "gpu" }],
    ["unwatch_resources", { host: undefined }],
    ["unwatch_resources", { host: "gpu" }],
    ["end_process", { pid: 7, started: 8, host: undefined }],
    ["end_process", { pid: 7, started: 8, host: "gpu" }],
    ["set_note", { target: { kind: "worktree", path: "/r/w" }, text: "n", host: undefined }],
    ["set_note", { target: { kind: "session", id: "s" }, text: "", host: "gpu" }],
    ["set_prompt", { prompt: "1", content: "a", host: undefined }],
    ["close_prompt", { prompt: "1", content: null, host: "gpu" }],
    ["create_review", { path: "/r/w" }],
    ["plan_bring_back", { path: "/r/v" }],
    ["bring_back", { path: "/r/v", into: "b", base: "cd", tip: "ab" }],
    ["discard_review", { path: "/r/v", force: false }],
    ["watch_worktree", { path: "/r", base: "branch" }],
    ["unwatch_worktree", {}],
    ["expand_ignored", { path: "/r", folders: ["target"] }],
    ["set_view", { terminal: 3, focused: true, visible: false, at: AT }],
    ["set_view", { terminal: null, focused: false, visible: true, at: AT, host: "gpu" }],
    ["set_view", { terminal: null, focused: false, visible: true, at: AT }],
    ["list_changes", { path: "/r", base: "head" }],
    ["mark_seen", { path: "/r", base: "head", files: ["a"], seen: true, shown: "1-a" }],
    ["list_comments", { path: "/r" }],
    ["add_comment", { path: "/r", file: "a", from: 1, to: 2, body: "b" }],
    ["resolve_comment", { path: "/r", id: 3, resolved: true }],
    ["delete_comment", { path: "/r", id: 3 }],
    ["edit_comment", { path: "/r", id: 3, body: "b2" }],
    ["read_mention", { id: "7", host: undefined }],
    ["alert_for", { every: true, host: "gpu" }],
    ["mark_agent", { id: "s", mark: { kind: "remind", at_ms: 9 }, host: "gpu" }],
    ["mark_agent", { id: "s", mark: { kind: "keep" }, host: undefined }],
    ["list_scripts", { path: "/r" }],
    ["list_sessions", {}],
    ["locate_session", { id: "s", target: "log" }],
    ["delete_session", { id: "s" }],
    ["who_wrote", { worktree: "/r", path: "a.ts", line: 3, side: "base", base: "branch" }],
    ["get_moved", { worktree: "/r", path: "a.ts", base: "branch" }],
    ["list_session_files", { id: "s" }],
    ["get_usage_history", { days: [1, 2], allAccounts: true }],
    ["search_files", { worktree: "/r", query: "q" }],
    ["open_file", { worktree: "/r", path: "a.ts", base: "head", sinceSeen: false }],
    ["open_file", { worktree: "/r", path: "a.ts", base: "head", sinceSeen: true }],
    ["open_table", { worktree: "/r", path: "a.csv" }],
    [
      "edit_table",
      { worktree: "/r", path: "a.csv", content: "a\n", edit: { op: "remove_row", at: 0 } },
    ],
    ["save_file", { worktree: "/r", path: "a.ts", content: "x", version: "v" }],
    ["create_file", { worktree: "/r", folder: "src", name: "b.ts" }],
    ["rename_file", { worktree: "/r", path: "a.ts", name: "c.ts" }],
    ["move_file", { worktree: "/r", path: "a.ts", folder: "src" }],
    ["delete_file", { worktree: "/r", path: "src" }],
    ["create_folder", { worktree: "/r", folder: "src", name: "lib" }],
    ["open_in_editor", { worktree: "/r", path: "a.ts", reveal: true }],
    ["code_open", { worktree: "/r", path: "a.ts", text: "fn" }],
    [
      "code_edit",
      { worktree: "/r", path: "a.ts", seq: 2, changes: [{ from: 0, to: 1, text: "x" }] },
    ],
    ["code_close", { worktree: "/r", path: "a.ts", host: "gpu-box" }],
    ["restart_code_server", { worktree: "/r", language: "rust" }],
    ["show_code_errors", { worktree: "/r", language: "typescript" }],
    ["trust_project", { project: "/r", language: "rust", allowed: true, host: undefined }],
    ["trust_project", { project: "/r", language: undefined, allowed: false, host: "devbox" }],
    ["dismiss_code_offer", { language: "rust" }],
    ["list_code_languages", {}],
    ["get_code_log", { worktree: "/r", language: "rust" }],
    ["list_code_servers", {}],
    ["find_occurrences", { id: 4, worktree: "/r", path: "a.ts", seq: 2, at: 7 }],
    ["cancel_query", { id: 4, host: "gpu-box" }],
    ["hover", { id: 3, worktree: "/r", path: "a.ts", seq: 2, at: 5 }],
    ["hover", { id: 4, worktree: "/r", path: "a.ts", seq: 0, at: 1, host: "gpu-box" }],
    ["complete", { id: 5, worktree: "/r", path: "a.ts", seq: 2, cursor: [5, true] }],
    [
      "resolve_completion",
      { id: 6, worktree: "/r", path: "a.ts", seq: 2, item: [5, 1], host: "gpu-box" },
    ],
    ["find_references", { id: 5, worktree: "/r", path: "a.ts", seq: 2, word: [7, "show"] }],
    ["find_definition", { id: 6, worktree: "/r", path: "a.ts", seq: 2, at: 7, host: "gpu-box" }],
    ["outline", { id: 5, worktree: "/r", path: "a.ts", seq: 3, host: "gpu-box" }],
    ["get_settings", {}],
    ["set_settings", { settings: DEFAULT_SETTINGS }],
    ["create_account", { name: "Work" }],
    ["remove_account", { configDir: "/w", deleteFolder: true }],
    ["open_settings_file", {}],
    ["get_diagnostics", {}],
    ["get_shared", {}],
    ["import_instructions", { configDir: "/w" }],
    ["open_shared", {}],
    ["list_themes", {}],
    ["create_theme", { id: "dawn", name: "Dawn", extends: "one-light" }],
    ["open_theme", { id: "dusk" }],
    ["open_themes_folder", {}],
    ["plugin_install", { from: { kind: "git", url: "https://x.com/d", ref: null } }],
    ["plugin_confirm", { review: 2 }],
    ["plugin_cancel", { review: 3 }],
    ["plugin_remove", { id: "dusk" }],
    ["plugin_enable", { id: "dusk", enabled: false }],
    ["plugin_grant", { id: "dusk", permission: "notify", granted: true }],
    ["plugin_check_updates", {}],
    ["get_plugin_log", { id: "docker" }],
    ["read_plugin_list", { why: "opened" }],
    ["install_listed", { id: "zig", shown: "0f" }],
    ["cancel_listed", { id: "zig" }],
    ["list_stored_servers", {}],
    ["install_server", { plugin: "rust" }],
    ["cancel_server", { plugin: "rust" }],
    ["remove_server", { plugin: "rust" }],
    [
      "run_plugin_command",
      { plugin: "docker", command: "restart", shownHost: "gpu-box", worktree: "/r" },
    ],
    [
      "show_plugin_views",
      { shown: [{ plugin: "docker", view: "list", host: null, worktree: "/r" }] },
    ],
    [
      "plugin_action",
      { plugin: "docker", view: "list", action: "stop", shownHost: "gpu-box", worktree: "/r" },
    ],
    ["list_uninstall", { keepData: true, accounts: false }],
    ["uninstall", { keepData: false, accounts: true }],
    ["check_update", { manual: false }],
    ["check_update", { manual: true }],
    ["install_update", { whenIdle: false }],
    ["install_update", { whenIdle: true }],
    ["cancel_update", {}],
    ["unsaved_edits", { count: 2 }],
    ["show_notification", { title: "fix login finished", body: "shop", agent: "a" }],
    ["check_notifications", {}],
    ["open_notification_settings", {}],
    ["check_terminal_permissions", {}],
    ["open_privacy_settings", { pane: "accessibility" }],
    ["play_tone", { volume: 40 }],
    ["set_mode", { mode: "native" }],
  ]);
});

test("an element of the page is asked for on a channel of its own (38.14)", async () => {
  const calls = record();
  const ask = { kind: "point", x: 1, y: 2 } as const;
  const answer = tauriTransport.pickElement(20_000, ask);
  type Args = { port: number; ask: unknown; onAnswer: Channel<unknown> };
  const [name, args] = calls[0] as [string, Args];
  expect([name, args.port, args.ask]).toEqual(["pick_element", 20_000, ask]);
  args.onAnswer.onmessage({ element: null });
  expect(await answer).toEqual({ element: null });
  // The layer says it, without a toast.
  mockIPC(() => {
    throw "this app cannot point at an element";
  });
  const failed = await tauriTransport.pickElement(20_000, ask).catch((error) => error);
  expect([failed, notice()]).toEqual(["this app cannot point at an element", null]);
});

test("the app is asked when the mouse was pressed, and a failure shows nothing (38.25)", async () => {
  mockIPC((cmd) => (cmd === "since_press" ? 12.5 : null));
  expect(await tauriTransport.sincePress()).toBe(12.5);
  mockIPC(() => {
    throw "no such command";
  });
  const failed = await tauriTransport.sincePress().catch((error) => error);
  expect([failed, notice()]).toEqual(["no such command", null]);
});

test("pull request actions call their commands", async () => {
  const calls = record();
  await tauriTransport.listPulls("/r", true);
  await tauriTransport.openPull("/r", 7);
  await tauriTransport.actOnPull("/r", 7, { kind: "close" });
  await tauriTransport.createPull("/r/w", "T", "B", "main", true, null);
  expect(calls).toEqual([
    ["list_pulls", { project: "/r", force: true }],
    ["open_pull", { project: "/r", number: 7 }],
    ["act_on_pull", { project: "/r", number: 7, action: { kind: "close" } }],
    [
      "create_pull",
      { worktree: "/r/w", form: { title: "T", body: "B", base: "main", draft: true, push: null } },
    ],
  ]);
});

test("Actions run actions call their commands", async () => {
  const calls = record();
  await tauriTransport.listRuns("/r", "main", false);
  await tauriTransport.openRun("/r", 9);
  await tauriTransport.openJobLog("/r", 4);
  await tauriTransport.actOnRun("/r", 9, { kind: "rerun", failed: true }, null);
  expect(calls).toEqual([
    ["list_runs", { project: "/r", branch: "main", force: false }],
    ["open_run", { project: "/r", run: 9 }],
    ["open_job_log", { project: "/r", job: 4 }],
    [
      "act_on_run",
      { project: "/r", run: 9, action: { kind: "rerun", failed: true }, branch: null },
    ],
  ]);
});

test("the archived worktrees' requests call their commands (38.13)", async () => {
  const calls = record();
  await tauriTransport.planArchive("/w");
  await tauriTransport.archiveWorktree("/w", "t", ["script"]);
  await tauriTransport.listArchives();
  await tauriTransport.planArchiveRestore(7);
  await tauriTransport.restoreArchive(7, "/w", null);
  await tauriTransport.deleteArchive(7);
  await tauriTransport.measureWorktrees("/r");
  await tauriTransport.stopMeasuring();
  expect(calls).toEqual([
    ["plan_archive", { path: "/w" }],
    ["archive_worktree", { path: "/w", token: "t", accepted: ["script"] }],
    ["list_archives", {}],
    ["plan_archive_restore", { id: 7 }],
    ["restore_archive", { id: 7, path: "/w", branch: null }],
    ["delete_archive", { id: 7 }],
    ["measure_worktrees", { project: "/r" }],
    ["stop_measuring", {}],
  ]);
});

test("a command that fails shows why as an error toast, and rejects already handled (9.21)", async () => {
  mockIPC(() => {
    throw "the hive link is down";
  });
  // Every command but these: a new one sent with a bare `invoke` fails here.
  const own = [
    "connect",
    "openTerminal",
    "resumeSession",
    "attachTerminal",
    "watchTerminal",
    "saveFile",
    "playTone",
    "setTray",
    "unsavedEdits",
    "pastedFiles",
    "findOccurrences",
    "cancelQuery",
    "hover",
    "complete",
    "resolveCompletion",
    "findReferences",
    "findDefinition",
    "outline",
    "pickElement",
    "sincePress",
  ];
  const methods = Object.entries(tauriTransport).filter(([name]) => !own.includes(name));
  expect(methods.length).toBe(Object.keys(tauriTransport).length - own.length);
  for (const [name, method] of methods) {
    useHive.setState({ notices: [] });
    const failure = await (method as () => Promise<void>)().then(
      () => "sent",
      (error: unknown) => error,
    );
    expect([name, failure, notice(), noticeKind()]).toEqual([
      name,
      "the hive link is down",
      "the hive link is down",
      "error",
    ]);
  }
  // These leave the failure to their caller.
  useHive.setState({ notices: [] });
  await expect(tauriTransport.openTerminal("/w", 80, 24, () => {})).rejects.toBe(
    "the hive link is down",
  );
  await expect(tauriTransport.attachTerminal(7, () => {})).rejects.toBe("the hive link is down");
  const resume = { id: "s", fork: false, cwd: "/w" };
  await expect(tauriTransport.resumeSession(resume, 80, 24, () => {})).rejects.toBe(
    "the hive link is down",
  );
  await expect(tauriTransport.saveFile("/w", "a", "", null)).rejects.toBe("the hive link is down");
  // A tone the app cannot play falls back to the webview's (`notify.ts`).
  await expect(tauriTransport.playTone(40)).rejects.toBe("the hive link is down");
  // The menu bar icon is a hint: `followTray` drops its failure, without a toast.
  const tray = { shown: false, urgent: null, agents: [], usage: [] };
  await expect(tauriTransport.setTray(tray)).rejects.toBe("the hive link is down");
  // So is the count of unsaved edits: `followUnsaved` sends it again at the next change.
  await expect(tauriTransport.unsavedEdits(2)).rejects.toBe("the hive link is down");
  // A paste whose files cannot be read pastes the clipboard's text (`terminals.ts`).
  await expect(tauriTransport.pastedFiles()).rejects.toBe("the hive link is down");
  // A code query goes at every rest of the cursor; the editor falls back on its own (30.2b).
  const down = "the hive link is down";
  await expect(tauriTransport.findOccurrences(1, "/w", "a", 0, 0, null)).rejects.toBe(down);
  await expect(tauriTransport.cancelQuery(1, null)).rejects.toBe(down);
  await expect(tauriTransport.hover(1, "/w", "a", 0, 0, null)).rejects.toBe(down);
  await expect(tauriTransport.complete(1, "/w", "a", 0, 0, false, null)).rejects.toBe(down);
  await expect(tauriTransport.resolveCompletion(1, "/w", "a", 0, 1, 0, null)).rejects.toBe(down);
  await expect(tauriTransport.findReferences(1, "/w", "a", 0, 0, "a", null)).rejects.toBe(down);
  await expect(tauriTransport.findDefinition(1, "/w", "a", 0, 0, null)).rejects.toBe(down);
  await expect(tauriTransport.outline(1, "/w", "a", 0, null)).rejects.toBe(down);
  expect(notice()).toBeNull();
});

test("the files copied in Finder are read by the app side (18.3)", async () => {
  const calls = record("/tmp/a.png ");
  expect(await tauriTransport.pastedFiles()).toBe("/tmp/a.png ");
  expect(calls).toEqual([["pasted_files", {}]]);
});

test("requests about the shown host's data name it; this Mac's settings never do (26.18)", async () => {
  const calls = record();
  useHive.setState({ host: "gpu-box" });
  await tauriTransport.listProjects();
  await tauriTransport.openFile("/w", "a", "head");
  await tauriTransport.saveFile("/w", "a", "x", null);
  await tauriTransport.openTerminal("/w", 80, 24, () => {});
  // A host given wins over the one shown: this Mac's, or another.
  await tauriTransport.openTerminal("/w", 80, 24, () => {}, undefined, null);
  await tauriTransport.openTerminal("/w", 80, 24, () => {}, undefined, "lab");
  await tauriTransport.getSettings();
  await tauriTransport.reconnectHost("lab");
  await tauriTransport.restartRemote("lab");
  await tauriTransport.byeHosts([["lab", false]]);
  useHive.setState({ host: null });
  await tauriTransport.listProjects();
  const hosts = calls.map(([cmd, args]) => [cmd, args.host]);
  expect(hosts).toEqual([
    ["list_projects", "gpu-box"],
    ["open_file", "gpu-box"],
    ["save_file", "gpu-box"],
    ["open_terminal", "gpu-box"],
    ["open_terminal", undefined],
    ["open_terminal", "lab"],
    ["get_settings", undefined],
    ["reconnect_host", "lab"],
    ["restart_remote", "lab"],
    ["bye_hosts", undefined],
    ["list_projects", undefined],
  ]);
  expect(calls.at(-2)?.[1]).toEqual({ byes: [["lab", false]] });
});

test("commit, push and workflow requests call their commands (27.6)", async () => {
  const calls = record();
  await tauriTransport.stageFiles("/r/w", ["a"], true);
  await tauriTransport.listHunks("/r/w", "a");
  const ask = { action: "stage", id: 1, version: "v", index: "i" } as const;
  await tauriTransport.applyHunk("/r/w", "a", ask);
  await tauriTransport.commit("/r/w", "m");
  await tauriTransport.getPushTarget("/r/w");
  const at = { remote: "origin", merge: "refs/heads/b" };
  await tauriTransport.push("/r/w", "b", at);
  await tauriTransport.listWorkflows("/r", "/r/w");
  await tauriTransport.runWorkflow("/r", "ci.yml", "b", [{ name: "n", value: "v" }]);
  expect(calls).toEqual([
    ["stage_files", { worktree: "/r/w", paths: ["a"], staged: true }],
    ["list_hunks", { worktree: "/r/w", path: "a" }],
    ["apply_hunk", { worktree: "/r/w", path: "a", ask }],
    ["commit", { worktree: "/r/w", message: "m" }],
    ["get_push_target", { worktree: "/r/w" }],
    ["push", { worktree: "/r/w", branch: "b", at }],
    ["list_workflows", { project: "/r", worktree: "/r/w" }],
    [
      "run_workflow",
      { project: "/r", workflow: "ci.yml", branch: "b", inputs: [{ name: "n", value: "v" }] },
    ],
  ]);
});

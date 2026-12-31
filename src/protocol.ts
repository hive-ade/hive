import type { GitAction, PushTarget, Staged, Workflows } from "./git";
import type { FileHunks } from "./hunks";
import type { PullDetail, PullState, Pulls, PullThreads } from "./pulls";
import type { JobLog, RunDetail, Runs } from "./runs";

// The service's messages to the app and what they carry: `hive_protocol::Control` as the app
// reads it. `protocol.test.ts` checks them against the samples the Rust side writes
// (`crates/hive-protocol/app-messages.json`).

/**
 * A message as the app side forwards it (26.17): a remote host's carries its alias as `host`,
 * the local service's none.
 */
export type HostMessage = ServiceMessage & { host?: string };

/** Service → app messages the store understands. Mirrors `hive_protocol::Control`. */
export type ServiceMessage =
  // `warning`: why the service still uses the folders of Hive before 22.1, its files not moved
  // into `~/.hive` (shown in the status bar).
  // `you` (29.12): who a shared service takes this app's user for, on a joined Hive only.
  | {
      type: "welcome";
      version: string;
      distro: string | null;
      warning?: string | null;
      you?: Guest;
      // 29.12: whether the service is shared now (its shared socket is open).
      shared?: boolean;
    }
  // `problems`: the keymap's (28.7), each a line; the entries they name are ignored.
  | { type: "settings"; settings: Settings; problems?: string[] }
  // A refused `set_settings`, or a settings file the service ignored (then `settings` holds
  // the defaults).
  | { type: "settings_failed"; message: string }
  // 30.5: the themes Settings → Appearance lists, and the folder's problems. Not sent before
  // 30.5c; the app uses them from 30.5d.
  | { type: "themes"; themes: ThemeInfo[]; problems: string[] }
  // 30.5: the theme to show, resolved by the service: the slot of a named theme's appearance,
  // or both with `system`.
  | {
      type: "theme";
      shown: "dark" | "light" | "system";
      dark?: ResolvedTheme;
      light?: ResolvedTheme;
    }
  // 31.2a: the plugins Settings → Plugins lists, by id, and every problem of them (`plugin`
  // empty: the folder's or `plugins.json`'s).
  | { type: "plugins"; plugins: PluginInfo[] }
  | { type: "plugin_problems"; problems: PluginProblem[] }
  // 31.2i: the install dialog of a plugin fetched and checked (also from `hive plugin dev`), the
  // newer tags of the plugins installed from Git, and why a plugin request did nothing.
  | { type: "plugin_review"; review: PluginReview }
  | { type: "plugin_updates"; updates: PluginUpdate[]; problems: string[] }
  | { type: "plugin_failed"; message: string }
  // 31.2i: the last 64 KiB of a plugin's log (31.2f), answering `get_plugin_log`.
  | { type: "plugin_log"; id: string; text: string }
  // 38.21a: the language servers Hive can download, by plugin id, and one of them each time it
  // changes (its download goes, ends, or it is removed).
  | { type: "stored_servers"; servers: StoredServer[] }
  | { type: "stored_server"; server: StoredServer }
  // 39.12f: Hive's signed list of plugins, answering `read_plugin_list` and again whenever it or
  // what is installed of it changes; one plugin of it, whose install starts, ends or fails; and
  // everything withdrawn, which the app side gives to each remote host (39.12h).
  | { type: "plugin_list"; list: PluginList }
  | { type: "listed_plugin"; plugin: ListedPlugin }
  | { type: "plugin_withdrawals"; serial: number; withdrawals: Withdrawal[] }
  // 31.2b: the grammars of the plugins in use, for the editor's languages.
  | { type: "plugin_grammars"; grammars: PluginGrammar[] }
  // 31.2h: what a plugin's view or status item shows at a place (its tree, its status, or why
  // neither), and why an action on a view failed (shown in the view until its next render).
  // The place is nested: its `host` (null: this Mac) is never the message's sender's.
  | { type: "plugin_view"; place: ShownView; content: ViewContent }
  | { type: "plugin_action_failed"; plugin: string; view: string; message: string }
  // 31.2e: the layout to show, the plugins' changes and the user's own `layout` merged by the
  // service: each slot's elements in order (a hidden one in none), the changes in effect, and
  // the problems of the user's `layout`. Only the local service sends it.
  | {
      type: "layout";
      slots: Record<string, string[]>;
      changes: LayoutChange[];
      problems: string[];
    }
  // 31.2d: a plugin command (its palette row or its chord) that did not run, and why: until
  // 31.2f runs plugins' code, every one. Shown as an error toast.
  | { type: "plugin_command_failed"; plugin: string; command: string; message: string }
  | ({ type: "diagnostics" } & Diagnostics)
  | ({ type: "shared" } & Shared)
  // 23.5: what uninstalling with these choices removes, and the account folders Hive made.
  | ({ type: "uninstall_list" } & UninstallList)
  // 23.5: Hive is uninstalled; `failed` is what could not go.
  | { type: "uninstalled"; failed: UninstallFailure[] }
  // From the app side (Rust), not the service: a newer release on GitHub (4.19), downloaded.
  | { type: "update_ready"; version: string }
  | { type: "update_failed"; error: string }
  // From the app side (Rust, 33.17): a newer release downloading; `percent` null without a length.
  | { type: "update_downloading"; version: string; percent: number | null }
  // From the app side (Rust, 33.17): the update waits for `agents` mid-turn to finish and for
  // `unsaved` open files to be saved (33.18), or counts `seconds` down to the restart (0:
  // restarting now).
  | {
      type: "update_waiting";
      version: string;
      agents: number;
      unsaved: number;
      seconds: number | null;
    }
  // From the app side (Rust, 33.17): a download ended with nothing to offer: the slot empties.
  | { type: "update_cleared" }
  | { type: "update_installed"; version: string }
  // From the app side (Rust): macOS runs the app translocated (17.10), so updates cannot
  // install; `notice` on the first UI of the run only.
  | { type: "translocated"; notice: boolean }
  // From the app side (Rust, macOS): whether an element of the previewed page can be pointed at
  // (38.14); false: this macOS is too old.
  | { type: "element_picker"; ready: boolean }
  // From the app side (Rust): the user clicked the OS notification about `agent` (13.5).
  | { type: "notification_clicked"; agent: string }
  // From the app side (Rust): ⌘Q, the Dock's Quit or logging out while agents would end
  // (D17.3); the UI asks as the window's Close button does.
  | { type: "quit_requested" }
  // From the app side (Rust): whether the OS lets Hive show notifications (17.19).
  | { type: "notification_permission"; permission: NotificationPermission }
  | {
      type: "terminal_permissions";
      screen_recording: NotificationPermission;
      accessibility: NotificationPermission;
    }
  // From the app side (Rust): a click on one of the app menu's own items (17.13, `menu.ts`).
  | { type: "menu"; item: string }
  // From the app side (Rust): a check the user asked for found no update; `error` null: up to date.
  | { type: "update_checked"; error: string | null }
  // From the app side (Rust): the user chose `agent` in the menu bar icon's menu (17.22).
  | { type: "tray_clicked"; agent: string }
  // From the app side (Rust, macOS): files dropped from Finder at (`x`, `y`), CSS pixels from
  // the window's top left (18.1); `text` is their paths, shell-quoted, each followed by a space.
  | { type: "files_dropped"; text: string; x: number; y: number }
  // From the app side (Rust): a terminal kept through a WebContent crash (18.21), sent to the
  // reloaded page right after `welcome`, which reattaches to it; or one a remote service kept
  // that the app does not have (26.16, the app restarted), whose tab opens from its ring.
  // `worktree` and `account` as `terminal_opened`'s; both null when it had not answered yet.
  | {
      type: "terminal_kept";
      channel: number;
      cwd: string;
      worktree: string | null;
      account: string | null;
      /** The shared service's terminal it watched (29.14a): read-only again. */
      watched?: number | null;
    }
  // From the app side (Rust): a terminal the UI shows was attached again after a reconnect
  // (26.16); the UI redraws it.
  | { type: "terminal_reattached"; channel: number }
  // From the app side (Rust, 26.17): a remote host's link changed; replayed to a reloaded UI.
  | ({ type: "host_link"; host: string; owner?: string } & HostLink)
  // `protocol`/`version` are the service's; `app_*` and `bundled` are added by the app side (Rust).
  // `bundled`: the app runs the `hive` its installer brought (not a development build).
  // `terminals` (26.17): how many terminals the service runs, which restarting it would end;
  // absent from a service before 26.17.
  | {
      type: "version_mismatch";
      protocol: number;
      version: string;
      terminals?: number;
      app_protocol: number;
      app_version: string;
      bundled: boolean;
    }
  // `worktree`: the followed worktree the service placed the terminal's cwd in, null outside.
  // `account`: the name of the Claude account it runs as (21.7).
  | { type: "terminal_opened"; channel: number; worktree: string | null; account: string }
  // No terminal opened for the `resume_session` asked on `channel` (32.8q), and why (shown as is).
  | { type: "resume_session_failed"; channel: number; id: string; message: string }
  | { type: "terminal_exited"; channel: number; code: number | null }
  // 36.20: a closed terminal is held for its Undo, or no longer.
  | { type: "terminal_held"; channel: number; held: boolean }
  | { type: "unhooked_agent"; channel: number }
  // `hive badge` in that terminal; empty clears it.
  | { type: "badge"; channel: number; text: string }
  // 17.25: a program's OSC 9;4 progress (`value` 0–100), sent when it changes.
  | { type: "terminal_progress"; channel: number; state: ProgressState; value: number }
  // 17.25: a shell command longer than `notifications.command_secs` ended in a terminal with
  // no agent, out of view of the focused window (the service decided).
  // `quiet` here and below (36.15): held back in a silenced space, an inbox item alone.
  | {
      type: "command_finished";
      channel: number;
      exit: number | null;
      secs: number;
      quiet?: boolean;
    }
  // 17.25: a program's OSC 9 / 777 notification, cleaned by the service; `notify`: also an
  // OS notification (out of view).
  | {
      type: "terminal_notification";
      channel: number;
      title: string;
      body: string;
      notify: boolean;
      quiet?: boolean;
    }
  | ({ type: "agent_detected"; channel: number } & Omit<Agent, "terminal">)
  | { type: "agent_removed"; channel: number; id: string }
  | { type: "agent_title"; channel: number; id: string; title: string }
  | ({ type: "agent_state"; id: string } & AgentStatus)
  // 28.8: one of the agent's background commands ended, sent once; `alert` is the service's call
  // (`failed` plays the tone, and `notify` says whether it also shows an OS notification).
  | ({
      type: "background_finished";
      channel: number;
      agent: string;
      status: BackgroundStatus;
      exit: number | null;
      secs: number;
      alert: BackgroundAlert;
      notify: boolean;
      quiet?: boolean;
    } & Omit<BackgroundCommand, "since_ms" | "ended">)
  // 37.9: the agent met one of the user's own alert rules, by its name: a bell row, with the tone
  // and an OS notification as the service says. Never what matched.
  | {
      type: "rule_alert";
      channel: number;
      id: string;
      rule: string;
      tone: boolean;
      notify: boolean;
    }
  | ({ type: "agent_usage"; id: string } & AgentUsage)
  // 36.17: the agent's prompt cache; null once its Claude Code says nothing of it.
  | { type: "agent_cache"; id: string; cache: PromptCache | null }
  // The current account's 5-hour window (12.1); null when none came yet or it reset.
  // `week` (15.3) is absent from an older service, and so are the pace's `limit_at` and
  // `week_limit_at` (17.23: when each reaches 100% at its pace, Unix s; null when it lasts).
  | {
      type: "session_usage";
      usage: SessionWindow | null;
      week?: SessionWindow | null;
      limit_at?: number | null;
      week_limit_at?: number | null;
    }
  // A window of the current account reached 80% or 95%, once per window (17.23).
  | { type: "usage_alert"; window: UsageWindow; threshold: number; resets_at: number }
  | { type: "subagent_worktrees"; worktrees: string[] }
  | { type: "projects"; projects: Project[] }
  | { type: "project_added"; project: Project }
  | { type: "add_project_failed"; path: string; error: ProjectError; message: string }
  /** A new project's folder `path` was made, and `project` (the one holding it) follows it. */
  | { type: "project_created"; project: Project; path: string }
  | { type: "dir_created"; parent: string; name: string }
  | { type: "create_dir_failed"; parent: string; name: string; message: string }
  | { type: "project_removed"; id: string }
  | { type: "remove_project_failed"; id: string; message: string }
  | { type: "spaces"; spaces: Space[]; current: string }
  // 36.15: every silenced space of that service, by id.
  | { type: "silences"; spaces: Record<string, Silence> }
  | { type: "space_failed"; message: string }
  | ({ type: "gh_accounts" } & GhAccounts)
  | { type: "gh_identity"; account: GhAccount; name: string; email: string }
  | { type: "gh_identity_failed"; account: GhAccount; message: string }
  // `claude`: whether that service finds a `claude` on the user's `PATH` (27.11).
  | { type: "claude_logins"; logins: ClaudeLogin[]; claude: boolean }
  // 29.12: a remote host's own Settings → Sharing, and a save it refused.
  | ({ type: "sharing" } & SharingState)
  | { type: "sharing_failed"; message: string }
  // 29.12: a shared service had no seat for this app; the app side acts on it, never the UI.
  | { type: "busy"; message: string }
  // 29.13: a request this app's role may not make, refused by the service before any work.
  | { type: "not_allowed"; request: string }
  // 29.13: a teammate's link went past a cap of the shared service; the app side acts on it.
  | { type: "limit"; message: string }
  // 29.15: where the other apps connected to a shared service are (never this one).
  | { type: "presence"; people: PresencePerson[] }
  | { type: "notice"; message: string }
  | ({ type: "pulls" } & Pulls)
  | { type: "pull"; project: string; number: number; pull: PullDetail | null; error: string | null }
  | ({ type: "pull_threads"; project: string; number: number } & PullThreads)
  // `quote_for_agent`'s answer (38.10), handled by `quoteAnswered` (src/viewer/quote.ts), not
  // stored.
  | { type: "quoted"; id: number; paste: string; error: string | null }
  // `show_quote`'s (38.14), by `quoteShown` there: only looked at.
  | { type: "quote_shown"; id: number; text: string }
  | { type: "pull_done"; project: string; number: number; message: string }
  | { type: "pull_failed"; project: string; number: number | null; message: string }
  // A worktree's pull request merged or closed (17.27): the inbox offers to remove the worktree.
  | {
      type: "pull_ended";
      project: string;
      worktree: string;
      number: number;
      title: string;
      state: PullState;
    }
  | ({ type: "runs" } & Runs)
  | { type: "run"; project: string; run: number; detail: RunDetail | null; error: string | null }
  | ({ type: "job_log" } & JobLog)
  | { type: "run_done"; project: string; run: number; message: string }
  | { type: "run_failed"; project: string; run: number; message: string }
  // 27.6: workflows run by hand, and the Changes panel's git actions.
  | ({ type: "workflows" } & Workflows)
  | {
      type: "workflow_started";
      project: string;
      branch: string;
      run: number | null;
      message: string;
    }
  | { type: "workflow_failed"; project: string; message: string }
  | ({ type: "push_target" } & PushTarget)
  | { type: "git_done"; worktree: string; action: GitAction; message: string }
  | { type: "git_failed"; worktree: string; action: GitAction; message: string }
  | ({ type: "file_hunks" } & FileHunks)
  | ({ type: "branches" } & Branches)
  | ({ type: "worktree_name_validated" } & NameCheck)
  | { type: "worktree_created"; project: Project; path: string; notes: string[] }
  | ({ type: "create_worktree_failed" } & CreateFailure)
  | { type: "worktree_removed"; project: Project; path: string }
  | { type: "remove_worktree_failed"; path: string; message: string }
  | { type: "worktree_renamed"; project: Project; from: string; path: string }
  | { type: "rename_worktree_failed"; path: string; name: string; message: string }
  | ({ type: "bring_back_plan" } & BringBackPlan)
  | {
      type: "brought_back";
      project: Project;
      path: string;
      commits: number;
      fast_forward: boolean;
    }
  | { type: "bring_back_failed"; path: string; message: string }
  | { type: "worktree_status"; path: string; status: WorktreeStatus | null }
  | { type: "conflicts"; project: string; worktrees: WorktreeConflicts[] }
  | ({ type: "files" } & WorktreeFiles)
  // A refused request, e.g. watching a worktree that is not followed. Not stored. `channel` is
  // the terminal it is about (its input refused past 4 MiB unread, Q17), shown as a toast; 0 or
  // absent: answered where it was asked.
  | { type: "error"; message: string; channel?: number }
  | ({ type: "changes" } & Changes)
  | { type: "comments"; path: string; comments: ReviewComment[] }
  // 29.17: this app's person's mentions, all of them, oldest first.
  | { type: "mentions"; items: Mention[] }
  | ({ type: "commits" } & Commits)
  | ({ type: "scripts" } & WorktreeScripts)
  | ({ type: "file" } & FileText)
  // Consumed by the Tauri side (26.16), never forwarded to the UI: it answers with
  // `terminal_kept` or `terminal_reattached`, and clears a reset terminal's screen in its output.
  | { type: "terminals_kept"; terminals: KeptTerminal[] }
  | { type: "terminal_reset"; channel: number; offset: number }
  // Who drives a shared terminal now (29.14b), and whether it is this app.
  | {
      type: "driving";
      channel: number;
      // The shared terminal's service-wide id, as presence names it, and the PTY's size.
      terminal: number;
      driver: string;
      driver_name: string;
      you: boolean;
      cols: number;
      rows: number;
    }
  // To the app driving it: the teammate `by` asks to drive the terminal (29.14b).
  | {
      type: "drive_asked";
      channel: number;
      terminal: number;
      by: string;
      by_name: string;
      // The asking app, for the hand over (they may have two).
      app: string | null;
    }
  // A shared service's terminals (29.14a), for the sidebar to watch them.
  | { type: "terminals"; terminals: SharedTerminal[] }
  // Consumed by the Tauri side (the `hive-file:` scheme, 24.2), never forwarded to the UI.
  | {
      type: "file_range";
      id: number;
      size: number;
      mime: string;
      version: string;
      error: string | null;
    }
  | ({ type: "table" } & TableText)
  | {
      type: "table_edited";
      worktree: string;
      path: string;
      content: string | null;
      sheet: Sheet | null;
      error: string | null;
    }
  | ({ type: "search_results" } & SearchResults)
  | ({ type: "dirs" } & Dirs)
  | { type: "sessions"; sessions: Session[]; error: string | null; truncated: boolean }
  // Handled by `openSession` (src/sessions.ts), not stored.
  | {
      type: "session_located";
      id: string;
      target: SessionTarget;
      windows_path: string | null;
      error: string | null;
    }
  | { type: "session_deleted"; id: string }
  // Handled by `restore` (src/sessions.ts), not stored.
  | { type: "restore_sessions"; sessions: OpenSession[] }
  | { type: "delete_session_failed"; id: string; message: string }
  // Handled by `resume` (src/sessions.ts), not stored.
  | { type: "session_moved"; id: string; config_dir: string | null }
  | { type: "move_session_failed"; id: string; message: string }
  // Who wrote a line (27.5): the open question's answer (`provenance` in the store).
  | {
      type: "line_author";
      worktree: string;
      path: string;
      line: number;
      side: LineSide;
      origin: LineOrigin;
    }
  // The lines of a file's diff that moved (37.16), kept while it shows (`moved` in the store).
  | ({ type: "moved" } & MovedText)
  // The files a session changed (27.5), kept by session (`sessionFiles` in the store).
  | { type: "session_files"; id: string; files: SessionFile[]; truncated: boolean }
  // A session's last turn (36.12), for its resume card; and the user's notes, all of them.
  | ({ type: "resume_card"; id: string } & ResumeTurn)
  | { type: "notes"; items: Note[] }
  // The tokens used by day, project and worktree (37.10), for the dialog that asked.
  | ({ type: "usage_history" } & UsageHistory)
  | { type: "note_failed"; message: string }
  // Claude's prompt open in Hive (38.11), the owner's only: opened (again) on its agent's terminal,
  // saved and closed, waited for no more, and not saved.
  | { type: "prompt_opened"; channel: number; prompt: string; content: string }
  | { type: "prompt_closed"; prompt: string }
  | { type: "prompt_ended"; prompt: string }
  | { type: "prompt_failed"; prompt: string; message: string }
  // A worktree's turn history (37.13), what a restore would change, and a restore's end.
  | ({ type: "turns" } & Turns)
  | ({ type: "restore_plan" } & RestorePlan)
  | ({ type: "restored" } & Restored)
  // The archived worktrees (38.13), and what a project's others take on disk while asked.
  | ({ type: "archive_plan" } & ArchivePlan)
  | ({ type: "archives" } & Archives)
  | ({ type: "archive_restore_plan" } & ArchiveRestorePlan)
  | { type: "archive_failed"; id: number; message: string }
  | { type: "archive_worktree_failed"; path: string; message: string; risk: ArchiveRisk | null }
  | ({ type: "worktree_use" } & WorktreeUse)
  // What an agent did in its turns (37.8), while the dialog that asked for it is open.
  | { type: "timeline"; id: string; timeline: Timeline }
  // What the terminals take of the machine (37.7), sent while the dialog asks for it; and a
  // process that was ended, or why it was not.
  | ({ type: "resources" } & Resources)
  | { type: "process_ended"; pid: number; started: number; error: string | null }
  | { type: "file_saved"; worktree: string; path: string; version: string }
  | { type: "save_failed"; worktree: string; path: string; error: SaveError; message: string }
  | { type: "file_created"; worktree: string; path: string }
  | { type: "file_renamed"; worktree: string; path: string; to: string }
  | { type: "folder_created"; worktree: string; path: string }
  | { type: "file_deleted"; worktree: string; path: string }
  | { type: "file_op_failed"; worktree: string; message: string }
  // A worktree's language server (30.2a): to every app on a change, and as `code_open`'s
  // answer with its `path` (`language` null: no server for the file's type).
  | ({ type: "code_status" } & CodeStatus)
  // The answer to `list_code_languages` (38.21d).
  | ({ type: "code_languages" } & CodeLanguages)
  // The last of a server's error output (the header's "Show log").
  | { type: "code_log"; worktree: string; language: string; text: string }
  // The servers Settings shows (30.2a), the local service's only.
  | { type: "code_servers"; servers: CodeServerInfo[] }
  // `find_occurrences`' answer (30.2b): `source` "text" with no ranges when no server answers
  // for the file, the editor then finding whole-word matches itself.
  | ({ type: "occurrences" } & Occurrences)
  // An open file's diagnostics (30.4b), at this app's edit `seq` of it; empty when they went.
  | {
      type: "code_diagnostics";
      worktree: string;
      path: string;
      seq: number;
      items: CodeDiagnostic[];
      // Why the service shows none of them (38.21c: a project on a TypeScript below 7).
      hidden?: string;
    }
  // The answer to `hover` `id` (30.4a): Markdown, empty when there is nothing to show. Handled by
  // `hoverAnswered` (src/viewer/hover.tsx), not stored.
  | { type: "hover_info"; id: number; markdown: string; range: CodeRange | null }
  // The answer to `complete` `id` (31.5) and to `resolve_completion` `id`: handled by
  // `completionAnswered` (src/viewer/completion.tsx), not stored.
  | {
      type: "completions";
      id: number;
      from: number;
      items: CompletionItem[];
      incomplete: boolean;
    }
  | { type: "completion_doc"; id: number; markdown: string; edits: CodeChange[] }
  // `find_references`' answer (30.3): `source` "text" for `git grep` matches. Handled by
  // `referencesAnswered` (src/viewer/references.ts), which keeps it for the panel.
  | ({ type: "references" } & References)
  // `find_definition`'s answer (30.3), handled by `definitionAnswered`, not stored.
  | { type: "definition"; id: number; locations: DefinitionLocation[] }
  // `find_paths`' answer (36.19), on the terminal's channel: a file, or null, for each text
  // asked. Handled by `pathsAnswered` (src/terminalPaths.ts), not stored.
  | ({ type: "terminal_paths" } & TerminalPaths)
  // An open file's outline (30.4c), the answer to `outline` with its `id`.
  | ({ type: "symbols" } & Symbols)
  // Handled by `openTarget` (src/viewer/external.ts), not stored.
  // An empty `path` is the worktree's folder (`openFolder`); an empty `worktree` too, the
  // settings file. `reveal`: a path the service checked only to show in the file manager.
  | {
      type: "editor_target";
      worktree: string;
      path: string;
      reveal: boolean;
      windows_path: string | null;
      error: string | null;
    }
  // Sent by the app side (Rust) when the bridge exits or its output closes.
  | { type: "disconnected"; reason: string; bundled: boolean }
  // Sent by the app side (Rust) on Windows, where the service runs in WSL or on Windows itself
  // (12.5.4), first on every connect: the mode (null until the user chose one) and whether WSL
  // has a distribution (else the mode is always "native").
  | { type: "app_mode"; mode: AppMode | null; wsl: boolean };

/** Where the service runs on Windows (12.5.4). */
export type AppMode = "wsl" | "native";

/** The language server of one plugin, as the service's store has it (38.21a). */
export type StoredServer = {
  /** The plugin's id, as `installServer` names it. */
  plugin: string;
  /** The server's name (`rust-analyzer`). */
  name: string;
  /** The version Hive names and its download's bytes; null: no build for this computer. */
  offered: ServerVersion | null;
  /** The version installed and its bytes on disk. */
  installed: ServerVersion | null;
  /** Installing now replaces the installed one with another build. */
  update: boolean;
  /** The download on its way; `received` is 0 while it waits for its turn. */
  download: { received: number; size: number } | null;
  /** Why the last install failed. */
  failed: ServerFailure | null;
  /** The bytes a removal could not delete (tried again when the service starts). */
  left: number;
  /** Why the version installed was withdrawn (39.12f): Hive starts it no more. */
  withdrawn: string | null;
};

export type ServerVersion = { version: string; bytes: number };

/** Why an install, or a read of Hive's list, failed. */
export type ServerFailure = { kind: ServerFailureKind; message: string };

/** What kind of failure an install had (38.21a): which actions fit it. */
export type ServerFailureKind = "network" | "mismatch" | "archive" | "publisher" | "disk" | "other";

/**
 * Why a remote host's link stopped (26.17): only `network` is retried by itself. `denied`
 * (29.12): a joined Hive refused this user (not on its Sharing list), or joining it failed.
 * `ssh` (32.8f): this Mac's `ssh` cannot run.
 */
export type HostFailure =
  "host_key" | "auth" | "platform" | "install" | "version" | "limit" | "denied" | "network" | "ssh";

/**
 * A remote host's link (26.17, `host_link`), as the app side tells it: `connecting`;
 * `installing` this app's Linux build for `cpu`; `connected`; `reconnecting` (the next try in
 * `retry_secs`); `disconnected` with its `kind` (`version`: the remote's and the app's versions
 * and how many terminals a restart would end, Q8); `removed` from the settings.
 */
export type HostLink =
  | { state: "connecting" }
  | { state: "installing"; cpu: string }
  // 29.13c: from its service's `welcome`, whether it is shared now and, on a joined Hive, who
  // it takes this user for.
  | { state: "connected"; shared?: boolean; you?: Guest }
  // `kind` (29.13c): why, as `disconnected`'s; `limit` is a shared service's drop past a cap.
  | { state: "reconnecting"; reason: string; retry_secs: number; kind?: HostFailure }
  | {
      state: "disconnected";
      reason: string;
      kind: HostFailure;
      version?: string;
      app_version?: string;
      terminals?: number;
    }
  | { state: "removed" };

/**
 * A host link's state as the UI keeps it: a joined Hive's (29.12) says whose it is (`owner`),
 * and only its owner restarts it.
 */
export type HostLinkOf = HostLink & { owner?: string };

/** What a teammate may do on a shared Hive (29.12). Mirrors `hive_protocol::ShareRole`. */
export type ShareRole = "viewer" | "collaborator";

/** A teammate on a Sharing list (29.12). Mirrors `hive_protocol::Person`. */
export type Person = {
  login: string;
  display: string;
  git_name: string;
  git_email: string;
  role: ShareRole;
};

/** Settings → Sharing of a remote Linux host's Hive (29.12). Mirrors `hive_protocol::Sharing`. */
export type Sharing = { on: boolean; group: string; spaces: string[]; people: Person[] };

/** Who a joined Hive takes this app's user for (29.12). Mirrors `hive_protocol::Guest`. */
export type Guest = { name: string; display: string; role: ShareRole };

/**
 * The tab a person has open (29.15): a terminal, a file or a file's diff, its path relative to
 * the worktree. Mirrors `hive_protocol::multiplayer::ViewTab`.
 */
export type ViewTab =
  // Its service-wide id when it is a shared one (29.14b): the service's, never the app's.
  | { kind: "terminal"; id?: number | null }
  | { kind: "file"; path: string }
  | { kind: "diff"; path: string };

/**
 * One other app on a shared service (29.15): its person (login and display name), which of
 * their apps, the avatar colour (0–7, a theme token) the service picked, where it is (null
 * outside the shared spaces), and whether its window has the focus, has been away for 5
 * minutes, or dropped and may come back. Mirrors `hive_protocol::multiplayer::PresencePerson`.
 */
export type PresencePerson = {
  name: string;
  display: string;
  app: string;
  color: number;
  worktree: string | null;
  tab: ViewTab | null;
  line: number | null;
  focused: boolean;
  away: boolean;
  reconnecting: boolean;
};

/** Whom this app follows (29.15): a person's login and which of their apps. */
export type Following = { name: string; app: string };

/** Where this app is, for presence (29.15): `view`'s new fields. */
export type ViewAt = {
  worktree: string | null;
  tab: ViewTab | null;
  line: number | null;
  following: Following | null;
};

/**
 * A host's `sharing` (29.12): its settings, its owner's login name, the owner's groups, its
 * spaces, and why it cannot be shared (`unavailable`) or why its socket is not open (`error`).
 */
export type SharingState = {
  sharing: Sharing;
  owner: string;
  groups: string[];
  spaces: { id: string; name: string }[];
  unavailable: string | null;
  error: string | null;
};

/** Someone else's Hive the user joins (29.12). Mirrors `hive_protocol::JoinedHost`. */
export type JoinedHost = { alias: string; owner: string };

/**
 * How the app names a joined Hive's link and host: `<owner>@<alias>`. It must stay equal to
 * `hive_protocol::JoinedHost::name`, the name the app side gives the link (`host_link.host`);
 * `src/shell/Hosts.test.tsx` and the mock (`mockHosts.ts`) rely on that shape.
 */
export const joinedName = (joined: JoinedHost) => `${joined.owner}@${joined.alias}`;

/**
 * Mirrors `hive_protocol::multiplayer::SharedTerminal` (29.14a): a terminal of a shared service,
 * by its service-wide id, that the app may watch.
 */
export type SharedTerminal = {
  id: number;
  /** The logins of who opened it and who types in it (its opener until 29.14b). */
  opener: string;
  driver: string;
  /** Their display names (the Sharing list's, else the login). */
  opener_name: string;
  driver_name: string;
  cwd: string;
  worktree: string | null;
  /** The PTY's size, the driver's (D29.7). */
  cols: number;
  rows: number;
  /** The Claude account's name. */
  account: string;
};

/** Mirrors `hive_protocol::KeptTerminal` (26.16): a terminal a remote service kept running. */
export type KeptTerminal = {
  channel: number;
  cwd: string;
  worktree: string | null;
  account: string;
  offset: number;
};

/** Mirrors `hive_protocol::Worktree`: every field comes from the service. */
export type Worktree = {
  id: string;
  name: string;
  path: string;
  branch: string | null;
  main: boolean;
  claude: boolean;
  /** Null when git could not tell. */
  status: WorktreeStatus | null;
  /** The worktree (its path) this one reviews (27.4): shown under that one. */
  review_of?: string | null;
};

/** A commit "Bring changes back" would bring (27.4). */
export type ReviewCommit = { id: string; summary: string };

/**
 * What "Bring changes back" of a review would do (27.4): its branch's commits missing from the
 * reviewed worktree's branch `into` (at `base`), newest first (at most 100 listed, `total` counts them all),
 * and whether `into` only moves forward to `tip`.
 */
export type ReviewPlan = {
  reviewed: string;
  into: string;
  /** `into`'s commit when planned: "Bring back" must still find it there. */
  base: string;
  branch: string;
  tip: string;
  commits: ReviewCommit[];
  total: number;
  fast_forward: boolean;
};

/** The service's `bring_back_plan`: a plan, or why there is none. */
export type BringBackPlan = { path: string; plan: ReviewPlan | null; error: string | null };

/**
 * Mirrors `hive_protocol::WorktreeStatus`: files changed and their lines added and removed
 * against HEAD, commits ahead of and behind the main worktree's branch (null for the main
 * worktree), all merged there, and the last commit's time.
 */
export type WorktreeStatus = {
  changes: number;
  added: number;
  removed: number;
  ahead: number | null;
  behind: number | null;
  merged: boolean;
  last_commit_ms: number;
};

/**
 * Mirrors `hive_protocol::WorktreeConflicts` (37.11): what the worktree at `path` would conflict
 * with if both were merged; the files both changed that are too large to compare, which may
 * conflict (absent: none); and the others it was not compared with, by reason (absent: none).
 */
export type WorktreeConflicts = {
  path: string;
  with: ConflictWith[];
  large?: ConflictWith[];
  unchecked?: Unchecked[];
};

/** Mirrors `hive_protocol::Unchecked`. */
export type Unchecked = { why: NotCompared; others: number };

/**
 * Mirrors `hive_protocol::NotCompared`: git older than 2.38, files too large, too many of them,
 * histories that cross, git failing or taking too long, or a turn that has not come yet.
 */
export type NotCompared = "git" | "size" | "many" | "history" | "failed" | "waiting";

/**
 * Mirrors `hive_protocol::ConflictWith`: a worktree, or a branch without one (null), its name, the
 * files both changed, how many more there are (absent: none), those the marked worktree does not
 * have (absent: none), and whether one of the two changed since (absent: no).
 */
export type ConflictWith = {
  worktree: string | null;
  name: string;
  files: string[];
  more?: number;
  absent?: string[];
  old?: boolean;
};

/** Mirrors `hive_protocol::Project`; `error` says why its worktrees could not be listed. */
export type Project = {
  id: string;
  name: string;
  path: string;
  worktrees: Worktree[];
  error: string | null;
  /**
   * A group (14.1): a folder of repositories, whose one worktree is its folder (its own
   * terminals and agents); its repositories have it as `parent`. Absent from an older service.
   */
  group?: boolean;
  /**
   * A folder project (23.1): a group whose folder holds no repository. It has a files panel,
   * but no changes, pull requests, runs or new worktree; "Initialize git" makes it a project.
   */
  folder?: boolean;
  parent?: string | null;
  /**
   * A colocated Jujutsu repository (28.26): the Changes panel warns next to the main worktree's
   * Stage/Commit. Absent from an older service.
   */
  jj?: boolean;
  /**
   * In a jj repository whose main worktree is detached, the branch the other worktrees are
   * compared with (the first of main, master, trunk). Absent from an older service.
   */
  trunk?: string | null;
};

export type ProjectError =
  | "empty_path"
  | "not_absolute"
  | "not_found"
  | "not_a_directory"
  | "not_a_git_repository"
  | "protected_folder"
  | "in_other_space"
  | "storage"
  | "invalid_name"
  | "name_taken"
  | "create_failed";

/**
 * Mirrors `hive_protocol::SpaceEnv`: what a space's terminals get; null leaves the user's own.
 */
export type SpaceEnv = {
  git_name: string | null;
  git_email: string | null;
  /**
   * The `gh` account whose token its terminals get (9.30), and its folder as `GH_CONFIG_DIR`
   * (24.13); null: `gh`'s active account.
   */
  gh_account: SpaceGhAccount | null;
  /**
   * The folder of its Claude account (22.5), one of `Settings["claude"].accounts`:
   * `CLAUDE_CONFIG_DIR`. Null, or a folder no account has: the default account.
   */
  claude_account: string | null;
};

/** Mirrors `hive_protocol::GhAccount`: a `gh` login on a host. */
export type GhAccount = { host: string; login: string };
/**
 * Mirrors `hive_protocol::SpaceGhAccount` (24.13): a space's `gh` account and the gh config
 * folder it is logged in to, one of `Settings["gh"].config_dirs`; null: `gh`'s own config.
 */
export type SpaceGhAccount = GhAccount & { config_dir: string | null };
/** Mirrors `hive_protocol::GhLogin`: an account as `gh auth status` lists it. */
export type GhLogin = GhAccount & { active: boolean; logged_in: boolean };
/** The accounts of `gh` in a config folder, logins only; `problem` says what went wrong. */
export type GhAccounts = {
  gh_config_dir: string | null;
  accounts: GhLogin[];
  problem: string | null;
};
/**
 * An account's git identity (21.5), from `gh_identity` (`name`, `email`) or
 * `gh_identity_failed` (`message`).
 */
export type GhIdentity =
  { account: GhAccount; name: string; email: string } | { account: GhAccount; message: string };

/** Mirrors `hive_protocol::Space` (6.14): its projects' ids and its terminals' environment. */
/** `groups` (14.1): which of `projects` are groups; sent only when there are some. */
export type Space = {
  id: string;
  name: string;
  projects: string[];
  groups?: string[];
  env: SpaceEnv;
};

/**
 * Mirrors `hive_protocol::Silence` (36.15): a space whose alerts are held back until `until_ms`
 * (ms since the epoch; null: until turned on again), but those of an agent that asks for an
 * action (a permission, a plan, a question, an error) when `except_actions`.
 */
export type Silence = { until_ms: number | null; except_actions: boolean };

/** A project's branches; `current` is checked out in its main worktree (the "default"). */
export type Branches = {
  project: string;
  local: string[];
  remote: string[];
  current: string | null;
  error: string | null;
};

/** The service's verdict on a new worktree name, with the folder and branch it would get. */
export type NameCheck = {
  project: string;
  name: string;
  folder: string;
  branch: string;
  error: string | null;
};

export type CreateFailure = { project: string; name: string; message: string };

/**
 * Every file git lists in the watched worktree `path`: sorted `/`-separated relative paths,
 * replaced as a whole on each `files`. `ignored`: what git ignores, apart (14.2): files, and
 * folders as `dir/`, with one level of each folder sent in `expand_ignored`. `truncated` when
 * the service's cap cut the list.
 */
export type WorktreeFiles = {
  path: string;
  files: string[];
  ignored: string[];
  truncated: boolean;
};

/** Mirrors `hive_protocol::FileStatus`: against HEAD, as `git status` shows it. */
export type FileStatus = "added" | "modified" | "deleted" | "renamed" | "untracked";

/** Mirrors `hive_protocol::ChangedFile`; line counts are null for a binary file. */
export type ChangedFile = {
  path: string;
  status: FileStatus;
  old_path: string | null;
  added: number | null;
  removed: number | null;
  /** What of it is staged (27.6); null when nothing of it is left to commit. */
  staged: Staged | null;
  /** Its seen mark (27.1): "changed" when its diff changed since it was marked; absent: none. */
  seen?: SeenMark;
  /** Its text changed since it was marked and the text of then is kept (37.12): "Since I saw it". */
  since_seen?: boolean;
  /** What it is to its reader (37.14); absent for code. */
  class?: FileClass;
};

/**
 * Mirrors `hive_protocol::ReviewComment` (27.3): a review comment the service keeps on lines
 * (1-based, inclusive) of a worktree's file, moved with its code; `outdated` once it is gone.
 */
export type ReviewComment = {
  id: number;
  file: string;
  from: number;
  to: number;
  body: string;
  code: string[];
  before: string[];
  after: string[];
  /** Their login. */
  author: string;
  /** Their display name, set by the service (29.17); the login shows without one. */
  author_name?: string;
  ms: number;
  /** When its text was last edited (29.17); `ms` stays when it was written. */
  edited?: number;
  resolved: boolean;
  outdated: boolean;
  /** Whether this app may edit it (its author's) and delete it (also the owner's), 29.17. */
  can_edit?: boolean;
  can_delete?: boolean;
};

/**
 * Mirrors `hive_protocol::multiplayer::Mention` (29.17): a comment that names this app's person,
 * with its file and first line when it named them.
 */
export type Mention = {
  id: string;
  worktree: string;
  comment: number;
  file: string;
  line: number;
  /** Its author's login. */
  by: string;
  ms: number;
  read: boolean;
  /** Its worktree's space is silenced (36.15): it plays and shows nothing. Absent when not. */
  quiet?: boolean;
};

/**
 * Mirrors `hive_protocol::multiplayer::SeenBy`: how many of a diff's files another person saw,
 * `noise` of them with nothing to read (37.14; absent when none).
 */
export type SeenBy = { name: string; count: number; noise?: number };

/** Mirrors `hive_protocol::FileClass` (37.14): what a changed file is to its reader. */
export type FileClass = "code" | "tests" | "docs" | "generated" | "renamed";

/** Mirrors `hive_protocol::SeenMark`. */
export type SeenMark = "seen" | "changed";

/**
 * What a worktree's changes are compared with (9.11, 27.2): its HEAD, the merge-base with the main
 * worktree's branch (the service finds it), the worktree as it was when an agent's last turn
 * started (the service's snapshot), when turn `n` of a session did (37.13), or a commit picked by
 * its full id.
 */
export type DiffBase =
  | "head"
  | "branch"
  | { turn: { session: string } }
  | { past_turn: { session: string; n: number } }
  | { commit: { id: string } };

/** Mirrors `hive_protocol::TurnBase`: an agent whose last turn the worktree can be compared with. */
export type TurnBase = {
  session: string;
  /** The agent's title, or the start of its session id. */
  title: string;
  started_ms: number;
  /** The snapshot finished after the agent's first edit: that edit may be missing. */
  late: boolean;
};

/** Mirrors `hive_protocol::CommitInfo`: a commit the worktree can be compared with (27.2). */
export type CommitInfo = {
  id: string;
  short: string;
  author: string;
  time_ms: number;
  subject: string;
  /** Made on the worktree's branch since it left the main worktree's branch. */
  on_branch: boolean;
};

/** A worktree's last commits (`commits`), its branch's first. */
export type Commits = {
  path: string;
  commits: CommitInfo[];
  truncated: boolean;
  error: string | null;
};

/** A worktree's changes against its base, sorted by path, with the service's totals. */
export type Changes = {
  path: string;
  /** The base used: the one asked, or "head" when `base_error` says why not. */
  base: DiffBase;
  /** The main worktree's branch it can be compared with; null for the main worktree. */
  branch: string | null;
  base_error: string | null;
  files: ChangedFile[];
  added: number;
  removed: number;
  error: string | null;
  /** The agents whose last turn can be compared with, the latest first (absent before 27.2). */
  turns?: TurnBase[];
  /** The other people's counts of seen files against this base, the most first (29.17). */
  seen_by?: SeenBy[];
  /**
   * In the answer to a `mark_seen` with `shown`: the file not marked, as it changed since it was
   * shown (37.12). Not kept in the store.
   */
  not_marked?: string;
};

/**
 * Mirrors `hive_protocol::OpenSession`: a session that ran in a Hive terminal, with its terminal's
 * Claude config folder (null: the default account).
 */
export type OpenSession = { id: string; cwd: string; config_dir: string | null };

/** A Claude Code session of a followed project, as the service read it from its log. */
export type Session = {
  id: string;
  project: string;
  worktree: string;
  cwd: string;
  title: string | null;
  last_role: "user" | "assistant" | null;
  last_text: string | null;
  messages: number;
  model: string | null;
  branch: string | null;
  /** The last turn's context and the output so far, in tokens. */
  context_tokens: number;
  output_tokens: number;
  updated_ms: number;
  log: string;
  /** By how its log ends; a session running in a Hive terminal shows its live state instead. */
  state: AgentState;
  /** A `claude` is known to run it: in a Hive terminal (see `agents`), or outside Hive. */
  running: boolean;
  /** The Claude config folder of the account it ran as (12.2); null: the default account's. */
  config_dir: string | null;
  /**
   * What to type in a terminal to go on with it, in its folder and as its account, for the
   * shell Hive's terminals run; null when that shell (Command Prompt) cannot quote its folders.
   */
  resume_command: string | null;
  /** The files Hive recorded it changing (27.5), 0 when none. */
  files_changed: number;
};
export type SessionTarget = "log" | "folder";

/** Which side of a file a line number counts on (27.5): the worktree's file, or the diff's base. */
export type LineSide = "worktree" | "base";

/**
 * Lines of a file's diff that moved (37.16): `lines` of them from `line` of its `side`; the other
 * end is `line` of `path` as it is there, on the other side (`old_path`: the file's name at the
 * base, where the lines were, when it had another). `changed`: the spaces around them did.
 */
export type MovedBlock = {
  side: LineSide;
  line: number;
  lines: number;
  other: { path: string; old_path?: string; line: number };
  changed: boolean;
};

/**
 * What moved in a file's diff (37.16), of the texts `version` and `base_version` name (as
 * {@link FileText}'s, null for none); `error` says why nothing was looked for, `too_large` how many
 * changed files were left out for their size.
 */
export type MovedText = {
  worktree: string;
  path: string;
  base: DiffBase;
  version: string | null;
  base_version: string | null;
  blocks: MovedBlock[];
  too_large: number;
  error: string | null;
};

/** A commit, as `git blame` names it (`ms`: its author time). */
export type LineCommit = { id: string; author: string; ms: number; summary: string };

/** The recorded edit that wrote a line (27.5); `start`/`len`: the lines still from it. */
export type LineEdit = {
  session: string;
  title: string | null;
  /** Its log is gone (deleted in the Sessions view): the record stays. */
  deleted: boolean;
  project: string | null;
  worktree: string;
  agent: string | null;
  agent_type: string | null;
  tool: string;
  tool_use_id: string | null;
  ms: number;
  /** The user changed the edit before accepting it. */
  user_modified: boolean;
  start: number;
  len: number;
};

/**
 * Who wrote a line, as far as Hive recorded (27.5): a session's edit (`commit` null: followed
 * live; set: found through `git blame`, so only probable), the user in Hive's editor, or unknown.
 */
export type LineOrigin =
  | { kind: "session"; edit: LineEdit; commit: LineCommit | null }
  | { kind: "editor"; ms: number }
  | { kind: "unknown"; commit: LineCommit | null };

/** What a note of the user's is on (36.12). */
export type NoteTarget = { kind: "session"; id: string } | { kind: "worktree"; path: string };

/** A note of the user's (36.12): one plain line. */
export type Note = { target: NoteTarget; text: string };

/**
 * How a turn, or one thing in it, ended (37.8): `asking` is a call that waits for a permission, and
 * `unfinished` one whose end nothing told, nor when.
 */
export type BarState = "running" | "asking" | "ok" | "failed" | "interrupted" | "unfinished";
/** One turn of an agent in `timeline` (37.8). */
export type TimelineTurn = {
  /** What names it in this agent's timeline. */
  n: number;
  /** On the service's clock. */
  start_ms: number;
  ms: number;
  how: BarState;
  /** False when Hive saw no prompt begin it: a background task did, or the prompt is gone. */
  prompted: boolean;
  /** Its tool calls, its subagents' too. */
  calls: number;
};
/**
 * The time something took, overlaps counted once; `running`: it still grows; `unsure`: some of it
 * is a guess, as a bar's.
 */
export type Total = { ms: number; running: boolean; unsure: boolean };
/**
 * One thing in a lane (37.8), in ms from the turn's start; it has no `end` while it goes on, or may.
 * A dialog is `interrupted` when its turn ended with it open, and `unfinished` when nothing tells
 * when it was answered: the agent did something else beside it.
 */
export type Bar = {
  /** What names it in this agent's timeline. */
  n: number;
  start: number;
  end: number | null;
  how: BarState;
  /** The subagent whose dialog or compaction it is; left out for the agent's own. */
  by?: string;
  /**
   * No hook tells when a permission is given, so a wait took this long at most, its command's run
   * in it, and a call that did not say how long it ran has no time but its end.
   */
  unsure?: boolean;
};
/** A lane of a turn (37.8): a tool, a subagent, the compactions, or a kind of dialog. */
export type Lane = {
  kind: "tool" | "subagent" | "compaction" | "permission" | "plan" | "answer";
  name: string | null;
  total: Total;
  calls: number;
  bars: Bar[];
};
/** What a turn was made of (37.8), its lanes in the order they first appeared. */
export type TurnLanes = {
  n: number;
  /** To the end of the last thing in it: past the turn's own when a subagent outlived it. */
  ms: number;
  /** Some of what it did is no longer kept. */
  partial: boolean;
  /** How long some dialog was open for the user. */
  waited: Total;
  lanes: Lane[];
};
/** An agent's turns (37.8), the newest first, and one of them whole. */
export type Timeline = {
  /** The service's clock as it was made. */
  at_ms: number;
  turns: TimelineTurn[];
  /** It had turns before these, no longer kept. */
  earlier: boolean;
  /** The turn asked for; null when there is none, or it is no longer kept. */
  shown: TurnLanes | null;
};
/** One process in `resources` (37.7); `pid` and `started` name it. */
export type ProcessUse = {
  pid: number;
  started: number;
  /** Its program, and the script an interpreter runs; never its arguments. */
  name: string;
  /** In thousandths of one core; null until it was read twice. */
  cpu: number | null;
  /** In bytes. */
  memory: number;
};
/** An open terminal in `resources` (37.7), its sums and its busiest processes. */
export type TerminalUse = {
  id: number;
  cwd: string;
  worktree: string | null;
  /** The teammate who opened it; null: the user. */
  opener: string | null;
  agent: { id: string; title: string | null } | null;
  cpu: number | null;
  memory: number;
  processes: ProcessUse[];
  more: number;
};
/** A process a closed terminal left behind (37.7), and the first ones it started, by name. */
export type LeftProcess = ProcessUse & {
  cwd: string | null;
  worktree: string | null;
  below: string[];
  below_more: number;
};
/** What each terminal's processes use, and those closed terminals left behind (37.7). */
export type Resources = {
  /** False on native Windows, which reads none. */
  available: boolean;
  /** macOS's physical footprint, or Linux's resident memory. */
  memory: "footprint" | "resident";
  terminals: TerminalUse[];
  left: LeftProcess[];
  left_more: number;
};

/** A session's last turn (36.12), each part null when its service has none. */
export type ResumeTurn = {
  prompt: string | null;
  answer: string | null;
  /** The files the turn changed: the first by path, and how many in all. */
  files: TurnFiles | null;
};

/** The files a turn, or a restore, changed: the first by path, and how many in all. */
export type TurnFiles = { paths: string[]; total: number };

/** Mirrors `hive_protocol::PastTurn` (37.13): a turn a worktree can be compared with and restored to. */
export type PastTurn = {
  session: string;
  n: number;
  /** The agent's title, or the start of its session id. */
  title: string;
  /** The first line of its prompt; null when it was not told. */
  prompt: string | null;
  started_ms: number;
  /** As `TurnBase`'s. */
  late: boolean;
  /** Changed until the next turn, or until now for the latest; null when that is not known. */
  files: TurnFiles | null;
};

/** Mirrors `hive_protocol::SavedFiles`: what one restore replaced, which can come back (37.13). */
/** `undo`: it was the undo of another restore. */
export type SavedFiles = { id: number; made_ms: number; undo: boolean; files: TurnFiles };

/** A worktree's turns kept and what its restores replaced, each the latest first (37.13). */
export type Turns = {
  path: string;
  turns: PastTurn[];
  saves: SavedFiles[];
  error: string | null;
};

/** Mirrors `hive_protocol::RestoreFrom`: a session's turn (its last without `n`), or a save. */
export type RestoreFrom =
  { turn: { session: string; n: number | null } } | { save: { id: number } };

/** A file there gets its older content, one that was not there goes, one gone comes back. */
export type RestoreChange = "write" | "delete" | "bring_back";

/** What a restore of the worktree `path` (or of its one `file`) changes and what it leaves. */
export type RestorePlan = {
  path: string;
  from: RestoreFrom;
  file: string | null;
  files: { path: string; change: RestoreChange }[];
  kept: { path: string; why: string }[];
  /** Names this plan to `restore`, which does nothing once anything in it changed. */
  token: string;
  error: string | null;
};

/** A restore, or the undo of one, that ended: `save` puts back the files it changed, if any. */
export type Restored = {
  path: string;
  files: number;
  save: number | null;
  undone: boolean;
  error: string | null;
};

/**
 * What archiving the worktree at `path` keeps (`changed` uncommitted files, its branch, null on
 * none, and its last Claude session's name) and what is lost (`not_kept`, each with why, `more` not
 * named, and `notes`); `error` when it cannot be archived now (38.13).
 */
export type ArchivePlan = {
  path: string;
  changed: number;
  branch: string | null;
  session: string | null;
  not_kept: { path: string; why: string }[];
  more: number;
  notes: string[];
  /** Names this plan to `archive_worktree`, which does nothing once what is lost changed. */
  token: string;
  error: string | null;
};

/**
 * What an archive is refused for that the user may go past once told of it (38.13): something runs
 * in the worktree, or its archive script failed.
 */
export type ArchiveRisk = "running" | "script";

/** An archived worktree (38.13): it stays until the user deletes it, also once restored. */
export type Archive = {
  id: number;
  /** Its project's id, followed or not. */
  project: string;
  path: string;
  name: string;
  branch: string | null;
  session: string | null;
  changed: number;
  archived_ms: number;
  restored_ms: number | null;
  /** What the archive takes on disk. */
  bytes: number;
};

/** Every archived worktree, the latest first; `error` names those that cannot be read. */
export type Archives = { archives: Archive[]; error: string | null };

/**
 * How the archive `id` comes back now: `notes` say what is not as it was, `resume` is its Claude
 * session when it can go on there, `error` why it cannot come back (38.13).
 */
export type ArchiveRestorePlan = {
  id: number;
  path: string;
  branch: string | null;
  resume: string | null;
  notes: string[];
  error: string | null;
};

/**
 * What the worktree at `path` takes on disk (at least, when `partial`), when it was last used, and
 * whether that was long ago with nothing running in it (38.13).
 */
export type WorktreeUse = {
  path: string;
  bytes: number;
  partial: boolean;
  last_use_ms: number;
  idle: boolean;
};

/** A file a session changed (27.5): `path` relative to `worktree`, `first_line` to open it at. */
export type SessionFile = {
  worktree: string;
  path: string;
  edits: number;
  lines_now: number;
  first_line: number | null;
  last_ms: number;
};

/** A line of a file holding the searched text (`line` is 1-based). */
export type SearchMatch = { path: string; line: number; text: string };
/** The service's answer to a search of a worktree's file contents. */
export type SearchResults = {
  worktree: string;
  query: string;
  matches: SearchMatch[];
  truncated: boolean;
  error: string | null;
};

/**
 * The service's answer to `list_dirs`: `path` as asked (the home folder for an empty one), as a
 * Linux path for `add_project`, the folder above the listed one and the listed subfolders.
 */
export type Dirs = {
  path: string;
  windows: boolean;
  linux_path: string | null;
  parent: string | null;
  dirs: { name: string; git: boolean }[];
  error: string | null;
  /** Why a project there would be followed badly (a network or cloud folder): a warning. */
  warning: string | null;
  /** `linux_path` is a Claude config folder: it holds `.claude.json` or `settings.json`. */
  claude: boolean;
};

/**
 * Mirrors `hive_protocol::Sheet`: one sheet of a table file (23.6), its first `rows` (each its
 * cells; rows may differ in length) and how many it has (`total`, more when `partial`). `name`
 * is empty for a CSV or TSV file.
 */
export type Sheet = { name: string; rows: string[][]; total: number; partial: boolean };

/** Mirrors `Control::Table`: a table file's sheets, none when `error` says why. */
export type TableText = { worktree: string; path: string; sheets: Sheet[]; error: string | null };

/** Mirrors `hive_protocol::TableEdit` (25.4): one change to a CSV or TSV text's table. */
export type TableEdit =
  | { op: "set_cell"; row: number; column: number; value: string }
  | { op: "insert_row" | "remove_row" | "insert_column" | "remove_column"; at: number };

/** Mirrors `hive_protocol::SaveError`. */
export type SaveError = "conflict" | "too_large" | "invalid_path" | "io";

/**
 * Mirrors `hive_protocol::Media` (24.2, 24.3): the file is an image or a PDF (`mime`, read
 * from its bytes), shown from `url`, which the Tauri pump (or the mock) adds.
 */
export type FileMedia = { mime: string; token: string; version: string; url: string };

/**
 * Mirrors `Control::File`: a file's text on disk (`content`, null when gone) and at its base
 * (`base`, null when new), both null when `binary` or `too_large`; `version` is opaque.
 */
export type FileText = {
  worktree: string;
  path: string;
  content: string | null;
  base: string | null;
  version: string | null;
  binary: boolean;
  too_large: boolean;
  error: string | null;
  // Absent from an older service.
  media?: FileMedia | null;
  /**
   * A file outside the worktree a language server named as a definition (30.3, Q5): `path`
   * absolute, shown read-only (no edit buffer, no save). Absent from an older service.
   */
  external?: boolean;
  /** As `version`, of `base` (37.16): what a {@link MovedText} is about. Absent for none. */
  base_version?: string;
  /**
   * Asked "Since I saw it" (37.12): whether `base` is the text it was marked seen with, or
   * (false) that text is gone and `base` is the diff's. Absent when not asked.
   */
  since_seen?: boolean;
};

/**
 * A detected agent (Stage 1: presence only). `id` is its session id and `terminal` its tab.
 * `project`/`worktree` are ids placed by the service from the agent's own cwd (#19); null
 * outside every followed project.
 */
export type Agent = {
  id: string;
  terminal: number;
  project: string | null;
  worktree: string | null;
  cwd: string | null;
};

/** An agent's displayed state, already resolved by the service ("the most urgent wins"). */
export type AgentState =
  | "idle"
  | "working"
  | "waiting_permission"
  | "waiting_plan"
  | "waiting_answer"
  | "waiting_you"
  | "error"
  | "with_subagents"
  | "ended";

/**
 * A live subagent (`id` = its `agent_id`) with its own state, and the id of its own worktree
 * (#22) when it has one.
 */
export type Subagent = {
  id: string;
  agent_type: string | null;
  /** An agent team teammate's name, once a hook said it; shown over `agent_type`. */
  teammate_name: string | null;
  state: AgentState;
  worktree: string | null;
  /** It looks stuck (37.6); absent when it does not. */
  stuck?: Stuck;
} & Running &
  Doing;

/**
 * Mirrors `hive_protocol::Stuck` (37.6): the same call `times` times in the last `secs` seconds, or
 * one running since `since_ms` (ms since the epoch). It only informs: no alert, nothing pending.
 */
export type Stuck =
  | { kind: "repeating"; tool: string; times: number; secs: number }
  | { kind: "long"; tool: string; since_ms: number };

/** A Claude Code effort level (36.18). */
export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

/** The model (its id) and the effort an agent or subagent runs with (36.18); absent when not known. */
export type Running = { model?: string; effort?: Effort };

/** What an agent or subagent is doing (its current tool call) and since when (ms since the epoch) its state lasts. */
export type Doing = { activity: string | null; since_ms: number };

/**
 * Mirrors `hive_protocol::Alert`: why a new state alerts (`notify`): it finished, it asks for an
 * action (🟡 or 🔴; the Dock bounces, 17.16), or it waits for you otherwise.
 */
export type Alert = "finished" | "waiting" | "action";

/**
 * What `agent_state` says about an agent, stored by its session id. `urgency` (higher wins),
 * `pending` (needs the user) and `alert` are the service's, so the app keeps no
 * table of its own.
 */
export type AgentStatus = {
  state: AgentState;
  urgency: number;
  pending: boolean;
  /** It waits for you because the user interrupted it: nothing alerts. */
  interrupted: boolean;
  /** Set only on the message whose state changed; never on the snapshot after `welcome`. */
  alert: Alert | null;
  /** Show an OS notification for `alert`: the service's call (out of the focused window's view). */
  notify: boolean;
  subagents: Subagent[];
  /**
   * What the dialog it is on asks (36.10), one line of untrusted text the service cleaned and cut:
   * only for the bell's list. A command may hold a secret, so this field is put in no OS
   * notification, tray or log (`activity`, which has a Bash command's first line when the call has
   * no description, has its own rule). Absent without one, or when this user is not alerted for the
   * agent.
   */
  asks?: string;
  /** When the dialog that `asks` opened (ms since the epoch); absent without `asks`. */
  asks_since_ms?: number;
  /** Its background commands (28.8), running ones oldest first; absent when there are none. */
  background?: BackgroundCommand[];
  /**
   * This user keeps it pending (36.9): `pending`, looked at or not, until its state changes.
   * Absent when they do not.
   */
  kept?: boolean;
  /**
   * When this user asked to be reminded of it (36.9; ms since the epoch): not `pending` until
   * then. Absent without a reminder.
   */
  remind_at?: number;
  /**
   * Its space is silenced and this state's alert is held back (36.15), or an earlier one of its
   * `stop`'s group alerted this app already (36.11): an inbox item, no tone, Dock bounce or OS
   * notification. Absent when it is not.
   */
  quiet?: boolean;
  /**
   * Why its turn failed, when that stops many agents at once (36.11): those of one `group` are one
   * row of the bell. Absent with any other state or failure.
   */
  stop?: Stop;
  /**
   * Its last turn failed and it has done nothing since: it shows the error, or waits for the user
   * once Claude Code told of it idle (36.13). Absent otherwise.
   */
  failed?: boolean;
  /** The agent itself looks stuck (37.6); absent when it does not. */
  stuck?: Stuck;
} & Doing;

/** Mirrors `hive_protocol::StopReason` (36.11). */
export type StopReason =
  | "rate_limit"
  | "authentication_failed"
  | "oauth_org_not_allowed"
  | "account_on_hold"
  | "billing_error"
  | "server_error"
  | "cloud_credential_error";

/**
 * Mirrors `hive_protocol::Stop` (36.11): an agent stopped, with the others of its `group` on its
 * service, by one cause. `account`: the Claude account's name, only for the owner, when there are
 * several.
 */
export type Stop = { reason: StopReason; group: number; account?: string };

/**
 * Mirrors `hive_protocol::AgentMark` (36.9): what the user asks of an agent that waits. Kept
 * pending until its state changes, reminded of at a time (ms since the epoch), or neither again.
 */
export type AgentMark = { kind: "keep" } | { kind: "remind"; at_ms: number } | { kind: "clear" };

/**
 * Mirrors `hive_protocol::BackgroundCommand` (28.8): a `run_in_background` Bash command or a
 * `Monitor` watch of the agent (`by` null) or of one of its subagents, listed while it runs and
 * for 10 s after it `ended`.
 */
export type BackgroundCommand = {
  id: string;
  kind: "shell" | "monitor";
  /** Cut at 1000 characters by the service; empty when not known. */
  command: string;
  description: string | null;
  by: string | null;
  since_ms: number;
  /** How it ended; `alert` is the service's call that it failed. */
  ended?: { status: BackgroundStatus; exit: number | null; ms: number; alert: BackgroundAlert };
};
/** How a background command ended; `unknown` when it only left Claude Code's list. */
export type BackgroundStatus = "completed" | "failed" | "stopped" | "unknown";
/** Whether its end alerts: `failed` plays the tone, `quiet` is only an inbox item. */
export type BackgroundAlert = "quiet" | "failed";

/**
 * What `agent_usage` says: the last turn's context, the window the service assumes, and the
 * session's output tokens.
 */
/** A Claude account's 5-hour or 7-day usage window: the percentage used and when it resets (Unix s). */
export type SessionWindow = { used_percentage: number; resets_at: number };
/**
 * One of the user's own alert rules (37.9): what an agent does or how it is (`when`), and whether
 * its alert plays the tone and shows an OS notification besides the bell's row. Absent, `on` is
 * true, `tone` and `notify` false.
 */
export type AlertRule = { name: string; on?: boolean; tone?: boolean; notify?: boolean } & (
  | { when: "file"; pattern: string }
  | { when: "command"; text: string }
  | { when: "context"; percent: number }
  | { when: "failures"; count: number }
  | { when: "stuck" }
);

/** Which window a `usage_alert` is about: the 5-hour one or the 7-day one. */
export type UsageWindow = "session" | "week";

export type AgentUsage = {
  context_tokens: number;
  context_limit: number;
  output_tokens: number;
} & Running;

/**
 * An agent's prompt cache (36.17): when it goes cold (Unix s; null: cold already), and the tokens
 * its next prompt reads again once cold (null: not known).
 */
export type PromptCache = { expires_at: number | null; recache_tokens: number | null };

/**
 * Mirrors `hive_protocol::Settings`: the service's settings file, read and saved whole. The
 * service checks the ranges (#37).
 */
/** A terminal's OSC 9;4 progress state (17.25), ConEmu's 0–4. */
export type ProgressState = "none" | "normal" | "error" | "indeterminate" | "paused";

export type Settings = {
  terminal: {
    /** null: the theme's (`terminal.font_family`, 30.5 Q4). */
    font_family: string | null;
    /** 8 to 32; null: the theme's. */
    font_size: number | null;
    scrollback: number;
    cursor_style: "block" | "bar" | "underline";
    cursor_blink: boolean;
    copy_on_select: boolean;
    /**
     * macOS: which Option keys are Meta (Esc + key) rather than the keys that type accents
     * (17.14, D20.1).
     */
    option_as_meta: "off" | "left" | "right" | "both";
    /** xterm's screen reader mode, for VoiceOver (18.37). */
    screen_reader: boolean;
    /** New terminals' shell when the service runs natively on Windows; ignored elsewhere. */
    shell: "default" | "cmd" | "git_bash";
  };
  /**
   * `theme`: a theme's id or "system" (30.5), which shows `dark_theme` or `light_theme` by the
   * system's appearance. `diff_colors`: the diff's green and red, or blue and orange (28.6).
   */
  appearance: {
    theme: string;
    dark_theme: string;
    light_theme: string;
    diff_colors: "standard" | "color-blind";
  };
  /**
   * `volume`: the alert tone's, in percent; 0 mutes it. `bounce`: bounce the Dock icon once when
   * an agent needs an action while Hive is not focused (17.16). `menu_bar`: show the menu bar
   * icon (17.22). `command_secs`: a shell command that ran this long notifies when it ends
   * (17.25); 0 never. `away_minutes`: this long without the focus is an absence, whose return
   * offers a summary (36.13); 0 never.
   */
  notifications: {
    volume: number;
    bounce: boolean;
    menu_bar: boolean;
    command_secs: number;
    away_minutes: number;
  };
  agents: {
    silence_secs: number;
    long_command_mins: number;
    confirm_close: boolean;
    keep_awake: boolean;
    /** Claude's Ctrl+G opens the prompt in Hive (38.11), not in the user's own editor. */
    prompt_in_hive: boolean;
    /** The user's own alert rules (37.9): as written by hand, so one listed in the `problems` of
     * the settings, which the service skips, may be anything (`listRules`). */
    alert_rules: AlertRule[];
  };
  worktrees: { default_base: string | null };
  /**
   * By project id. `code` (30.2a, Q4): the one answer for every language's server given before
   * 38.21d; false refuses them all. `code_languages` (38.21d): the answer for each language;
   * anything but true or false is a newer Hive's, kept as it is.
   */
  projects: Record<
    string,
    { scripts: ProjectScripts; code?: boolean | null; code_languages?: Record<string, unknown> }
  >;
  /**
   * The Claude accounts (12.2) besides the default one (`~/.claude`, always there); each space
   * names its own (`SpaceEnv.claude_account`, 22.5). `default_name`: the default account's name
   * (21.4), "Default" unless renamed; the service turns an empty one back into "Default".
   * `share_sessions` (21.10, D22.5): a session resumed from the history runs as its project's
   * space's account, its log moved into that account's folder; off, as the account it ran as.
   * `share_instructions` (33.22): every account's `CLAUDE.md` imports `~/.claude/CLAUDE.md`
   * (the service makes one with the import where there is none); off, nothing is written.
   */
  claude: {
    accounts: Account[];
    default_name: string;
    share_sessions: boolean;
    share_instructions: boolean;
  };
  /** The gh config folders (24.13) besides `gh`'s own, whose accounts a space may pick. */
  gh: { config_dirs: string[] };
  /**
   * The remote hosts the app links to over ssh (26.17), each an alias of the user's
   * `~/.ssh/config`, and how long a remote keeps its terminals after the link drops (1 to
   * 10080 minutes).
   */
  remote: { hosts: string[]; keep_minutes: number; joined: JoinedHost[] };
  /**
   * The user's shortcuts (28.7): a command id mapped to a chord, a list of chords, or `[]` /
   * null for none; only the changes to the defaults. Any other value is the service's problem
   * to name and passed back untouched; the keymap itself may be anything a hand edit wrote.
   */
  keymap: Keymap;
  /** Code intelligence's language servers (30.2a), checked by the service. */
  code: CodeSettings;
  /**
   * The user's own layout changes (31.2e), as the file holds them: checked and merged by the
   * service (the `layout` message), passed back untouched.
   */
  layout: unknown;
  /**
   * Each plugin's own settings by its id (31.2g, Q10), checked by the service against what the
   * plugin declares; absent while empty, and passed back untouched. Never a secret.
   */
  plugins?: Record<string, { settings: Record<string, boolean | number | string> }>;
};

/**
 * Mirrors `hive_protocol::CodeSettings` (30.2a): the most servers at once (1–16), the most
 * resident memory of one in MiB (256–65536), the idle minutes before one stops (1–1440), the
 * languages turned off, and the user's own servers.
 */
export type CodeSettings = {
  max_servers: number;
  memory_mib: number;
  idle_minutes: number;
  off: string[];
  /** The languages whose diagnostics are not shown (30.4b). */
  diagnostics_off: string[];
  servers: CodeServerSetting[];
};

/** Mirrors `hive_protocol::CodeServerSetting`: `files` are `*.ext` or whole names. */
export type CodeServerSetting = {
  language: string;
  files: string[];
  program: string;
  args: string[];
};

/** Mirrors `hive_protocol::CodeState`: a language server's state, as the header shows it. */
export type CodeState =
  | "unsupported"
  | "ask"
  | "not_trusted"
  | "off"
  | "missing"
  // 38.21d: Hive can install one; its download; why the last one failed; its files damaged; a
  // program it needs is not there; a command of the user's installs it.
  | "offer"
  | "installing"
  | "failed"
  | "damaged"
  | "needs_tool"
  | "command"
  | "starting"
  | "indexing"
  | "ready"
  | "stopped"
  | "crashed";

/** Mirrors `hive_protocol::CodeHelp` (38.21d): what the line's buttons act on. */
export type CodeHelp =
  /**
   * Hive's server of `plugin`, as `installServer` names it, and its download's bytes; `report`:
   * the last one failed for what Hive's own list or the publisher must put right.
   */
  | { kind: "server"; plugin: string; size: number; report: boolean }
  /** The page that says how to install the program `name`. */
  | { kind: "tool"; name: string; url: string }
  /** A command the user runs in a terminal; Hive never does. */
  | { kind: "command"; command: string }
  /** Nothing could limit the server, so the line asks: a restart tries again, its log says why. */
  | { kind: "unconfined" };

/** Mirrors `hive_protocol::CodeLanguage`: a language Hive can install a server for. */
export type CodeLanguage = { plugin: string; name: string; size: number };

/**
 * Mirrors `hive_protocol::CodeAnswer`: `allowed` is null until the user answered; `before`: no
 * answer, but the project was allowed before 38.21d, for a server of the user's own alone;
 * `limited`: until it is answered, Hive's own copy runs unasked, limited to the project (38.21c).
 */
export type CodeAnswer = {
  language: string;
  name: string;
  allowed: boolean | null;
  before: boolean;
  limited: boolean;
};

/** Mirrors `hive_protocol::CodeProject`; `refused`: every language at once. */
export type CodeProject = { id: string; name: string; refused: boolean; languages: CodeAnswer[] };

/** What `code_languages` tells (38.21d). */
export type CodeLanguages = { available: CodeLanguage[]; projects: CodeProject[] };

/** Mirrors the fields of `hive_protocol::Control::CodeStatus` (30.2a). */
export type CodeStatus = {
  worktree: string;
  /** The worktree's project, for `trust_project`. */
  project: string;
  /** The file `code_open` asked about; null for a server's change. */
  path: string | null;
  language: string | null;
  state: CodeState;
  /** The header's line, as the service wrote it. */
  message: string | null;
  /** The server's own progress while indexing, or how far its download is. */
  progress: string | null;
  help: CodeHelp | null;
};

/** Mirrors `hive_protocol::CodeServerInfo`: a server Settings lists. */
export type CodeServerInfo = {
  language: string;
  name: string;
  program: string;
  path: string | null;
  version: string | null;
  note: string | null;
};

/** Mirrors `hive_protocol::CodeChange`: UTF-16 offsets in the text before it. */
export type CodeChange = { from: number; to: number; text: string };

/**
 * Mirrors `hive_protocol::CompletionItem` (31.5): the label and detail the popup shows, the
 * edit accepting it makes and its further edits (an import), offsets of the text asked about.
 */
export type CompletionItem = {
  label: string;
  detail: string | null;
  edit: CodeChange;
  edits: CodeChange[];
};

/** Mirrors `hive_protocol::CodeSeverity`. */
export type CodeSeverity = "error" | "warning" | "info" | "hint";

/**
 * Mirrors `hive_protocol::CodeDiagnostic` (30.4b): UTF-16 offsets in the text at the message's
 * `seq`, the server's message (at most 1,000 characters) and its code.
 */
export type CodeDiagnostic = {
  from: number;
  to: number;
  severity: CodeSeverity;
  message: string;
  code: string | null;
};
/** Mirrors `hive_protocol::CodeRange`: UTF-16 offsets of an open file's text (30.4a). */
export type CodeRange = { from: number; to: number };
/** Mirrors `hive_protocol::SymbolKind`: LSP's kinds folded into the few the outline shows. */
export type SymbolKind =
  | "module"
  | "class"
  | "interface"
  | "struct"
  | "enum"
  | "member"
  | "function"
  | "method"
  | "property"
  | "variable"
  | "constant"
  | "type"
  | "other";

/** Mirrors `hive_protocol::CodeSymbol`: `at` is where its name starts, a UTF-16 offset. */
export type CodeSymbol = {
  name: string;
  kind: SymbolKind;
  at: number;
  depth: number;
};

/** Mirrors the fields of `hive_protocol::Control::Symbols` (30.4c). */
export type Symbols = {
  id: number;
  /** In document order, a nested one right after its parent; at most 5,000. */
  items: CodeSymbol[];
  /** The server listed more than 5,000. */
  truncated: boolean;
  /** Why there are none: no server for the file, or it failed. */
  error: string | null;
};

/** Mirrors `hive_protocol::CodeSource`: who found a query's answer (30.2b). */
export type CodeSource = "server" | "text";

/** Mirrors the fields of `hive_protocol::Control::Occurrences` (30.2b). */
export type Occurrences = { id: number; ranges: CodeRange[]; source: CodeSource };

/** Mirrors `hive_protocol::ReferenceMatch` (30.3): a 0-based line, UTF-16 units on it. */
export type ReferenceMatch = { line: number; character: number; length: number; text: string };

/** Mirrors `hive_protocol::ReferenceFile` (30.3): a path relative to the worktree. */
export type ReferenceFile = { path: string; matches: ReferenceMatch[] };

/** Mirrors the fields of `hive_protocol::Control::References` (30.3). */
export type References = {
  id: number;
  symbol: string;
  files: ReferenceFile[];
  source: CodeSource;
  truncated: boolean;
  error: string | null;
};

/**
 * Mirrors `hive_protocol::DefinitionLocation` (30.3): `path` relative to the worktree, or
 * absolute when `external` (outside it, opened read-only, Q5).
 */
export type DefinitionLocation = {
  path: string;
  line: number;
  character: number;
  external: boolean;
};

/** Mirrors `hive_protocol::TerminalPath` (36.19): relative to the worktree, `line` 1-based. */
export type TerminalPath = { path: string; line: number | null };

/** The files the texts of `find_paths` `query` name in terminal `channel`'s worktree (36.19). */
export type TerminalPaths = {
  channel: number;
  query: number;
  worktree: string | null;
  paths: (TerminalPath | null)[];
};

/** Mirrors `hive_protocol::keymap::Keymap`: what the file holds, checked by the service. */
export type Keymap = Record<string, string | string[] | null | unknown> | unknown;

/**
 * Mirrors `hive_protocol::Account`: a Claude account, a name and its `CLAUDE_CONFIG_DIR`.
 * `hive_folder`: Hive made the folder (22.3), so removing the account may delete it; always
 * sent by the service, left out of the accounts the app adds.
 */
export type Account = { name: string; config_dir: string; hive_folder?: boolean };

/**
 * Mirrors `hive_protocol::ClaudeLogin` (21.6): whether the account whose folder is `config_dir`
 * (null: the default one) has logged in, from its `.claude.json` (never the credentials, #45),
 * and its name in that service's settings (27.11).
 */
export type ClaudeLogin = { config_dir: string | null; name: string; logged_in: boolean };

/**
 * Mirrors `hive_protocol::AccountDir`: the Claude account a terminal is opened with (12.2),
 * `config_dir` null for the default one. A terminal opened without one gets its project's space's
 * account (22.5).
 */
export type AccountDir = { config_dir: string | null };

/** A project's scripts (6.8): the user's own, kept only in the settings. */
export type ProjectScripts = {
  /** Typed into a new terminal in each worktree the app creates. */
  setup: string | null;
  /** Typed into a new terminal when chosen. */
  run: { name: string; command: string }[];
  /** Run by the service before it removes a worktree. */
  archive: string | null;
};

/** Mirrors `hive_protocol::ScriptSource`: where a worktree's script comes from (23.4). */
export type ScriptSource = "settings" | "package_json" | "taskfile" | "makefile";

/** Mirrors `hive_protocol::Script`: `command` is what Hive types into a new terminal. */
export type Script = { name: string; command: string; source: ScriptSource };

/**
 * A worktree's scripts (23.4, `scripts`): the project's run scripts from the settings first,
 * then the repository's; `problems` says why a file was not read or what was left out; `port`
 * is the first of the worktree's 10 ports (null when it has no block).
 */
export type WorktreeScripts = {
  path: string;
  scripts: Script[];
  problems: string[];
  port: number | null;
};

/**
 * Whether the OS lets Hive show notifications (17.19): `unknown` where the app cannot ask (a
 * development build, a platform without a check) or before the user answered.
 */
export type NotificationPermission = "granted" | "denied" | "unknown";

/** What the settings' About section shows (the service's `diagnostics`). */
export type Diagnostics = {
  settings_file: string;
  /** The `claude` wrapper Hive terminals run first. */
  wrapper: string;
  /** The `claude` it runs, as found on the service's `PATH`; null when none is. */
  claude: string | null;
  /** Why the service runs no git (Apple's Command Line Tools missing); null when git runs. */
  git_error: string | null;
};

/** What an item uninstalling removes is (23.5): the dialog groups them by it. */
export type UninstallKind = "data" | "account" | "program" | "cache" | "app";

/**
 * What uninstalling Hive with `keep_data` and `accounts` removes (23.5, the service's
 * `uninstall_list`): `items` in the order they go, the app last, only what exists;
 * `account_folders` the account folders Hive made, whether they go or not.
 */
export type UninstallList = {
  keep_data: boolean;
  accounts: boolean;
  items: { path: string; kind: UninstallKind }[];
  account_folders: string[];
};

/** Something uninstalling could not remove, and why. */
export type UninstallFailure = { path: string; error: string };

/**
 * The folder every Claude account shares (21.9, the service's `shared`): a plugin Hive's
 * terminals pass to every `claude`, and the names of what it holds, checked by the service.
 */
export type Shared = {
  folder: string;
  /** What its skills, agents and commands are named under: `/<plugin>:<name>`. */
  plugin: string;
  skills: string[];
  agents: string[];
  commands: string[];
  mcp_servers: string[];
  /**
   * Why the folder could not be made or read, or its `.mcp.json` was not understood; or why
   * `import_instructions` was refused for an account no longer there.
   */
  error: string | null;
  /**
   * Whether each account reads `~/.claude/CLAUDE.md` (33.22), in the accounts' order, none
   * whose folder is `~/.claude` itself.
   */
  instructions: AccountInstructions[];
};

/**
 * Whether a Claude account reads the user's `~/.claude/CLAUDE.md` (33.22): its own `CLAUDE.md`
 * `imported` it, has none (`missing`), has one `without` the import (the button adds it), is a
 * `link` whose file does not import it, or is `unreadable` (`error` says why). `error` also says
 * why the button's import was not done. Mirrors `hive_protocol::AccountInstructions`.
 */
export type AccountInstructions = {
  config_dir: string;
  state: "imported" | "missing" | "without" | "link" | "unreadable";
  error: string | null;
};

/**
 * A theme of the list (30.5): built-ins first, then `~/.hive/themes/<id>.json` by id, then the
 * plugins' themes (`<plugin>.<name>`, 31.2c) by id.
 */
export type ThemeInfo = {
  id: string;
  name: string;
  appearance: "dark" | "light";
  builtin: boolean;
  /** Its count of errors. */
  problems: number;
  /** The plugin whose theme it is, grouped by its id (names may repeat); null for a built-in or one of yours. */
  plugin: ThemePlugin | null;
};

/** Mirrors `hive_protocol::theme::ThemePlugin`: the plugin a theme comes from (31.2c). */
export type ThemePlugin = { id: string; name: string };

/** How a plugin is shown where its name alone could be another's (31.2c): "Dusk Pack (dusk-pack)". */
export const pluginLabel = (plugin: ThemePlugin) => `${plugin.name} (${plugin.id})`;

/** What a plugin may reach (31.2a): what its manifest asks for, or what the user granted. */
export type PluginPermissions = {
  files: boolean;
  network: string[];
  process: string[];
  agents: boolean;
  notify: boolean;
};

/** Where an installed plugin came from (31.2a). */
export type PluginSource =
  | { kind: "folder"; path: string }
  | { kind: "git"; url: string; ref: string; commit: string }
  | { kind: "dev"; path: string }
  // 39.12f: Hive's signed list, which holds all of it.
  | { kind: "list" };

/** Why the app asks for Hive's list (39.12f): `opened` reads it at most once an hour, `again` now. */
export type ListRead = "opened" | "again";

/** Hive's signed list of plugins as the service has it (39.12f), and how reading it goes. */
export type PluginList = {
  serial: number;
  /** The day it was made (`2026-12-30`). */
  made: string;
  /** Made more than 14 days ago. */
  old: boolean;
  /** Being read from the network now. */
  reading: boolean;
  /** Why the last read gave no new list: this is the copy Hive has. */
  problem: ServerFailure | null;
  /** By id; one withdrawn only while it is installed. */
  plugins: ListedPlugin[];
};

/** One plugin of Hive's list (39.12f): its texts are lines of text, never Markdown or HTML. */
export type ListedPlugin = {
  id: string;
  name: string;
  version: string;
  description: string;
  authors: string[];
  kind: "language" | "theme" | "tool";
  /** The ids of its languages, as `code.off` and a project's answers name them. */
  languages: string[];
  /** It comes with Hive: only its server is installed. */
  bundled: boolean;
  /** One line about this version. */
  notes: string;
  /** The day it was added. */
  added: string;
  /** Where its files come from, at which tag; null: it has none. */
  repository: string | null;
  tag: string | null;
  adds: string;
  /** Each permission it asks for, in the install dialog's words. */
  asks: string[];
  server: ListedServer | null;
  /** Why it cannot be installed. */
  refused: string | null;
  /**
   * Why the version installed was withdrawn: it is off and cannot be turned on; it can be removed, or
   * updated when the list has another version.
   */
  withdrawn: string | null;
  installed: string | null;
  /** Hive's list installed it: not from its Git address, nor with Hive. */
  listed: boolean;
  /** What is installed is not all there: installing it again puts it right. */
  damaged: boolean;
  /** What installing now would replace it with. */
  update: ListedUpdate | null;
  /** Being installed, its server's download too. */
  installing: boolean;
  failed: ServerFailure | null;
  /** What this page says, given back by `installListed`. */
  shown: string;
};

/** The language server of a listed plugin (39.12f). */
export type ListedServer = {
  name: string;
  license: string | null;
  home: string | null;
  /** It only reads the project, limited to it; else it may run programs and use the network. */
  reads: boolean;
  /** What Hive downloads on this computer; null: nothing. */
  offered: ServerVersion | null;
  /** The kinds of computer Hive has a build for (`darwin-arm64`). */
  platforms: string[];
  /** The bytes of that once unpacked; 0: nothing. */
  unpacked: number;
  /** The programs it needs. */
  needs: ListedNeed[];
  /** The one this computer already has: the settings' own, else one on the login `PATH`. */
  mac: ListedMac | null;
  /** The command that installs it, where Hive downloads none: to copy, never run. */
  setup: string | null;
};

/** A program a listed server needs: what it comes with, how to install that, and whether it is there. */
export type ListedNeed = { program: string; name: string; url: string; found: boolean };

/**
 * A language server this computer has of its own; `settings`: the settings name it (`code.servers`).
 * Its `version` is null for now: only running it would say.
 */
export type ListedMac = { name: string; path: string; version: string | null; settings: boolean };

/** What an update from the list changes; `alone`: "Update all" leaves it out. */
export type ListedUpdate = { version: string; asks: string[]; alone: boolean };

/** A plugin withdrawn from the list, or some versions of it (null: all). */
export type Withdrawal = { id: string; versions: string[] | null; why: string };

/** A plugin of the list (31.2a), checked by the service. */
export type PluginInfo = {
  id: string;
  name: string;
  version: string;
  description: string;
  /** `null`: a folder Hive did not install, which stays off. */
  source: PluginSource | null;
  /** The user's switch as stored; in use only when also `usable`. */
  enabled: boolean;
  usable: boolean;
  permissions: PluginPermissions;
  granted: PluginPermissions;
  /** What it adds, in the service's words: `1 grammar, 2 themes, code`, or `nothing`. */
  adds: string;
  /** Each permission kind it asks (31.2i), in the install dialog's words, and how much of it is granted. */
  asks: PluginAsk[];
  /** How many of each contribution; `code`: it has `plugin.wasm`. */
  contributes: {
    grammars: number;
    themes: number;
    servers: number;
    commands: number;
    views: number;
    status: number;
    layout: number;
    settings: number;
    code: boolean;
  };
  /** Its commands (31.2d), in the manifest's order: the palette and the keymap take a plugin in use's. */
  commands: PluginCommand[];
  /** Why Hive turned it off for its crashes (31.2f); `null` while it may run. */
  stopped: string | null;
  /**
   * Why it was withdrawn from Hive's list (39.12f): it is off and cannot be turned on; it can be
   * removed, or updated when the list has another version.
   */
  withdrawn: string | null;
  /** Hive's list installed it (39.12f): not from a folder, nor from its Git address. */
  listed: boolean;
  /** Its views (31.2h), in the manifest's order: the rail's and the tabs'. */
  views: PluginViewInfo[];
  /** Its status items (31.2h), in the manifest's order. */
  status: PluginStatusInfo[];
};

/**
 * A command a plugin adds (31.2d): "<name>: <label>" in the palette, `<plugin>.<id>` in the
 * keymap; `view` (31.2h): the view it opens, which the app opens itself (no code runs).
 */
export type PluginCommand = { id: string; label: string; view: string | null };

/** A view of a plugin (31.2h): a panel view of the rail, or a tab opened by a command. */
export type PluginViewInfo = { id: string; label: string; icon: string; place: "panel" | "tab" };

/** A status item of a plugin (31.2h), on one side of the status bar. */
export type PluginStatusInfo = { id: string; side: "left" | "right" };

/** A row's button (31.2h): a click calls the plugin's `on-action` with `id`. */
export type RowAction = { id: string; label: string };

/** A row of a plugin's view (31.2h); `icon` from Hive's set, `state` a theme colour's name. */
export type ViewRow = {
  label: string;
  detail: string | null;
  icon: string | null;
  badge: string | null;
  state: string | null;
  actions: RowAction[];
};

/** One node of a plugin's view, without its children (31.2h, `hive_protocol::plugin::view`). */
export type ViewNode =
  | { kind: "section"; title: string }
  | { kind: "list" }
  | ({ kind: "row" } & ViewRow)
  | { kind: "table"; columns: string[]; rows: string[][] }
  | { kind: "text"; text: string }
  | { kind: "markdown"; text: string }
  | { kind: "button"; label: string; action: string; style: "normal" | "primary" | "danger" }
  | { kind: "empty"; message: string }
  | { kind: "progress"; label: string; value: number | null };

/** A node of a plugin's view as the service checked and nested it: its children in order. */
export type TreeNode = ViewNode & { children: TreeNode[] };

/** A status item's content (31.2h): its text, icon, tooltip, state colour and command. */
export type StatusItem = {
  text: string;
  icon: string | null;
  tooltip: string | null;
  state: string | null;
  command: string | null;
};

/** What a view or status item shows (31.2h): its tree, its status, or why it has neither. */
export type ViewContent =
  | { kind: "tree"; nodes: TreeNode[] }
  | { kind: "status"; item: StatusItem }
  | { kind: "error"; message: string };

/** A view or status item the app shows now, where the user is (31.2h, `show_plugin_views`). */
export type ShownView = {
  plugin: string;
  view: string;
  host: string | null;
  worktree: string | null;
};

/** A problem of the plugins (31.2a): a plugin's, or the folder's (`plugin` empty). */
export type PluginProblem = { plugin: string; message: string };

/** One permission kind a plugin asks (31.2i): Settings → Plugins' switch for it. */
export type PluginAsk = {
  permission: PluginPermission;
  text: string;
  /** Every host or program it asks of this kind (or the flag), some of them, or none. */
  granted: "whole" | "part" | "nothing";
};

/** Where a plugin is installed from (31.2i): a folder, or an `https://` Git URL at a tag. */
export type PluginFrom =
  { kind: "folder"; path: string } | { kind: "git"; url: string; ref: string | null };

/** One permission kind, as Settings → Plugins switches it (31.2i). */
export type PluginPermission = "files" | "network" | "process" | "agents" | "notify";

/** The install dialog (31.2i), in the service's words; installed only once confirmed. */
export type PluginReview = {
  review: number;
  id: string;
  name: string;
  version: string;
  description: string;
  source: PluginSource;
  /** What it adds: `1 grammar, 2 themes, code`. */
  adds: string;
  /** What it asks for, one line each. */
  asks: string[];
  /** Why it cannot be installed; empty when it can. */
  problems: string[];
  /**
   * When it replaces an installed version: that version, what it newly asks, what it no longer
   * asks, and what it asks of a kind the user had turned off (which stays off).
   */
  update: { version: string; asks: string[]; drops: string[]; off: string[] } | null;
};

/** A newer version tag of a plugin installed from Git (31.2i). */
export type PluginUpdate = { id: string; url: string; ref: string };

/** What a plugin's grammar may colour a match as: the theme's syntax groups (31.2b). */
export type GrammarToken =
  | "keyword"
  | "name"
  | "function"
  | "constant"
  | "type"
  | "operator"
  | "comment"
  | "string"
  | "plain";

/**
 * A rule of a grammar's state (31.2b): `match` run at the reader's place as a sticky regex, what
 * it matched coloured as `token`, then `next` replaces the state, `push` enters one over it, or
 * `pop` goes back to the one below.
 */
export type GrammarRule = {
  match: string;
  token: GrammarToken;
  next?: string;
  push?: string;
  pop?: boolean;
};

/**
 * A language's highlighting from a plugin (31.2b, spike §5.1), checked by the service: run by
 * Hive's own worker (`src/viewer/grammarWorker.ts`), never as plugin code.
 */
export type PluginGrammar = {
  plugin: string;
  /** Its file in the plugin, `grammars/<name>.json`. */
  file: string;
  name: string;
  /** `*.<ending>` or a whole file name, as `code.servers`' `files`. */
  files: string[];
  comment: { line?: string; block?: { open: string; close: string } };
  /** By name, `start` among them. */
  states: Record<string, GrammarRule[]>;
};

/**
 * A layout change in effect (31.2e): the element, the plugin that made it (empty: the user's
 * settings), the slot it moved to (null: hidden) and its place there (0 the first).
 */
export type LayoutChange = { id: string; by: string; to: string | null; order: number };

/** A theme ready to apply (30.5): every value checked and written by the service. */
export type ResolvedTheme = {
  id: string;
  name: string;
  appearance: "dark" | "light";
  /** CSS custom properties by name (`--bg`). */
  vars: Record<string, string>;
  /** The ones that replace `vars` with `diff_colors: color-blind`. */
  colorblind_vars: Record<string, string>;
  terminal: {
    /** xterm's `ITheme` and search colours by their xterm names. */
    colors: Record<string, string>;
    line_height: number;
    font_family: string;
    font_size: number;
  };
  fallback: boolean;
  problems: string[];
  hints: string[];
  warnings: { text: string; background: string; ratio: number | null; needs: number }[];
};

/** Token counts (37.10), as Claude Code's logs say them. */
export type UsageTokens = {
  input: number;
  output: number;
  cache_read: number;
  cache_written: number;
};

/** What a model used; `model` is null for the unknown ones and those past the most listed. */
export type UsageModel = { model: string | null; tokens: UsageTokens };

/** What was used in a worktree (its folder `path`), maybe since `removed`. */
export type UsageWorktree = {
  path: string;
  name: string;
  removed: boolean;
  tokens: UsageTokens;
  models: UsageModel[];
};

/** What was used in a followed project; `others`: its worktrees not listed, the least used. */
export type UsageProject = {
  id: string;
  name: string;
  tokens: UsageTokens;
  models: UsageModel[];
  worktrees: UsageWorktree[];
  others: { count: number; tokens: UsageTokens } | null;
};

/**
 * The tokens used on some days (37.10), each since `from_ms`, by project, the most first; of the
 * current space's `account`, or of all the `accounts` there are (`all_accounts`). Before
 * `since_ms` nothing is known; tokens used until `missing_ms` may not be counted. `counting`:
 * the bytes of logs read so far, while the numbers are only theirs. `error`: why some logs are
 * not counted.
 */
export type UsageHistory = {
  days: { from_ms: number; tokens: UsageTokens }[];
  all_accounts: boolean;
  account: string;
  accounts: number;
  projects: UsageProject[];
  since_ms: number;
  missing_ms: number | null;
  counting: { done: number; total: number } | null;
  error: string | null;
};

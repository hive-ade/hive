//! The protocol's contract with the app (9.25): one sample of every `Control` message the app
//! receives, written to `app-messages.json` next to this file. `src/protocol.test.ts` runs each
//! through the app's reducer and checks it against the app's types, so a message renamed, or a
//! field renamed, added or removed here fails the frontend's tests until the app follows.
//! Every message also has its row in `docs/architecture.md`'s message catalog (9.26).

use hive_protocol::*;

/// Every `Control` variant, sorted into the ones the app sends and the ones it receives
/// (service → app). It defines `to_app` (no wildcard: a new variant does not compile until it is
/// sorted here) and `VARIANTS`, whose every received one needs a sample in `samples`.
macro_rules! sort {
    (sent: $($sent:ident)|+; received: $($received:ident)|+;) => {
        /// Whether the app receives `message`.
        fn to_app(message: &Control) -> bool {
            match message {
                $(Control::$sent { .. })|+ => false,
                $(Control::$received { .. })|+ => true,
            }
        }
        /// Every variant, by name, with whether the app receives it.
        const VARIANTS: &[(&str, bool)] = &[
            $((stringify!($sent), false),)+
            $((stringify!($received), true),)+
        ];
    };
}

sort! {
    sent:
        Hello
        | Bye
        | OpenTerminal
        | Resize
        | CloseTerminal
        | HoldTerminal
        | Ack
        | AttachTerminal
        | WatchTerminal
        | UnwatchTerminal
        | HandOver
        | TakeBack
        | AskToDrive
        | FindPaths
        | Hook
        | SetPrompt
        | ClosePrompt
        // Not the app's either way: `hive edit` asks and reads the answer (38.11).
        | EditPrompt
        | PromptShown
        | StatuslineUsage
        | ListProjects
        | AddProject
        | RemoveProject
        | InitGit
        | CreateProject
        | CreateDir
        | CreateSpace
        | UpdateSpace
        | DeleteSpace
        | SelectSpace
        | ListClaudeLogins
        | ListGhAccounts
        | SwitchGhAccount
        | GetGhIdentity
        | ListPulls
        | OpenPull
        | QuoteForAgent
        | ShowQuote
        | ActOnPull
        | CreatePull
        | ListRuns
        | OpenRun
        | OpenJobLog
        | ActOnRun
        | ListWorkflows
        | RunWorkflow
        | StageFiles
        | ListHunks
        | ApplyHunk
        | Commit
        | GetPushTarget
        | Push
        | ListBranches
        | ValidateWorktreeName
        | CreateWorktree
        | CreateIssueWorktree
        | RemoveWorktree
        | RenameWorktree
        | CreateReview
        | PlanBringBack
        | BringBack
        | DiscardReview
        | WatchWorktree
        | UnwatchWorktree
        | ExpandIgnored
        | View
        | ListChanges
        | ListCommits
        | MarkSeen
        | ListComments
        | AddComment
        | ResolveComment
        | DeleteComment
        | EditComment
        | ReadMention
        | AlertFor
        | MarkAgent
        | SilenceSpace
        | ListScripts
        | ListSessions
        | LocateSession
        | DeleteSession
        | MoveSession
        | ResumeSession
        | WhoWrote
        | GetMoved
        | ListSessionFiles
        | GetResumeCard
        | ListTurns
        | PlanRestore
        | Restore
        | UndoRestore
        | PlanArchive
        | ArchiveWorktree
        | ListArchives
        | PlanArchiveRestore
        | RestoreArchive
        | DeleteArchive
        | MeasureWorktrees
        | StopMeasuring
        | GetUsageHistory
        | WatchTimeline
        | UnwatchTimeline
        | WatchResources
        | UnwatchResources
        | EndProcess
        | SetNote
        | SearchFiles
        | ListDirs
        | OpenFile
        | ReadFile
        | OpenTable
        | EditTable
        | SaveFile
        | CreateFile
        | RenameFile
        | MoveFile
        | CreateFolder
        | DeleteFile
        | OpenInEditor
        | CodeOpen
        | CodeEdit
        | CodeClose
        | RestartCodeServer
        | ShowCodeErrors
        | TrustProject
        | DismissCodeOffer
        | ListCodeLanguages
        | GetCodeLog
        | ListCodeServers
        | FindOccurrences
        | CancelQuery
        | Hover
        | Complete
        | ResolveCompletion
        | FindReferences
        | FindDefinition
        | Outline
        | GetSettings
        | Resync
        | SetSettings
        | CreateAccount
        | RemoveAccount
        | GetSharing
        | SetSharing
        | OpenSettingsFile
        | GetDiagnostics
        | GetShared
        | OpenShared
        | ImportInstructions
        | ListThemes
        | CreateTheme
        | OpenTheme
        | OpenThemesFolder
        | PluginInstall
        | PluginDev
        | PluginConfirm
        | PluginCancel
        | PluginRemove
        | PluginEnable
        | PluginGrant
        | ReadPluginList
        | InstallListed
        | CancelListed
        | ListStoredServers
        | InstallServer
        | CancelServer
        | RemoveServer
        | PluginCheckUpdates
        | GetPluginLog
        | RunPluginCommand
        | ShowPluginViews
        | PluginAction
        | ListUninstall
        | Uninstall
        // Not the app's either way: `hive agents` asks and reads the answer (28.10).
        | ListAgents
        | AgentListed
        | AgentsListed;
    received:
        Welcome
        | Mentions
        | VersionMismatch
        | TerminalOpened
        | TerminalExited
        | TerminalHeld
        | TerminalsKept
        | TerminalReset
        | Driving
        | DriveAsked
        | TerminalPaths
        | Terminals
        | Badge
        | UnhookedAgent
        | TerminalProgress
        | CommandFinished
        | TerminalNotification
        | AgentDetected
        | AgentState
        | BackgroundFinished
        | RuleAlert
        | SubagentWorktrees
        | AgentTitle
        | AgentUsage
        | AgentCache
        | SessionUsage
        | UsageAlert
        | AgentRemoved
        | Projects
        | ProjectAdded
        | AddProjectFailed
        | ProjectCreated
        | DirCreated
        | CreateDirFailed
        | ProjectRemoved
        | RemoveProjectFailed
        | Spaces
        | Silences
        | SpaceFailed
        | ClaudeLogins
        | GhAccounts
        | GhIdentity
        | GhIdentityFailed
        | Notice
        | Pulls
        | Pull
        | PullThreads
        | Quoted
        | QuoteShown
        | PullDone
        | PullFailed
        | PullEnded
        | Runs
        | Run
        | JobLog
        | RunDone
        | RunFailed
        | Workflows
        | WorkflowStarted
        | WorkflowFailed
        | PushTarget
        | FileHunks
        | GitDone
        | GitFailed
        | Branches
        | WorktreeNameValidated
        | WorktreeCreated
        | CreateWorktreeFailed
        | WorktreeRemoved
        | RemoveWorktreeFailed
        | WorktreeRenamed
        | RenameWorktreeFailed
        | BringBackPlan
        | BroughtBack
        | BringBackFailed
        | WorktreeStatus
        | Conflicts
        | Files
        | Changes
        | Comments
        | Commits
        | Scripts
        | Sessions
        | RestoreSessions
        | SessionLocated
        | SessionDeleted
        | DeleteSessionFailed
        | SessionMoved
        | MoveSessionFailed
        | ResumeSessionFailed
        | LineAuthor
        | Moved
        | SessionFiles
        | ResumeCard
        | Turns
        | RestorePlan
        | Restored
        | ArchivePlan
        | Archives
        | ArchiveRestorePlan
        | ArchiveFailed
        | ArchiveWorktreeFailed
        | WorktreeUse
        | Timeline
        | Resources
        | ProcessEnded
        | Notes
        | NoteFailed
        | PromptOpened
        | PromptClosed
        | PromptEnded
        | PromptFailed
        | SearchResults
        | Dirs
        | File
        | FileRange
        | Table
        | TableEdited
        | FileSaved
        | SaveFailed
        | FileCreated
        | FileRenamed
        | FolderCreated
        | FileDeleted
        | FileOpFailed
        | CodeStatus
        | CodeLog
        | CodeServers
        | CodeLanguages
        | Occurrences
        | CodeDiagnostics
        | HoverInfo
        | Completions
        | CompletionDoc
        | References
        | Definition
        | Symbols
        | EditorTarget
        | Settings
        | SettingsFailed
        | Themes
        | Theme
        | Plugins
        | PluginProblems
        | PluginReview
        | PluginUpdates
        | PluginFailed
        | PluginLog
        | StoredServers
        | StoredServer
        | PluginList
        | ListedPlugin
        | PluginWithdrawals
        | Layout
        | PluginGrammars
        | PluginCommandFailed
        | PluginView
        | PluginActionFailed
        | Sharing
        | SharingFailed
        | Busy
        | NotAllowed
        | Limit
        | Presence
        | Diagnostics
        | Shared
        | UsageHistory
        | UninstallList
        | Uninstalled
        | Error;
}

/// `node` with `children`, as a view's tree holds it.
fn tree(
    node: plugin::view::ViewNode,
    children: Vec<plugin::view::TreeNode>,
) -> plugin::view::TreeNode {
    plugin::view::TreeNode { node, children }
}

fn s(text: &str) -> String {
    text.to_owned()
}

/// A server being updated after a failed try, some of an older one still on disk.
fn stored_server() -> servers::StoredServer {
    let version = |version: &str, bytes| servers::ServerVersion {
        version: s(version),
        bytes,
    };
    servers::StoredServer {
        plugin: s("rust"),
        name: s("rust-analyzer"),
        offered: Some(version("2026-12-21", 9)),
        installed: Some(version("2026-12-14", 20)),
        update: true,
        download: Some(servers::ServerDownload {
            received: 3,
            size: 9,
        }),
        failed: Some(servers::ServerFailure {
            kind: servers::ServerFailureKind::Network,
            message: s("m"),
        }),
        left: 5,
        withdrawn: Some(s("m")),
    }
}

/// A listed plugin with an update that asks for more.
fn listed_plugin() -> plugin::list::ListedPlugin {
    plugin::list::ListedPlugin {
        id: s("zig"),
        name: s("Zig"),
        version: s("1.1.0"),
        description: s("Zig files."),
        authors: vec![s("Ana")],
        kind: plugin::list::ListedKind::Language,
        languages: vec![s("zig")],
        bundled: true,
        notes: s("Newer."),
        added: s("2026-12-01"),
        repository: Some(s("https://github.com/x/zig")),
        tag: Some(s("v1.1.0")),
        adds: s("1 language"),
        asks: vec![s("run zls")],
        server: Some(plugin::list::ListedServer {
            name: s("zls"),
            license: Some(s("MIT")),
            home: Some(s("https://zigtools.org")),
            reads: true,
            offered: stored_server().offered,
            platforms: vec![s("darwin-arm64")],
            unpacked: 9,
            needs: vec![plugin::list::ListedNeed {
                program: s("zig"),
                name: s("Zig"),
                url: s("https://ziglang.org"),
                found: true,
            }],
            mac: Some(plugin::list::ListedMac {
                name: s("zls"),
                path: s("/opt/homebrew/bin/zls"),
                version: Some(s("0.14.0")),
                settings: true,
            }),
            setup: Some(s("zig fetch zls")),
        }),
        refused: Some(s("m")),
        withdrawn: Some(s("m")),
        installed: Some(s("1.0.0")),
        listed: true,
        damaged: true,
        update: Some(plugin::list::ListedUpdate {
            version: s("1.1.0"),
            asks: vec![s("run zls")],
            alone: true,
        }),
        installing: true,
        failed: stored_server().failed,
        shown: s("0f"),
    }
}

fn used() -> UsageTokens {
    UsageTokens {
        input: 1,
        output: 2,
        cache_read: 3,
        cache_written: 4,
    }
}

fn project() -> Project {
    Project {
        id: s("/r"),
        name: s("r"),
        path: s("/r"),
        worktrees: vec![Worktree {
            id: s("/r"),
            name: s("main"),
            path: s("/r"),
            branch: Some(s("main")),
            main: true,
            claude: false,
            status: Some(WorktreeStatus {
                changes: 1,
                added: 3,
                removed: 4,
                ahead: None,
                behind: None,
                merged: false,
                last_commit_ms: 2,
            }),
            review_of: None,
        }],
        error: None,
        group: false,
        folder: false,
        parent: Some(s("/g")),
        jj: true,
        trunk: Some(s("main")),
    }
}

/// One of every message the app receives, with nested values kept small.
fn samples() -> Vec<Control> {
    use Control::*;
    let m = || s("m");
    vec![
        Welcome {
            version: s("0.4.0"),
            distro: Some(s("Ubuntu")),
            warning: Some(s("cannot move Hive's files into /h/.hive")),
            you: Some(Guest {
                name: s("bob"),
                display: s("Bob"),
                role: ShareRole::Viewer,
            }),
            shared: true,
        },
        VersionMismatch {
            protocol: 1,
            version: s("0.4.0"),
            terminals: Some(2),
        },
        TerminalOpened {
            worktree: Some(s("/r")),
            account: s("Work"),
        },
        TerminalExited { code: Some(0) },
        TerminalHeld { held: true },
        TerminalsKept {
            terminals: vec![KeptTerminal {
                channel: 2,
                cwd: s("/r/src"),
                worktree: Some(s("/r")),
                account: s("Work"),
                offset: 4096,
            }],
        },
        TerminalReset { offset: 1024 },
        Driving {
            terminal: 7,
            driver: s("bob"),
            driver_name: s("Bob"),
            you: false,
            cols: 120,
            rows: 40,
        },
        DriveAsked {
            terminal: 7,
            by: s("bob"),
            by_name: s("Bob"),
            app: Some(s("bobs-mac")),
        },
        TerminalPaths {
            query: 4,
            worktree: Some(s("/r")),
            paths: vec![
                Some(TerminalPath {
                    path: s("src/a.ts"),
                    line: Some(42),
                }),
                None,
            ],
        },
        Terminals {
            terminals: vec![multiplayer::SharedTerminal {
                id: 7,
                opener: s("alice"),
                opener_name: s("Alice"),
                driver: s("alice"),
                driver_name: s("Alice"),
                cwd: s("/r/src"),
                worktree: Some(s("/r")),
                cols: 120,
                rows: 40,
                account: s("Work"),
            }],
        },
        Badge { text: s("db") },
        UnhookedAgent,
        TerminalProgress {
            state: ProgressState::Normal,
            value: 40,
        },
        CommandFinished {
            exit: Some(1),
            secs: 12,
            quiet: true,
        },
        TerminalNotification {
            title: s("build"),
            body: s("done"),
            notify: true,
            quiet: true,
        },
        AgentDetected {
            id: s("s"),
            project: Some(s("/r")),
            worktree: Some(s("/r")),
            cwd: Some(s("/r")),
        },
        AgentState {
            id: s("s"),
            state: hive_protocol::AgentState::Working,
            urgency: 2,
            pending: false,
            interrupted: false,
            alert: None,
            notify: false,
            subagents: vec![SubagentState {
                id: s("a"),
                agent_type: Some(s("Explore")),
                teammate_name: Some(s("researcher")),
                state: hive_protocol::AgentState::Working,
                worktree: None,
                activity: None,
                since_ms: 1,
                model: Some(s("claude-haiku-4-5")),
                effort: Some(Effort::Low),
                stuck: Some(Stuck::Long {
                    tool: s("Bash"),
                    since_ms: 1,
                }),
            }],
            activity: Some(s("Reading a.rs")),
            asks: Some(s("make deploy")),
            asks_since_ms: Some(2),
            since_ms: 1,
            background: vec![
                BackgroundCommand {
                    id: s("b1"),
                    kind: BackgroundKind::Shell,
                    command: s("bun test --watch"),
                    description: Some(s("Watch the tests")),
                    by: None,
                    since_ms: 1,
                    ended: None,
                },
                BackgroundCommand {
                    id: s("b2"),
                    kind: BackgroundKind::Monitor,
                    command: s("tail -f log"),
                    description: None,
                    by: Some(s("a")),
                    since_ms: 1,
                    ended: Some(BackgroundEnd {
                        status: BackgroundStatus::Completed,
                        exit: Some(0),
                        ms: 2,
                        alert: BackgroundAlert::Quiet,
                    }),
                },
            ],
            kept: true,
            remind_at: Some(3),
            quiet: true,
            stop: Some(Stop {
                reason: StopReason::RateLimit,
                group: 4,
                account: Some(s("Work")),
            }),
            failed: true,
            stuck: Some(Stuck::Repeating {
                tool: s("Edit"),
                times: 5,
                secs: 180,
            }),
        },
        BackgroundFinished {
            agent: s("s"),
            id: s("b3"),
            kind: BackgroundKind::Shell,
            command: s("make"),
            description: Some(s("Build")),
            by: Some(s("a")),
            status: BackgroundStatus::Failed,
            exit: Some(2),
            secs: 4,
            alert: BackgroundAlert::Failed,
            notify: true,
            quiet: true,
        },
        RuleAlert {
            id: s("s"),
            rule: s("Secrets"),
            tone: true,
            notify: true,
        },
        SubagentWorktrees { worktrees: vec![] },
        AgentTitle {
            id: s("s"),
            title: s("t"),
        },
        AgentUsage {
            id: s("s"),
            context_tokens: 1,
            context_limit: 200_000,
            output_tokens: 2,
            model: Some(s("claude-opus-5-5")),
            effort: Some(Effort::High),
        },
        AgentCache {
            id: s("s"),
            cache: Some(PromptCache {
                expires_at: Some(1_738_429_200),
                recache_tokens: Some(45_000),
            }),
        },
        SessionUsage {
            usage: Some(SessionWindow {
                used_percentage: 42,
                resets_at: 1_738_425_600,
            }),
            week: Some(SessionWindow {
                used_percentage: 41,
                resets_at: 1_738_857_600,
            }),
            limit_at: Some(1_738_420_200),
            week_limit_at: None,
        },
        UsageAlert {
            window: UsageWindow::Session,
            threshold: 80,
            resets_at: 1_738_425_600,
        },
        AgentRemoved { id: s("s") },
        Projects {
            projects: vec![project()],
        },
        ProjectAdded { project: project() },
        AddProjectFailed {
            path: s("/x"),
            error: ProjectError::NotFound,
            message: m(),
        },
        ProjectCreated {
            project: project(),
            path: s("/r"),
        },
        DirCreated {
            parent: s("/p"),
            name: s("n"),
        },
        CreateDirFailed {
            parent: s("/p"),
            name: s("n"),
            message: m(),
        },
        ProjectRemoved { id: s("/r") },
        RemoveProjectFailed {
            id: s("/r"),
            message: m(),
        },
        Spaces {
            spaces: vec![Space {
                id: s("default"),
                name: s("Default"),
                projects: vec![s("/r"), s("/g")],
                groups: vec![s("/g")],
                env: SpaceEnv::default(),
            }],
            current: s("default"),
        },
        Silences {
            spaces: std::collections::BTreeMap::from([(
                s("default"),
                Silence {
                    until_ms: Some(3),
                    except_actions: true,
                },
            )]),
        },
        SpaceFailed { message: m() },
        ClaudeLogins {
            logins: vec![ClaudeLogin {
                config_dir: None,
                name: s("Default"),
                logged_in: true,
            }],
            claude: true,
        },
        GhAccounts {
            gh_config_dir: None,
            accounts: vec![],
            problem: None,
        },
        GhIdentity {
            account: GhAccount {
                host: s("github.com"),
                login: s("me"),
            },
            name: s("me"),
            email: s("1+me@users.noreply.github.com"),
        },
        GhIdentityFailed {
            account: GhAccount {
                host: s("github.com"),
                login: s("me"),
            },
            message: m(),
        },
        Notice { message: m() },
        Pulls {
            project: s("/r"),
            repo: None,
            mine: vec![],
            review: vec![],
            fetched_ms: 0,
            error: Some(m()),
            no_remote: true,
        },
        Pull {
            project: s("/r"),
            number: 1,
            pull: None,
            error: Some(m()),
        },
        PullThreads {
            project: s("/r"),
            number: 1,
            threads: vec![PullThread {
                id: s("PRRT_1"),
                path: s("src/a.ts"),
                lines: Some(ThreadLines {
                    from: 3,
                    to: 4,
                    old: false,
                }),
                resolved: false,
                outdated: false,
                url: Some(s("https://github.com/o/r/pull/1#discussion_r1")),
                comments: vec![ThreadComment {
                    id: s("c"),
                    author: s("bob"),
                    body: s("Why?"),
                    at: s("2026-12-28T09:00:00Z"),
                }],
                more: 0,
            }],
            more: 2,
            error: None,
        },
        Quoted {
            id: 1,
            paste: s("> text\n"),
            error: None,
        },
        QuoteShown {
            id: 1,
            text: s("> text\n"),
        },
        PullDone {
            project: s("/r"),
            number: 1,
            message: m(),
        },
        PullFailed {
            project: s("/r"),
            number: None,
            message: m(),
        },
        PullEnded {
            project: s("/r"),
            worktree: s("/r/.claude/worktrees/a"),
            number: 1,
            title: s("Fix the login"),
            state: PullState::Merged,
        },
        Runs {
            project: s("/r"),
            branch: None,
            runs: vec![],
            fetched_ms: 0,
            error: Some(m()),
            no_remote: true,
        },
        Run {
            project: s("/r"),
            run: 1,
            detail: None,
            error: Some(m()),
        },
        JobLog {
            project: s("/r"),
            job: 1,
            log: Some(s("log")),
            error: None,
        },
        RunDone {
            project: s("/r"),
            run: 1,
            message: m(),
        },
        RunFailed {
            project: s("/r"),
            run: 1,
            message: m(),
        },
        Workflows {
            project: s("/r"),
            worktree: s("/r"),
            workflows: vec![Workflow {
                file: s("ci.yml"),
                name: s("ci"),
                inputs: vec![WorkflowInput {
                    name: s("level"),
                    description: m(),
                    required: true,
                    default: Some(s("a")),
                    kind: s("choice"),
                    options: vec![s("a")],
                }],
            }],
            error: None,
        },
        WorkflowStarted {
            project: s("/r"),
            branch: s("main"),
            run: Some(1),
            message: m(),
        },
        WorkflowFailed {
            project: s("/r"),
            message: m(),
        },
        PushTarget {
            worktree: s("/r"),
            branch: Some(s("main")),
            target: Some(s("origin/main")),
            at: Some(PushAt {
                remote: s("origin"),
                merge: s("refs/heads/main"),
            }),
            set_upstream: false,
            ahead: Some(1),
            error: None,
        },
        FileHunks {
            worktree: s("/r"),
            path: s("a.txt"),
            version: Some(s("v")),
            index: s("i"),
            hunks: vec![Hunk {
                id: 0,
                line: 3,
                added: 1,
                removed: 2,
                staged: true,
                whole: false,
                coarse: false,
            }],
            note: Some(s("why")),
            failed: Some(m()),
            save: Some(7),
        },
        GitDone {
            worktree: s("/r"),
            action: GitAction::Commit,
            message: m(),
        },
        GitFailed {
            worktree: s("/r"),
            action: GitAction::Push,
            message: m(),
        },
        Branches {
            project: s("/r"),
            local: vec![s("main")],
            remote: vec![],
            current: Some(s("main")),
            error: None,
        },
        WorktreeNameValidated {
            project: s("/r"),
            name: s("x"),
            folder: s(".claude/worktrees/x/"),
            branch: s("worktree-x"),
            error: None,
        },
        WorktreeCreated {
            project: project(),
            path: s("/r/.claude/worktrees/x"),
            notes: vec![],
        },
        CreateWorktreeFailed {
            project: s("/r"),
            name: s("x"),
            message: m(),
        },
        WorktreeRemoved {
            project: project(),
            path: s("/r/.claude/worktrees/x"),
        },
        RemoveWorktreeFailed {
            path: s("/r/.claude/worktrees/x"),
            message: m(),
        },
        WorktreeRenamed {
            project: project(),
            from: s("/r/.claude/worktrees/x"),
            path: s("/r/.claude/worktrees/y"),
        },
        RenameWorktreeFailed {
            path: s("/r/.claude/worktrees/x"),
            name: s("y"),
            message: m(),
        },
        BringBackPlan {
            path: s("/r/.claude/worktrees/review-x"),
            plan: Some(ReviewPlan {
                reviewed: s("/r/.claude/worktrees/x"),
                into: s("worktree-x"),
                base: s("beef"),
                branch: s("review-x"),
                tip: s("c0ffee"),
                commits: vec![ReviewCommit {
                    id: s("c0ffee"),
                    summary: s("Fix the login"),
                }],
                total: 1,
                fast_forward: false,
            }),
            error: None,
        },
        BroughtBack {
            project: project(),
            path: s("/r/.claude/worktrees/review-x"),
            commits: 1,
            fast_forward: false,
        },
        BringBackFailed {
            path: s("/r/.claude/worktrees/review-x"),
            message: m(),
        },
        WorktreeStatus {
            path: s("/r"),
            status: None,
        },
        Conflicts {
            project: s("/r"),
            worktrees: vec![WorktreeConflicts {
                path: s("/r/w"),
                with: vec![ConflictWith {
                    worktree: Some(s("/r/x")),
                    name: s("x"),
                    files: vec![s("a.rs")],
                    more: 1,
                    absent: vec![s("a.rs")],
                    old: true,
                }],
                large: vec![ConflictWith {
                    worktree: None,
                    name: s("main"),
                    files: vec![s("b.lock")],
                    more: 0,
                    absent: vec![],
                    old: false,
                }],
                unchecked: vec![Unchecked {
                    why: NotCompared::Size,
                    others: 2,
                }],
            }],
        },
        Files {
            path: s("/r"),
            files: vec![s("a.rs")],
            ignored: vec![s(".env"), s("target/")],
            truncated: false,
        },
        Changes {
            path: s("/r"),
            base: DiffBase::Head,
            branch: None,
            base_error: None,
            files: vec![ChangedFile {
                path: s("a"),
                status: FileStatus::Modified,
                old_path: None,
                added: Some(1),
                removed: Some(0),
                staged: Some(Staged::Partly),
                seen: Some(SeenMark::Seen),
                class: FileClass::Tests,
                since_seen: true,
            }],
            added: 1,
            removed: 0,
            error: None,
            turns: vec![TurnBase {
                session: s("s1"),
                title: s("claude"),
                started_ms: 1,
                late: false,
            }],
            seen_by: vec![multiplayer::SeenBy {
                name: s("bob"),
                count: 1,
                noise: 1,
            }],
            not_marked: Some(s("a")),
        },
        Commits {
            path: s("/r"),
            commits: vec![CommitInfo {
                id: s("0123456789012345678901234567890123456789"),
                short: s("0123456"),
                author: s("A"),
                time_ms: 1_000,
                subject: s("fix: x"),
                on_branch: true,
            }],
            truncated: false,
            error: None,
        },
        Mentions {
            items: vec![multiplayer::Mention {
                id: s("7"),
                worktree: s("/r"),
                comment: 1,
                file: s("src/a.rs"),
                line: 2,
                by: s("bob"),
                ms: 1_700_000_000_000,
                read: false,
                quiet: true,
            }],
        },
        Comments {
            path: s("/r"),
            comments: vec![ReviewComment {
                id: 1,
                file: s("src/a.rs"),
                from: 2,
                to: 3,
                body: s("Why this?"),
                code: vec![s("let a = 1;"), s("let b = 2;")],
                before: vec![s("fn f() {")],
                after: vec![s("}")],
                author: s("me"),
                author_name: Some(s("Me")),
                ms: 1_700_000_000_000,
                resolved: false,
                outdated: false,
                edited: Some(1_700_000_100_000),
                can_edit: true,
                can_delete: true,
            }],
        },
        Scripts {
            path: s("/r"),
            scripts: vec![Script {
                name: s("dev"),
                command: s("bun run dev"),
                source: ScriptSource::PackageJson,
            }],
            problems: vec![m()],
            port: Some(20_000),
        },
        Sessions {
            sessions: vec![],
            error: None,
            truncated: false,
        },
        RestoreSessions { sessions: vec![] },
        SessionLocated {
            id: s("s"),
            target: SessionTarget::Log,
            windows_path: None,
            error: Some(m()),
        },
        SessionDeleted { id: s("s") },
        DeleteSessionFailed {
            id: s("s"),
            message: m(),
        },
        SessionMoved {
            id: s("s"),
            config_dir: Some(s("/w")),
        },
        MoveSessionFailed {
            id: s("s"),
            message: m(),
        },
        ResumeSessionFailed {
            id: s("s"),
            message: m(),
        },
        LineAuthor {
            worktree: s("/r"),
            path: s("a.rs"),
            line: 3,
            side: LineSide::Worktree,
            origin: LineOrigin::Session {
                edit: Box::new(LineEdit {
                    session: s("s"),
                    title: Some(s("t")),
                    deleted: false,
                    project: Some(s("/r")),
                    worktree: s("/r"),
                    agent: Some(s("a1")),
                    agent_type: Some(s("general-purpose")),
                    tool: s("Edit"),
                    tool_use_id: Some(s("toolu_1")),
                    ms: 5,
                    user_modified: true,
                    start: 2,
                    len: 3,
                }),
                commit: Some(LineCommit {
                    id: s("abc"),
                    author: s("A"),
                    ms: 6,
                    summary: s("fix"),
                }),
            },
        },
        Moved {
            worktree: s("/r"),
            path: s("a.rs"),
            base: DiffBase::Head,
            version: Some(s("v")),
            base_version: Some(s("b")),
            blocks: vec![MovedBlock {
                side: LineSide::Worktree,
                line: 3,
                lines: 14,
                other: MovedEnd {
                    path: s("src/new.rs"),
                    old_path: Some(s("src/old.rs")),
                    line: 120,
                },
                changed: true,
            }],
            too_large: 1,
            error: None,
        },
        SessionFiles {
            id: s("s"),
            files: vec![SessionFile {
                worktree: s("/r"),
                path: s("a.rs"),
                edits: 2,
                lines_now: 3,
                first_line: Some(4),
                last_ms: 5,
            }],
            truncated: false,
        },
        ResumeCard {
            id: s("s"),
            prompt: Some(s("p")),
            answer: Some(s("a")),
            files: Some(TurnFiles {
                paths: vec![s("a.rs")],
                total: 2,
            }),
        },
        Control::Timeline {
            id: s("s"),
            timeline: hive_protocol::Timeline {
                at_ms: 9,
                turns: vec![TimelineTurn {
                    n: 1,
                    start_ms: 2,
                    ms: 7,
                    how: BarState::Running,
                    prompted: true,
                    calls: 1,
                }],
                earlier: true,
                shown: Some(TurnLanes {
                    n: 1,
                    ms: 7,
                    partial: true,
                    waited: Total {
                        ms: 3,
                        running: true,
                        unsure: true,
                    },
                    lanes: vec![Lane {
                        kind: LaneKind::Permission,
                        name: Some(s("Bash")),
                        total: Total {
                            ms: 3,
                            running: true,
                            unsure: true,
                        },
                        calls: 1,
                        bars: vec![Bar {
                            n: 2,
                            start: 4,
                            end: Some(5),
                            how: BarState::Ok,
                            by: Some(s("Explore")),
                            unsure: true,
                        }],
                    }],
                }),
            },
        },
        Resources {
            available: true,
            memory: MemoryKind::Footprint,
            terminals: vec![TerminalUse {
                id: 1,
                cwd: s("/r"),
                worktree: Some(s("/r")),
                opener: Some(s("Bob")),
                agent: Some(TerminalAgent {
                    id: s("s"),
                    title: Some(s("t")),
                }),
                cpu: Some(1500),
                memory: 9,
                processes: vec![ProcessUse {
                    pid: 7,
                    started: 8,
                    name: s("claude"),
                    cpu: Some(1500),
                    memory: 9,
                }],
                more: 0,
            }],
            left: vec![LeftProcess {
                process: ProcessUse {
                    pid: 9,
                    started: 8,
                    name: s("node vite"),
                    cpu: Some(0),
                    memory: 9,
                },
                cwd: Some(s("/r")),
                worktree: Some(s("/r")),
                below: vec![s("esbuild")],
                below_more: 0,
            }],
            left_more: 0,
        },
        ProcessEnded {
            pid: 9,
            started: 8,
            error: Some(s("e")),
        },
        Notes {
            items: vec![Note {
                target: NoteTarget::Session { id: s("s") },
                text: s("t"),
            }],
        },
        NoteFailed { message: s("m") },
        PromptOpened {
            prompt: s("1"),
            content: s("c"),
        },
        PromptClosed { prompt: s("1") },
        PromptEnded { prompt: s("1") },
        PromptFailed {
            prompt: s("1"),
            message: s("m"),
        },
        ArchivePlan {
            path: s("/r"),
            changed: 3,
            branch: Some(s("b")),
            session: Some(s("t")),
            not_kept: vec![KeptFile {
                path: s("target/"),
                why: s("w"),
            }],
            more: 1,
            notes: vec![s("n")],
            token: s("t"),
            error: Some(s("e")),
        },
        Archives {
            archives: vec![Archive {
                id: 7,
                project: s("/r"),
                path: s("/r/w"),
                name: s("w"),
                branch: Some(s("b")),
                session: Some(s("t")),
                changed: 3,
                archived_ms: 7,
                restored_ms: Some(8),
                bytes: 9,
            }],
            error: Some(s("e")),
        },
        ArchiveRestorePlan {
            id: 7,
            path: s("/r/w"),
            branch: Some(s("b")),
            resume: Some(s("s")),
            notes: vec![s("n")],
            error: Some(s("e")),
        },
        ArchiveFailed {
            id: 7,
            message: s("m"),
        },
        ArchiveWorktreeFailed {
            path: s("/r/w"),
            message: s("m"),
            risk: Some(hive_protocol::ArchiveRisk::Script),
        },
        WorktreeUse {
            path: s("/r/w"),
            bytes: 9,
            partial: true,
            last_use_ms: 8,
            idle: true,
        },
        Turns {
            path: s("/r"),
            turns: vec![PastTurn {
                session: s("s"),
                n: 2,
                title: s("t"),
                prompt: Some(s("p")),
                started_ms: 1,
                late: true,
                files: Some(TurnFiles {
                    paths: vec![s("a.rs")],
                    total: 1,
                }),
            }],
            saves: vec![SavedFiles {
                id: 7,
                made_ms: 7,
                undo: false,
                files: TurnFiles {
                    paths: vec![s("a.rs")],
                    total: 1,
                },
            }],
            error: Some(s("e")),
        },
        RestorePlan {
            path: s("/r"),
            from: RestoreFrom::Turn {
                session: s("s"),
                n: Some(2),
            },
            file: Some(s("a.rs")),
            files: vec![RestoreFile {
                path: s("a.rs"),
                change: RestoreChange::BringBack,
            }],
            kept: vec![KeptFile {
                path: s("b.rs"),
                why: s("w"),
            }],
            token: s("0"),
            error: Some(s("e")),
        },
        Restored {
            path: s("/r"),
            files: 1,
            save: Some(7),
            undone: false,
            error: Some(s("e")),
        },
        SearchResults {
            worktree: s("/r"),
            query: s("q"),
            matches: vec![],
            truncated: false,
            error: None,
        },
        Dirs {
            path: s("/"),
            windows: false,
            linux_path: Some(s("/")),
            parent: None,
            dirs: vec![],
            error: None,
            warning: Some(m()),
            claude: false,
        },
        File {
            worktree: s("/r"),
            path: s("a.rs"),
            content: Some(s("a")),
            base: None,
            version: Some(s("v")),
            binary: false,
            too_large: false,
            error: None,
            media: Some(Media {
                mime: s("image/png"),
                token: s("t"),
                version: s("4-1"),
            }),
            external: false,
            base_version: Some(s("b")),
            since_seen: Some(true),
        },
        FileRange {
            id: 1,
            size: 4,
            mime: s("image/png"),
            version: s("4-1"),
            error: None,
        },
        Table {
            worktree: s("/r"),
            path: s("a.csv"),
            sheets: vec![Sheet {
                name: s(""),
                rows: vec![vec![s("a"), s("b")], vec![s("1")]],
                total: 3,
                partial: false,
            }],
            error: None,
        },
        TableEdited {
            worktree: "/r".into(),
            path: "a.csv".into(),
            content: Some("a\n".into()),
            sheet: Some(Sheet {
                name: String::new(),
                rows: vec![vec!["a".into()]],
                total: 1,
                partial: false,
            }),
            error: None,
        },
        FileSaved {
            worktree: s("/r"),
            path: s("a.rs"),
            version: s("v"),
        },
        SaveFailed {
            worktree: s("/r"),
            path: s("a.rs"),
            error: SaveError::Conflict,
            message: m(),
        },
        FileCreated {
            worktree: s("/r"),
            path: s("b.rs"),
        },
        FileRenamed {
            worktree: s("/r"),
            path: s("b.rs"),
            to: s("c.rs"),
        },
        FolderCreated {
            worktree: s("/r"),
            path: s("d"),
        },
        FileDeleted {
            worktree: s("/r"),
            path: s("c.rs"),
        },
        FileOpFailed {
            worktree: s("/r"),
            message: m(),
        },
        CodeStatus {
            worktree: s("/r"),
            project: s("/r"),
            path: Some(s("src/main.rs")),
            language: Some(s("rust")),
            state: CodeState::Indexing,
            message: Some(s("Rust: indexing…")),
            progress: Some(s("Indexing 40/120")),
            help: Some(CodeHelp::Server {
                plugin: s("rust"),
                size: 14_628_291,
                report: false,
            }),
        },
        CodeLog {
            worktree: s("/r"),
            language: s("rust"),
            text: s("error: no Cargo.toml"),
        },
        CodeDiagnostics {
            worktree: s("/r"),
            path: s("src/main.rs"),
            seq: 3,
            items: vec![CodeDiagnostic {
                from: 4,
                to: 9,
                severity: CodeSeverity::Error,
                message: s("mismatched types"),
                code: Some(s("E0308")),
            }],
            hidden: Some(s("Read with TypeScript 7")),
        },
        CodeServers {
            servers: vec![CodeServerInfo {
                language: s("rust"),
                name: s("Rust"),
                program: s("rust-analyzer"),
                path: Some(s("/usr/bin/rust-analyzer")),
                version: Some(s("rust-analyzer 1.95.0")),
                note: None,
            }],
        },
        CodeLanguages {
            available: vec![CodeLanguage {
                plugin: s("rust"),
                name: s("Rust"),
                size: 14_628_291,
            }],
            projects: vec![CodeProject {
                id: s("/r"),
                name: s("r"),
                refused: false,
                languages: vec![CodeAnswer {
                    language: s("rust"),
                    name: s("Rust"),
                    allowed: None,
                    before: true,
                    limited: false,
                }],
            }],
        },
        HoverInfo {
            id: 7,
            markdown: s("```rust\nfn main()\n```"),
            range: Some(CodeRange { from: 3, to: 7 }),
        },
        Completions {
            id: 10,
            from: 4,
            items: vec![CompletionItem {
                label: s("console"),
                detail: Some(s("var console: Console")),
                edit: CodeChange {
                    from: 4,
                    to: 6,
                    text: s("console"),
                },
                edits: vec![CodeChange {
                    from: 0,
                    to: 0,
                    text: s("import { console } from \"./log\";\n"),
                }],
            }],
            incomplete: false,
        },
        CompletionDoc {
            id: 11,
            markdown: s("```typescript\nvar console: Console\n```"),
            edits: vec![],
        },
        Occurrences {
            id: 8,
            ranges: vec![CodeRange { from: 4, to: 9 }],
            source: CodeSource::Server,
        },
        References {
            id: 9,
            symbol: s("show"),
            files: vec![ReferenceFile {
                path: s("src/a.ts"),
                matches: vec![ReferenceMatch {
                    line: 4,
                    character: 2,
                    length: 4,
                    text: s("  show();"),
                }],
            }],
            source: CodeSource::Text,
            truncated: false,
            error: None,
        },
        Definition {
            id: 10,
            locations: vec![DefinitionLocation {
                path: s("/usr/lib/node_modules/x/index.d.ts"),
                line: 12,
                character: 4,
                external: true,
            }],
        },
        Symbols {
            id: 3,
            items: vec![CodeSymbol {
                name: s("main"),
                kind: SymbolKind::Function,
                at: 40,
                depth: 1,
            }],
            truncated: false,
            error: None,
        },
        EditorTarget {
            worktree: s("/r"),
            path: s("a.rs"),
            reveal: false,
            windows_path: None,
            error: Some(m()),
        },
        Settings {
            settings: hive_protocol::Settings::default(),
            problems: vec![m()],
        },
        SettingsFailed { message: m() },
        Themes {
            themes: vec![theme::ThemeInfo {
                id: s("dusk"),
                name: s("Dusk"),
                appearance: theme::Appearance::Dark,
                builtin: false,
                problems: 1,
                plugin: Some(theme::ThemePlugin {
                    id: s("dusk-pack"),
                    name: s("Dusk Pack"),
                }),
            }],
            problems: vec![m()],
        },
        Theme {
            shown: theme::Shown::System,
            dark: Some(Box::new(theme::ResolvedTheme {
                id: s("dusk"),
                name: s("Dusk"),
                appearance: theme::Appearance::Dark,
                vars: [(s("--bg"), s("#1e2127"))].into(),
                colorblind_vars: [(s("--diff-added"), s("#85beff"))].into(),
                terminal: theme::ThemeTerminal {
                    colors: [(s("background"), s("#1e2127"))].into(),
                    line_height: 1.2,
                    font_family: s("monospace"),
                    font_size: 13.0,
                },
                fallback: false,
                problems: vec![m()],
                hints: vec![m()],
                warnings: vec![theme::ContrastWarning {
                    text: s("colors.text-2"),
                    background: s("colors.selected"),
                    ratio: Some(4.03),
                    needs: 4.5,
                }],
            })),
            light: Some(Box::new(theme::ResolvedTheme {
                id: s("gone"),
                name: s("gone"),
                appearance: theme::Appearance::Light,
                vars: [(s("--bg"), s("#f0f0ee"))].into(),
                colorblind_vars: [].into(),
                terminal: theme::ThemeTerminal {
                    colors: [(s("background"), s("#f0f0ee"))].into(),
                    line_height: 1.2,
                    font_family: s("monospace"),
                    font_size: 13.0,
                },
                fallback: true,
                problems: vec![m()],
                hints: vec![],
                warnings: vec![],
            })),
        },
        Plugins {
            plugins: vec![plugin::PluginInfo {
                id: s("dusk-pack"),
                name: s("Dusk"),
                version: s("1.0.0"),
                description: m(),
                source: Some(plugin::PluginSource::Folder { path: s("/p") }),
                enabled: true,
                usable: true,
                permissions: plugin::Permissions {
                    network: vec![s("api.github.com")],
                    ..Default::default()
                },
                granted: plugin::Permissions::default(),
                contributes: plugin::Contributions {
                    themes: 1,
                    ..Default::default()
                },
                adds: s("1 theme"),
                asks: vec![plugin::PluginAsk {
                    permission: plugin::PluginPermission::Network,
                    text: s("Connect to api.github.com"),
                    granted: plugin::Granted::Nothing,
                }],
                commands: vec![
                    plugin::PluginCommand {
                        id: s("restart"),
                        label: s("Restart"),
                        view: None,
                    },
                    plugin::PluginCommand {
                        id: s("show"),
                        label: s("Show containers"),
                        view: Some(s("containers")),
                    },
                ],
                stopped: Some(m()),
                withdrawn: Some(m()),
                listed: true,
                views: vec![plugin::view::PluginViewInfo {
                    id: s("containers"),
                    label: s("Containers"),
                    icon: s("box"),
                    place: plugin::view::ViewPlace::Panel,
                }],
                status: vec![plugin::view::PluginStatusInfo {
                    id: s("running"),
                    side: plugin::view::StatusSide::Right,
                }],
            }],
        },
        PluginProblems {
            problems: vec![plugin::PluginProblem {
                plugin: s("dusk-pack"),
                message: m(),
            }],
        },
        PluginReview {
            review: plugin::PluginReview {
                review: 1,
                id: s("dusk-pack"),
                name: s("Dusk"),
                version: s("1.1.0"),
                description: m(),
                source: plugin::PluginSource::Git {
                    url: s("https://example.com/dusk"),
                    reference: s("v1.1.0"),
                    commit: s("abc"),
                },
                adds: s("1 theme"),
                asks: vec![s("Run docker")],
                problems: vec![m()],
                update: Some(plugin::PluginChange {
                    version: s("1.0.0"),
                    asks: vec![s("Run docker")],
                    drops: vec![m()],
                    off: vec![m()],
                }),
            },
        },
        PluginUpdates {
            updates: vec![plugin::PluginUpdate {
                id: s("dusk-pack"),
                url: s("https://example.com/dusk"),
                reference: s("v1.1.0"),
            }],
            problems: vec![m()],
        },
        PluginFailed { message: m() },
        PluginLog {
            id: s("dusk-pack"),
            text: m(),
        },
        StoredServers {
            servers: vec![stored_server()],
        },
        StoredServer {
            server: stored_server(),
        },
        PluginList {
            list: plugin::list::PluginList {
                serial: 7,
                made: s("2026-12-30"),
                old: true,
                reading: true,
                problem: stored_server().failed,
                plugins: vec![listed_plugin()],
            },
        },
        ListedPlugin {
            plugin: listed_plugin(),
        },
        PluginWithdrawals {
            serial: 7,
            withdrawals: vec![
                plugin::list::Withdrawal {
                    id: s("zig"),
                    versions: Some(vec![s("1.0.0")]),
                    why: m(),
                },
                plugin::list::Withdrawal {
                    id: s("dusk"),
                    versions: None,
                    why: m(),
                },
            ],
        },
        Layout {
            slots: [(s("statusbar.left"), vec![s("statusbar.version")])].into(),
            changes: vec![
                plugin::LayoutChange {
                    id: s("statusbar.version"),
                    by: s("tidy"),
                    to: Some(s("statusbar.left")),
                    order: 0,
                },
                plugin::LayoutChange {
                    id: s("titlebar.update"),
                    by: String::new(),
                    to: None,
                    order: 0,
                },
            ],
            problems: vec![m()],
        },
        PluginGrammars {
            grammars: vec![plugin::PluginGrammar {
                plugin: s("prisma"),
                file: s("grammars/prisma.json"),
                name: s("Prisma"),
                files: vec![s("*.prisma")],
                comment: plugin::GrammarComment {
                    line: Some(s("//")),
                    block: None,
                },
                states: [(
                    s("start"),
                    vec![plugin::GrammarRule {
                        pattern: s("model"),
                        token: plugin::GrammarToken::Keyword,
                        next: None,
                        push: None,
                        pop: false,
                    }],
                )]
                .into(),
            }],
        },
        PluginCommandFailed {
            plugin: s("dusk-pack"),
            command: s("restart"),
            message: m(),
        },
        PluginView {
            place: plugin::view::ShownView {
                plugin: s("docker"),
                view: s("containers"),
                host: None,
                worktree: Some(s("/w")),
            },
            content: plugin::view::ViewContent::Tree {
                nodes: vec![
                    tree(
                        plugin::view::ViewNode::Section {
                            title: s("Compose"),
                        },
                        vec![tree(
                            plugin::view::ViewNode::List,
                            vec![tree(
                                plugin::view::ViewNode::Row(plugin::view::ViewRow {
                                    label: s("web"),
                                    detail: Some(s("Up 2 hours")),
                                    icon: Some(s("box")),
                                    badge: Some(s("8080")),
                                    state: Some(s("state.idle")),
                                    actions: vec![plugin::view::RowAction {
                                        id: s("restart:web"),
                                        label: s("Restart"),
                                    }],
                                }),
                                Vec::new(),
                            )],
                        )],
                    ),
                    tree(
                        plugin::view::ViewNode::Table {
                            columns: vec![s("Name"), s("State")],
                            rows: vec![vec![s("db"), s("exited")]],
                        },
                        Vec::new(),
                    ),
                    tree(plugin::view::ViewNode::Text { text: m() }, Vec::new()),
                    tree(plugin::view::ViewNode::Markdown { text: m() }, Vec::new()),
                    tree(
                        plugin::view::ViewNode::Button {
                            label: s("Pull"),
                            action: s("pull"),
                            style: plugin::view::ButtonStyle::Primary,
                        },
                        Vec::new(),
                    ),
                    tree(plugin::view::ViewNode::Empty { message: m() }, Vec::new()),
                    tree(
                        plugin::view::ViewNode::Progress {
                            label: s("Pulling"),
                            value: Some(40),
                        },
                        Vec::new(),
                    ),
                ],
            },
        },
        PluginActionFailed {
            plugin: s("docker"),
            view: s("containers"),
            message: m(),
        },
        Sharing {
            sharing: hive_protocol::Sharing {
                on: true,
                group: s("team"),
                spaces: vec![s("work")],
                people: vec![Person {
                    login: s("bob"),
                    display: s("Bob"),
                    git_name: s("Bob B"),
                    git_email: s("bob@example.com"),
                    role: ShareRole::Collaborator,
                }],
            },
            owner: s("alice"),
            groups: vec![s("team")],
            spaces: vec![SpaceChoice {
                id: s("work"),
                name: s("Work"),
            }],
            unavailable: Some(m()),
            error: Some(m()),
        },
        SharingFailed { message: m() },
        Busy { message: m() },
        NotAllowed {
            request: s("save_file"),
        },
        Limit { message: m() },
        Presence {
            people: vec![multiplayer::PresencePerson {
                name: s("bob"),
                display: s("Bob"),
                app: s("a1"),
                color: 3,
                worktree: Some(s("/r")),
                tab: Some(multiplayer::ViewTab::File {
                    path: s("src/a.rs"),
                }),
                line: Some(12),
                focused: true,
                away: false,
                reconnecting: false,
            }],
        },
        Diagnostics {
            settings_file: s("/h/.hive/settings.json"),
            wrapper: s("/h/.hive/bin/claude"),
            claude: None,
            git_error: Some(m()),
        },
        Shared {
            folder: s("/h/.hive/shared"),
            plugin: s("hive-shared"),
            skills: vec![s("review")],
            agents: vec![s("tester")],
            commands: vec![s("about")],
            mcp_servers: vec![s("db")],
            error: Some(m()),
            instructions: vec![AccountInstructions {
                config_dir: s("/h/.claude-work"),
                state: InstructionsState::Without,
                error: Some(m()),
            }],
        },
        UsageHistory {
            days: vec![UsageDay {
                from_ms: 86_400_000,
                tokens: used(),
            }],
            all_accounts: false,
            account: s("Work"),
            accounts: 2,
            projects: vec![UsageProject {
                id: s("/r"),
                name: s("r"),
                tokens: used(),
                models: vec![UsageModel {
                    model: Some(s("claude-opus-5-5")),
                    tokens: used(),
                }],
                worktrees: vec![UsageWorktree {
                    path: s("/r/.claude/worktrees/a"),
                    name: s("a"),
                    removed: true,
                    tokens: used(),
                    models: vec![UsageModel {
                        model: None,
                        tokens: used(),
                    }],
                }],
                others: Some(UsageOthers {
                    count: 1,
                    tokens: used(),
                }),
            }],
            since_ms: 1,
            missing_ms: Some(2),
            counting: Some(UsageCounting { done: 1, total: 2 }),
            error: Some(m()),
        },
        UninstallList {
            keep_data: false,
            accounts: true,
            items: vec![UninstallItem {
                path: s("/h/.hive/accounts/work"),
                kind: UninstallKind::Account,
            }],
            account_folders: vec![s("/h/.hive/accounts/work")],
        },
        Uninstalled {
            failed: vec![UninstallFailure {
                path: s("/Applications/Hive.app"),
                error: m(),
            }],
        },
        Error { message: m() },
    ]
}

/// The fixture is rewritten from `samples`, and the test fails when that changed it: commit the
/// new file, and the app's types with it.
#[test]
fn the_app_messages_fixture_holds_one_sample_of_each_message_the_app_receives() {
    let samples = samples();
    assert!(samples.iter().all(to_app));
    assert!(!to_app(&Control::ListProjects));
    let json = serde_json::to_value(&samples).unwrap();
    let mut types: Vec<&str> = json
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["type"].as_str().unwrap())
        .collect();
    types.sort_unstable();
    types.dedup();
    assert_eq!(types.len(), samples.len(), "one sample per message");
    let mut received: Vec<String> = VARIANTS
        .iter()
        .filter(|(_, to_app)| *to_app)
        .map(|(name, _)| tag(name))
        .collect();
    received.sort_unstable();
    assert_eq!(
        types, received,
        "every message the app receives has a sample"
    );

    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/app-messages.json");
    let before = std::fs::read_to_string(path).unwrap_or_default();
    let now = serde_json::to_string_pretty(&samples).unwrap() + "\n";
    std::fs::write(path, &now).unwrap();
    assert!(
        before == now,
        "{path} was stale and has been rewritten: commit it"
    );
}

/// A variant's `"type"`: its name in snake_case, as `#[serde(rename_all = "snake_case")]` gives it.
fn tag(name: &str) -> String {
    let mut tag = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !tag.is_empty() {
            tag.push('_');
        }
        tag.push(c.to_ascii_lowercase());
    }
    tag
}

/// Each row of `docs/architecture.md`'s message catalog: the message's `"type"` and whether it
/// goes to the app (its direction ends at the app or a client).
fn catalog() -> Vec<(String, bool)> {
    let doc = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/architecture.md"
    ));
    let table = doc
        .split("### Message catalog")
        .nth(1)
        .and_then(|rest| rest.split("\n\n").find(|part| part.starts_with('|')))
        .unwrap_or_default();
    table
        .lines()
        .filter_map(|row| {
            let mut cells = row.split(" | ");
            let message = cells.next()?.strip_prefix("| `")?;
            let tag = message.split([' ', '`']).next()?;
            let direction = cells.next()?;
            Some((
                tag.to_owned(),
                direction.ends_with("app") || direction.ends_with("client"),
            ))
        })
        .collect()
}

/// The catalog lists every `Control` message once, in the direction `to_app` sorts it, and no
/// message that no longer exists.
#[test]
fn the_architecture_catalog_lists_every_message_exactly() {
    let mut catalog = catalog();
    catalog.sort_unstable();
    let mut code: Vec<(String, bool)> = VARIANTS
        .iter()
        .map(|&(name, to_app)| (tag(name), to_app))
        .collect();
    code.sort_unstable();
    let missing: Vec<_> = code.iter().filter(|m| !catalog.contains(m)).collect();
    let stale: Vec<_> = catalog.iter().filter(|m| !code.contains(m)).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "not in the catalog as (type, to the app): {missing:?}; in the catalog, not in the code: {stale:?}"
    );
    assert_eq!(catalog, code, "one row per message");
    assert_eq!(tag("RenameWorktreeFailed"), "rename_worktree_failed");
}

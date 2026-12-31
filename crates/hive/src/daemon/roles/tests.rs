use super::*;

#[cfg(unix)]
use hive_protocol::{
    AccountDir, DiffBase, GhAccount, LineSide, PullAction, PushAt, RestoreFrom, Role, RunAction,
    SessionTarget,
};

/// What a request needs of a teammate (the role table's row it is in).
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::daemon) enum Needs {
    Bye,
    Viewer,
    Collaborator,
    Owner,
}

/// One sample of every request an app sends, with what it needs of a teammate.
#[cfg(unix)]
pub(in crate::daemon) fn requests() -> Vec<(Control, Needs)> {
    use Needs::{Collaborator, Owner, Viewer};
    let w = || "/r".to_owned();
    let p = || "a.txt".to_owned();
    let gh = || GhAccount {
        host: "github.com".into(),
        login: "alice".into(),
    };
    let at = || PushAt {
        remote: "origin".into(),
        merge: "refs/heads/main".into(),
    };
    vec![
        (Control::Bye { end: true }, Needs::Bye),
        (
            Control::Hello {
                protocol: 1,
                version: "1".into(),
                role: Role::App,
                keep_secs: None,
                app_id: None,
            },
            Owner,
        ),
        (
            Control::OpenTerminal {
                cwd: w(),
                cols: 80,
                rows: 24,
                account: None,
            },
            Collaborator,
        ),
        (Control::Resize { cols: 80, rows: 24 }, Collaborator),
        (Control::CloseTerminal, Collaborator),
        (Control::HoldTerminal, Collaborator),
        (Control::Ack { bytes: 1 }, Viewer),
        (Control::AttachTerminal { from: 0 }, Collaborator),
        (
            Control::HandOver {
                to: "carol".into(),
                app: None,
            },
            Collaborator,
        ),
        (Control::TakeBack, Collaborator),
        (Control::AskToDrive, Collaborator),
        (
            Control::WatchTerminal {
                terminal: 3,
                from: 0,
            },
            Viewer,
        ),
        (Control::UnwatchTerminal, Viewer),
        (
            Control::FindPaths {
                query: 1,
                texts: vec!["a.rs:3".into()],
            },
            Viewer,
        ),
        (
            Control::Hook {
                event: "x".into(),
                terminal_id: None,
                payload: serde_json::Value::Null,
                sent_ns: 0,
            },
            Owner,
        ),
        (
            Control::StatuslineUsage {
                claude_dir: "/c".into(),
                usage: None,
                week: None,
                session: None,
            },
            Owner,
        ),
        (Control::ListProjects, Viewer),
        (Control::AddProject { path: w() }, Owner),
        (Control::RemoveProject { id: w() }, Owner),
        (Control::InitGit { id: w() }, Owner),
        (
            Control::CreateProject {
                parent: w(),
                name: "n".into(),
                git: true,
            },
            Owner,
        ),
        (
            Control::CreateDir {
                parent: w(),
                name: "n".into(),
            },
            Owner,
        ),
        (
            Control::CreateSpace {
                name: "n".into(),
                env: Default::default(),
            },
            Owner,
        ),
        (
            Control::UpdateSpace {
                id: "s".into(),
                name: "n".into(),
                env: Default::default(),
            },
            Owner,
        ),
        (Control::DeleteSpace { id: "s".into() }, Owner),
        (
            Control::SilenceSpace {
                id: "s".into(),
                silence: None,
            },
            Owner,
        ),
        (Control::SelectSpace { id: "s".into() }, Viewer),
        (Control::ListClaudeLogins, Owner),
        (
            Control::ListGhAccounts {
                gh_config_dir: None,
            },
            Owner,
        ),
        (
            Control::SwitchGhAccount {
                gh_config_dir: None,
                account: gh(),
            },
            Owner,
        ),
        (
            Control::GetGhIdentity {
                gh_config_dir: None,
                account: gh(),
            },
            Owner,
        ),
        (
            Control::ListPulls {
                project: w(),
                force: true,
            },
            Viewer,
        ),
        (
            Control::OpenPull {
                project: w(),
                number: 1,
            },
            Viewer,
        ),
        (
            Control::QuoteForAgent {
                id: 1,
                quote: hive_protocol::Quote::JobLog {
                    job: "test".into(),
                    workflow: "CI".into(),
                    run: 1,
                    branch: String::new(),
                    event: String::new(),
                    url: String::new(),
                    log: "x".into(),
                },
            },
            Owner,
        ),
        // Only shown, and the owner's all the same: it reads their worktree's files.
        (
            Control::ShowQuote {
                id: 1,
                quote: hive_protocol::Quote::Element {
                    worktree: w(),
                    picked: hive_protocol::element::Picked {
                        page: String::new(),
                        selector: "a".into(),
                        matches: 1,
                        text: String::new(),
                        hint: None,
                    },
                    note: String::new(),
                },
            },
            Owner,
        ),
        (
            Control::ActOnPull {
                project: w(),
                number: 1,
                action: PullAction::Ready,
            },
            Owner,
        ),
        (
            Control::CreatePull {
                worktree: w(),
                title: "t".into(),
                body: String::new(),
                base: "main".into(),
                draft: false,
                push: None,
            },
            Owner,
        ),
        (
            Control::ListRuns {
                project: w(),
                branch: None,
                force: false,
            },
            Viewer,
        ),
        (
            Control::OpenRun {
                project: w(),
                run: 1,
            },
            Viewer,
        ),
        (
            Control::OpenJobLog {
                project: w(),
                job: 1,
            },
            Viewer,
        ),
        (
            Control::ActOnRun {
                project: w(),
                run: 1,
                action: RunAction::Cancel,
                branch: None,
            },
            Owner,
        ),
        (
            Control::ListWorkflows {
                project: w(),
                worktree: w(),
            },
            Owner,
        ),
        (
            Control::RunWorkflow {
                project: w(),
                workflow: "ci".into(),
                branch: "main".into(),
                inputs: Vec::new(),
            },
            Owner,
        ),
        (
            Control::StageFiles {
                worktree: w(),
                paths: vec![p()],
                staged: true,
            },
            Collaborator,
        ),
        (
            Control::Commit {
                worktree: w(),
                message: "m".into(),
            },
            Collaborator,
        ),
        (
            Control::ListHunks {
                worktree: w(),
                path: p(),
            },
            Owner,
        ),
        (
            Control::ApplyHunk {
                worktree: w(),
                path: p(),
                ask: hive_protocol::HunkAsk {
                    action: hive_protocol::HunkAction::Stage,
                    id: 0,
                    version: None,
                    index: String::new(),
                },
            },
            Owner,
        ),
        (Control::GetPushTarget { worktree: w() }, Owner),
        (
            Control::Push {
                worktree: w(),
                branch: "main".into(),
                at: at(),
            },
            Owner,
        ),
        (Control::ListBranches { project: w() }, Viewer),
        (
            Control::ValidateWorktreeName {
                project: w(),
                name: "n".into(),
            },
            Collaborator,
        ),
        (
            Control::CreateWorktree {
                project: w(),
                name: "n".into(),
                base: None,
            },
            Collaborator,
        ),
        (
            Control::CreateIssueWorktree {
                project: w(),
                number: 1,
                base: None,
            },
            Collaborator,
        ),
        (
            Control::RemoveWorktree {
                path: w(),
                force: false,
            },
            Collaborator,
        ),
        (
            Control::RenameWorktree {
                path: w(),
                name: "n".into(),
            },
            Collaborator,
        ),
        (Control::CreateReview { path: w() }, Collaborator),
        (Control::PlanBringBack { path: w() }, Collaborator),
        (
            Control::BringBack {
                path: w(),
                into: "main".into(),
                base: "a".into(),
                tip: "b".into(),
            },
            Collaborator,
        ),
        (
            Control::DiscardReview {
                path: w(),
                force: false,
            },
            Collaborator,
        ),
        (
            Control::WatchWorktree {
                path: w(),
                base: DiffBase::Head,
            },
            Viewer,
        ),
        (Control::UnwatchWorktree, Viewer),
        (
            Control::ExpandIgnored {
                path: w(),
                folders: vec!["target".into()],
            },
            Viewer,
        ),
        (
            Control::View {
                terminal: None,
                focused: true,
                visible: true,
                worktree: Some(w()),
                tab: None,
                line: None,
                following: None,
            },
            Viewer,
        ),
        (
            Control::ListChanges {
                path: w(),
                base: DiffBase::Head,
            },
            Viewer,
        ),
        (Control::ListCommits { path: w() }, Viewer),
        (
            Control::MarkSeen {
                path: w(),
                base: DiffBase::Head,
                files: vec![p()],
                seen: true,
                shown: None,
            },
            Viewer,
        ),
        (Control::ListComments { path: w() }, Viewer),
        (
            Control::AddComment {
                path: w(),
                file: p(),
                from: 1,
                to: 1,
                body: "b".into(),
            },
            Viewer,
        ),
        (
            Control::ResolveComment {
                path: w(),
                id: 1,
                resolved: true,
            },
            Viewer,
        ),
        (Control::DeleteComment { path: w(), id: 1 }, Viewer),
        (Control::ReadMention { id: "1".into() }, Viewer),
        (Control::AlertFor { every: true }, Viewer),
        (
            Control::MarkAgent {
                id: "s".into(),
                mark: hive_protocol::AgentMark::Keep,
            },
            Viewer,
        ),
        (
            Control::EditComment {
                path: w(),
                id: 1,
                body: "b".into(),
            },
            Viewer,
        ),
        (Control::ListScripts { path: w() }, Collaborator),
        (Control::ListSessions, Viewer),
        (
            Control::LocateSession {
                id: "s".into(),
                target: SessionTarget::Log,
            },
            Owner,
        ),
        (Control::DeleteSession { id: "s".into() }, Owner),
        (
            Control::MoveSession {
                id: "s".into(),
                config_dir: None,
            },
            Owner,
        ),
        (
            Control::ResumeSession {
                id: "s".into(),
                fork: false,
                account: None,
                typed: true,
                cols: 80,
                rows: 24,
            },
            Owner,
        ),
        (
            Control::WhoWrote {
                worktree: w(),
                path: p(),
                line: 1,
                side: LineSide::Worktree,
                base: DiffBase::Head,
            },
            Viewer,
        ),
        (
            Control::GetMoved {
                worktree: w(),
                path: p(),
                base: DiffBase::Head,
            },
            Owner,
        ),
        (Control::ListSessionFiles { id: "s".into() }, Viewer),
        (Control::GetResumeCard { id: "s".into() }, Owner),
        // The turns' prompts, and restores (37.13): nobody else's.
        (Control::ListTurns { path: w() }, Owner),
        (
            Control::PlanRestore {
                path: w(),
                from: RestoreFrom::Save { id: 1 },
                file: None,
            },
            Owner,
        ),
        (
            Control::Restore {
                path: w(),
                from: RestoreFrom::Save { id: 1 },
                file: None,
                token: "t".into(),
            },
            Owner,
        ),
        (Control::UndoRestore { path: w(), save: 1 }, Owner),
        // The owner's archived worktrees, and what removes one with its changes (38.13).
        (Control::PlanArchive { path: w() }, Owner),
        (
            Control::ArchiveWorktree {
                path: w(),
                token: "t".into(),
                accepted: Vec::new(),
            },
            Owner,
        ),
        (Control::ListArchives, Owner),
        (Control::PlanArchiveRestore { id: 1 }, Owner),
        (
            Control::RestoreArchive {
                id: 1,
                path: w(),
                branch: None,
            },
            Owner,
        ),
        (Control::DeleteArchive { id: 1 }, Owner),
        (
            Control::MeasureWorktrees {
                project: "/r".into(),
            },
            Owner,
        ),
        (Control::StopMeasuring, Owner),
        (
            Control::GetUsageHistory {
                days: vec![0, 1],
                all_accounts: true,
            },
            Owner,
        ),
        (Control::WatchResources, Owner),
        (Control::UnwatchResources, Owner),
        (Control::EndProcess { pid: 7, started: 8 }, Owner),
        (
            Control::WatchTimeline {
                id: "s".into(),
                turn: None,
            },
            Owner,
        ),
        (Control::UnwatchTimeline, Owner),
        (
            Control::SetNote {
                target: hive_protocol::NoteTarget::Worktree { path: w() },
                text: "n".into(),
            },
            Owner,
        ),
        (
            Control::SearchFiles {
                worktree: w(),
                query: "q".into(),
            },
            Viewer,
        ),
        (
            Control::ListDirs {
                path: "/".into(),
                windows: false,
                hidden: false,
            },
            Owner,
        ),
        (
            Control::OpenFile {
                worktree: w(),
                path: p(),
                base: DiffBase::Head,
                since_seen: false,
            },
            Viewer,
        ),
        (
            Control::ReadFile {
                id: 1,
                token: "t".into(),
                path: p(),
                offset: 0,
                len: 1,
            },
            Viewer,
        ),
        (
            Control::OpenTable {
                worktree: w(),
                path: p(),
            },
            Viewer,
        ),
        (
            Control::EditTable {
                worktree: w(),
                path: p(),
                content: String::new(),
                edit: None,
            },
            Collaborator,
        ),
        (
            Control::SaveFile {
                worktree: w(),
                path: p(),
                content: String::new(),
                version: None,
            },
            Collaborator,
        ),
        (
            Control::CreateFile {
                worktree: w(),
                folder: String::new(),
                name: "n".into(),
            },
            Collaborator,
        ),
        (
            Control::RenameFile {
                worktree: w(),
                path: p(),
                name: "n".into(),
            },
            Collaborator,
        ),
        (
            Control::MoveFile {
                worktree: w(),
                path: p(),
                folder: "src".into(),
            },
            Collaborator,
        ),
        (
            Control::CreateFolder {
                worktree: w(),
                folder: String::new(),
                name: "n".into(),
            },
            Collaborator,
        ),
        (
            Control::DeleteFile {
                worktree: w(),
                path: p(),
            },
            Collaborator,
        ),
        (
            Control::OpenInEditor {
                worktree: w(),
                path: p(),
                reveal: false,
            },
            Owner,
        ),
        (Control::GetSettings, Owner),
        (Control::Resync, Viewer),
        (
            Control::SetSettings {
                settings: Default::default(),
            },
            Owner,
        ),
        (Control::CreateAccount { name: "n".into() }, Owner),
        (
            Control::RemoveAccount {
                config_dir: "/c".into(),
                delete_folder: false,
            },
            Owner,
        ),
        (Control::GetSharing, Owner),
        (
            Control::SetSharing {
                sharing: Default::default(),
            },
            Owner,
        ),
        (Control::OpenSettingsFile, Owner),
        (Control::GetDiagnostics, Owner),
        (Control::GetShared, Owner),
        (Control::OpenShared, Owner),
        (
            Control::ImportInstructions {
                config_dir: "/h/.claude-work".into(),
            },
            Owner,
        ),
        (Control::ListThemes, Owner),
        (
            Control::CreateTheme {
                id: "dusk".into(),
                name: "Dusk".into(),
                extends: "one-dark".into(),
            },
            Owner,
        ),
        (Control::OpenTheme { id: "dusk".into() }, Owner),
        (Control::OpenThemesFolder, Owner),
        (
            Control::PluginInstall {
                from: hive_protocol::plugin::PluginFrom::Folder { path: w() },
            },
            Owner,
        ),
        (Control::PluginDev { folder: w() }, Owner),
        (Control::EditPrompt { path: w() }, Owner),
        (
            Control::SetPrompt {
                prompt: "1".into(),
                content: "x".into(),
            },
            Owner,
        ),
        (
            Control::ClosePrompt {
                prompt: "1".into(),
                content: None,
            },
            Owner,
        ),
        (Control::PluginConfirm { review: 1 }, Owner),
        (Control::PluginCancel { review: 1 }, Owner),
        (Control::PluginRemove { id: "dusk".into() }, Owner),
        (
            Control::PluginEnable {
                id: "dusk".into(),
                enabled: false,
            },
            Owner,
        ),
        (
            Control::RunPluginCommand {
                plugin: "docker".into(),
                command: "restart".into(),
                host: None,
                worktree: Some("/r".into()),
            },
            Owner,
        ),
        (Control::ShowPluginViews { shown: Vec::new() }, Owner),
        (
            Control::PluginAction {
                plugin: "docker".into(),
                view: "list".into(),
                action: "stop".into(),
                host: None,
                worktree: Some("/r".into()),
            },
            Owner,
        ),
        (
            Control::PluginGrant {
                id: "dusk".into(),
                permission: hive_protocol::plugin::PluginPermission::Files,
                granted: true,
            },
            Owner,
        ),
        (Control::PluginCheckUpdates, Owner),
        (Control::GetPluginLog { id: "dusk".into() }, Owner),
        (Control::ListStoredServers, Owner),
        (
            Control::ReadPluginList {
                why: hive_protocol::plugin::list::ListRead::Again,
            },
            Owner,
        ),
        (
            Control::InstallListed {
                id: "zig".into(),
                shown: "1f".into(),
            },
            Owner,
        ),
        (Control::CancelListed { id: "zig".into() }, Owner),
        (
            Control::PluginWithdrawals {
                serial: 1,
                withdrawals: Vec::new(),
            },
            Owner,
        ),
        (
            Control::InstallServer {
                plugin: "rust".into(),
            },
            Owner,
        ),
        (
            Control::CancelServer {
                plugin: "rust".into(),
            },
            Owner,
        ),
        (
            Control::RemoveServer {
                plugin: "rust".into(),
            },
            Owner,
        ),
        (
            Control::ListUninstall {
                keep_data: true,
                accounts: false,
                app: None,
            },
            Owner,
        ),
        (
            Control::Uninstall {
                keep_data: true,
                accounts: false,
                app: None,
            },
            Owner,
        ),
        (Control::ListAgents, Owner),
        // Code intelligence runs the project's build tools on the owner's trust (30.2a).
        (
            Control::CodeOpen {
                worktree: "/r".into(),
                path: "a.rs".into(),
                text: String::new(),
            },
            Owner,
        ),
        (
            Control::CodeEdit {
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 1,
                changes: vec![],
            },
            Owner,
        ),
        (
            Control::CodeClose {
                worktree: "/r".into(),
                path: "a.rs".into(),
            },
            Owner,
        ),
        (
            Control::RestartCodeServer {
                worktree: "/r".into(),
                language: "rust".into(),
            },
            Owner,
        ),
        (
            Control::TrustProject {
                project: "/r".into(),
                language: Some("rust".into()),
                allowed: true,
            },
            Owner,
        ),
        (
            Control::ShowCodeErrors {
                worktree: "/r".into(),
                language: "typescript".into(),
            },
            Owner,
        ),
        (
            Control::DismissCodeOffer {
                language: "rust".into(),
            },
            Owner,
        ),
        (Control::ListCodeLanguages, Owner),
        (
            Control::GetCodeLog {
                worktree: "/r".into(),
                language: "rust".into(),
            },
            Owner,
        ),
        (Control::ListCodeServers, Owner),
        (
            Control::Outline {
                id: 1,
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 0,
            },
            Owner,
        ),
        (
            Control::Hover {
                id: 1,
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 0,
                at: 0,
            },
            Owner,
        ),
        (
            Control::Complete {
                id: 1,
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 0,
                at: 0,
                explicit: true,
            },
            Owner,
        ),
        (
            Control::ResolveCompletion {
                id: 2,
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 0,
                completion: 1,
                index: 0,
            },
            Owner,
        ),
        (
            Control::FindOccurrences {
                id: 1,
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 0,
                at: 0,
            },
            Owner,
        ),
        (Control::CancelQuery { id: 1 }, Owner),
        (
            Control::FindReferences {
                id: 1,
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 0,
                at: 0,
                symbol: "a".into(),
            },
            Owner,
        ),
        (
            Control::FindDefinition {
                id: 1,
                worktree: "/r".into(),
                path: "a.rs".into(),
                seq: 0,
                at: 0,
            },
            Owner,
        ),
    ]
}

/// The messages only the service sends, by name: an app sending one is unexpected.
#[cfg(unix)]
const SERVICE_MESSAGES: &[&str] = &[
    "CodeStatus",
    "CodeLog",
    "CodeServers",
    "CodeLanguages",
    "Occurrences",
    "CodeDiagnostics",
    "HoverInfo",
    "Completions",
    "CompletionDoc",
    "References",
    "Definition",
    "Symbols",
    "AgentListed",
    "AgentsListed",
    "Welcome",
    "VersionMismatch",
    "TerminalOpened",
    "TerminalExited",
    "TerminalHeld",
    "TerminalsKept",
    "TerminalReset",
    "Driving",
    "DriveAsked",
    "TerminalPaths",
    "Terminals",
    "Badge",
    "UnhookedAgent",
    "TerminalProgress",
    "CommandFinished",
    "TerminalNotification",
    "AgentDetected",
    "AgentState",
    "BackgroundFinished",
    "RuleAlert",
    "SubagentWorktrees",
    "AgentTitle",
    "AgentUsage",
    "AgentCache",
    "SessionUsage",
    "UsageAlert",
    "AgentRemoved",
    "Projects",
    "ProjectAdded",
    "AddProjectFailed",
    "ProjectCreated",
    "DirCreated",
    "CreateDirFailed",
    "ProjectRemoved",
    "RemoveProjectFailed",
    "Spaces",
    "Silences",
    "SpaceFailed",
    "ClaudeLogins",
    "GhAccounts",
    "GhIdentity",
    "GhIdentityFailed",
    "Notice",
    "Pulls",
    "Pull",
    "PullThreads",
    "Quoted",
    "QuoteShown",
    "PullDone",
    "PullFailed",
    "PullEnded",
    "Runs",
    "Run",
    "JobLog",
    "RunDone",
    "RunFailed",
    "Workflows",
    "WorkflowStarted",
    "WorkflowFailed",
    "PushTarget",
    "GitDone",
    "GitFailed",
    "FileHunks",
    "Branches",
    "WorktreeNameValidated",
    "WorktreeCreated",
    "CreateWorktreeFailed",
    "WorktreeRemoved",
    "RemoveWorktreeFailed",
    "WorktreeRenamed",
    "RenameWorktreeFailed",
    "BringBackPlan",
    "BroughtBack",
    "BringBackFailed",
    "WorktreeStatus",
    "Conflicts",
    "Files",
    "Changes",
    "Comments",
    "Mentions",
    "Commits",
    "Scripts",
    "Sessions",
    "RestoreSessions",
    "SessionLocated",
    "SessionDeleted",
    "DeleteSessionFailed",
    "SessionMoved",
    "MoveSessionFailed",
    "ResumeSessionFailed",
    "LineAuthor",
    "SessionFiles",
    "ResumeCard",
    "Turns",
    "RestorePlan",
    "Restored",
    "ArchivePlan",
    "Archives",
    "ArchiveRestorePlan",
    "ArchiveFailed",
    "ArchiveWorktreeFailed",
    "WorktreeUse",
    "Moved",
    "UsageHistory",
    "Timeline",
    "Resources",
    "ProcessEnded",
    "Notes",
    "NoteFailed",
    "PromptShown",
    "PromptOpened",
    "PromptClosed",
    "PromptEnded",
    "PromptFailed",
    "SearchResults",
    "Dirs",
    "File",
    "FileRange",
    "Table",
    "TableEdited",
    "FileSaved",
    "SaveFailed",
    "FileCreated",
    "FileRenamed",
    "FolderCreated",
    "FileDeleted",
    "FileOpFailed",
    "EditorTarget",
    "Settings",
    "SettingsFailed",
    "Themes",
    "Theme",
    "Plugins",
    "PluginProblems",
    "PluginReview",
    "PluginUpdates",
    "PluginFailed",
    "PluginLog",
    "StoredServers",
    "StoredServer",
    "PluginList",
    "ListedPlugin",
    "Layout",
    "PluginGrammars",
    "PluginCommandFailed",
    "PluginView",
    "PluginActionFailed",
    "Sharing",
    "SharingFailed",
    "Busy",
    "NotAllowed",
    "Limit",
    "Presence",
    "Diagnostics",
    "Shared",
    "UninstallList",
    "Uninstalled",
    "Error",
];

/// A variant's name as the code names it, from its protocol `type` (`save_file`: `SaveFile`).
#[cfg(unix)]
fn camel(tag: &str) -> String {
    let words = tag.split('_').map(|word| {
        let mut chars = word.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_ascii_uppercase().to_string() + chars.as_str()
        })
    });
    words.collect()
}

#[cfg(unix)]
#[test]
fn every_service_message_is_unexpected_from_an_app() {
    // The protocol's sample of every message the app receives (9.25), each ruled here.
    let mut samples: Vec<Control> = serde_json::from_str(include_str!(
        "../../../../hive-protocol/tests/app-messages.json"
    ))
    .unwrap();
    // The one that goes both ways (39.12f): from the owner's app to a remote service, its row is
    // among the requests.
    samples.retain(|message| !matches!(message, Control::PluginWithdrawals { .. }));
    // And what only the hook socket's CLI receives: `hive agents`' answer, and `hive edit`'s.
    let agent = serde_json::json!({
        "type": "agent_listed",
        "agent": {"id": "s", "terminal": 2, "project": null, "worktree": null, "cwd": null,
                  "title": null, "state": "idle", "pending": false, "since_ms": 0,
                  "activity": null, "subagents": [], "usage": null}
    });
    samples.extend([
        serde_json::from_value(agent).unwrap(),
        Control::AgentsListed,
        Control::PromptShown,
    ]);
    let mut names = Vec::new();
    for message in &samples {
        assert_eq!(rule(message), Rule::Unexpected, "{message:?}");
        names.push(camel(&name(message)));
    }
    names.sort();
    let mut listed: Vec<String> = SERVICE_MESSAGES.iter().map(|n| (*n).to_owned()).collect();
    listed.sort();
    assert_eq!(names, listed);
}

#[cfg(unix)]
#[test]
fn every_variant_is_a_request_with_its_row_or_a_service_message() {
    // A new variant fails here until it has its sample and its row (or is the service's).
    let mut named: Vec<String> = requests()
        .iter()
        .map(|(request, _)| camel(&name(request)))
        .chain(SERVICE_MESSAGES.iter().map(|name| (*name).to_owned()))
        .collect();
    let count = named.len();
    named.sort();
    named.dedup();
    assert_eq!(named.len(), count, "a variant listed twice");
    let mut every: Vec<String> = AUDIENCES.iter().map(|(n, _)| (*n).to_owned()).collect();
    every.sort();
    every.dedup();
    assert_eq!(named, every);
    assert_eq!(every.len(), AUDIENCES.len(), "an audience listed twice");
}

#[cfg(unix)]
#[test]
fn every_request_is_in_its_row_of_the_role_table() {
    for (request, needs) in requests() {
        let got = match rule(&request) {
            Rule::Bye => Needs::Bye,
            Rule::Serve(ShareRole::Viewer, _) => Needs::Viewer,
            Rule::Serve(ShareRole::Collaborator, _) => Needs::Collaborator,
            Rule::NotAllowed => Needs::Owner,
            Rule::Unexpected => panic!("{request:?} is an app's request"),
        };
        assert_eq!(got, needs, "{request:?}");
    }
    // An account chosen by its folder is the owner's to choose (§3): the space's is a
    // teammate's.
    let account = Control::OpenTerminal {
        cwd: "/r".into(),
        cols: 80,
        rows: 24,
        account: Some(AccountDir { config_dir: None }),
    };
    assert_eq!(rule(&account), Rule::NotAllowed);
    // A message only the service sends is unexpected from an app.
    let error = Control::Error {
        message: "x".into(),
    };
    assert_eq!(rule(&error), Rule::Unexpected);
}

#[cfg(unix)]
#[test]
fn every_place_a_request_names_is_checked() {
    let places = |request: &Control| match rule(request) {
        Rule::Serve(_, places) => places,
        other => panic!("{other:?}"),
    };
    let folder = |path: &str| Place::Folder(path.into());
    let within = |path: &str| Place::In("/r".into(), path.into());
    // Every request served with a worktree, a file, a project or a space names it.
    for (request, needs) in requests() {
        if !matches!(needs, Needs::Viewer | Needs::Collaborator) {
            continue;
        }
        let json = serde_json::to_value(&request).unwrap();
        let fields = ["path", "worktree", "project", "cwd", "token", "id"];
        // A session's id is no place: its files are filtered on the way out (D29.9).
        // An agent's, marked, neither: it is one the session is sent, or an error (36.9).
        let session = matches!(
            request,
            Control::ListSessionFiles { .. } | Control::MarkAgent { .. }
        );
        // A terminal watched by its id is a place; a mention's id is its person's own, the
        // person from the session (29.17).
        let watched = matches!(request, Control::WatchTerminal { .. });
        let mention = matches!(request, Control::ReadMention { .. });
        // Nor is a `view`'s worktree: presence names it only when a shared space holds it
        // (29.15).
        let view = matches!(request, Control::View { .. });
        let unnamed = session || mention || view;
        let named = fields.iter().any(|field| json.get(field).is_some());
        let names = watched || (!unnamed && named);
        assert_eq!(!places(&request).is_empty(), names, "{request:?}");
    }
    let file = Control::SaveFile {
        worktree: "/r".into(),
        path: "a/b.txt".into(),
        content: String::new(),
        version: None,
    };
    assert_eq!(places(&file), [folder("/r"), within("a/b.txt")]);
    let stage = Control::StageFiles {
        worktree: "/r".into(),
        paths: vec!["a".into(), "b".into()],
        staged: true,
    };
    assert_eq!(places(&stage), [folder("/r"), within("a"), within("b")]);
    let expand = Control::ExpandIgnored {
        path: "/r".into(),
        folders: vec!["t".into()],
    };
    assert_eq!(places(&expand), [folder("/r"), within("t")]);
    let create = Control::CreateFile {
        worktree: "/r".into(),
        folder: "src".into(),
        name: "n".into(),
    };
    let named = [folder("/r"), within("src"), Place::Name("n".into())];
    assert_eq!(places(&create), named);
    let folder_made = Control::CreateFolder {
        worktree: "/r".into(),
        folder: "src".into(),
        name: "n".into(),
    };
    assert_eq!(places(&folder_made), named);
    let rename = Control::RenameFile {
        worktree: "/r".into(),
        path: "a".into(),
        name: "n".into(),
    };
    let renamed = [folder("/r"), within("a"), Place::Name("n".into())];
    assert_eq!(places(&rename), renamed);
    let moved = Control::MoveFile {
        worktree: "/r".into(),
        path: "a".into(),
        folder: "src".into(),
    };
    assert_eq!(places(&moved), [folder("/r"), within("a"), within("src")]);
    let read = Control::ReadFile {
        id: 1,
        token: "t".into(),
        path: "a".into(),
        offset: 0,
        len: 1,
    };
    assert_eq!(places(&read), [Place::Token("t".into(), "a".into())]);
    let watch = Control::WatchTerminal {
        terminal: 3,
        from: 0,
    };
    assert_eq!(places(&watch), [Place::Terminal(3)]);
    let select = Control::SelectSpace { id: "s".into() };
    assert_eq!(places(&select), [Place::Space("s".into())]);
    let pulls = Control::ListPulls {
        project: "/r".into(),
        force: false,
    };
    assert_eq!(places(&pulls), [Place::Project("/r".into())]);
    let open = Control::OpenTerminal {
        cwd: "/r/src".into(),
        cols: 80,
        rows: 24,
        account: None,
    };
    assert_eq!(places(&open), [folder("/r/src")]);
    let comment = Control::AddComment {
        path: "/r".into(),
        file: "a".into(),
        from: 1,
        to: 1,
        body: "b".into(),
    };
    assert_eq!(places(&comment), [folder("/r"), within("a")]);
}

#[test]
fn a_teammate_is_sent_only_what_its_audience_lets_it_see() {
    let shown = |audience: Audience| -> Vec<&str> {
        let named = AUDIENCES.iter().filter(|(_, a)| *a == audience);
        named.map(|(name, _)| *name).collect()
    };
    assert_eq!(
        shown(Audience::Pass),
        [
            "Welcome",
            "VersionMismatch",
            "Busy",
            "NotAllowed",
            "Limit",
            "Error",
            "FileRange",
            "SpaceFailed",
            "Mentions",
            "Presence"
        ]
    );
    // Never the owner's alone: settings, accounts, `gh`, usage, diagnostics, the shared
    // folder, Uninstall, the answers to the owner's own requests.
    for never in [
        "Settings",
        "Sharing",
        "ClaudeLogins",
        "GhAccounts",
        "GhIdentity",
        "SessionUsage",
        "UsageAlert",
        "UsageHistory",
        "RuleAlert",
        "Diagnostics",
        "Shared",
        "UninstallList",
        "PushTarget",
        "Workflows",
        "Dirs",
        "EditorTarget",
        "RestoreSessions",
        "TerminalsKept",
        "SubagentWorktrees",
        "Conflicts",
        "Notice",
    ] {
        assert!(shown(Audience::Never).contains(&never), "{never}");
    }
    assert_eq!(audience(&Control::Resync), Audience::Never);
    let settings = Control::Settings {
        settings: Default::default(),
        problems: Vec::new(),
    };
    assert_eq!(audience(&settings), Audience::Never);
}

#[cfg(unix)]
#[test]
fn a_message_is_named_as_the_protocol_names_it() {
    let save = Control::DeleteFile {
        worktree: "/r".into(),
        path: "a".into(),
    };
    assert_eq!(name(&save), "delete_file");
    assert_eq!(name(&Control::ListProjects), "list_projects");
    assert_eq!(camel("delete_file"), "DeleteFile");
}

#[cfg(unix)]
#[test]
fn a_request_naming_more_places_than_any_needs_is_refused_before_they_are_resolved() {
    let names = |n: usize| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
    let stage = |n| Control::StageFiles {
        worktree: "/r".into(),
        paths: names(n),
        staged: true,
    };
    let expand = |n| Control::ExpandIgnored {
        path: "/r".into(),
        folders: names(n),
    };
    for request in [stage(PLACES), expand(PLACES)] {
        assert!(matches!(rule(&request), Rule::Serve(..)), "{request:?}");
    }
    assert_eq!(rule(&stage(PLACES + 1)), Rule::NotAllowed);
    assert_eq!(rule(&expand(PLACES + 1)), Rule::NotAllowed);
}

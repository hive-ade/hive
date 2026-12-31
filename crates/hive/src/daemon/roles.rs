//! What a teammate's session may ask for and what it is sent (29.13a and 29.13b,
//! `docs/spike/multiplayer.md` §3's role table and §4's three kinds of message).
//!
//! Both tables name every `Control` variant, with no wildcard: a new message does not compile
//! until it is sorted here, so nothing reaches a teammate, or is done for one, unclassified.
//! [`rule`] is checked before any work: what every role may do (see the shared spaces), what a
//! Collaborator may also do (run code, change files and worktrees, commit), and the rest, the
//! owner's alone (settings, accounts, `gh`, usage, diagnostics, the shared folder, Uninstall,
//! projects and spaces; push, pull requests, runs and workflows, D29.4; deleting and moving
//! sessions, D29.9), answered `not_allowed`. Every place a request names (a worktree, a file, a
//! project, a space) must be in a shared space ([`Place`]). [`audience`] says how a teammate's
//! session gets each message the service sends: filtered to what it may see.

use hive_protocol::Control;
#[cfg(unix)]
use hive_protocol::ShareRole;

/// What a teammate's request gets.
#[cfg(unix)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Rule {
    /// `bye`: the end of their own session only (a guest's `end` is ignored, spike §4).
    Bye,
    /// Done for a teammate of at least this role (a Viewer: anyone), when every place is in a
    /// shared space; else refused before any work, as `NotAllowed` is.
    Serve(ShareRole, Vec<Place>),
    /// The owner's alone: refused before any work, `not_allowed {request}`.
    NotAllowed,
    /// Not a request an app makes (a service → app message): refused as unexpected.
    Unexpected,
}

/// A place a teammate's request names, each one checked to be in a shared space before the
/// request is done (spike §8, service side 2).
#[cfg(unix)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    /// A folder: a worktree, or one in it (a terminal's `cwd`). Resolved (`..` and links
    /// followed), the worktree holding it most deeply (`projects::place`) must be of a project
    /// of a shared space.
    Folder(String),
    /// A file or folder by its path in the worktree (the first): relative, with no `..` and no
    /// `.git` in any case; the deepest of its folders that exists is checked as a
    /// [`Place::Folder`] (a link out of the worktree, or into another project's, is refused),
    /// and, resolved, must not be in the `.git` of the worktree holding it (a link there,
    /// R32.5.3).
    In(String, String),
    /// A file's new name: one name, no folder.
    Name(String),
    /// A project, by its id.
    Project(String),
    /// A space, by its id.
    Space(String),
    /// `read_file`'s worktree, by its token (24.2), and the file in it, as [`Place::In`].
    Token(String, String),
    /// A terminal by its id (29.14a): one open, its `cwd` a [`Place::Folder`].
    Terminal(u32),
}

/// The most places one request of a teammate's names (a `stage_files`' paths, an
/// `expand_ignored`'s folders), as many as `stage_files` takes at all.
#[cfg(unix)]
pub(super) const PLACES: usize = 10_000;

/// What every role may do: see.
#[cfg(unix)]
fn see(places: Vec<Place>) -> Rule {
    Rule::Serve(ShareRole::Viewer, places)
}

/// What a Collaborator may also do: run code, change files and worktrees, commit.
#[cfg(unix)]
fn change(places: Vec<Place>) -> Rule {
    Rule::Serve(ShareRole::Collaborator, places)
}

/// What a teammate's `request` gets (§3's role table, D29.4, D29.9).
#[cfg(unix)]
pub(super) fn rule(request: &Control) -> Rule {
    use Place::{Name, Project, Space, Token};
    let folder = |path: &String| Place::Folder(path.clone());
    let within = |worktree: &String, path: &String| Place::In(worktree.clone(), path.clone());
    let file = |worktree: &String, path: &String| vec![folder(worktree), within(worktree, path)];
    match request {
        Control::Bye { .. } => Rule::Bye,
        // More places than a request needs: refused before any is resolved.
        Control::ExpandIgnored { folders: many, .. } | Control::StageFiles { paths: many, .. }
            if many.len() > PLACES =>
        {
            Rule::NotAllowed
        }
        // See the shared spaces: the tree, states, files, diffs, sessions, pull requests and
        // runs; comments (§3's first two rows).
        Control::ListProjects
        | Control::UnwatchWorktree
        | Control::View { .. }
        | Control::ListSessions
        | Control::ListSessionFiles { .. }
        | Control::Resync
        // Its own mentions (29.17): the person comes from the session.
        | Control::ReadMention { .. }
        // What its own app is alerted for (29.16).
        | Control::AlertFor { .. }
        // Its own person's reminders (36.9), of an agent it is sent (`State::mark_agent`).
        | Control::MarkAgent { .. } => see(Vec::new()),
        Control::SelectSpace { id } => see(vec![Space(id.clone())]),
        // Watch a terminal of a shared space, read-only (29.14a).
        Control::WatchTerminal { terminal, .. } => see(vec![Place::Terminal(*terminal)]),
        // A watcher's acknowledgements make room in its own window (a driver's pace its PTY).
        Control::UnwatchTerminal | Control::Ack { .. } => see(Vec::new()),
        // The files a line of a terminal of theirs, or one they watch, names (36.19): each one
        // answered is checked as `open_file`'s place is (`State::find_paths`).
        Control::FindPaths { .. } => see(Vec::new()),
        Control::WatchWorktree { path, .. }
        | Control::ListChanges { path, .. }
        | Control::ListCommits { path }
        | Control::ListComments { path }
        | Control::ResolveComment { path, .. }
        | Control::MarkSeen { path, .. }
        | Control::DeleteComment { path, .. }
        | Control::EditComment { path, .. } => see(vec![folder(path)]),
        Control::SearchFiles { worktree, .. } => see(vec![folder(worktree)]),
        Control::ExpandIgnored { path, folders } => {
            let inside = folders.iter().map(|f| within(path, f));
            see(std::iter::once(folder(path)).chain(inside).collect())
        }
        Control::AddComment {
            path, file: name, ..
        } => see(file(path, name)),
        Control::WhoWrote { worktree, path, .. }
        | Control::OpenFile { worktree, path, .. }
        | Control::OpenTable { worktree, path } => see(file(worktree, path)),
        Control::ReadFile { token, path, .. } => see(vec![Token(token.clone(), path.clone())]),
        Control::ListBranches { project }
        | Control::ListPulls { project, .. }
        | Control::OpenPull { project, .. }
        | Control::ListRuns { project, .. }
        | Control::OpenRun { project, .. }
        | Control::OpenJobLog { project, .. } => see(vec![Project(project.clone())]),
        // Open terminals and chats (as the owner, on the space's account: one chosen by its
        // folder is the owner's to choose, §3), type in and close their own.
        Control::OpenTerminal {
            cwd, account: None, ..
        } => change(vec![folder(cwd)]),
        // Hand over, take back and ask to drive (29.14b): a Viewer never drives; the service
        // checks who drives, opened or watches the terminal.
        Control::Resize { .. }
        | Control::CloseTerminal
        | Control::HoldTerminal
        | Control::AttachTerminal { .. }
        | Control::HandOver { .. }
        | Control::TakeBack
        | Control::AskToDrive => change(Vec::new()),
        // Save, create, rename, move and delete files; create, rename and remove worktrees;
        // commit.
        Control::ValidateWorktreeName { project, .. }
        | Control::CreateWorktree { project, .. }
        | Control::CreateIssueWorktree { project, .. } => change(vec![Project(project.clone())]),
        // Its run scripts are the owner's settings (§3), and only a Collaborator may run them.
        Control::ListScripts { path } => change(vec![folder(path)]),
        Control::RemoveWorktree { path, .. }
        | Control::RenameWorktree { path, .. }
        | Control::CreateReview { path }
        | Control::PlanBringBack { path }
        | Control::BringBack { path, .. }
        | Control::DiscardReview { path, .. } => change(vec![folder(path)]),
        Control::Commit { worktree, .. } => change(vec![folder(worktree)]),
        Control::StageFiles {
            worktree, paths, ..
        } => {
            let inside = paths.iter().map(|p| within(worktree, p));
            change(std::iter::once(folder(worktree)).chain(inside).collect())
        }
        Control::SaveFile { worktree, path, .. }
        | Control::EditTable { worktree, path, .. }
        | Control::DeleteFile { worktree, path } => change(file(worktree, path)),
        Control::CreateFile {
            worktree,
            folder: into,
            name,
        }
        | Control::CreateFolder {
            worktree,
            folder: into,
            name,
        } => {
            let mut places = file(worktree, into);
            places.push(Name(name.clone()));
            change(places)
        }
        Control::RenameFile {
            worktree,
            path,
            name,
        } => {
            let mut places = file(worktree, path);
            places.push(Name(name.clone()));
            change(places)
        }
        Control::MoveFile {
            worktree,
            path,
            folder: into,
        } => {
            let mut places = file(worktree, path);
            places.push(within(worktree, into));
            change(places)
        }
        // The owner's alone.
        Control::OpenTerminal {
            account: Some(_), ..
        }
        | Control::Hello { .. }
        | Control::Hook { .. }
        | Control::StatuslineUsage { .. }
        | Control::AddProject { .. }
        | Control::RemoveProject { .. }
        | Control::InitGit { .. }
        | Control::CreateProject { .. }
        | Control::CreateDir { .. }
        | Control::CreateSpace { .. }
        | Control::UpdateSpace { .. }
        | Control::DeleteSpace { .. }
        // A silence is the owner's (36.15): a teammate never sets one.
        | Control::SilenceSpace { .. }
        | Control::ListClaudeLogins
        | Control::ListGhAccounts { .. }
        | Control::SwitchGhAccount { .. }
        | Control::GetGhIdentity { .. }
        | Control::ActOnPull { .. }
        | Control::CreatePull { .. }
        | Control::ActOnRun { .. }
        // What is pasted into an agent (38.10): the owner's agents take the owner's words.
        | Control::QuoteForAgent { .. }
        | Control::ShowQuote { .. }
        | Control::ListWorkflows { .. }
        | Control::RunWorkflow { .. }
        | Control::GetPushTarget { .. }
        | Control::Push { .. }
        // Staging by hunk writes the owner's index from what their own diff shows (37.15).
        | Control::ListHunks { .. }
        | Control::ApplyHunk { .. }
        | Control::LocateSession { .. }
        | Control::DeleteSession { .. }
        | Control::MoveSession { .. }
        // A resume opens its terminal on an account the service picks, which an `open_terminal`
        // with an account already is (above).
        | Control::ResumeSession { .. }
        // The owner's prompts and notes (36.12).
        | Control::GetResumeCard { .. }
        // The owner's prompts, and Claude's file of one (38.11): never a teammate's to see or edit.
        | Control::EditPrompt { .. }
        | Control::SetPrompt { .. }
        | Control::ClosePrompt { .. }
        // What the owner spent, in every project and space (37.10).
        | Control::GetUsageHistory { .. }
        | Control::SetNote { .. }
        // The turns' prompts, and what puts the owner's files back (37.13).
        | Control::ListTurns { .. }
        | Control::PlanRestore { .. }
        | Control::Restore { .. }
        | Control::UndoRestore { .. }
        // What the owner put away, and what removes a worktree with its changes (38.13).
        | Control::PlanArchive { .. }
        | Control::ArchiveWorktree { .. }
        | Control::ListArchives
        | Control::PlanArchiveRestore { .. }
        | Control::RestoreArchive { .. }
        | Control::DeleteArchive { .. }
        | Control::MeasureWorktrees { .. }
        | Control::StopMeasuring
        // It reads every changed file (37.16): the owner's machine works it out for its owner.
        | Control::GetMoved { .. }
        // What the owner's agents did, and when (37.8).
        | Control::WatchTimeline { .. }
        | Control::UnwatchTimeline
        // The owner's processes (37.7): a teammate neither sees nor ends them.
        | Control::WatchResources
        | Control::UnwatchResources
        | Control::EndProcess { .. }
        | Control::ListDirs { .. }
        | Control::OpenInEditor { .. }
        | Control::GetSettings
        | Control::SetSettings { .. }
        | Control::CreateAccount { .. }
        | Control::RemoveAccount { .. }
        | Control::GetSharing
        | Control::SetSharing { .. }
        | Control::OpenSettingsFile
        | Control::GetDiagnostics
        | Control::GetShared
        | Control::OpenShared
        | Control::ImportInstructions { .. }
        // Themes are the owner's, as the settings (30.5c).
        | Control::ListThemes
        | Control::CreateTheme { .. }
        | Control::OpenTheme { .. }
        | Control::OpenThemesFolder
        // Plugins are the owner's, as the themes (31.2i).
        | Control::PluginInstall { .. }
        | Control::PluginConfirm { .. }
        | Control::PluginCancel { .. }
        | Control::PluginRemove { .. }
        | Control::PluginEnable { .. }
        | Control::PluginGrant { .. }
        | Control::ListStoredServers
        | Control::InstallServer { .. }
        | Control::CancelServer { .. }
        | Control::RemoveServer { .. }
        // Hive's list (39.12f): the owner's, as what it installs.
        | Control::ReadPluginList { .. }
        | Control::InstallListed { .. }
        | Control::CancelListed { .. }
        | Control::PluginWithdrawals { .. }
        | Control::PluginCheckUpdates
        | Control::GetPluginLog { .. }
        | Control::PluginDev { .. }
        // Plugins are the owner's (31.2a): a teammate is sent none, so runs none (31.2d).
        | Control::RunPluginCommand { .. }
        // Plugin views are the owner's, as its commands (31.2h).
        | Control::ShowPluginViews { .. }
        | Control::PluginAction { .. }
        | Control::ListUninstall { .. }
        | Control::Uninstall { .. }
        // Code intelligence (30.2a): its servers run the project's build tools, on the owner's
        // trust (Q4); a teammate's file is never handed to one (the orchestrator's default).
        | Control::CodeOpen { .. }
        | Control::CodeEdit { .. }
        | Control::CodeClose { .. }
        | Control::RestartCodeServer { .. }
        | Control::ShowCodeErrors { .. }
        | Control::TrustProject { .. }
        | Control::GetCodeLog { .. }
        | Control::ListCodeServers
        // The line's offers and answers (38.21d): the owner's Mac and projects.
        | Control::DismissCodeOffer { .. }
        | Control::ListCodeLanguages
        | Control::FindOccurrences { .. }
        | Control::CancelQuery { .. }
        // Hover (30.4a): a question to the owner's servers, as `code_open`.
        | Control::Hover { .. }
        // References and definitions (30.3): questions to the owner's servers, as `hover`.
        | Control::FindReferences { .. }
        | Control::FindDefinition { .. }
        | Control::Outline { .. }
        // Completion (31.5): questions to the owner's servers, as `hover`.
        | Control::Complete { .. }
        | Control::ResolveCompletion { .. }
        | Control::ListAgents => Rule::NotAllowed,
        Control::AgentListed { .. }
        | Control::AgentsListed
        | Control::CodeStatus { .. }
        | Control::CodeLog { .. }
        | Control::CodeServers { .. }
        | Control::CodeLanguages { .. }
        | Control::Occurrences { .. }
        | Control::CodeDiagnostics { .. }
        | Control::HoverInfo { .. }
        | Control::Completions { .. }
        | Control::CompletionDoc { .. }
        | Control::References { .. }
        | Control::Definition { .. }
        | Control::Symbols { .. }
        | Control::Welcome { .. }
        | Control::VersionMismatch { .. }
        | Control::TerminalOpened { .. }
        | Control::TerminalExited { .. }
        | Control::TerminalHeld { .. }
        | Control::TerminalsKept { .. }
        | Control::TerminalReset { .. }
        | Control::Driving { .. }
        | Control::DriveAsked { .. }
        | Control::TerminalPaths { .. }
        | Control::Terminals { .. }
        | Control::Badge { .. }
        | Control::UnhookedAgent
        | Control::TerminalProgress { .. }
        | Control::CommandFinished { .. }
        | Control::TerminalNotification { .. }
        | Control::AgentDetected { .. }
        | Control::AgentState { .. }
        | Control::BackgroundFinished { .. }
        | Control::RuleAlert { .. }
        | Control::SubagentWorktrees { .. }
        | Control::AgentTitle { .. }
        | Control::AgentUsage { .. }
        | Control::AgentCache { .. }
        | Control::SessionUsage { .. }
        | Control::UsageAlert { .. }
        | Control::AgentRemoved { .. }
        | Control::Projects { .. }
        | Control::ProjectAdded { .. }
        | Control::AddProjectFailed { .. }
        | Control::ProjectCreated { .. }
        | Control::DirCreated { .. }
        | Control::CreateDirFailed { .. }
        | Control::ProjectRemoved { .. }
        | Control::RemoveProjectFailed { .. }
        | Control::Spaces { .. }
        | Control::Silences { .. }
        | Control::SpaceFailed { .. }
        | Control::ClaudeLogins { .. }
        | Control::GhAccounts { .. }
        | Control::GhIdentity { .. }
        | Control::GhIdentityFailed { .. }
        | Control::Notice { .. }
        | Control::Pulls { .. }
        | Control::Pull { .. }
        | Control::PullThreads { .. }
        | Control::Quoted { .. }
        | Control::QuoteShown { .. }
        | Control::PullDone { .. }
        | Control::PullFailed { .. }
        | Control::PullEnded { .. }
        | Control::Runs { .. }
        | Control::Run { .. }
        | Control::JobLog { .. }
        | Control::RunDone { .. }
        | Control::RunFailed { .. }
        | Control::Workflows { .. }
        | Control::WorkflowStarted { .. }
        | Control::WorkflowFailed { .. }
        | Control::PushTarget { .. }
        | Control::FileHunks { .. }
        | Control::GitDone { .. }
        | Control::GitFailed { .. }
        | Control::Branches { .. }
        | Control::WorktreeNameValidated { .. }
        | Control::WorktreeCreated { .. }
        | Control::CreateWorktreeFailed { .. }
        | Control::WorktreeRemoved { .. }
        | Control::RemoveWorktreeFailed { .. }
        | Control::WorktreeRenamed { .. }
        | Control::RenameWorktreeFailed { .. }
        | Control::BringBackPlan { .. }
        | Control::BroughtBack { .. }
        | Control::BringBackFailed { .. }
        | Control::WorktreeStatus { .. }
        | Control::Conflicts { .. }
        | Control::Files { .. }
        | Control::Changes { .. }
        | Control::Comments { .. }
        | Control::Mentions { .. }
        | Control::Commits { .. }
        | Control::Scripts { .. }
        | Control::Sessions { .. }
        | Control::RestoreSessions { .. }
        | Control::SessionLocated { .. }
        | Control::SessionDeleted { .. }
        | Control::DeleteSessionFailed { .. }
        | Control::SessionMoved { .. }
        | Control::MoveSessionFailed { .. }
        | Control::ResumeSessionFailed { .. }
        | Control::LineAuthor { .. }
        | Control::Moved { .. }
        | Control::SessionFiles { .. }
        | Control::ResumeCard { .. }
        | Control::Turns { .. }
        | Control::RestorePlan { .. }
        | Control::Restored { .. }
        | Control::UsageHistory { .. }
        | Control::Timeline { .. }
        | Control::Resources { .. }
        | Control::ProcessEnded { .. }
        | Control::Notes { .. }
        | Control::NoteFailed { .. }
        | Control::PromptShown
        | Control::PromptOpened { .. }
        | Control::PromptClosed { .. }
        | Control::PromptEnded { .. }
        | Control::PromptFailed { .. }
        | Control::SearchResults { .. }
        | Control::Dirs { .. }
        | Control::File { .. }
        | Control::FileRange { .. }
        | Control::Table { .. }
        | Control::TableEdited { .. }
        | Control::FileSaved { .. }
        | Control::SaveFailed { .. }
        | Control::FileCreated { .. }
        | Control::FileRenamed { .. }
        | Control::FolderCreated { .. }
        | Control::FileDeleted { .. }
        | Control::FileOpFailed { .. }
        | Control::EditorTarget { .. }
        | Control::Settings { .. }
        | Control::SettingsFailed { .. }
        | Control::Themes { .. }
        | Control::Theme { .. }
        | Control::Plugins { .. }
        | Control::PluginProblems { .. }
        | Control::PluginReview { .. }
        | Control::PluginUpdates { .. }
        | Control::PluginFailed { .. }
        | Control::PluginLog { .. }
        | Control::StoredServers { .. }
        | Control::StoredServer { .. }
        | Control::PluginList { .. }
        | Control::ListedPlugin { .. }
        | Control::Layout { .. }
        | Control::PluginGrammars { .. }
        | Control::PluginCommandFailed { .. }
        | Control::PluginView { .. }
        | Control::PluginActionFailed { .. }
        | Control::Sharing { .. }
        | Control::SharingFailed { .. }
        | Control::Busy { .. }
        | Control::NotAllowed { .. }
        | Control::Limit { .. }
        | Control::Presence { .. }
        | Control::Diagnostics { .. }
        | Control::Shared { .. }
        | Control::UninstallList { .. }
        | Control::Uninstalled { .. }
        | Control::ArchivePlan { .. }
        | Control::Archives { .. }
        | Control::ArchiveRestorePlan { .. }
        | Control::ArchiveFailed { .. }
        | Control::ArchiveWorktreeFailed { .. }
        | Control::WorktreeUse { .. }
        | Control::Error { .. } => Rule::Unexpected,
    }
}

/// How a teammate's session gets a message the service sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Audience {
    /// As it is: the handshake, refusals, and the replies that name nothing but the asker's own
    /// request (a `read_file`'s range, a space it could not select), and `presence`, made for
    /// each session already with nothing of an unshared space (29.15).
    Pass,
    /// Only the shared spaces, without their environment (an account is never shown by its
    /// folder, spike §3), with the session's own selected space.
    Spaces,
    /// Only the projects of the shared spaces.
    Projects,
    /// Only for a worktree the session was sent.
    Status,
    /// Only on a terminal's channel the session knows it by: its own terminals' (until 29.14,
    /// the orchestrator's default) and their agents'.
    Terminal,
    /// As [`Audience::Terminal`], never as an OS notification (`notify` false): a terminal's
    /// own notification (OSC 9 / 777) is its owner's (an agent's alerts are each session's own,
    /// 29.16).
    Quiet,
    /// Only of a worktree the session was sent (its `path` or `worktree`), of a shared space.
    Worktree,
    /// Only of a project of a shared space (the project it carries).
    Project,
    /// Only of a project of a shared space the session was sent (its id).
    ProjectId,
    /// The sessions of the shared spaces only, with no log path, account folder or resume
    /// command (an account is never shown by its folder, §3).
    Sessions,
    /// A session's files in the worktrees the session was sent only (D29.9's history).
    SessionFiles,
    /// The terminals of the worktrees the session was sent only (29.14a).
    Terminals,
    /// Never: the owner's alone (settings, accounts, usage, diagnostics, …), the answer to a
    /// request only the owner may make, or a message only an app sends.
    Never,
}

/// Defines [`audience`] from one list of every variant, and [`AUDIENCES`], the same table by
/// name, for the tests.
macro_rules! tables {
    (messages { $($audience:ident: $($received:ident)|+;)+ }) => {
        /// How a teammate's session gets `message`.
        pub(super) fn audience(message: &Control) -> Audience {
            match message {
                $($(Control::$received { .. })|+ => Audience::$audience,)+
            }
        }

        /// Every variant with its audience, by name.
        #[cfg(test)]
        pub(super) const AUDIENCES: &[(&str, Audience)] =
            &[$($((stringify!($received), Audience::$audience),)+)+];
    };
}

tables! {
    messages {
        // `mentions` is sent only to its person's own sessions (29.17), never to every session;
        // `presence` is made for each session (29.15).
        Pass:
            Welcome | VersionMismatch | Busy | NotAllowed | Limit | Error | FileRange | SpaceFailed
            | Mentions | Presence;
        Spaces: Spaces;
        Projects: Projects;
        Status: WorktreeStatus;
        Terminal:
            TerminalOpened | TerminalExited | TerminalHeld | TerminalReset | Driving | DriveAsked
            | Badge | UnhookedAgent
            | TerminalProgress | CommandFinished | AgentDetected | AgentTitle | AgentUsage
            | AgentCache | AgentRemoved
            // Their `pending`, `notify` and `alert` already the session's own (29.16).
            | AgentState | BackgroundFinished;
        Quiet: TerminalNotification;
        Worktree:
            Files | Changes | Commits | Comments | Scripts | LineAuthor | SearchResults | File
            | Table | TableEdited | FileSaved | SaveFailed | FileCreated | FileRenamed
            | FolderCreated | FileDeleted | FileOpFailed | GitDone | GitFailed
            | RemoveWorktreeFailed | RenameWorktreeFailed | BringBackPlan | BringBackFailed
            | PullEnded | TerminalPaths;
        Project:
            WorktreeCreated | WorktreeRemoved | WorktreeRenamed | BroughtBack | ProjectAdded
            | ProjectCreated;
        ProjectId:
            Branches | WorktreeNameValidated | CreateWorktreeFailed | Pulls | Pull | PullThreads
            | PullFailed | Runs | Run | JobLog | ProjectRemoved;
        Sessions: Sessions;
        SessionFiles: SessionFiles;
        Terminals: Terminals;
        Never:
            Hello | Bye | OpenTerminal | Resize | CloseTerminal | HoldTerminal | Ack | AttachTerminal | HandOver
            | TakeBack | AskToDrive | FindPaths | Hook
            | StatuslineUsage | ListProjects | AddProject | RemoveProject | InitGit | CreateProject
            // The owner's silences (36.15): a teammate is told of none.
            | SilenceSpace | Silences
            | CreateDir | CreateSpace | UpdateSpace | DeleteSpace | SelectSpace | ListClaudeLogins
            | ListGhAccounts | SwitchGhAccount | GetGhIdentity | ListPulls | OpenPull | ActOnPull
            | QuoteForAgent | Quoted | ShowQuote | QuoteShown | CreatePull | ListRuns | OpenRun | OpenJobLog | ActOnRun | ListWorkflows | RunWorkflow
            | ListHunks | ApplyHunk | FileHunks
            | StageFiles | Commit | GetPushTarget | Push | ListBranches | ValidateWorktreeName
            | CreateWorktree | CreateIssueWorktree | RemoveWorktree | RenameWorktree | CreateReview
            | PlanBringBack | BringBack | DiscardReview | WatchWorktree | UnwatchWorktree
            | ExpandIgnored | View | ListChanges | ListCommits | MarkSeen | ListComments
            | AddComment | ResolveComment | DeleteComment | EditComment | ReadMention | AlertFor
            | MarkAgent
            | ListScripts
            | ListSessions
            | LocateSession | DeleteSession | MoveSession | ResumeSession | WhoWrote
            | ListSessionFiles
            // The owner's prompts and notes (36.12).
            | GetResumeCard | ResumeCard | SetNote | Notes | NoteFailed
            | EditPrompt | PromptShown | PromptOpened | SetPrompt | ClosePrompt | PromptClosed
            | PromptEnded | PromptFailed
            | ListTurns | Turns | PlanRestore | RestorePlan | Restore | UndoRestore | Restored
            // The owner's archived worktrees, and what the others take on disk (38.13).
            | PlanArchive | ArchivePlan | ArchiveWorktree | ListArchives | Archives
            | PlanArchiveRestore | ArchiveRestorePlan | RestoreArchive | DeleteArchive
            | ArchiveFailed | ArchiveWorktreeFailed | MeasureWorktrees | StopMeasuring
            | WorktreeUse
            // Asked by the owner alone (37.16).
            | GetMoved | Moved
            // What the owner used (37.10).
            | GetUsageHistory | UsageHistory
            // What the owner's agents did, and when (37.8).
            | WatchTimeline | UnwatchTimeline | Timeline
            // The owner's processes (37.7).
            | WatchResources | UnwatchResources | Resources | EndProcess | ProcessEnded
            | SearchFiles | ListDirs | OpenFile | ReadFile | OpenTable | EditTable | SaveFile
            | CreateFile | RenameFile | MoveFile | CreateFolder | DeleteFile | OpenInEditor
            | GetSettings | Resync | SetSettings | CreateAccount | RemoveAccount | GetSharing
            | SetSharing | OpenSettingsFile | GetDiagnostics | GetShared | OpenShared
            | ImportInstructions
            | ListThemes | CreateTheme | OpenTheme | OpenThemesFolder | RunPluginCommand
            | ShowPluginViews | PluginAction | PluginView | PluginActionFailed
            | PluginInstall | PluginDev | PluginReview | PluginConfirm | PluginCancel
            | PluginRemove | PluginEnable | PluginGrant | PluginCheckUpdates | PluginUpdates
            | PluginFailed | GetPluginLog | PluginLog
            // The programs on the owner's machine (38.21a).
            | ListStoredServers | StoredServers | InstallServer | CancelServer | RemoveServer
            | StoredServer
            | ReadPluginList | PluginList | InstallListed | CancelListed | ListedPlugin
            | PluginWithdrawals
            | ListUninstall | Uninstall | ListAgents | AgentListed | AgentsListed | TerminalsKept
            | WatchTerminal | UnwatchTerminal
            // Every worktree of a repository, a space's not shared too (37.11).
            | Conflicts
            // The owner's own rules (37.9).
            | RuleAlert
            | SubagentWorktrees | SessionUsage | UsageAlert | AddProjectFailed | DirCreated
            | CreateDirFailed | RemoveProjectFailed | ClaudeLogins | GhAccounts | GhIdentity
            | GhIdentityFailed | Notice | PullDone | RunDone | RunFailed | Workflows
            | WorkflowStarted | WorkflowFailed | PushTarget | RestoreSessions | SessionLocated
            | SessionDeleted | DeleteSessionFailed | SessionMoved | MoveSessionFailed
            | ResumeSessionFailed
            | Dirs | EditorTarget | Settings | SettingsFailed | Themes | Theme | Plugins
            | PluginProblems | Layout | PluginGrammars | PluginCommandFailed | Sharing
            | SharingFailed | Diagnostics | Shared | UninstallList | Uninstalled
            | CodeOpen | CodeEdit | CodeClose | CodeStatus | RestartCodeServer | TrustProject
            | GetCodeLog | CodeLog | ListCodeServers | CodeServers | Hover | HoverInfo
            | DismissCodeOffer | ListCodeLanguages | CodeLanguages | ShowCodeErrors
            | FindOccurrences | Occurrences | CancelQuery | Outline | Symbols | FindReferences
            | References | FindDefinition | Definition | CodeDiagnostics | Complete | Completions
            | ResolveCompletion | CompletionDoc;
    }
}

/// A message's type, as the protocol names it (`save_file`, …).
#[cfg(unix)]
pub(super) fn name(message: &Control) -> String {
    let value = serde_json::to_value(message).unwrap_or_default();
    value["type"].as_str().unwrap_or_default().to_owned()
}

#[cfg(test)]
pub(super) mod tests;

//! What a teammate's session may ask for and what it is sent (29.13a, `docs/spike/multiplayer.md`
//! §3's role table and §4's three kinds of message).
//!
//! Both tables name every `Control` variant, with no wildcard: a new message does not compile
//! until it is sorted here, so nothing reaches a teammate, or is done for one, unclassified. Until
//! 29.13b opens the role table, every request of a teammate's app is answered `not_allowed`
//! before any work, and a teammate is sent only the handshake and refusals, the shared spaces,
//! their projects and those projects' worktree statuses.

use hive_protocol::Control;

/// What a teammate's request gets.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    /// `bye`: the end of their own session only (a guest's `end` is ignored, spike §4).
    Bye,
    /// Refused before any work: `not_allowed {request}`.
    NotAllowed,
    /// Not a request an app makes (a service → app message): refused as unexpected.
    Unexpected,
}

/// How a teammate's session gets a message the service sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Audience {
    /// As it is: the handshake and refusals.
    Pass,
    /// Only the shared spaces, without their environment (an account is never shown by its
    /// folder, spike §3), with the session's own selected space.
    Spaces,
    /// Only the projects of the shared spaces.
    Projects,
    /// Only for a worktree the session was sent.
    Status,
    /// Never: the owner's alone (settings, accounts, usage, diagnostics, …), a reply only the
    /// owner can ask for until 29.13b, or a message only an app sends.
    Never,
}

/// Defines [`rule`] and [`audience`] from one list of every variant, and [`RULES`] /
/// [`AUDIENCES`], the same tables by name, for the tests.
macro_rules! tables {
    (
        requests { $($request:ident: $($sent:ident)|+;)+ }
        messages { $($audience:ident: $($received:ident)|+;)+ }
    ) => {
        /// What a teammate's `request` gets.
        #[cfg(unix)]
        pub(super) fn rule(request: &Control) -> Rule {
            match request {
                $($(Control::$sent { .. })|+ => Rule::$request,)+
            }
        }

        /// How a teammate's session gets `message`.
        pub(super) fn audience(message: &Control) -> Audience {
            match message {
                $($(Control::$received { .. })|+ => Audience::$audience,)+
            }
        }

        /// Every variant with its rule, by name.
        #[cfg(all(test, unix))]
        pub(super) const RULES: &[(&str, Rule)] = &[$($((stringify!($sent), Rule::$request),)+)+];

        /// Every variant with its audience, by name.
        #[cfg(test)]
        pub(super) const AUDIENCES: &[(&str, Audience)] =
            &[$($((stringify!($received), Audience::$audience),)+)+];
    };
}

tables! {
    requests {
        Bye: Bye;
        NotAllowed:
            Hello | OpenTerminal | Resize | CloseTerminal | Ack | AttachTerminal | Hook
            | StatuslineUsage | ListProjects | AddProject | RemoveProject | InitGit | CreateProject
            | CreateDir | CreateSpace | UpdateSpace | DeleteSpace | SelectSpace | ListClaudeLogins
            | ListGhAccounts | SwitchGhAccount | GetGhIdentity | ListPulls | OpenPull | ActOnPull
            | CreatePull | ListRuns | OpenRun | OpenJobLog | ActOnRun | ListWorkflows | RunWorkflow
            | StageFiles | Commit | GetPushTarget | Push | ListBranches | ValidateWorktreeName
            | CreateWorktree | CreateIssueWorktree | RemoveWorktree | RenameWorktree | CreateReview
            | PlanBringBack | BringBack | DiscardReview | WatchWorktree | UnwatchWorktree
            | ExpandIgnored | View | ListChanges | ListCommits | MarkSeen | ListComments
            | AddComment | ResolveComment | DeleteComment | ListScripts | ListSessions
            | LocateSession | DeleteSession | MoveSession | WhoWrote | ListSessionFiles
            | SearchFiles | ListDirs | OpenFile | ReadFile | OpenTable | EditTable | SaveFile
            | CreateFile | RenameFile | MoveFile | CreateFolder | DeleteFile | OpenInEditor
            | GetSettings | Resync | SetSettings | CreateAccount | RemoveAccount | GetSharing
            | SetSharing | OpenSettingsFile | GetDiagnostics | GetShared | OpenShared
            | ListUninstall | Uninstall | ListAgents;
        Unexpected:
            AgentListed | AgentsListed | Welcome | VersionMismatch | TerminalOpened
            | TerminalExited | TerminalsKept | TerminalReset | Badge | UnhookedAgent
            | TerminalProgress | CommandFinished | TerminalNotification | AgentDetected
            | AgentState | BackgroundFinished | SubagentWorktrees | AgentTitle | AgentUsage
            | SessionUsage | UsageAlert | AgentRemoved | Projects | ProjectAdded | AddProjectFailed
            | ProjectCreated | DirCreated | CreateDirFailed | ProjectRemoved | RemoveProjectFailed
            | Spaces | SpaceFailed | ClaudeLogins | GhAccounts | GhIdentity | GhIdentityFailed
            | Notice | Pulls | Pull | PullDone | PullFailed | PullEnded | Runs | Run | JobLog
            | RunDone | RunFailed | Workflows | WorkflowStarted | WorkflowFailed | PushTarget
            | GitDone | GitFailed | Branches | WorktreeNameValidated | WorktreeCreated
            | CreateWorktreeFailed | WorktreeRemoved | RemoveWorktreeFailed | WorktreeRenamed
            | RenameWorktreeFailed | BringBackPlan | BroughtBack | BringBackFailed | WorktreeStatus
            | Files | Changes | Comments | Commits | Scripts | Sessions | RestoreSessions
            | SessionLocated | SessionDeleted | DeleteSessionFailed | SessionMoved
            | MoveSessionFailed | LineAuthor | SessionFiles | SearchResults | Dirs | File
            | FileRange | Table | TableEdited | FileSaved | SaveFailed | FileCreated | FileRenamed
            | FolderCreated | FileDeleted | FileOpFailed | EditorTarget | Settings | SettingsFailed
            | Sharing | SharingFailed | Busy | NotAllowed | Limit | Diagnostics | Shared
            | UninstallList | Uninstalled | Error;
    }
    messages {
        Pass: Welcome | VersionMismatch | Busy | NotAllowed | Limit | Error;
        Spaces: Spaces;
        Projects: Projects;
        Status: WorktreeStatus;
        Never:
            Hello | Bye | OpenTerminal | Resize | CloseTerminal | Ack | AttachTerminal | Hook
            | StatuslineUsage | ListProjects | AddProject | RemoveProject | InitGit | CreateProject
            | CreateDir | CreateSpace | UpdateSpace | DeleteSpace | SelectSpace | ListClaudeLogins
            | ListGhAccounts | SwitchGhAccount | GetGhIdentity | ListPulls | OpenPull | ActOnPull
            | CreatePull | ListRuns | OpenRun | OpenJobLog | ActOnRun | ListWorkflows | RunWorkflow
            | StageFiles | Commit | GetPushTarget | Push | ListBranches | ValidateWorktreeName
            | CreateWorktree | CreateIssueWorktree | RemoveWorktree | RenameWorktree | CreateReview
            | PlanBringBack | BringBack | DiscardReview | WatchWorktree | UnwatchWorktree
            | ExpandIgnored | View | ListChanges | ListCommits | MarkSeen | ListComments
            | AddComment | ResolveComment | DeleteComment | ListScripts | ListSessions
            | LocateSession | DeleteSession | MoveSession | WhoWrote | ListSessionFiles
            | SearchFiles | ListDirs | OpenFile | ReadFile | OpenTable | EditTable | SaveFile
            | CreateFile | RenameFile | MoveFile | CreateFolder | DeleteFile | OpenInEditor
            | GetSettings | Resync | SetSettings | CreateAccount | RemoveAccount | GetSharing
            | SetSharing | OpenSettingsFile | GetDiagnostics | GetShared | OpenShared
            | ListUninstall | Uninstall | ListAgents | AgentListed | AgentsListed | TerminalOpened
            | TerminalExited | TerminalsKept | TerminalReset | Badge | UnhookedAgent
            | TerminalProgress | CommandFinished | TerminalNotification | AgentDetected
            | AgentState | BackgroundFinished | SubagentWorktrees | AgentTitle | AgentUsage
            | SessionUsage | UsageAlert | AgentRemoved | ProjectAdded | AddProjectFailed
            | ProjectCreated | DirCreated | CreateDirFailed | ProjectRemoved | RemoveProjectFailed
            | SpaceFailed | ClaudeLogins | GhAccounts | GhIdentity | GhIdentityFailed | Notice
            | Pulls | Pull | PullDone | PullFailed | PullEnded | Runs | Run | JobLog | RunDone
            | RunFailed | Workflows | WorkflowStarted | WorkflowFailed | PushTarget | GitDone
            | GitFailed | Branches | WorktreeNameValidated | WorktreeCreated
            | CreateWorktreeFailed | WorktreeRemoved | RemoveWorktreeFailed | WorktreeRenamed
            | RenameWorktreeFailed | BringBackPlan | BroughtBack | BringBackFailed | Files
            | Changes | Comments | Commits | Scripts | Sessions | RestoreSessions | SessionLocated
            | SessionDeleted | DeleteSessionFailed | SessionMoved | MoveSessionFailed | LineAuthor
            | SessionFiles | SearchResults | Dirs | File | FileRange | Table | TableEdited
            | FileSaved | SaveFailed | FileCreated | FileRenamed | FolderCreated | FileDeleted
            | FileOpFailed | EditorTarget | Settings | SettingsFailed | Sharing | SharingFailed
            | Diagnostics | Shared | UninstallList | Uninstalled;
    }
}

/// A message's type, as the protocol names it (`save_file`, …).
#[cfg(unix)]
pub(super) fn name(message: &Control) -> String {
    let value = serde_json::to_value(message).unwrap_or_default();
    value["type"].as_str().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn every_variant_has_one_rule_and_one_audience() {
        let mut names: Vec<_> = RULES.iter().map(|(name, _)| *name).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "a variant listed twice");
        let mut heard: Vec<_> = AUDIENCES.iter().map(|(name, _)| *name).collect();
        heard.sort_unstable();
        heard.dedup();
        assert_eq!(heard, names, "the two tables name the same variants");
    }

    #[cfg(unix)]
    #[test]
    fn a_teammate_may_ask_for_nothing_yet_but_its_goodbye() {
        // Only `bye` is not refused; every message a service sends is unexpected from an app.
        let bye = RULES.iter().filter(|(_, rule)| *rule == Rule::Bye);
        assert_eq!(bye.map(|(name, _)| *name).collect::<Vec<_>>(), ["Bye"]);
        let unexpected = RULES.iter().filter(|(_, rule)| *rule == Rule::Unexpected);
        let unexpected: Vec<_> = unexpected.map(|(name, _)| *name).collect();
        for name in ["AgentListed", "AgentsListed", "Welcome", "Error"] {
            assert!(unexpected.contains(&name), "{name}");
        }
        assert!(!unexpected.contains(&"SaveFile") && !unexpected.contains(&"ListAgents"));
        assert_eq!(rule(&Control::Bye { end: true }), Rule::Bye);
        assert_eq!(rule(&Control::ListProjects), Rule::NotAllowed);
        assert_eq!(rule(&Control::Resync), Rule::NotAllowed);
        let error = Control::Error {
            message: "x".into(),
        };
        assert_eq!(rule(&error), Rule::Unexpected);
    }

    #[test]
    fn a_teammate_is_sent_only_the_handshake_refusals_and_the_shared_spaces() {
        let shown: Vec<_> = AUDIENCES
            .iter()
            .filter(|(_, audience)| *audience != Audience::Never)
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(
            shown,
            [
                "Welcome",
                "VersionMismatch",
                "Busy",
                "NotAllowed",
                "Limit",
                "Error",
                "Spaces",
                "Projects",
                "WorktreeStatus"
            ]
        );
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
    }
}

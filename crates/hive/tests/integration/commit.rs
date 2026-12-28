//! Staging, committing and pushing from the Changes panel (27.6) through the service, against a
//! bare repository beside the project standing for GitHub (never a real remote).

use hive_protocol::{Control, GitAction, Hunk, HunkAction, HunkAsk, PushAt, Role, SpaceEnv};

use crate::common::{Conn, stop};
use crate::worktree::Repo;

/// The next answer to a git request, skipping what the watches send meanwhile.
async fn answer(app: &mut Conn, request: Control) -> Control {
    app.send(0, request).await;
    loop {
        let (_, message) = app.control().await;
        if matches!(
            message,
            Control::GitDone { .. }
                | Control::GitFailed { .. }
                | Control::PushTarget { .. }
                | Control::FileHunks { .. }
                | Control::Restored { .. }
        ) {
            return message;
        }
    }
}

#[tokio::test]
async fn a_change_is_committed_as_the_space_and_pushed_never_forced() {
    let repo = Repo::new();
    let bare = repo.env.path("github.git");
    let bare = bare.to_str().unwrap();
    repo.git(&["init", "-q", "--bare", bare]);
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let root = repo.root.display().to_string();
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    assert!(matches!(
        app.control().await.1,
        Control::ProjectAdded { .. }
    ));
    // The space's git identity (21.5) signs the commit.
    let identity = SpaceEnv {
        git_name: Some("Space Me".into()),
        git_email: Some("space@me".into()),
        ..SpaceEnv::default()
    };
    let update = Control::UpdateSpace {
        id: "default".into(),
        name: "Default".into(),
        env: identity,
    };
    app.send(0, update).await;
    while !matches!(app.any_control().await.1, Control::Spaces { .. }) {}

    repo.write("a.txt", "a\n");
    repo.write("b.txt", "b\n");
    let stage = Control::StageFiles {
        worktree: root.clone(),
        paths: vec!["a.txt".into()],
        staged: true,
    };
    let staged = Control::GitDone {
        worktree: root.clone(),
        action: GitAction::Stage,
        message: "Staged a.txt".into(),
    };
    assert_eq!(answer(&mut app, stage.clone()).await, staged);
    // Unstaged and staged again.
    let unstage = Control::StageFiles {
        worktree: root.clone(),
        paths: vec!["a.txt".into()],
        staged: false,
    };
    let Control::GitDone {
        action: GitAction::Unstage,
        ..
    } = answer(&mut app, unstage).await
    else {
        panic!("expected the unstage")
    };
    assert_eq!(answer(&mut app, stage).await, staged);
    let commit = Control::Commit {
        worktree: root.clone(),
        message: "Add a".into(),
    };
    let Control::GitDone {
        action: GitAction::Commit,
        message,
        ..
    } = answer(&mut app, commit).await
    else {
        panic!("expected the commit")
    };
    let short = repo.git(&["log", "-1", "--format=%h"]);
    assert_eq!(message, format!("Committed {short}: Add a"));
    assert_eq!(
        repo.git(&["log", "-1", "--format=%an <%ae>|%s"]),
        "Space Me <space@me>|Add a"
    );
    assert_eq!(repo.git(&["status", "--porcelain"]), "?? b.txt");

    // No upstream and no origin: refused, nothing run.
    let ask = Control::GetPushTarget {
        worktree: root.clone(),
    };
    let none = "main has no upstream and this repository has no remote origin";
    assert_eq!(
        answer(&mut app, ask.clone()).await,
        Control::PushTarget {
            worktree: root.clone(),
            branch: None,
            target: None,
            at: None,
            set_upstream: false,
            ahead: None,
            error: Some(none.into()),
        }
    );
    repo.git(&["remote", "add", "origin", bare]);
    assert_eq!(
        answer(&mut app, ask.clone()).await,
        Control::PushTarget {
            worktree: root.clone(),
            branch: Some("main".into()),
            target: Some("origin/main".into()),
            at: Some(PushAt {
                remote: "origin".into(),
                merge: "refs/heads/main".into(),
            }),
            set_upstream: true,
            ahead: None,
            error: None,
        }
    );
    let push = Control::Push {
        worktree: root.clone(),
        branch: "main".into(),
        at: PushAt {
            remote: "origin".into(),
            merge: "refs/heads/main".into(),
        },
    };
    let pushed = Control::GitDone {
        worktree: root.clone(),
        action: GitAction::Push,
        message: "Pushed main to origin/main, now its upstream".into(),
    };
    assert_eq!(answer(&mut app, push.clone()).await, pushed);
    assert_eq!(
        repo.git_in(
            repo.env.path("github.git").as_path(),
            &["rev-parse", "main"]
        ),
        repo.git(&["rev-parse", "HEAD"])
    );

    // Someone else pushes first: git's refusal, and their commit stays.
    let other = repo.env.path("other");
    let other_path = other.to_str().unwrap();
    repo.git(&["clone", "-q", "-b", "main", bare, other_path]);
    repo.git_in(&other, &["commit", "-q", "--allow-empty", "-m", "theirs"]);
    repo.git_in(&other, &["push", "-q", "origin", "main"]);
    let theirs = repo.git_in(&other, &["rev-parse", "HEAD"]);
    repo.git(&["commit", "-q", "--allow-empty", "-m", "mine"]);
    let Control::PushTarget { ahead, .. } = answer(&mut app, ask).await else {
        panic!("expected the target")
    };
    assert_eq!(ahead, Some(1));
    let Control::GitFailed {
        action: GitAction::Push,
        message,
        ..
    } = answer(&mut app, push.clone()).await
    else {
        panic!("expected the refusal")
    };
    assert!(message.contains("[rejected]"), "{message}");
    assert_eq!(
        repo.git_in(
            repo.env.path("github.git").as_path(),
            &["rev-parse", "main"]
        ),
        theirs
    );

    // A detached HEAD has nothing to push.
    repo.git(&["switch", "-q", "--detach"]);
    let Control::GitFailed { message, .. } = answer(&mut app, push).await else {
        panic!("expected the refusal")
    };
    assert_eq!(
        message,
        "This worktree is on no branch (a detached HEAD): nothing to push"
    );
    // Only a worktree of a followed project.
    let elsewhere = Control::Commit {
        worktree: "/elsewhere".into(),
        message: "m".into(),
    };
    let refused = Control::GitFailed {
        worktree: "/elsewhere".into(),
        action: GitAction::Commit,
        message: "/elsewhere is not a worktree of a followed project".into(),
    };
    assert_eq!(answer(&mut app, elsewhere).await, refused);
    // The workflows run by hand are read off the frame loop: none in this repository.
    let list = Control::ListWorkflows {
        project: root.clone(),
        worktree: root.clone(),
    };
    app.send(0, list).await;
    loop {
        if let Control::Workflows {
            workflows, error, ..
        } = app.control().await.1
        {
            assert_eq!((workflows, error), (vec![], None));
            break;
        }
    }
    // A run by hand too (its looks sleep off the runtime's workers): refused before any gh.
    let run = Control::RunWorkflow {
        project: root.clone(),
        workflow: "-x.yml".into(),
        branch: "main".into(),
        inputs: Vec::new(),
    };
    app.send(0, run).await;
    let refused = Control::WorkflowFailed {
        project: root.clone(),
        message: "\"-x.yml\" is not a workflow of this repository".into(),
    };
    assert_eq!(app.control().await.1, refused);
    drop(app);
    stop(daemon);
}

/// What `request` answers of a file's hunks: its version, its index, the hunks, the note and why
/// nothing was done.
type Hunks = (
    Option<String>,
    String,
    Vec<Hunk>,
    Option<String>,
    Option<String>,
);

async fn hunks(app: &mut Conn, request: Control) -> Hunks {
    let Control::FileHunks {
        path,
        version,
        index,
        hunks,
        note,
        failed,
        ..
    } = answer(app, request).await
    else {
        panic!("expected the hunks")
    };
    assert_eq!(path, "a.txt");
    (version, index, hunks, note, failed)
}

#[tokio::test]
async fn a_hunk_is_staged_from_the_file_as_it_was_shown() {
    let repo = Repo::new();
    repo.write("a.txt", "1\n2\n3\n4\n5\n");
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-q", "-m", "a"]);
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let root = repo.root.display().to_string();
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    assert!(matches!(
        app.control().await.1,
        Control::ProjectAdded { .. }
    ));
    repo.write("a.txt", "one\n2\n3\n4\nfive");
    let list = |worktree: &str| Control::ListHunks {
        worktree: worktree.into(),
        path: "a.txt".into(),
    };
    let (version, index, listed, note, failed) = hunks(&mut app, list(&root)).await;
    let lines: Vec<_> = listed.iter().map(|h| (h.id, h.line, h.staged)).collect();
    assert_eq!(lines, [(0, 1, false), (1, 5, false)]);
    assert_eq!((note, failed), (None, None));
    let ask = HunkAsk {
        action: HunkAction::Stage,
        id: 1,
        version,
        index,
    };
    let stage = Control::ApplyHunk {
        worktree: root.clone(),
        path: "a.txt".into(),
        ask,
    };
    let (_, _, listed, _, failed) = hunks(&mut app, stage.clone()).await;
    let lines: Vec<_> = listed.iter().map(|h| (h.id, h.line, h.staged)).collect();
    assert_eq!(lines, [(0, 1, false), (1, 5, true)]);
    assert_eq!(failed, None);
    assert_eq!(repo.git(&["show", ":a.txt"]), "1\n2\n3\n4\nfive");
    // Asked again of what was shown before: refused, with the hunks as they are.
    let (_, _, again, _, failed) = hunks(&mut app, stage).await;
    assert_eq!(again, listed);
    assert_eq!(failed.as_deref(), Some(hive::hunks::MOVED));
    // Discarded, then put back.
    let (version, index, ..) = hunks(&mut app, list(&root)).await;
    let discard = Control::ApplyHunk {
        worktree: root.clone(),
        path: "a.txt".into(),
        ask: HunkAsk {
            action: HunkAction::Discard,
            id: 0,
            version,
            index,
        },
    };
    let Control::FileHunks { save, failed, .. } = answer(&mut app, discard).await else {
        panic!("expected the hunks")
    };
    assert_eq!(failed, None);
    assert_eq!(
        std::fs::read_to_string(repo.root.join("a.txt")).unwrap(),
        "1\n2\n3\n4\nfive"
    );
    let undo = Control::UndoRestore {
        path: root.clone(),
        save: save.unwrap(),
    };
    let undone = answer(&mut app, undo).await;
    assert!(
        matches!(
            &undone,
            Control::Restored {
                files: 1,
                undone: true,
                error: None,
                ..
            }
        ),
        "{undone:?}"
    );
    assert_eq!(
        std::fs::read_to_string(repo.root.join("a.txt")).unwrap(),
        "one\n2\n3\n4\nfive"
    );
    // Not a worktree of a followed project.
    let (version, index, none, note, failed) = hunks(&mut app, list("/nowhere")).await;
    assert_eq!(
        (version, index, none.len(), failed),
        (None, String::new(), 0, None)
    );
    let why = "/nowhere is not a worktree of a followed project";
    assert_eq!(note.as_deref(), Some(why));
    drop(app);
    stop(daemon);
}

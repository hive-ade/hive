//! Archived worktrees (38.13) through the real service: a terminal in one keeps it, all of it
//! outlives its folder, its branch and `git gc`, and a service started later brings it back.

use std::path::Path;

use hive_protocol::{Archive, ArchiveRisk, Control, Role};

use crate::common::Conn;
use crate::worktree::Repo;

/// The answer to `message`, past what the service sends by itself as the worktrees change.
async fn request(app: &mut Conn, message: Control) -> Control {
    app.send(0, message).await;
    loop {
        match app.control().await {
            (0, Control::Projects { .. }) => {}
            (0, answer) => return answer,
            _ => {}
        }
    }
}

async fn follow(app: &mut Conn, root: &str) {
    let added = request(app, Control::AddProject { path: root.into() }).await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
}

/// The token of the plan to archive `path`, and how many files are not committed.
async fn plan(app: &mut Conn, path: &str) -> (String, u64) {
    match request(app, Control::PlanArchive { path: path.into() }).await {
        Control::ArchivePlan {
            token,
            changed,
            error: None,
            ..
        } => (token, changed),
        other => panic!("{other:?}"),
    }
}

/// The next list of the archives, sent once one is asked for or anything was done to them.
async fn archives(app: &mut Conn) -> Vec<Archive> {
    loop {
        match app.control().await.1 {
            Control::Archives {
                archives,
                error: None,
            } => return archives,
            Control::Projects { .. } => {}
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn an_archived_worktree_outlives_its_branch_and_the_service_and_comes_back() {
    let repo = Repo::new();
    assert!(repo.hive(&["create", "a"]).status.success());
    let root = repo.root.display().to_string();
    let path = format!("{root}/.claude/worktrees/a");
    let at = Path::new(&path);
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    std::fs::write(at.join("README"), "changed").unwrap();
    std::fs::write(at.join("new"), "new").unwrap();
    app.open_terminal(1, at).await;
    let project = root.clone();
    let used = request(&mut app, Control::MeasureWorktrees { project }).await;
    assert!(
        matches!(&used, Control::WorktreeUse { path: of, idle: false, .. } if *of == path),
        "{used:?}"
    );
    app.send(0, Control::StopMeasuring).await;
    let (token, changed) = plan(&mut app, &path).await;
    assert_eq!(changed, 2);
    let archive = |token: &str, accepted: Vec<ArchiveRisk>| Control::ArchiveWorktree {
        path: path.clone(),
        token: token.into(),
        accepted,
    };
    let busy = request(&mut app, archive(&token, Vec::new())).await;
    let Control::ArchiveWorktreeFailed {
        message,
        risk: Some(ArchiveRisk::Running),
        ..
    } = &busy
    else {
        panic!("{busy:?}");
    };
    assert!(message.starts_with("in use by "), "{message}");
    assert_eq!(std::fs::read_to_string(at.join("new")).unwrap(), "new");
    assert_eq!(archives(&mut app).await, []);
    // The user goes on anyway, as with a removal.
    let gone = request(&mut app, archive(&token, vec![ArchiveRisk::Running])).await;
    assert!(matches!(gone, Control::WorktreeRemoved { .. }), "{gone:?}");
    assert!(!at.exists());
    assert_eq!(archives(&mut app).await.len(), 1);
    drop(app);
    assert!(daemon.wait_exit().success());

    repo.git(&["branch", "-D", "worktree-a"]);
    repo.git(&["gc", "-q", "--prune=now"]);
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::ListArchives).await;
    let kept = archives(&mut app).await;
    let [one] = kept.as_slice() else {
        panic!("{kept:?}");
    };
    assert_eq!((one.name.as_str(), one.changed), ("a", 2));
    let id = one.id;
    let planned = request(&mut app, Control::PlanArchiveRestore { id }).await;
    let Control::ArchiveRestorePlan {
        path: to,
        branch,
        error: None,
        ..
    } = planned
    else {
        panic!("{planned:?}");
    };
    assert_eq!((&to, branch.as_deref()), (&path, Some("worktree-a")));
    let restore = Control::RestoreArchive {
        id,
        path: to,
        branch,
    };
    let back = request(&mut app, restore).await;
    assert!(matches!(back, Control::WorktreeCreated { .. }), "{back:?}");
    assert_eq!(
        std::fs::read_to_string(at.join("README")).unwrap(),
        "changed"
    );
    assert_eq!(std::fs::read_to_string(at.join("new")).unwrap(), "new");
    // It is kept until the user deletes it.
    assert!(archives(&mut app).await[0].restored_ms.is_some());
    app.send(0, Control::DeleteArchive { id }).await;
    assert_eq!(archives(&mut app).await, []);
    drop(app);
    assert!(daemon.wait_exit().success());
}

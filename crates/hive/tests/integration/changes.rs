use std::os::unix::ffi::OsStrExt;

use hive_protocol::{
    ChangedFile, Control, DiffBase, FileClass, FileStatus, LineSide, MovedBlock, MovedEnd, Role,
    SeenMark, Staged,
};

use crate::common::{Conn, stop};
use crate::worktree::Repo;

async fn changes(conn: &mut Conn, path: &str) -> Control {
    let path = path.to_owned();
    let base = DiffBase::Branch;
    conn.send(0, Control::ListChanges { path, base }).await;
    conn.control().await.1
}

async fn follow(conn: &mut Conn, path: &str) {
    let path = path.to_owned();
    conn.send(0, Control::AddProject { path }).await;
    assert!(matches!(
        conn.control().await.1,
        Control::ProjectAdded { .. }
    ));
}

fn file(path: &str, status: FileStatus, added: Option<u64>, removed: Option<u64>) -> ChangedFile {
    ChangedFile {
        path: path.into(),
        status,
        old_path: None,
        added,
        removed,
        // What these tests stage is what `git add` and `git mv` made (27.6).
        staged: Some(match status {
            FileStatus::Added | FileStatus::Renamed => Staged::Yes,
            _ => Staged::No,
        }),
        seen: None,
        // By their names, all these tests need (37.14).
        class: if path.ends_with(".txt") {
            FileClass::Docs
        } else {
            FileClass::Code
        },
        since_seen: false,
    }
}

/// The blocks that moved in a file's diff (37.16), of the very texts `open_file` answers with.
#[tokio::test]
async fn a_moved_block_is_told_at_both_ends_of_the_texts_shown() {
    let total = "fn total(items: &[Item]) -> u32 {\n    items.iter().map(price).sum()\n}\n";
    let repo = Repo::new();
    repo.commit("a.rs", &format!("mod b;\n\n{total}"));
    repo.write("a.rs", "mod b;\n");
    repo.write("b.rs", total);
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let worktree = repo.root.display().to_string();
    follow(&mut app, &worktree).await;
    let block = |side, line, path: &str, there| MovedBlock {
        side,
        line,
        lines: 3,
        other: MovedEnd {
            path: path.into(),
            old_path: None,
            line: there,
        },
        changed: false,
    };
    for (path, want) in [
        ("a.rs", block(LineSide::Base, 3, "b.rs", 1)),
        ("b.rs", block(LineSide::Worktree, 1, "a.rs", 3)),
    ] {
        let (worktree, path, base) = (worktree.clone(), path.to_owned(), DiffBase::Head);
        let open = Control::OpenFile {
            worktree: worktree.clone(),
            path: path.clone(),
            base: base.clone(),
            since_seen: false,
        };
        app.send(0, open).await;
        let (_, shown) = app.control().await;
        let Control::File {
            version,
            base_version,
            ..
        } = shown
        else {
            panic!("{shown:?}")
        };
        let ask = Control::GetMoved {
            worktree: worktree.clone(),
            path: path.clone(),
            base: base.clone(),
        };
        app.send(0, ask).await;
        let told = Control::Moved {
            worktree,
            path,
            base,
            version,
            base_version,
            blocks: vec![want],
            too_large: 0,
            error: None,
        };
        assert_eq!(app.control().await, (0, told));
    }
    stop(daemon);
}

#[tokio::test]
async fn a_worktree_lists_what_differs_from_head() {
    let repo = Repo::new();
    repo.commit(".gitignore", "*.log\n");
    repo.commit("a.txt", "1\n2\n3\n");
    repo.commit("c.txt", "gone\n");
    repo.commit("old name.txt", "r\n");
    repo.commit("img.bin", "\0\x01");
    repo.write("a.txt", "1\nTWO\n3\n4\n");
    repo.write("n.txt", "n\n");
    repo.git(&["add", "n.txt"]);
    std::fs::remove_file(repo.root.join("c.txt")).unwrap();
    repo.git(&["mv", "old name.txt", "new name.txt"]);
    repo.write("img.bin", "\0\x02");
    repo.write("u dir/u.txt", "u1\nu2");
    repo.write("x.log", "ignored\n");
    // A name that is not UTF-8 (macOS refuses to create one).
    let not_utf8 = cfg!(target_os = "linux");
    if not_utf8 {
        let odd = std::ffi::OsStr::from_bytes(b"odd\xff");
        std::fs::write(repo.root.join(odd), "z\n").unwrap();
    }
    let root = repo.root.display().to_string();

    let daemon = repo.env.daemon();
    let mut conn = repo.env.connect(Role::App).await;
    // Only a worktree of a followed project.
    let refused = changes(&mut conn, &root).await;
    let error = format!("{root} is not a worktree of a followed project");
    assert_eq!(
        refused,
        Control::Changes {
            base: DiffBase::Head,
            branch: None,
            base_error: None,
            path: root.clone(),
            files: vec![],
            added: 0,
            removed: 0,
            error: Some(error),
            turns: vec![],
            seen_by: vec![],
            not_marked: None,
        }
    );
    follow(&mut conn, &root).await;

    // The main worktree is compared with HEAD, whatever the base asked.
    let no_branch =
        Some("No branch to compare with: this is the main worktree, or it is detached".to_owned());
    let mut renamed = file("new name.txt", FileStatus::Renamed, Some(0), Some(0));
    renamed.old_path = Some("old name.txt".into());
    renamed.class = FileClass::Renamed;
    assert_eq!(
        changes(&mut conn, &root).await,
        Control::Changes {
            base: DiffBase::Head,
            branch: None,
            base_error: no_branch.clone(),
            path: root.clone(),
            files: vec![
                file("a.txt", FileStatus::Modified, Some(2), Some(1)),
                file("c.txt", FileStatus::Deleted, Some(0), Some(1)),
                file("img.bin", FileStatus::Modified, None, None),
                file("n.txt", FileStatus::Added, Some(1), Some(0)),
                renamed,
                file("odd\u{fffd}", FileStatus::Untracked, Some(1), Some(0)),
                file("u dir/u.txt", FileStatus::Untracked, Some(2), Some(0)),
            ]
            .into_iter()
            .filter(|f| not_utf8 || f.path != "odd\u{fffd}")
            .collect(),
            added: 5 + u64::from(not_utf8),
            removed: 2,
            error: None,
            turns: vec![],
            seen_by: vec![],
            not_marked: None,
        }
    );

    // Before the first commit everything is new.
    let fresh = repo.env.path("home/fresh");
    std::fs::create_dir(&fresh).unwrap();
    let fresh = fresh.canonicalize().unwrap();
    repo.git_in(&fresh, &["init", "-q", "-b", "main"]);
    std::fs::write(fresh.join("staged.txt"), "s\n").unwrap();
    repo.git_in(&fresh, &["add", "staged.txt"]);
    std::fs::write(fresh.join("loose.txt"), "l\n").unwrap();
    let fresh = fresh.display().to_string();
    follow(&mut conn, &fresh).await;
    assert_eq!(
        changes(&mut conn, &fresh).await,
        Control::Changes {
            base: DiffBase::Head,
            branch: None,
            base_error: no_branch,
            path: fresh.clone(),
            files: vec![
                file("loose.txt", FileStatus::Untracked, Some(1), Some(0)),
                file("staged.txt", FileStatus::Added, Some(1), Some(0)),
            ],
            added: 2,
            removed: 0,
            error: None,
            turns: vec![],
            seen_by: vec![],
            not_marked: None,
        }
    );

    // A worktree that vanished answers why.
    std::fs::remove_dir_all(repo.root.join(".git")).unwrap();
    let Control::Changes { files, error, .. } = changes(&mut conn, &root).await else {
        panic!("expected changes")
    };
    assert_eq!(files, vec![]);
    assert!(error.is_some());
    drop(conn);
    stop(daemon);
}

/// Each changed file's path and seen mark (27.1).
fn marks(reply: Control) -> Vec<(String, Option<SeenMark>)> {
    let Control::Changes { files, base, .. } = reply else {
        panic!("expected changes: {reply:?}")
    };
    assert_eq!(base, DiffBase::Branch);
    files.into_iter().map(|f| (f.path, f.seen)).collect()
}

/// The base side of the file `path` of `worktree`, asked since it was seen or not (37.12), and
/// whether it was answered so.
async fn open(
    conn: &mut Conn,
    worktree: &str,
    path: &str,
    since_seen: bool,
) -> (Option<String>, Option<bool>) {
    let open = Control::OpenFile {
        worktree: worktree.into(),
        path: path.into(),
        base: DiffBase::Branch,
        since_seen,
    };
    conn.send(0, open).await;
    match conn.control().await.1 {
        Control::File {
            base, since_seen, ..
        } => (base, since_seen),
        other => panic!("expected file: {other:?}"),
    }
}

#[tokio::test]
async fn seen_marks_are_kept_invalidated_and_dropped_with_the_worktree() {
    let repo = Repo::new();
    assert!(repo.hive(&["create", "a"]).status.success());
    let root = repo.root.display().to_string();
    let wt = format!("{root}/.claude/worktrees/a");
    std::fs::write(format!("{wt}/README"), "changed").unwrap();
    std::fs::write(format!("{wt}/new.txt"), "n\n").unwrap();
    let mut daemon = repo.env.daemon();
    let mut conn = repo.env.connect(Role::App).await;
    follow(&mut conn, &root).await;

    let mark = Control::MarkSeen {
        path: wt.clone(),
        base: DiffBase::Branch,
        files: vec!["README".into(), "nope".into()],
        seen: true,
        shown: None,
    };
    conn.send(0, mark).await;
    let seen = Some(SeenMark::Seen);
    let expected = vec![("README".to_owned(), seen), ("new.txt".to_owned(), None)];
    assert_eq!(marks(conn.control().await.1), expected);
    // In Hive's folder, kept across a restart.
    let file = repo.env.path("data/hive/seen.json");
    assert!(std::fs::read_to_string(&file).unwrap().contains(&wt));
    drop(conn);
    stop(daemon);
    // What no mark names (left by a crash) goes at the next start.
    let left = repo.env.path("data/hive/seen/copy-3");
    std::fs::write(&left, "left").unwrap();
    daemon = repo.env.daemon();
    let mut conn = repo.env.connect(Role::App).await;
    assert_eq!(marks(changes(&mut conn, &wt).await), expected);
    crate::common::wait_until(|| !left.exists());

    // A new change to it: changed since seen.
    std::fs::write(format!("{wt}/README"), "changed again").unwrap();
    let changed = vec![
        ("README".to_owned(), Some(SeenMark::Changed)),
        ("new.txt".to_owned(), None),
    ];
    let Control::Changes { files, .. } = changes(&mut conn, &wt).await else {
        panic!("expected changes")
    };
    assert_eq!(marks(changes(&mut conn, &wt).await), changed);
    // Offered since it was seen (37.12), and compared with that text when asked.
    let offered: Vec<bool> = files.iter().map(|f| f.since_seen).collect();
    assert_eq!(offered, [true, false]);
    assert_eq!(
        open(&mut conn, &wt, "README", false).await,
        (Some("hello".to_owned()), None)
    );
    let was = Some("changed".to_owned());
    assert_eq!(
        open(&mut conn, &wt, "README", true).await,
        (was, Some(true))
    );
    // Never seen: its base, said not to be what was asked.
    assert_eq!(
        open(&mut conn, &wt, "new.txt", true).await,
        (None, Some(false))
    );
    // Marked as it was shown, not as an agent left it since: said, and the mark stays.
    let shown = |version: &str| Control::MarkSeen {
        path: wt.clone(),
        base: DiffBase::Branch,
        files: vec!["README".into()],
        seen: true,
        shown: Some(version.into()),
    };
    conn.send(0, shown("an older version")).await;
    let refused = conn.control().await.1;
    let Control::Changes { not_marked, .. } = &refused else {
        panic!("{refused:?}")
    };
    assert_eq!(not_marked.as_deref(), Some("README"));
    assert_eq!(marks(refused), changed);
    let texts = || std::fs::read_dir(repo.env.path("data/hive/seen")).map_or(0, Iterator::count);
    assert_eq!(texts(), 1);

    // Removed, the worktree takes its marks along, and their texts.
    let remove = Control::RemoveWorktree {
        path: wt.clone(),
        force: true,
    };
    conn.send(0, remove).await;
    let removed = conn.control().await.1;
    assert!(
        matches!(removed, Control::WorktreeRemoved { .. }),
        "{removed:?}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
    assert_eq!(texts(), 0);
    drop(conn);
    stop(daemon);
}

#[tokio::test]
async fn a_colocated_jj_repository_compares_its_worktrees_with_its_trunk() {
    // What jj leaves (28.11, 28.26), made with git alone: `.jj/` beside `.git`, the main
    // worktree detached at its last change, the `main` bookmark exported and lagging.
    let repo = Repo::new();
    assert!(repo.hive(&["create", "a"]).status.success());
    let root = repo.root.display().to_string();
    let wt = format!("{root}/.claude/worktrees/a");
    let a = std::path::PathBuf::from(&wt);
    std::fs::write(a.join("agent.txt"), "1\n2\n").unwrap();
    repo.git_in(&a, &["add", "agent.txt"]);
    repo.git_in(&a, &["commit", "-q", "-m", "agent"]);
    repo.git(&["switch", "-q", "--detach"]);
    repo.commit("work.txt", "w\n");
    repo.write(".jj/.gitignore", "/*\n");
    let daemon = repo.env.daemon();
    let mut conn = repo.env.connect(Role::App).await;
    conn.send(0, Control::AddProject { path: root.clone() })
        .await;
    let Control::ProjectAdded { project } = conn.control().await.1 else {
        panic!("expected the project")
    };
    assert_eq!((project.jj, project.trunk.as_deref()), (true, Some("main")));
    let counts = |path: &str| {
        let w = project.worktrees.iter().find(|w| w.path == path).unwrap();
        let s = w.status.clone().expect("a status");
        (w.branch.clone(), s.ahead, s.behind, s.merged)
    };
    assert_eq!(counts(&root), (None, None, None, false));
    let branch = Some("worktree-a".to_owned());
    assert_eq!(counts(&wt), (branch, Some(1), Some(0), false));

    // "Compare with: branch" lists the agent's commit, against the trunk.
    let Control::Changes {
        base,
        branch,
        base_error,
        files,
        ..
    } = changes(&mut conn, &wt).await
    else {
        panic!("expected changes")
    };
    let expected = (DiffBase::Branch, Some("main".into()), None);
    assert_eq!((base, branch, base_error), expected);
    let paths: Vec<_> = files.into_iter().map(|f| f.path).collect();
    assert_eq!(paths, ["agent.txt"]);
    drop(conn);
    stop(daemon);
}

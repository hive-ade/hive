//! The diff since an agent's last turn and since a chosen commit (27.2), through the real
//! service: hooks fired by `hive hook` as Claude Code's wrapper fires them, from a terminal
//! running a stand-in `claude` (never the real one).

use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use hive_protocol::{
    ChangedFile, Control, DiffBase, FileClass, FileStatus, PastTurn, RestoreChange, RestoreFrom,
    Role, Staged,
};
use serde_json::json;

use crate::common::Conn;
use crate::worktree::Repo;

/// Runs `hive hook <event>` from terminal 1 with `payload` on stdin, as the wrapper does.
fn fire(repo: &Repo, event: &str, payload: serde_json::Value) {
    let mut child = repo
        .env
        .hive()
        .args(["hook", event])
        .env("HIVE_TERMINAL_ID", "1")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(payload.to_string().as_bytes()).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

/// Follows the project at `path`, once the service has added it.
async fn follow(app: &mut Conn, path: String) {
    app.send(0, Control::AddProject { path }).await;
    while !matches!(app.control().await, (0, Control::ProjectAdded { .. })) {}
}

/// The next `changes` of `path` against `base`, other messages skipped.
async fn changes(app: &mut Conn, path: &str, base: &DiffBase) -> Control {
    let (path, base) = (path.to_owned(), base.clone());
    app.send(0, Control::ListChanges { path, base }).await;
    loop {
        if let (0, changes @ Control::Changes { .. }) = app.control().await {
            return changes;
        }
    }
}

/// The `changes` of `path` against `base` once `ready` holds for them (the snapshot runs in the
/// background), asked at most 200 times.
async fn changes_once(
    app: &mut Conn,
    path: &str,
    base: &DiffBase,
    ready: impl Fn(&Control) -> bool,
) -> Control {
    for _ in 0..200 {
        let listed = changes(app, path, base).await;
        if ready(&listed) {
            return listed;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the changes never became ready");
}

fn turns(changes: &Control) -> Vec<String> {
    match changes {
        Control::Changes { turns, .. } => turns.iter().map(|t| t.session.clone()).collect(),
        _ => vec![],
    }
}

/// Every file under `dir` with its bytes; objects' bytes only (git may refresh their times).
fn files(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push((path.clone(), std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

#[tokio::test]
async fn the_diff_since_an_agents_last_turn_shows_only_what_changed_since() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    repo.commit("a.txt", "a\n");
    let fake = repo.env.fake_claude("home/claude");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let path = root.clone();
    follow(&mut app, path).await;
    app.open_terminal(1, &repo.root).await;
    app.input(1, &format!("'{}'\r", fake.display())).await;
    // Before the turn: the user's own edit, staged, and an untracked file.
    repo.write("a.txt", "a\nuser\n");
    repo.git(&["add", "a.txt"]);
    repo.write("notes.txt", "n\n");
    let git_before = files(&repo.root.join(".git"));
    fire(
        &repo,
        "SessionStart",
        json!({"session_id": "s1", "cwd": root}),
    );
    fire(
        &repo,
        "UserPromptSubmit",
        json!({"session_id": "s1", "cwd": root}),
    );
    let turn = DiffBase::Turn {
        session: "s1".into(),
    };
    let ready = |c: &Control| turns(c) == ["s1"];
    changes_once(&mut app, &root, &turn, ready).await;
    // The turn: an edit, a new file, and the untracked file changed.
    repo.write("a.txt", "a\nuser\nagent\n");
    repo.write("b.txt", "b\n");
    repo.write("notes.txt", "n\nmore\n");
    let edit = json!({"session_id": "s1", "cwd": root, "tool_name": "Edit"});
    fire(&repo, "PostToolUse", edit);
    let file = |path: &str, status, staged| ChangedFile {
        path: path.into(),
        status,
        old_path: None,
        added: Some(1),
        removed: Some(0),
        staged: Some(staged),
        seen: None,
        class: FileClass::Docs,
        since_seen: false,
    };
    let Control::Changes {
        base,
        base_error,
        files: listed,
        turns: listed_turns,
        ..
    } = changes(&mut app, &root, &turn).await
    else {
        unreachable!()
    };
    assert_eq!((base, base_error), (turn.clone(), None));
    assert_eq!(
        listed,
        [
            // What of each is staged (27.6): the user's staged edit, changed again since.
            file("a.txt", FileStatus::Modified, Staged::Partly),
            file("b.txt", FileStatus::Added, Staged::No),
            file("notes.txt", FileStatus::Modified, Staged::No),
        ]
    );
    assert!(!listed_turns[0].late);
    // The open file's base is its text at the turn's start.
    let open = Control::OpenFile {
        worktree: root.clone(),
        path: "a.txt".into(),
        base: turn.clone(),
        since_seen: false,
    };
    app.send(0, open).await;
    let file = loop {
        if let (0, file @ Control::File { .. }) = app.control().await {
            break file;
        }
    };
    let Control::File { content, base, .. } = file else {
        unreachable!()
    };
    assert_eq!(content.as_deref(), Some("a\nuser\nagent\n"));
    assert_eq!(base.as_deref(), Some("a\nuser\n"));
    // Nothing of the user's `.git` changed: not the index, no file added.
    let git_after = files(&repo.root.join(".git"));
    assert_eq!(git_after, git_before);

    // A commit picked: the commits listed, then the diff from the one before the last.
    app.send(0, Control::ListCommits { path: root.clone() })
        .await;
    let commits = loop {
        if let (0, Control::Commits { commits, .. }) = app.control().await {
            break commits;
        }
    };
    let subjects: Vec<&str> = commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["a.txt", "README"]);
    let picked = DiffBase::Commit {
        id: commits[1].id.clone(),
    };
    let Control::Changes {
        base,
        files: listed,
        ..
    } = changes(&mut app, &root, &picked).await
    else {
        unreachable!()
    };
    assert_eq!(base, picked);
    let names: Vec<&str> = listed.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(names, ["a.txt", "b.txt", "notes.txt"]);

    // The session ends: its last turn is no base any more, and falls back to HEAD (the history
    // still has it).
    fire(
        &repo,
        "SessionEnd",
        json!({"session_id": "s1", "cwd": root}),
    );
    let gone = changes_once(&mut app, &root, &turn, |c| turns(c).is_empty()).await;
    let Control::Changes {
        base, base_error, ..
    } = gone
    else {
        unreachable!()
    };
    assert_eq!(base, DiffBase::Head);
    assert_eq!(
        base_error.as_deref(),
        Some("No snapshot of this agent's last turn in this worktree")
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_snapshot_taken_sends_the_watched_worktrees_changes_again() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let path = root.clone();
    follow(&mut app, path).await;
    app.open_terminal(1, &repo.root).await;
    let turn = DiffBase::Turn {
        session: "s1".into(),
    };
    let watch = Control::WatchWorktree {
        path: root.clone(),
        base: turn.clone(),
    };
    app.send(0, watch).await;
    // A session id that fits no ref gets no snapshot (the service says why in its log).
    fire(
        &repo,
        "SessionStart",
        json!({"session_id": "bad id", "cwd": root}),
    );
    fire(
        &repo,
        "UserPromptSubmit",
        json!({"session_id": "bad id", "cwd": root}),
    );
    fire(
        &repo,
        "SessionStart",
        json!({"session_id": "s1", "cwd": root}),
    );
    fire(
        &repo,
        "UserPromptSubmit",
        json!({"session_id": "s1", "cwd": root}),
    );
    // Unasked: the watched worktree's changes once the snapshot is there.
    loop {
        let (_, message) = app.control().await;
        if let Control::Changes { turns, base, .. } = message
            && !turns.is_empty()
        {
            assert_eq!(turns.len(), 1);
            assert_eq!((turns[0].session.as_str(), base), ("s1", turn));
            break;
        }
    }
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// Asks `request` of the owner's app and answers the first message `is` takes.
async fn ask<T>(app: &mut Conn, request: Control, is: impl Fn(Control) -> Option<T>) -> T {
    app.send(0, request).await;
    loop {
        if let Some(answer) = is(app.control().await.1) {
            return answer;
        }
    }
}

fn restored(message: Control) -> Option<(u64, Option<u64>, bool, Option<String>)> {
    match message {
        Control::Restored {
            files,
            save,
            undone,
            error,
            ..
        } => Some((files, save, undone, error)),
        _ => None,
    }
}

/// The turns kept of `path`, once there are `n`, asked at most 200 times.
async fn history(app: &mut Conn, path: &str, n: usize) -> Vec<PastTurn> {
    let list = Control::ListTurns { path: path.into() };
    for _ in 0..200 {
        let turns = ask(app, list.clone(), |m| match m {
            Control::Turns { turns, .. } => Some(turns),
            _ => None,
        });
        let turns = turns.await;
        if turns.len() == n {
            return turns;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the turns never came");
}

/// Waits until what each of the `n` turns kept proves of its files is noted, which a turn's
/// listing does not wait for: a file edited before that is not restored.
async fn proven(repo: &Repo, n: usize) {
    let noted = || {
        let stores = std::fs::read_dir(repo.env.path("data/hive/snapshots")).unwrap();
        let records = stores.map(|store| store.unwrap().path().join("turns.json"));
        let turns = records.filter_map(|record| {
            let record: serde_json::Value =
                serde_json::from_slice(&std::fs::read(record).ok()?).ok()?;
            Some(record["turns"].as_array()?.clone())
        });
        turns
            .flatten()
            .filter(|turn| turn["proof"].is_string())
            .count()
    };
    for _ in 0..200 {
        if noted() == n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the turns were never compared");
}

// 37.13: from the prompts to the history, the diff of an earlier turn, a restore refused while
// the agent works, the restore, its undo, and what is left once the session ended.
#[tokio::test]
async fn an_earlier_turn_is_listed_compared_with_restored_and_undone() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    repo.commit("a.txt", "a\n");
    let fake = repo.env.fake_claude("home/claude");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, root.clone()).await;
    app.open_terminal(1, &repo.root).await;
    app.input(1, &format!("'{}'\r", fake.display())).await;
    let hook = |event: &str, extra: serde_json::Value| {
        let mut payload = json!({"session_id": "s1", "cwd": root});
        for (key, value) in extra.as_object().unwrap() {
            payload[key] = value.clone();
        }
        fire(&repo, event, payload);
    };
    hook("SessionStart", json!({}));
    hook("UserPromptSubmit", json!({"prompt": "First\nmore"}));
    history(&mut app, &root, 1).await;
    proven(&repo, 1).await;
    repo.write("a.txt", "agent\n");
    repo.write("new.txt", "n\n");
    hook("UserPromptSubmit", json!({"prompt": "Second"}));
    let turns = history(&mut app, &root, 2).await;
    let shown = |t: &PastTurn| (t.n, t.prompt.clone(), t.files.clone().unwrap().paths);
    assert_eq!(
        turns.iter().map(shown).collect::<Vec<_>>(),
        [
            (2, Some("Second".into()), vec![]),
            (
                1,
                Some("First…".into()),
                vec!["a.txt".to_owned(), "new.txt".to_owned()]
            ),
        ]
    );
    let past = DiffBase::PastTurn {
        session: "s1".into(),
        n: 1,
    };
    let Control::Changes {
        base, files: diff, ..
    } = changes(&mut app, &root, &past).await
    else {
        unreachable!()
    };
    let names: Vec<&str> = diff.iter().map(|f| f.path.as_str()).collect();
    assert_eq!((base, names), (past, vec!["a.txt", "new.txt"]));

    let from = RestoreFrom::Turn {
        session: "s1".into(),
        n: Some(1),
    };
    let plan = || Control::PlanRestore {
        path: root.clone(),
        from: from.clone(),
        file: None,
    };
    let planned = |message| match message {
        Control::RestorePlan {
            files,
            token,
            error,
            ..
        } => Some((files, token, error)),
        _ => None,
    };
    // The agent works.
    let (files_of, _, error) = ask(&mut app, plan(), planned).await;
    assert!(files_of.is_empty());
    assert!(
        error
            .unwrap()
            .starts_with("An agent works in this worktree")
    );
    hook("Stop", json!({}));
    let git_before = files(&repo.root.join(".git"));
    let mut answer = ask(&mut app, plan(), planned).await;
    for _ in 0..200 {
        if answer.2.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        answer = ask(&mut app, plan(), planned).await;
    }
    let (files_of, token, error) = answer;
    let changed: Vec<_> = files_of
        .iter()
        .map(|f| (f.path.as_str(), f.change))
        .collect();
    let expected = [
        ("new.txt", RestoreChange::Delete),
        ("a.txt", RestoreChange::Write),
    ];
    let mut sorted = changed.clone();
    sorted.sort_by_key(|(path, _)| std::cmp::Reverse(*path));
    assert_eq!((sorted, error), (expected.to_vec(), None));
    let restore = Control::Restore {
        path: root.clone(),
        from: from.clone(),
        file: None,
        token: token.clone(),
    };
    let (files_changed, save, undone, error) = ask(&mut app, restore.clone(), restored).await;
    assert_eq!((files_changed, undone, error), (2, false, None));
    let read = |name: &str| std::fs::read_to_string(repo.root.join(name)).ok();
    assert_eq!((read("a.txt"), read("new.txt")), (Some("a\n".into()), None));
    // The list it was agreed to is spent.
    let (_, none, _, error) = ask(&mut app, restore, restored).await;
    assert_eq!(none, None);
    assert!(error.unwrap().contains("changed since the list"));
    let undo = Control::UndoRestore {
        path: root.clone(),
        save: save.unwrap(),
    };
    let (files_changed, _, undone, error) = ask(&mut app, undo, restored).await;
    assert_eq!((files_changed, undone, error), (2, true, None));
    let both = (Some("agent\n".into()), Some("n\n".into()));
    assert_eq!((read("a.txt"), read("new.txt")), both);
    assert_eq!(files(&repo.root.join(".git")), git_before);

    // The session ends: its turns stay in the history.
    hook("SessionEnd", json!({}));
    let turn = DiffBase::Turn {
        session: "s1".into(),
    };
    changes_once(&mut app, &root, &turn, turns_none).await;
    assert_eq!(history(&mut app, &root, 2).await[1].n, 1);
    drop(app);
    assert!(daemon.wait_exit().success());
}

// 37.13: the turns follow a worktree renamed in Hive, and go with it when it is removed.
#[tokio::test]
async fn turns_follow_a_renamed_worktree_and_go_with_a_removed_one() {
    let repo = Repo::new();
    assert!(repo.hive(&["create", "a"]).status.success());
    let of = |name: &str| format!("{}/.claude/worktrees/{name}", repo.root.display());
    let fake = repo.env.fake_claude("home/claude");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, repo.root.display().to_string()).await;
    app.open_terminal(1, Path::new(&of("a"))).await;
    app.input(1, &format!("'{}'\r", fake.display())).await;
    let payload = json!({"session_id": "s1", "cwd": of("a"), "prompt": "Go"});
    for event in ["SessionStart", "UserPromptSubmit"] {
        fire(&repo, event, payload.clone());
    }
    history(&mut app, &of("a"), 1).await;
    app.send(1, Control::CloseTerminal).await;
    while !matches!(app.control().await, (1, Control::TerminalExited { .. })) {}
    let rename = Control::RenameWorktree {
        path: of("a"),
        name: "b".into(),
    };
    ask(&mut app, rename, |m| match m {
        Control::WorktreeRenamed { .. } => Some(()),
        Control::RenameWorktreeFailed { message, .. } => panic!("{message}"),
        _ => None,
    })
    .await;
    let kept = history(&mut app, &of("b"), 1).await;
    assert_eq!(kept[0].prompt.as_deref(), Some("Go"));
    let stores = || {
        let folder = std::fs::read_dir(repo.env.path("data/hive/snapshots"));
        let of_repo = folder.unwrap().map(|e| e.unwrap().path().join("store.git"));
        of_repo.filter(|store| store.exists()).count()
    };
    assert_eq!(stores(), 1);
    let remove = Control::RemoveWorktree {
        path: of("b"),
        force: true,
    };
    ask(&mut app, remove, |m| match m {
        Control::WorktreeRemoved { .. } => Some(()),
        Control::RemoveWorktreeFailed { message, .. } => panic!("{message}"),
        _ => None,
    })
    .await;
    assert_eq!(stores(), 0);
    drop(app);
    assert!(daemon.wait_exit().success());
}

fn turns_none(changes: &Control) -> bool {
    turns(changes).is_empty()
}

//! The resume card and the user's notes (36.12), through the real service: an agent's hooks and
//! its log, as Claude Code writes them (never the real one).

use hive_protocol::{Control, Note, NoteTarget, Role, TurnFiles};
use serde_json::json;

use crate::agents::{hook, settled};
use crate::common::{Conn, stop};
use crate::worktree::Repo;

fn on_session(id: &str, text: &str) -> Note {
    Note {
        target: NoteTarget::Session { id: id.into() },
        text: text.into(),
    }
}

fn on_worktree(path: &str, text: &str) -> Note {
    Note {
        target: NoteTarget::Worktree { path: path.into() },
        text: text.into(),
    }
}

/// Sends `note`; the answer.
async fn set(app: &mut Conn, note: Note) -> Control {
    let Note { target, text } = note;
    app.send(0, Control::SetNote { target, text }).await;
    next_notes(app).await
}

/// The next `notes` or `note_failed`, other messages skipped.
async fn next_notes(app: &mut Conn) -> Control {
    loop {
        let message = app.control().await.1;
        if matches!(message, Control::Notes { .. } | Control::NoteFailed { .. }) {
            return message;
        }
    }
}

async fn follow(app: &mut Conn, path: &str) {
    let path = path.to_owned();
    app.send(0, Control::AddProject { path }).await;
    while !matches!(app.control().await, (0, Control::ProjectAdded { .. })) {}
}

/// `message` answered by `done`, other messages (notes too) kept.
async fn until(app: &mut Conn, message: Control, done: impl Fn(&Control) -> bool) -> Vec<Control> {
    app.send(0, message).await;
    let mut seen = Vec::new();
    loop {
        let next = app.control().await.1;
        let last = done(&next);
        seen.push(next);
        if last {
            return seen;
        }
    }
}

#[tokio::test]
async fn notes_are_kept_and_follow_their_worktree_and_session() {
    let repo = Repo::new();
    assert!(repo.hive(&["create", "a"]).status.success());
    let root = repo.root.display().to_string();
    let wt = format!("{root}/.claude/worktrees/a");
    // A session run in the worktree and ended.
    let folder: String = (wt.chars())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let logs = repo.env.path("home/.claude/projects").join(folder);
    std::fs::create_dir_all(&logs).unwrap();
    let said = json!({"type": "user", "cwd": wt, "message": {"content": "hi"}});
    std::fs::write(logs.join("old.jsonl"), format!("{said}\n")).unwrap();
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;

    // Only in a followed project.
    let refused = set(&mut app, on_worktree(&wt, "x")).await;
    let message = format!("Cannot save the note: {wt} is not a worktree of a followed project");
    assert_eq!(refused, Control::NoteFailed { message });
    let refused = set(&mut app, on_session("old", "x")).await;
    let message = "Cannot save the note: no session old in the followed projects".into();
    assert_eq!(refused, Control::NoteFailed { message });
    follow(&mut app, &root).await;

    let status = repo.git(&["status", "--porcelain", "--ignored", "-uall"]);
    let mine = on_worktree(&wt, "for the demo");
    let its = on_session("old", "test the login");
    let items = vec![mine.clone()];
    assert_eq!(set(&mut app, mine.clone()).await, Control::Notes { items });
    let both = Control::Notes {
        items: vec![mine, its.clone()],
    };
    assert_eq!(set(&mut app, its).await, both);
    // In Hive's folder, never in the repository; after a restart, sent once welcomed.
    let file = repo.env.path("data/hive/notes.json");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("test the login")
    );
    assert_eq!(
        repo.git(&["status", "--porcelain", "--ignored", "-uall"]),
        status
    );
    drop(app);
    stop(daemon);
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    assert_eq!(next_notes(&mut app).await, both);
    // A reloaded UI gets them again.
    app.send(0, Control::Resync).await;
    assert_eq!(next_notes(&mut app).await, both);

    // Renamed: they move with it.
    let rename = Control::RenameWorktree {
        path: wt.clone(),
        name: "b".into(),
    };
    let renamed = |m: &Control| {
        matches!(
            m,
            Control::WorktreeRenamed { .. } | Control::RenameWorktreeFailed { .. }
        )
    };
    let wt = format!("{root}/.claude/worktrees/b");
    let seen = until(&mut app, rename, renamed).await;
    let mine = on_worktree(&wt, "for the demo");
    let moved = Control::Notes {
        items: vec![mine.clone(), on_session("old", "test the login")],
    };
    assert!(seen.contains(&moved), "{seen:?}");
    // The session's cwd is the old folder, no longer listed: its note is still known.
    let its = on_session("old", "try again");
    let items = vec![mine, its.clone()];
    assert_eq!(set(&mut app, its).await, Control::Notes { items });
    // Removed: they go.
    let remove = Control::RemoveWorktree {
        path: wt,
        force: true,
    };
    let removed = |m: &Control| matches!(m, Control::WorktreeRemoved { .. });
    let seen = until(&mut app, remove, removed).await;
    assert!(seen.contains(&Control::Notes { items: vec![] }), "{seen:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
    drop(app);
    stop(daemon);
}

#[tokio::test]
async fn a_deleted_sessions_note_and_a_removed_projects_go() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let folder: String = (root.chars())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let logs = repo.env.path("home/.claude/projects").join(folder);
    std::fs::create_dir_all(&logs).unwrap();
    let said = json!({"type": "user", "cwd": root, "message": {"content": "hi"}});
    for id in ["one", "two"] {
        std::fs::write(logs.join(format!("{id}.jsonl")), format!("{said}\n")).unwrap();
    }
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    let (one, mine) = (on_session("one", "x"), on_worktree(&root, "y"));
    set(&mut app, one.clone()).await;
    let items = vec![mine.clone(), one];
    assert_eq!(set(&mut app, mine.clone()).await, Control::Notes { items });
    // One without a note: nothing changes.
    let deleted = |m: &Control| matches!(m, Control::SessionDeleted { .. });
    let two = Control::DeleteSession { id: "two".into() };
    let seen = until(&mut app, two, deleted).await;
    let notes = |m: &Control| matches!(m, Control::Notes { .. });
    assert!(!seen.iter().any(notes), "{seen:?}");
    let one = Control::DeleteSession { id: "one".into() };
    let seen = until(&mut app, one, deleted).await;
    let left = Control::Notes { items: vec![mine] };
    assert!(seen.contains(&left), "{seen:?}");
    let remove = Control::RemoveProject { id: root };
    let removed = |m: &Control| matches!(m, Control::ProjectRemoved { .. });
    let seen = until(&mut app, remove, removed).await;
    assert!(seen.contains(&Control::Notes { items: vec![] }), "{seen:?}");
    drop(app);
    stop(daemon);
}

#[tokio::test]
async fn a_live_agents_card_shows_its_last_turn_and_its_note() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let log = repo.env.path("home/.claude/projects/-repo/s1.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let answer = json!([{"type": "text", "text": "Fixed."}]);
    let lines = [
        json!({"type": "user", "message": {"content": "fix the login"}}),
        json!({"type": "assistant", "message": {"content": answer}}),
    ];
    std::fs::write(&log, format!("{}\n{}\n", lines[0], lines[1])).unwrap();
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    app.open_terminal(1, &repo.root).await;
    let start = json!({"session_id": "s1", "cwd": root, "transcript_path": log});
    hook(&repo, &mut app, "1", "SessionStart", start).await;

    let card = async |app: &mut Conn, id: &str| {
        let ask = Control::GetResumeCard { id: id.into() };
        let is = |m: &Control| matches!(m, Control::ResumeCard { .. });
        until(app, ask, is).await.pop().unwrap()
    };
    let of = |id: &str, last: Option<(&str, &str)>, files| Control::ResumeCard {
        id: id.into(),
        prompt: last.map(|l| l.0.to_owned()),
        answer: last.map(|l| l.1.to_owned()),
        files,
    };
    // No prompt since it started: no snapshot, so no files.
    let last = Some(("fix the login", "Fixed."));
    assert_eq!(card(&mut app, "s1").await, of("s1", last, None));
    // Not a session Hive runs.
    assert_eq!(card(&mut app, "s2").await, of("s2", None, None));
    let prompt = json!({"session_id": "s1", "cwd": root});
    hook(&repo, &mut app, "1", "UserPromptSubmit", prompt).await;
    let none = Some(TurnFiles {
        paths: vec![],
        total: 0,
    });
    // The snapshot is taken in the background.
    let mut got = card(&mut app, "s1").await;
    for _ in 0..200 {
        if got == of("s1", last, none.clone()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        got = card(&mut app, "s1").await;
    }
    assert_eq!(got, of("s1", last, none));
    repo.write("src/login.rs", "x\n");
    let files = Some(TurnFiles {
        paths: vec!["src/login.rs".into()],
        total: 1,
    });
    assert_eq!(card(&mut app, "s1").await, of("s1", last, files));
    // Its note: it is in no list yet, but it runs.
    let note = on_session("s1", "ask Ana");
    let items = vec![note.clone()];
    assert_eq!(set(&mut app, note).await, Control::Notes { items });
    // An id Claude never writes, though a hook gave it to a live agent: no key of the file's.
    app.open_terminal(2, &repo.root).await;
    let start = json!({"session_id": "../s 2", "cwd": root});
    hook(&repo, &mut app, "2", "SessionStart", start).await;
    let refused = set(&mut app, on_session("../s 2", "x")).await;
    let message = r#"Cannot save the note: invalid session id "../s 2""#.into();
    assert_eq!(refused, Control::NoteFailed { message });
    settled(&mut app).await;
    drop(app);
    stop(daemon);
}

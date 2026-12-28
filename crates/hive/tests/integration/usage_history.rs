//! The tokens used by day, project and worktree (37.10), through the real service, over logs
//! written as Claude Code does (never the real ones).

use std::path::Path;

use hive_protocol::{Account, Control, Role};
use serde_json::json;

use crate::common::{Conn, stop};
use crate::worktree::Repo;

/// The log of the session `id`, run in `cwd` with the Claude folder `claude`: a message of
/// `input` tokens now, said twice as it grew.
fn session(claude: &Path, cwd: &str, id: &str, input: u64) {
    let folder: String = (cwd.chars())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let dir = claude.join("projects").join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let mut date = std::process::Command::new("date");
    let date = date.args(["-u", "+%Y-%m-%dT%H:%M:%S.000Z"]).output();
    let now = String::from_utf8(date.unwrap().stdout).unwrap();
    let said = |input: u64| {
        let usage = json!({"input_tokens": input, "output_tokens": 1});
        let message = json!({"id": id, "model": "claude-opus-5-5", "usage": usage});
        json!({"type": "assistant", "timestamp": now.trim(), "cwd": cwd, "requestId": "r",
            "message": message})
    };
    let first = json!({"type": "user", "cwd": cwd, "message": {"content": id}});
    let lines = format!("{first}\n{}\n{}\n", said(1), said(input));
    std::fs::write(dir.join(format!("{id}.jsonl")), lines).unwrap();
}

/// Sends `message`; the first answer that `is`, others skipped.
async fn ask(app: &mut Conn, message: Control, is: impl Fn(&Control) -> bool) -> Control {
    app.send(0, message).await;
    let answer = async {
        loop {
            let next = app.control().await.1;
            if is(&next) {
                return next;
            }
        }
    };
    let limit = std::time::Duration::from_secs(20);
    tokio::time::timeout(limit, answer).await.expect("answered")
}

/// Asks what was used over the two days around now; the answer once every log is counted.
async fn counted(app: &mut Conn, all_accounts: bool) -> Control {
    let now = hive::hook::now_ms();
    let days = vec![now - 86_400_000, now, now + 86_400_000];
    let asked = Control::GetUsageHistory { days, all_accounts };
    let whole = |m: &Control| matches!(m, Control::UsageHistory { counting: None, .. });
    ask(app, asked, whole).await
}

/// The input tokens of each worktree it says.
async fn used(app: &mut Conn, all_accounts: bool) -> Vec<(String, u64)> {
    let answer = counted(app, all_accounts).await;
    let Control::UsageHistory { projects, .. } = answer else {
        panic!("{answer:?}")
    };
    let worktrees = projects.into_iter().flat_map(|p| p.worktrees);
    worktrees.map(|w| (w.name, w.tokens.input)).collect()
}

#[tokio::test]
async fn a_deleted_and_a_moved_sessions_tokens_stay_where_they_were_used() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let (home, work) = (
        repo.env.path("home/.claude"),
        repo.env.path("home/.claude-work"),
    );
    session(&home, &root, "one", 10);
    session(&home, &root, "two", 200);
    std::fs::create_dir_all(work.join("projects")).unwrap();
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    let config_dir = add_account(&mut app, &work).await;

    // Never counted before they go: what they say is still counted.
    let delete = Control::DeleteSession { id: "one".into() };
    ask(&mut app, delete, |m| {
        matches!(m, Control::SessionDeleted { .. })
    })
    .await;
    let to = Control::MoveSession {
        id: "two".into(),
        config_dir,
    };
    ask(&mut app, to, |m| matches!(m, Control::SessionMoved { .. })).await;
    // The log now in Work's folder adds nothing: it was used as the default account.
    let main = |input| vec![("main".to_owned(), input)];
    assert_eq!(used(&mut app, false).await, main(210));
    assert_eq!(used(&mut app, true).await, main(210));
    // Kept across a restart.
    drop(app);
    stop(daemon);
    std::fs::remove_dir_all(work.join("projects")).unwrap();
    let daemon = repo.env.daemon();
    let mut app = repo.env.handshake(Role::App).await;
    assert_eq!(used(&mut app, false).await, main(210));
    // Its own folder's log says the rest.
    session(&work, &root, "three", 3000);
    assert_eq!(used(&mut app, false).await, main(210));
    assert_eq!(used(&mut app, true).await, main(3210));
    drop(app);
    stop(daemon);
}

/// Makes `work` the Claude folder of one more account; its folder, as a move asks for it.
async fn add_account(app: &mut Conn, work: &Path) -> Option<String> {
    let mut settings = hive::settings::new_install();
    let config_dir = work.display().to_string();
    settings.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: config_dir.clone(),
        hive_folder: false,
    });
    ask(app, Control::SetSettings { settings }, |m| {
        matches!(m, Control::Settings { .. })
    })
    .await;
    Some(config_dir)
}

/// Follows `root` as a project.
async fn follow(app: &mut Conn, root: &str) {
    let path = root.to_owned();
    ask(app, Control::AddProject { path }, |m| {
        matches!(m, Control::ProjectAdded { .. })
    })
    .await;
}

#[tokio::test]
async fn a_worktree_removed_before_any_count_keeps_its_tokens() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let far = repo.root.with_file_name("far").display().to_string();
    repo.git(&["worktree", "add", "-q", "-b", "far", &far]);
    let home = repo.env.path("home/.claude");
    session(&home, &far, "one", 10);
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    let remove = Control::RemoveWorktree {
        path: far.clone(),
        force: false,
    };
    ask(&mut app, remove, |m| {
        matches!(m, Control::WorktreeRemoved { .. })
    })
    .await;
    std::fs::remove_dir_all(home.join("projects")).unwrap();
    assert_eq!(used(&mut app, false).await, [("far".to_owned(), 10)]);
    drop(app);
    stop(daemon);
}

#[cfg(unix)]
#[tokio::test]
async fn a_session_deleted_before_it_could_be_counted_is_said_to_be_missing() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let home = repo.env.path("home/.claude");
    session(&home, &root, "one", 10);
    session(&home, &root, "two", 200);
    let folder = std::fs::read_dir(home.join("projects")).unwrap().next();
    let folder = folder.unwrap().unwrap().path();
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    let missing = |answer: Control| match answer {
        Control::UsageHistory { missing_ms, .. } => missing_ms.is_some(),
        _ => panic!("{answer:?}"),
    };
    let delete = async |app: &mut Conn, id: &str| {
        let delete = Control::DeleteSession { id: id.into() };
        ask(app, delete, |m| matches!(m, Control::SessionDeleted { .. })).await;
    };
    delete(&mut app, "one").await;
    assert!(!missing(counted(&mut app, false).await));
    // One of its subagents' logs cannot be read: it is deleted all the same.
    let mode = std::os::unix::fs::PermissionsExt::from_mode;
    let subagents = folder.join("two/subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    std::fs::write(subagents.join("a.jsonl"), "{}\n").unwrap();
    std::fs::set_permissions(subagents.join("a.jsonl"), mode(0)).unwrap();
    delete(&mut app, "two").await;
    assert!(!folder.join("two").exists());
    // Root reads it all the same.
    let unread = !nix::unistd::geteuid().is_root();
    assert_eq!(missing(counted(&mut app, false).await), unread);
    assert_eq!(used(&mut app, false).await, [("main".to_owned(), 210)]);
    drop(app);
    stop(daemon);
}

#[cfg(unix)]
#[tokio::test]
async fn a_session_moved_before_it_could_be_counted_is_said_to_be_missing() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let home = repo.env.path("home/.claude");
    let work = repo.env.path("home/.claude-work");
    session(&home, &root, "one", 10);
    std::fs::create_dir_all(work.join("projects")).unwrap();
    let folder = std::fs::read_dir(home.join("projects")).unwrap().next();
    // One of its subagents' logs cannot be read: it moves all the same.
    let subagents = folder.unwrap().unwrap().path().join("one/subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    let log = subagents.join("a.jsonl");
    std::fs::write(&log, "{}\n").unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode;
    std::fs::set_permissions(&log, mode(0)).unwrap();
    let daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    let config_dir = add_account(&mut app, &work).await;
    let id = "one".to_owned();
    ask(&mut app, Control::MoveSession { id, config_dir }, |m| {
        matches!(m, Control::SessionMoved { .. })
    })
    .await;
    assert!(!log.exists());
    let answer = counted(&mut app, true).await;
    let Control::UsageHistory { missing_ms, .. } = answer else {
        panic!("{answer:?}")
    };
    // Root reads it all the same.
    let unread = !nix::unistd::geteuid().is_root();
    assert_eq!(missing_ms.is_some(), unread);
    drop(app);
    stop(daemon);
}

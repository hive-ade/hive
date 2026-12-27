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
    loop {
        let next = app.control().await.1;
        if is(&next) {
            return next;
        }
    }
}

/// The input tokens of each worktree over the two days around now, once every log is counted.
async fn used(app: &mut Conn, all_accounts: bool) -> Vec<(String, u64)> {
    let now = hive::hook::now_ms();
    let days = vec![now - 86_400_000, now, now + 86_400_000];
    let asked = Control::GetUsageHistory { days, all_accounts };
    let whole = |m: &Control| matches!(m, Control::UsageHistory { counting: None, .. });
    let answer = ask(app, asked, whole).await;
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
    let added = Control::AddProject { path: root.clone() };
    ask(&mut app, added, |m| {
        matches!(m, Control::ProjectAdded { .. })
    })
    .await;
    let mut settings = hive::settings::new_install();
    let work_dir = work.display().to_string();
    settings.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: work_dir.clone(),
        hive_folder: false,
    });
    ask(&mut app, Control::SetSettings { settings }, |m| {
        matches!(m, Control::Settings { .. })
    })
    .await;

    // Never counted before they go: what they say is still counted.
    let delete = Control::DeleteSession { id: "one".into() };
    ask(&mut app, delete, |m| {
        matches!(m, Control::SessionDeleted { .. })
    })
    .await;
    let to = Control::MoveSession {
        id: "two".into(),
        config_dir: Some(work_dir),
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

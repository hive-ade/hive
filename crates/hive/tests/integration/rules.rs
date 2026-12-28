//! The user's own alert rules (37.9), through the real service: what an alert says, and that what
//! it matched goes nowhere.

use std::io::Write as _;

use hive_protocol::{AlertRules, Control, Role, Settings};
use serde_json::{Value, json};

use crate::agents::{hook, settled};
use crate::common::{Conn, Daemon};
use crate::worktree::Repo;

/// A service with its log in `daemon.log`, and an app that gave it `rules`, with the terminal 1.
async fn service(repo: &Repo, rules: Value) -> (Daemon, Conn) {
    let data = repo.env.path("data/hive");
    std::fs::create_dir_all(&data).unwrap();
    // A warning at its start, so the log read is its log.
    std::fs::write(data.join("themes"), "a file").unwrap();
    let file = std::fs::File::create(repo.env.path("daemon.log")).unwrap();
    let mut service = repo.env.hive();
    service.stdout(file.try_clone().unwrap()).stderr(file);
    let daemon = repo.env.daemon_with(&mut service);
    let mut app = repo.env.connect(Role::App).await;
    let mut settings = Settings::default();
    settings.agents.alert_rules = AlertRules(rules);
    app.send(
        0,
        Control::SetSettings {
            settings: settings.clone(),
        },
    )
    .await;
    let saved = Control::Settings {
        settings,
        problems: vec![],
    };
    assert!(settled(&mut app).await.contains(&(0, saved)));
    app.open_terminal(1, &repo.root).await;
    (daemon, app)
}

/// The rules' alerts among `seen`: the channel, the rule, its tone and its notification.
fn alerts(seen: &[(u32, Control)]) -> Vec<(u32, String, bool, bool)> {
    let alert = |(channel, message): &(u32, Control)| match message {
        Control::RuleAlert {
            id,
            rule,
            tone,
            notify,
        } => {
            assert_eq!(id, "s");
            Some((*channel, rule.clone(), *tone, *notify))
        }
        _ => None,
    };
    seen.iter().filter_map(alert).collect()
}

/// Every file under `dir` that holds `text`.
fn holding(dir: &std::path::Path, text: &str, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            holding(&entry.path(), text, found);
        } else if kind.is_file() {
            // One removed since it was listed holds nothing.
            let bytes = std::fs::read(entry.path()).unwrap_or_default();
            if bytes.windows(text.len()).any(|w| w == text.as_bytes()) {
                found.push(entry.path());
            }
        }
    }
}

#[tokio::test]
async fn an_alert_names_its_rule_and_what_matched_goes_to_no_app_log_or_file() {
    let repo = Repo::new();
    let rules = json!([
        {"name": "Keys", "when": "file", "pattern": "*.key", "tone": true, "notify": true},
        {"name": "Deploys", "when": "command", "text": "deploy --to", "notify": true},
        {"name": "Failing", "when": "failures", "count": 2},
    ]);
    let (mut daemon, mut app) = service(&repo, rules).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd, "source": "startup"});
    hook(&repo, &mut app, "1", "SessionStart", start.clone()).await;
    let call = |id: &str, tool: &str, input: Value| {
        json!({"session_id": "s", "cwd": cwd, "tool_name": tool, "tool_use_id": id,
               "tool_input": input})
    };
    // Past what the agent's row says it is doing.
    let path = format!("{cwd}/{}/MARKER.key", "a".repeat(200));
    let read = call("t1", "Read", json!({"file_path": path}));
    let deploy = call(
        "t2",
        "Bash",
        json!({"command": "deploy --to MARKER", "description": "Ship"}),
    );
    // Too large a write: its hook's end names the file.
    let written = call("t3", "Write", json!({"file_path": path, "content": "x"}));
    let mut seen = Vec::new();
    for (event, payload) in [
        ("PreToolUse", read.clone()),
        ("PostToolUseFailure", read.clone()),
        ("PreToolUse", deploy.clone()),
        ("PostToolUseFailure", deploy),
        ("PostToolUse", written),
        // Started again: no way round the minute.
        ("SessionStart", start),
        ("PreToolUse", read),
    ] {
        seen.extend(hook(&repo, &mut app, "1", event, payload).await);
    }
    // The last ones within the minute of the first.
    assert_eq!(
        alerts(&seen),
        [
            (1, "Keys".into(), true, true),
            (1, "Deploys".into(), false, true),
            (1, "Failing".into(), false, false),
        ]
    );
    let sent = format!("{seen:?}");
    assert!(sent.contains("Ship") && !sent.contains("MARKER"), "{sent}");
    drop(app);
    assert!(daemon.wait_exit().success());
    let logged = std::fs::read_to_string(repo.env.path("daemon.log")).unwrap();
    assert!(logged.contains("hive: warning"), "{logged}");
    let mut found = Vec::new();
    holding(repo.env.dir.path(), "deploy --to", &mut found);
    assert_eq!(found, [repo.env.path("data/hive/settings.json")]);
    found.clear();
    holding(repo.env.dir.path(), "MARKER", &mut found);
    assert_eq!(found, Vec::<std::path::PathBuf>::new());
}

/// The app's messages up to an `agent_usage` of `tokens`.
async fn until_used(
    app: &mut Conn,
    mut seen: Vec<(u32, Control)>,
    tokens: u64,
) -> Vec<(u32, Control)> {
    let used = |(_, message): &(u32, Control)| matches!(message, Control::AgentUsage { context_tokens, .. } if *context_tokens == tokens);
    while !seen.iter().any(used) {
        seen.push(app.control().await);
    }
    // The rules are looked at after it, in the same tick.
    seen.extend(settled(app).await);
    seen
}

#[tokio::test]
async fn a_context_rule_tells_of_what_is_used_from_now_on_not_of_a_resumed_past() {
    let repo = Repo::new();
    let rules = json!([{"name": "Full", "when": "context", "percent": 80, "tone": true}]);
    let (mut daemon, mut app) = service(&repo, rules).await;
    let cwd = repo.root.display().to_string();
    let log = repo.env.path("home/.claude/projects/-repo/s.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let turn = |id: &str, input: u64| {
        let usage = json!({"input_tokens": input, "output_tokens": 1});
        let record = json!({"type": "assistant", "message": {"id": id, "usage": usage}});
        format!("{record}\n")
    };
    for (source, want) in [("resume", 0), ("startup", 1)] {
        std::fs::write(&log, turn("m1", 170_000)).unwrap();
        let start = json!({"session_id": "s", "cwd": cwd, "transcript_path": log,
                           "source": source});
        let seen = hook(&repo, &mut app, "1", "SessionStart", start).await;
        let seen = until_used(&mut app, seen, 170_000).await;
        assert_eq!(alerts(&seen).len(), want, "{source}: {seen:?}");
        // Ended, so the next start is a new agent of the same session.
        let end = json!({"session_id": "s", "cwd": cwd, "reason": "other"});
        hook(&repo, &mut app, "1", "SessionEnd", end).await;
    }
    // Compacted, then full again.
    let start = json!({"session_id": "s", "cwd": cwd, "transcript_path": log, "source": "resume"});
    let seen = hook(&repo, &mut app, "1", "SessionStart", start).await;
    until_used(&mut app, seen, 170_000).await;
    for (id, tokens, want) in [("m2", 20_000, 0), ("m3", 180_000, 1)] {
        let mut file = std::fs::File::options().append(true).open(&log).unwrap();
        file.write_all(turn(id, tokens).as_bytes()).unwrap();
        let stop = json!({"session_id": "s", "cwd": cwd});
        let seen = hook(&repo, &mut app, "1", "Stop", stop).await;
        let seen = until_used(&mut app, seen, tokens).await;
        assert_eq!(alerts(&seen).len(), want, "{tokens}: {seen:?}");
    }
    drop(app);
    assert!(daemon.wait_exit().success());
}

use std::io::Write;
use std::process::Stdio;

use hive_protocol::AgentState::{self, *};
use hive_protocol::{
    AgentMark, Alert, BarState, Control, Effort, LaneKind, OpenSession, Role, SessionTarget, Stuck,
    SubagentState,
};
use serde_json::{Value, json};

use crate::common::Conn;
use crate::worktree::Repo;

/// Sends a hook call from terminal `terminal` as `hive hook <event>` does, and returns the
/// app's messages up to the point the service has handled it.
pub(crate) async fn hook(
    repo: &Repo,
    app: &mut Conn,
    terminal: &str,
    event: &str,
    payload: Value,
) -> Vec<(u32, Control)> {
    let sent_ns = hive::hook::monotonic_ns();
    hook_sent(repo, app, terminal, event, payload, sent_ns).await
}

/// [`hook`] stamped `sent_ns`.
async fn hook_sent(
    repo: &Repo,
    app: &mut Conn,
    terminal: &str,
    event: &str,
    payload: Value,
    sent_ns: u64,
) -> Vec<(u32, Control)> {
    let mut conn = repo.env.connect(Role::Hook).await;
    let hook = Control::Hook {
        event: event.into(),
        terminal_id: Some(terminal.into()),
        payload,
        sent_ns,
    };
    conn.send(0, hook).await;
    // The service closes a hook connection once it has handled the call.
    assert_eq!(conn.next().await, None);
    settled(app).await
}

/// The app's messages up to the answer to a `get_diagnostics` sent now, so up to everything
/// the service sent before.
pub(crate) async fn settled(app: &mut Conn) -> Vec<(u32, Control)> {
    app.send(0, Control::GetDiagnostics).await;
    let mut seen = Vec::new();
    loop {
        match app.control().await {
            (0, Control::Diagnostics { .. }) => return seen,
            other => seen.push(other),
        }
    }
}

fn merged(mut base: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

/// The message of a change into `state`: one that waits for the user alerts.
fn state(id: &str, state: AgentState, subagents: Vec<SubagentState>) -> Control {
    Control::AgentState {
        id: id.into(),
        state,
        urgency: state.urgency(),
        pending: state.pending(),
        interrupted: false,
        alert: Alert::entering(state),
        notify: state.pending(),
        subagents,
        activity: None,
        asks: None,
        asks_since_ms: None,
        since_ms: 0,
        background: vec![],
        kept: false,
        remind_at: None,
        quiet: false,
        stop: None,
        failed: state == Error,
        stuck: None,
    }
}

/// The message of an agent that finished: working or with subagents, then waiting for you.
fn finished(id: &str, subagents: Vec<SubagentState>) -> Control {
    let mut message = state(id, WaitingYou, subagents);
    if let Control::AgentState { alert, .. } = &mut message {
        *alert = Some(Alert::Finished);
    }
    message
}

fn sub(id: &str, state: AgentState) -> SubagentState {
    SubagentState {
        id: id.into(),
        agent_type: Some("Explore".into()),
        teammate_name: None,
        state,
        worktree: None,
        activity: None,
        since_ms: 0,
        model: None,
        effort: None,
        stuck: None,
    }
}

/// Runs `hive worktree <hook>` from terminal 1 and returns the app's messages up to the
/// `projects` it triggers, which the service lists once it has handled the call.
async fn worktree_hook(
    repo: &Repo,
    app: &mut Conn,
    hook: &str,
    payload: Value,
) -> Vec<(u32, Control)> {
    let mut child = repo
        .hive_cmd(&repo.root, &[hook])
        .env("HIVE_TERMINAL_ID", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(payload.to_string().as_bytes()).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
    let mut seen = Vec::new();
    loop {
        match app.control().await {
            (0, Control::Projects { .. }) => return seen,
            other => seen.push(other),
        }
    }
}

#[tokio::test]
async fn a_subagents_own_worktree_is_sent_with_it() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let worktree = |name: &str| format!("{root}/.claude/worktrees/{name}");
    let (sub_a, sub_b) = (worktree("sub-a"), worktree("sub-b"));
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    assert!(matches!(
        app.control().await,
        (0, Control::ProjectAdded { .. })
    ));
    app.open_terminal(1, &repo.root).await;
    let start = json!({"session_id": "s", "cwd": root});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let subagent = |id: &str, extra| {
        let ids = json!({"session_id": "s", "agent_id": id, "agent_type": "Explore", "cwd": root});
        merged(ids, extra)
    };
    let owning = |id: &str, path: &str| SubagentState {
        worktree: Some(path.into()),
        ..sub(id, Working)
    };
    let with = |subagents| vec![(1, state("s", WithSubagents, subagents))];
    // The worktrees subagents own where no agent runs, when they changed.
    let owned = |worktrees: &[&String]| {
        let worktrees = worktrees.iter().map(|w| w.to_string()).collect();
        (0, Control::SubagentWorktrees { worktrees })
    };
    let and = |mut seen: Vec<(u32, Control)>, more| {
        seen.push(more);
        seen
    };

    // In its agent's worktree a subagent has none of its own.
    let seen = hook(
        &repo,
        &mut app,
        "1",
        "SubagentStart",
        subagent("a", json!({})),
    )
    .await;
    assert_eq!(seen, with(vec![sub("a", Working)]));
    // A `WorktreeCreate` naming the subagent gives it the new worktree.
    let create = subagent("a", json!({"name": "sub-a"}));
    let seen = worktree_hook(&repo, &mut app, "hook-create", create).await;
    assert_eq!(seen, and(with(vec![owning("a", &sub_a)]), owned(&[&sub_a])));
    // One naming nobody: the subagent whose events come from inside it owns it.
    let create = json!({"session_id": "s", "cwd": root, "name": "sub-b"});
    assert_eq!(
        worktree_hook(&repo, &mut app, "hook-create", create).await,
        vec![]
    );
    // Hook cwds are placed resolved, so the folder exists.
    std::fs::create_dir(format!("{sub_b}/src")).unwrap();
    let inside = subagent("b", json!({"cwd": format!("{sub_b}/src")}));
    let seen = hook(&repo, &mut app, "1", "SubagentStart", inside).await;
    let both = with(vec![owning("a", &sub_a), owning("b", &sub_b)]);
    assert_eq!(seen, and(both, owned(&[&sub_a, &sub_b])));
    // A terminal of the user's in a subagent's worktree shows it too, until it closes (9.35).
    let opened = app.open_terminal(3, std::path::Path::new(&sub_b)).await;
    assert_eq!(opened.as_ref(), Some(&sub_b));
    assert_eq!(app.control().await, owned(&[&sub_a]));
    app.send(3, Control::CloseTerminal).await;
    assert_eq!(app.control().await, owned(&[&sub_a, &sub_b]));
    let exited = app.control().await;
    assert!(
        matches!(exited, (3, Control::TerminalExited { .. })),
        "{exited:?}"
    );
    // One whose shell exits at once leaves nothing behind that would hide it (9.20).
    let config = repo.env.path("config/fish");
    std::fs::create_dir_all(&config).unwrap();
    let exit = "if test \"$HIVE_TERMINAL_ID\" = 4; exec true; end\n";
    std::fs::write(config.join("config.fish"), exit).unwrap();
    let opened = app.open_terminal(4, std::path::Path::new(&sub_b)).await;
    assert_eq!(opened.as_ref(), Some(&sub_b));
    let mut seen = Vec::new();
    loop {
        match app.control().await {
            (4, Control::TerminalExited { .. }) => break,
            other => seen.push(other),
        }
    }
    seen.extend(settled(&mut app).await);
    let last = seen
        .iter()
        .rfind(|(_, m)| matches!(m, Control::SubagentWorktrees { .. }));
    assert!(
        last.is_none_or(|last| *last == owned(&[&sub_a, &sub_b])),
        "{seen:?}"
    );
    std::fs::remove_file(config.join("config.fish")).unwrap();
    // An agent of the user's own in a subagent's worktree shows it as usual, until it ends.
    app.open_terminal(2, &repo.root).await;
    let start = json!({"session_id": "s2", "cwd": sub_b});
    let seen = hook(&repo, &mut app, "2", "SessionStart", start).await;
    let placed = detected("s2", Some((&root, &sub_b)), &sub_b);
    let idle = (2, state("s2", Idle, vec![]));
    assert_eq!(seen, [(2, placed), idle, owned(&[&sub_a])]);
    let end = json!({"session_id": "s2", "cwd": sub_b});
    let seen = hook(&repo, &mut app, "2", "SessionEnd", end).await;
    let removed = (2, Control::AgentRemoved { id: "s2".into() });
    let ended = (2, state("s2", Ended, vec![]));
    assert_eq!(seen, [ended, removed, owned(&[&sub_a, &sub_b])]);
    // Removing the worktree unlinks it; the subagent leaving takes its own along.
    let remove = json!({"session_id": "s", "cwd": sub_a, "worktree_path": sub_a});
    let seen = worktree_hook(&repo, &mut app, "hook-remove", remove).await;
    let one = with(vec![sub("a", Working), owning("b", &sub_b)]);
    assert_eq!(seen, and(one, owned(&[&sub_b])));
    let seen = hook(
        &repo,
        &mut app,
        "1",
        "SubagentStop",
        subagent("b", json!({})),
    )
    .await;
    assert_eq!(seen, and(with(vec![sub("a", Working)]), owned(&[])));
    drop(app);
    assert!(daemon.wait_exit().success());
}

fn detected(id: &str, place: Option<(&str, &str)>, cwd: &str) -> Control {
    Control::AgentDetected {
        id: id.into(),
        project: place.map(|p| p.0.into()),
        worktree: place.map(|p| p.1.into()),
        cwd: Some(cwd.into()),
    }
}

#[tokio::test]
async fn agents_are_placed_by_their_cwd_and_removed_when_they_end() {
    let repo = Repo::new();
    assert!(repo.hive(&["create", "fix-a"]).status.success());
    let root = repo.root.display().to_string();
    let fix_a = format!("{root}/.claude/worktrees/fix-a");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    assert!(matches!(
        app.control().await,
        (0, Control::ProjectAdded { .. })
    ));
    // Both terminals start in the main worktree; only the payload's cwd places the agent.
    app.open_terminal(1, &repo.root).await;
    app.open_terminal(2, &repo.root).await;

    let cwd = format!("{fix_a}/src");
    std::fs::create_dir(&cwd).unwrap();
    let start = json!({"session_id": "s1", "cwd": cwd, "source": "startup"});
    let seen = hook(&repo, &mut app, "1", "SessionStart", start).await;
    let placed = detected("s1", Some((&root, &fix_a)), &cwd);
    assert_eq!(
        seen,
        vec![(1, placed.clone()), (1, state("s1", Idle, vec![]))]
    );
    // A reloaded UI (18.21) gets it again, place first.
    app.send(0, Control::Resync).await;
    assert_eq!(app.control().await, (1, placed));
    assert_eq!(app.control().await, (1, state("s1", Idle, vec![])));

    let home = repo.env.path("home").display().to_string();
    let outside = json!({"session_id": "s2", "cwd": home});
    let seen = hook(&repo, &mut app, "2", "SessionStart", outside).await;
    let placed = detected("s2", None, &home);
    assert_eq!(seen, vec![(2, placed), (2, state("s2", Idle, vec![]))]);

    // Not detected: a subagent, an unknown terminal, no session id, a terminal id that is not
    // ours. No state change: unknown or missing sessions, an unknown subagent, a notification
    // without a state.
    let ignored = [
        (
            "1",
            "SessionStart",
            json!({"session_id": "s1", "agent_id": "a", "cwd": root}),
        ),
        (
            "7",
            "SessionStart",
            json!({"session_id": "s3", "cwd": root}),
        ),
        ("1", "SessionStart", json!({"cwd": root})),
        (
            "x",
            "SessionStart",
            json!({"session_id": "s4", "cwd": root}),
        ),
        ("1", "SessionEnd", json!({"session_id": "unknown"})),
        (
            "1",
            "SessionEnd",
            json!({"session_id": "s1", "agent_id": "a"}),
        ),
        ("1", "Stop", json!({})),
        ("1", "Stop", json!({"session_id": "unknown"})),
        (
            "1",
            "Notification",
            json!({"session_id": "s1", "notification_type": "auth_success"}),
        ),
    ];
    for (terminal, event, payload) in ignored {
        let seen = hook(&repo, &mut app, terminal, event, payload.clone()).await;
        assert_eq!(seen, vec![], "{event} {payload}");
    }

    let end = json!({"session_id": "s1", "reason": "prompt_input_exit"});
    let seen = hook(&repo, &mut app, "1", "SessionEnd", end).await;
    let removed = Control::AgentRemoved { id: "s1".into() };
    assert_eq!(seen, vec![(1, state("s1", Ended, vec![])), (1, removed)]);

    // The agent's terminal exits: the agent goes first, then the terminal.
    app.input(2, "exit\r").await;
    assert_eq!(
        app.control().await,
        (2, Control::AgentRemoved { id: "s2".into() })
    );
    assert_eq!(
        app.control().await,
        (2, Control::TerminalExited { code: Some(0) })
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// Terminal `channel`'s output, read until it holds `text`; control messages are skipped.
async fn printed(app: &mut Conn, channel: u32, text: &str) {
    let mut seen = String::new();
    while !seen.contains(text) {
        let frame = app.next().await.expect("connection closed");
        if frame.kind == hive_protocol::FrameType::Terminal && frame.channel == channel {
            seen.push_str(&String::from_utf8_lossy(&frame.payload));
        }
    }
}

/// The last `agent_state` of `seen` as its state and its subagents' (name, type, state) lines.
fn team_lines(seen: &[(u32, Control)]) -> (AgentState, Vec<(Option<String>, AgentState)>) {
    let last = seen.iter().rev().find_map(|(_, message)| match message {
        Control::AgentState {
            state, subagents, ..
        } => Some((*state, subagents)),
        _ => None,
    });
    let (state, subagents) = last.expect("an agent_state");
    let lines = subagents.iter();
    let lines = lines.map(|s| (s.teammate_name.clone(), s.state));
    (state, lines.collect())
}

#[tokio::test]
async fn an_agent_team_shows_its_teammates_under_its_lead() {
    // Replays `fixtures/agent_team_synthetic.json`: synthetic until the human's recording
    // (TODO 26.10) replaces that file.
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/agent_team_synthetic.json")).unwrap();
    assert!(fixture["note"].as_str().unwrap().starts_with("SYNTHETIC"));
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let fake = repo.env.fake_claude("home/claude");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    app.input(1, &format!("echo stand-''in; '{}'\r", fake.display()))
        .await;
    printed(&mut app, 1, "stand-in").await;
    let mut steps = Vec::new();
    for call in fixture["calls"].as_array().unwrap() {
        let event = call[0].as_str().unwrap();
        let payload = merged(call[1].clone(), json!({"cwd": root}));
        steps.push(hook(&repo, &mut app, "1", event, payload).await);
    }
    let name = |n: &str| Some(n.to_owned());
    // All three at work under the lead, the lead's turn ends meanwhile, quietly.
    assert_eq!(
        team_lines(&steps[4]),
        (
            WithSubagents,
            vec![(None, Working), (None, Working), (None, Working)]
        )
    );
    assert_eq!(team_lines(&steps[6]).0, WaitingYou);
    let quiet = |step: &[(u32, Control)]| {
        !step
            .iter()
            .any(|(_, m)| matches!(m, Control::AgentState { alert: Some(_), .. }))
    };
    assert!(steps[..12].iter().all(|step| quiet(step)));
    // Each order ends with the teammate listed, idle and named, the idle ones in the order they
    // went idle. The lead's next `Stop` finishes, with no teammate working.
    let rested = vec![
        (name("researcher"), Idle),
        (name("tester"), Idle),
        (name("writer"), Idle),
    ];
    assert_eq!(team_lines(&steps[11]), (WaitingYou, rested.clone()));
    assert_eq!(team_lines(&steps[12]), (WaitingYou, rested.clone()));
    assert!(matches!(
        steps[12].as_slice(),
        [(
            1,
            Control::AgentState {
                alert: Some(Alert::Finished),
                pending: true,
                ..
            }
        )]
    ));
    // A message wakes one, which goes idle again; the list goes with the lead.
    let woken = vec![
        (name("researcher"), Idle),
        (name("tester"), Working),
        (name("writer"), Idle),
    ];
    assert_eq!(team_lines(&steps[13]), (WaitingYou, woken));
    let again = vec![
        (name("researcher"), Idle),
        (name("writer"), Idle),
        (name("tester"), Idle),
    ];
    assert_eq!(team_lines(&steps[14]), (WaitingYou, again));
    let removed = Control::AgentRemoved { id: "lead".into() };
    assert_eq!(steps[15].last(), Some(&(1, removed)));
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_subagent_that_fails_leaves_while_the_others_run_in_the_background() {
    // Replays `fixtures/failed_subagent_synthetic.json`: synthetic, from the hooks docs (27.7).
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/failed_subagent_synthetic.json")).unwrap();
    assert!(fixture["note"].as_str().unwrap().starts_with("SYNTHETIC"));
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let fake = repo.env.fake_claude("home/claude");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    app.input(1, &format!("echo stand-''in; '{}'\r", fake.display()))
        .await;
    printed(&mut app, 1, "stand-in").await;
    let mut steps = Vec::new();
    for call in fixture["calls"].as_array().unwrap() {
        let event = call[0].as_str().unwrap();
        let payload = merged(call[1].clone(), json!({"cwd": root}));
        steps.push(hook(&repo, &mut app, "1", event, payload).await);
    }
    let lines = |step: &[(u32, Control)]| {
        let last = step.iter().rev().find_map(|(_, message)| match message {
            Control::AgentState {
                state, subagents, ..
            } => Some((*state, subagents.clone())),
            _ => None,
        });
        let (state, subagents) = last.expect("an agent_state");
        let subs = subagents
            .iter()
            .map(|s| (s.id.clone(), s.agent_type.clone(), s.state));
        (state, subs.collect::<Vec<_>>())
    };
    let busy = |id: &str| (id.to_owned(), Some("general-purpose".to_owned()), Working);
    let four = vec![busy("g1"), busy("g2"), busy("g3"), busy("g4")];
    let mut five = four.clone();
    five.push(("f5".into(), None, Working));
    assert_eq!(lines(&steps[6]), (WithSubagents, five));
    // Its failure takes it off the list, not the agent into error.
    assert_eq!(lines(&steps[7]), (WithSubagents, four.clone()));
    // The lead's turn ends with the four in the background: they stay listed, and it waits
    // for you quietly (13.3), saying how many run.
    assert_eq!(lines(&steps[8]), (WaitingYou, four));
    assert!(matches!(
        steps[8].as_slice(),
        [(1, Control::AgentState { alert: None, activity: Some(doing), .. })]
            if doing == "4 background tasks"
    ));
    assert!(
        steps
            .iter()
            .flatten()
            .all(|(_, m)| !matches!(m, Control::AgentState { state: Error, .. }))
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn an_agents_background_commands_are_listed_and_end_once_they_leave_its_list() {
    // Replays `fixtures/background_synthetic.json`: synthetic until the human's recording
    // (28.8, `docs/spike/background-commands.md` section 8).
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/background_synthetic.json")).unwrap();
    assert!(fixture["note"].as_str().unwrap().starts_with("SYNTHETIC"));
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let fake = repo.env.fake_claude("home/claude");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    app.input(1, &format!("echo stand-''in; '{}'\r", fake.display()))
        .await;
    printed(&mut app, 1, "stand-in").await;
    let mut steps = Vec::new();
    for call in fixture["calls"].as_array().unwrap() {
        let event = call[0].as_str().unwrap();
        let payload = merged(call[1].clone(), json!({"cwd": root}));
        steps.push(hook(&repo, &mut app, "1", event, payload).await);
    }
    let listed = |step: &[(u32, Control)]| {
        let last = step.iter().rev().find_map(|(_, message)| match message {
            Control::AgentState { background, .. } => Some(background.clone()),
            _ => None,
        });
        let background = last.expect("an agent_state");
        let shown = background.into_iter().map(|c| {
            let ended = c.ended.map(|e| e.status);
            (c.id, c.command, c.description, ended)
        });
        shown.collect::<Vec<_>>()
    };
    let finished = |step: &[(u32, Control)]| {
        let ended = step.iter().filter_map(|(channel, message)| match message {
            Control::BackgroundFinished {
                agent,
                id,
                status,
                alert,
                notify,
                ..
            } => Some((
                *channel,
                agent.clone(),
                id.clone(),
                *status,
                *alert,
                *notify,
            )),
            _ => None,
        });
        ended.collect::<Vec<_>>()
    };
    let first = (
        "bash_1".to_owned(),
        "sleep 20; echo ok".to_owned(),
        Some("Wait, then say ok".to_owned()),
    );
    let second = (
        "bash_2".to_owned(),
        "sleep 5; exit 3".to_owned(),
        Some("Fail after 5 s".to_owned()),
    );
    let with = |(id, command, description): &(String, String, Option<String>), ended| {
        (id.clone(), command.clone(), description.clone(), ended)
    };
    assert_eq!(listed(&steps[2]), [with(&first, None)]);
    assert_eq!(listed(&steps[3]), [with(&first, None), with(&second, None)]);
    assert!(steps[..4].iter().all(|step| finished(step).is_empty()));
    // The turn ends with only the first listed: the second ended, quietly, its result unknown.
    use hive_protocol::{BackgroundAlert::Quiet, BackgroundStatus::Unknown};
    assert_eq!(
        listed(&steps[4]),
        [with(&first, None), with(&second, Some(Unknown))]
    );
    let quiet = |id: &str| (1, "bg".to_owned(), id.to_owned(), Unknown, Quiet, false);
    assert_eq!(finished(&steps[4]), [quiet("bash_2")]);
    // The finished message follows the state that lists it as ended.
    let order = steps[4]
        .iter()
        .map(|(_, m)| matches!(m, Control::AgentState { .. }));
    assert_eq!(order.collect::<Vec<_>>(), [true, false]);
    assert!(finished(&steps[5]).is_empty());
    assert_eq!(finished(&steps[6]), [quiet("bash_1")]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn clear_in_claude_ends_the_session_and_detects_the_new_one_in_the_same_terminal() {
    // `/clear` (20.3): Claude clears the screen and its scrollback, sends `SessionEnd`
    // ("clear") and then `SessionStart` ("clear") with a new session id, in the same process.
    let repo = Repo::new();
    assert!(repo.hive(&["create", "fix-a"]).status.success());
    let root = repo.root.display().to_string();
    let fix_a = format!("{root}/.claude/worktrees/fix-a");
    let fake = repo.env.fake_claude("home/claude");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    assert!(matches!(
        app.control().await,
        (0, Control::ProjectAdded { .. })
    ));
    app.open_terminal(1, std::path::Path::new(&fix_a)).await;
    let clear = "printf '\\033[2J\\033[3J\\033[H'; echo cleared-''screen";
    app.input(1, &format!("{clear}; '{}'\r", fake.display()))
        .await;
    printed(&mut app, 1, "cleared-screen").await;
    let start = |id: &str, source: &str| json!({"session_id": id, "cwd": fix_a, "source": source});
    hook(
        &repo,
        &mut app,
        "1",
        "SessionStart",
        start("old", "startup"),
    )
    .await;
    let end = |id: &str| json!({"session_id": id, "cwd": fix_a, "reason": "clear"});
    let placed = |id: &str| detected(id, Some((&root, &fix_a)), &fix_a);
    let ended = |id: &str| {
        let removed = Control::AgentRemoved { id: id.into() };
        vec![(1, state(id, Ended, vec![])), (1, removed)]
    };
    let seen = hook(&repo, &mut app, "1", "SessionEnd", end("old")).await;
    assert_eq!(seen, ended("old"));
    let seen = hook(&repo, &mut app, "1", "SessionStart", start("new", "clear")).await;
    assert_eq!(seen, [(1, placed("new")), (1, state("new", Idle, vec![]))]);
    // A second `/clear` whose two hook calls (separate processes) arrive the other way round.
    let seen = hook(
        &repo,
        &mut app,
        "1",
        "SessionStart",
        start("newer", "clear"),
    )
    .await;
    assert_eq!(
        seen,
        [(1, placed("newer")), (1, state("newer", Idle, vec![]))]
    );
    let seen = hook(&repo, &mut app, "1", "SessionEnd", end("new")).await;
    assert_eq!(seen, ended("new"));
    // One agent in the terminal: the latest session.
    app.send(0, Control::Resync).await;
    let resynced = settled(&mut app).await;
    let agents: Vec<_> = (resynced.iter())
        .filter(|(_, m)| matches!(m, Control::AgentDetected { .. }))
        .collect();
    assert_eq!(agents, [&(1, placed("newer"))]);
    // The terminal stays open and takes input: its `claude` gets it (the PTY echoes it).
    app.input(1, "typed-after-clear").await;
    printed(&mut app, 1, "typed-after-clear").await;
    let after = settled(&mut app).await;
    assert!(
        !(after.iter()).any(|(_, m)| matches!(m, Control::TerminalExited { .. })),
        "{after:?}"
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// How long an agent waits orders F8 (36.14): a reloaded page is told the same moment again.
#[tokio::test]
async fn a_reloaded_ui_is_told_the_same_since() {
    let repo = Repo::new();
    let _daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let start = json!({"session_id": "s", "cwd": repo.root.display().to_string()});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let dialog = json!({"session_id": "s", "tool_name": "Bash"});
    let seen = hook(&repo, &mut app, "1", "PermissionRequest", dialog).await;
    let asking = doing(state("s", WaitingPermission, vec![]), "Bash");
    assert_eq!(seen, [(1, asks(asking, "Bash"))]);

    let mut told = Vec::new();
    for _ in 0..2 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        app.send(0, Control::Resync).await;
        // The frame itself: `Conn::control` zeroes the times.
        told.push(loop {
            let frame = app.next().await.expect("connection closed");
            if let Ok(Control::AgentState {
                since_ms,
                asks_since_ms,
                ..
            }) = frame.to_control()
            {
                break (since_ms, asks_since_ms);
            }
        });
    }
    assert!(told[0].0 > 0 && told[0].1 > Some(0), "{told:?}");
    assert_eq!(told[0], told[1]);
}

#[tokio::test]
async fn agent_states_follow_hook_events_and_terminal_silence() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;

    let main = |extra| merged(json!({"session_id": "s"}), extra);
    let subagent = |extra| {
        let ids = json!({"session_id": "s", "agent_id": "a", "agent_type": "Explore"});
        merged(ids, extra)
    };
    let steps: [(&str, Value, Vec<Control>); 7] = [
        (
            "UserPromptSubmit",
            main(json!({})),
            vec![state("s", Working, vec![])],
        ),
        (
            "SubagentStart",
            subagent(json!({})),
            vec![state("s", WithSubagents, vec![sub("a", Working)])],
        ),
        (
            "PermissionRequest",
            // What the subagent asks to do is its activity.
            subagent(json!({"tool_name": "Bash", "tool_input": {"command": "make\nx"}})),
            vec![asks(
                state(
                    "s",
                    WaitingPermission,
                    vec![SubagentState {
                        activity: Some("make".into()),
                        ..sub("a", WaitingPermission)
                    }],
                ),
                "make…",
            )],
        ),
        // A failed tool is routine: still working, never an error.
        (
            "PostToolUseFailure",
            main(json!({"tool_name": "Bash"})),
            vec![],
        ),
        (
            "SubagentStop",
            subagent(json!({})),
            vec![state("s", Working, vec![])],
        ),
        (
            "Notification",
            main(json!({"notification_type": "permission_prompt"})),
            vec![state("s", WaitingPermission, vec![])],
        ),
        // Approved: working again (a dialog alone never decays with silence).
        (
            "PostToolUse",
            main(json!({"tool_name": "Bash"})),
            vec![state("s", Working, vec![])],
        ),
    ];
    for (event, payload, expected) in steps {
        let seen = hook(&repo, &mut app, "1", event, payload).await;
        let expected: Vec<_> = expected.into_iter().map(|m| (1, m)).collect();
        assert_eq!(seen, expected, "{event}");
    }

    // Rule 2: the terminal prints nothing for 5 s (an interrupt fires no Stop).
    let waited = std::time::Instant::now();
    assert_eq!(app.control().await, (1, finished("s", vec![])));
    assert!(waited.elapsed() >= std::time::Duration::from_secs(4));

    let seen = hook(
        &repo,
        &mut app,
        "1",
        "StopFailure",
        main(json!({"error": "x"})),
    )
    .await;
    assert_eq!(seen, vec![(1, state("s", Error, vec![]))]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn hook_events_delivered_out_of_order_apply_in_the_order_they_were_sent() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    // Two calls stamped by `hive hook` in one order reach the service in the other.
    let deliver = async |app: &mut Conn, event: &str, sent_ns| {
        let payload = json!({"session_id": "s"});
        hook_sent(&repo, app, "1", event, payload, sent_ns).await
    };
    let asking = state("s", WaitingPermission, vec![]);
    assert_eq!(
        deliver(&mut app, "PermissionRequest", 2).await,
        [(1, asking)]
    );
    // Handled, but the older event leaves the permission prompt shown.
    assert_eq!(deliver(&mut app, "PreToolUse", 1).await, []);
    // A later call of the real `hive hook` is stamped after both.
    let mut child = repo
        .env
        .hive()
        .args(["hook", "Stop"])
        .env("HIVE_TERMINAL_ID", "1")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(br#"{"session_id": "s"}"#).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
    assert_eq!(app.control().await, (1, state("s", WaitingYou, vec![])));
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_hook_stamped_far_in_the_future_never_makes_later_events_look_older() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let now = hive::hook::monotonic_ns;
    let launch = json!({"session_id": "s", "tool_name": "Bash",
        "tool_response": {"backgroundTaskId": "b1"}});
    hook(&repo, &mut app, "1", "PostToolUse", launch).await;
    // A forged stamp: its prompt and its list apply as if sent now.
    let prompt = json!({"session_id": "s"});
    hook_sent(&repo, &mut app, "1", "UserPromptSubmit", prompt, u64::MAX).await;
    let listed = json!({"session_id": "s", "background_tasks": [{"id": "b1", "type": "shell"}]});
    hook_sent(&repo, &mut app, "1", "Stop", listed, u64::MAX).await;
    // So a later turn still changes the state, and a later list still ends the command.
    let prompt = json!({"session_id": "s"});
    let working = hook_sent(&repo, &mut app, "1", "UserPromptSubmit", prompt, now()).await;
    assert!(
        working
            .iter()
            .any(|(_, m)| matches!(m, Control::AgentState { state: Working, .. }))
    );
    let empty = json!({"session_id": "s", "background_tasks": []});
    let stop = hook_sent(&repo, &mut app, "1", "Stop", empty, now()).await;
    let ended = stop.iter().filter_map(|(_, m)| match m {
        Control::BackgroundFinished { id, .. } => Some(id.as_str()),
        _ => None,
    });
    assert_eq!(ended.collect::<Vec<_>>(), ["b1"]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn an_agent_finishing_in_view_of_the_focused_window_is_not_pending() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let s = || json!({"session_id": "s"});
    let turn = async |app: &mut Conn, terminal, focused| {
        // Working when the view changes: looking at it sees nothing yet (15.6).
        hook(&repo, app, "1", "UserPromptSubmit", s()).await;
        let visible = true;
        let view = Control::View {
            terminal,
            focused,
            visible,
            worktree: None,
            tab: None,
            line: None,
            following: None,
        };
        app.send(0, view).await;
        // Answered after the view is applied: frames are handled in order.
        app.send(0, Control::ListProjects).await;
        assert!(matches!(app.control().await, (0, Control::Projects { .. })));
        hook(&repo, app, "1", "Stop", s()).await
    };
    // Seen as it finished: neither pending nor notified (it still alerts: tone and inbox).
    let finished = |pending| {
        let message = Control::AgentState {
            id: "s".into(),
            state: WaitingYou,
            urgency: WaitingYou.urgency(),
            pending,
            interrupted: false,
            alert: Some(Alert::Finished),
            notify: pending,
            subagents: vec![],
            activity: None,
            asks: None,
            asks_since_ms: None,
            since_ms: 0,
            background: vec![],
            kept: false,
            remind_at: None,
            quiet: false,
            stop: None,
            failed: false,
            stuck: None,
        };
        vec![(1, message)]
    };
    // Shown but the window is not focused, or focused on another terminal: pending as usual.
    assert_eq!(turn(&mut app, Some(1), false).await, finished(true));
    assert_eq!(turn(&mut app, Some(2), true).await, finished(true));
    assert_eq!(turn(&mut app, None, true).await, finished(true));
    assert_eq!(turn(&mut app, Some(1), true).await, finished(false));
    // Any other alert in view of the focused window is not notified either, yet pending.
    let ask = hook(&repo, &mut app, "1", "PermissionRequest", s()).await;
    let mut asking = state("s", WaitingPermission, vec![]);
    if let Control::AgentState { notify, .. } = &mut asking {
        *notify = false;
    }
    assert_eq!(ask, vec![(1, asking)]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn looking_at_an_agent_waiting_for_you_makes_it_not_pending_until_its_next_state() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let s = || json!({"session_id": "s"});
    // What a view sends before the next reply (frames are handled in order).
    let view = async |app: &mut Conn, terminal, focused| {
        let visible = true;
        let view = Control::View {
            terminal,
            focused,
            visible,
            worktree: None,
            tab: None,
            line: None,
            following: None,
        };
        app.send(0, view).await;
        app.send(0, Control::ListProjects).await;
        let mut sent = vec![];
        loop {
            match app.control().await {
                (0, Control::Projects { .. }) => return sent,
                other => sent.push(other),
            }
        }
    };
    let waiting = |pending| {
        let message = Control::AgentState {
            id: "s".into(),
            state: WaitingYou,
            urgency: WaitingYou.urgency(),
            pending,
            interrupted: false,
            alert: None,
            notify: false,
            subagents: vec![],
            activity: None,
            asks: None,
            asks_since_ms: None,
            since_ms: 0,
            background: vec![],
            kept: false,
            remind_at: None,
            quiet: false,
            stop: None,
            failed: false,
            stuck: None,
        };
        vec![(1, message)]
    };
    // It finishes out of view: pending.
    hook(&repo, &mut app, "1", "UserPromptSubmit", s()).await;
    hook(&repo, &mut app, "1", "Stop", s()).await;
    // Shown in an unfocused window: still pending, nothing sent.
    assert_eq!(view(&mut app, Some(1), false).await, []);
    // In view of the focused window: no longer pending, at once; looking away keeps it so.
    assert_eq!(view(&mut app, Some(1), true).await, waiting(false));
    assert_eq!(view(&mut app, None, true).await, []);
    // The next finish out of view is pending again.
    hook(&repo, &mut app, "1", "UserPromptSubmit", s()).await;
    let finished = hook(&repo, &mut app, "1", "Stop", s()).await;
    assert!(matches!(
        finished[..],
        [(1, Control::AgentState { pending: true, .. })]
    ));
    // A dialog stays pending in view.
    hook(&repo, &mut app, "1", "PermissionRequest", s()).await;
    assert_eq!(view(&mut app, Some(1), true).await, []);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn sessions_of_followed_projects_are_listed_located_and_deleted() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let logs = repo.env.path("home/.claude/projects").join(
        root.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>(),
    );
    std::fs::create_dir_all(&logs).unwrap();
    let outside = "0f6b3a52-1c2d-4e5f-8a9b-0c1d2e3f4a5b";
    for id in ["s", "old", outside] {
        let line =
            json!({"type": "user", "cwd": root, "message": {"content": format!("task {id}")}});
        std::fs::write(logs.join(format!("{id}.jsonl")), line.to_string()).unwrap();
    }
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    // The list the service pushes when a log or a record changes (D19.4) is no answer.
    let mut ask = async |message: Control| {
        let listing = message == Control::ListSessions;
        app.send(0, message).await;
        loop {
            match app.control().await.1 {
                Control::Sessions { .. } if !listing => {}
                answer => return answer,
            }
        }
    };
    // Only the followed projects' sessions.
    assert_eq!(
        ask(Control::ListSessions).await,
        Control::Sessions {
            sessions: vec![],
            error: None,
            truncated: false,
        }
    );
    let added = ask(Control::AddProject { path: root.clone() }).await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
    let Control::Sessions {
        sessions, error, ..
    } = ask(Control::ListSessions).await
    else {
        panic!("expected sessions")
    };
    let mut ids: Vec<_> = sessions
        .iter()
        .map(|s| (s.id.as_str(), s.running))
        .collect();
    ids.sort();
    assert_eq!(
        (ids, error),
        (vec![(outside, false), ("old", false), ("s", false)], None)
    );

    // A `claude` outside Hive that Claude's record names runs its session; a bare one
    // (no record, no arguments) runs none.
    let fake = repo.env.fake_claude("home/claude");
    let spawn = || {
        std::process::Command::new(&fake)
            .env("XDG_RUNTIME_DIR", repo.env.path("run"))
            .spawn()
            .unwrap()
    };
    let (mut recorded, mut bare) = (spawn(), spawn());
    let records = repo.env.path("home/.claude/sessions");
    std::fs::create_dir_all(&records).unwrap();
    let pid = recorded.id();
    let record = json!({"pid": pid, "sessionId": outside, "cwd": root});
    std::fs::write(records.join(format!("{pid}.json")), record.to_string()).unwrap();
    let Control::Sessions { sessions, .. } = ask(Control::ListSessions).await else {
        panic!("expected sessions")
    };
    let mut running: Vec<_> = sessions
        .iter()
        .map(|s| (s.id.as_str(), s.running))
        .collect();
    running.sort();
    assert_eq!(running, [(outside, true), ("old", false), ("s", false)]);
    for child in [&mut recorded, &mut bare] {
        child.kill().unwrap();
        child.wait().unwrap();
    }

    for target in [SessionTarget::Log, SessionTarget::Folder] {
        let located = ask(Control::LocateSession {
            id: "s".into(),
            target,
        })
        .await;
        let Control::SessionLocated { id, target: t, .. } = located else {
            panic!("expected a location: {located:?}")
        };
        assert_eq!((id.as_str(), t), ("s", target));
    }
    let Control::SessionLocated { error, .. } = ask(Control::LocateSession {
        id: "nope".into(),
        target: SessionTarget::Log,
    })
    .await
    else {
        panic!("expected a location")
    };
    assert_eq!(
        error.as_deref(),
        Some("no session nope in the followed projects")
    );

    // A running session is not deleted.
    app.open_terminal(1, &repo.root).await;
    let mut seen = hook(
        &repo,
        &mut app,
        "1",
        "SessionStart",
        json!({"session_id": "s", "cwd": root}),
    )
    .await
    .into_iter();
    // A session its hooks name runs, in Hive's terminal; the others do not. The app has a
    // list, so the changed one comes without asking (the record's change may come first).
    let expected = [(outside, false), ("old", false), ("s", true)];
    // At most the record's lists (before and after its `claude` ended), then the agent's.
    let mut lists = 0;
    loop {
        let next = match seen.next() {
            Some(message) => message,
            None => app.control().await,
        };
        let (0, Control::Sessions { sessions, .. }) = next else {
            continue;
        };
        let mut running: Vec<_> = (sessions.iter())
            .map(|s| (s.id.as_str(), s.running))
            .collect();
        running.sort();
        lists += 1;
        if running == expected {
            break;
        }
        assert!(lists < 3, "{running:?}, expected {expected:?}");
    }
    // Unchanged, the list is not sent again.
    app.send(0, Control::ListSessions).await;
    let locate = Control::LocateSession {
        id: "s".into(),
        target: SessionTarget::Log,
    };
    app.send(0, locate).await;
    loop {
        match app.control().await {
            (0, Control::SessionLocated { .. }) => break,
            (0, Control::Sessions { .. }) => panic!("an unchanged list was sent again"),
            _ => {}
        }
    }
    let mut ask = async |message: Control| {
        app.send(0, message).await;
        loop {
            if let (
                0,
                answer @ (Control::SessionDeleted { .. } | Control::DeleteSessionFailed { .. }),
            ) = app.control().await
            {
                return answer;
            }
        }
    };
    assert_eq!(
        ask(Control::DeleteSession { id: "s".into() }).await,
        Control::DeleteSessionFailed {
            id: "s".into(),
            message: "the session is running: end it first".into()
        }
    );
    assert_eq!(
        ask(Control::DeleteSession { id: "old".into() }).await,
        Control::SessionDeleted { id: "old".into() }
    );
    assert!(!logs.join("old.jsonl").exists());
    // Changed, it is: the unchanged one never comes.
    app.send(0, Control::ListSessions).await;
    let sessions = loop {
        if let (0, Control::Sessions { sessions, .. }) = app.control().await {
            break sessions;
        }
    };
    assert!(sessions.iter().all(|s| s.id != "old"), "{sessions:?}");
    // A reloaded UI asks for the projects again, and gets the list again.
    app.send(0, Control::ListProjects).await;
    app.send(0, Control::ListSessions).await;
    let again = loop {
        if let (0, Control::Sessions { sessions, .. }) = app.control().await {
            break sessions;
        }
    };
    assert_eq!(again, sessions);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_new_log_reaches_the_app_without_a_request() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let folder: String = (root.chars())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let projects = repo.env.path("home/.claude/projects");
    std::fs::create_dir_all(&projects).unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    loop {
        if let Control::ProjectAdded { .. } = app.control().await.1 {
            break;
        }
    }
    // The app asks once (its Sessions tab opens)…
    app.send(0, Control::ListSessions).await;
    loop {
        if let Control::Sessions { sessions, .. } = app.control().await.1 {
            assert_eq!(sessions, []);
            break;
        }
    }
    // …and a session started later (its log folder new too) comes without asking.
    let logs = projects.join(folder);
    std::fs::create_dir(&logs).unwrap();
    let line = json!({"type": "user", "cwd": root, "message": {"content": "later"}});
    std::fs::write(logs.join("new.jsonl"), format!("{line}\n")).unwrap();
    let sessions = loop {
        if let Control::Sessions { sessions, .. } = app.control().await.1 {
            break sessions;
        }
    };
    let ids: Vec<_> = sessions.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["new"]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn unreadable_session_logs_are_reported() {
    let repo = Repo::new();
    // Claude's `projects` is a file here: its logs cannot be listed.
    std::fs::create_dir_all(repo.env.path("home/.claude")).unwrap();
    std::fs::write(repo.env.path("home/.claude/projects"), "").unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::ListSessions).await;
    let Control::Sessions {
        sessions, error, ..
    } = app.control().await.1
    else {
        panic!("expected sessions")
    };
    assert!(sessions.is_empty());
    assert!(error.is_some_and(|e| e.contains("Not a directory")));
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn sessions_running_when_the_app_closes_are_sent_to_the_next_app() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    app.open_terminal(2, &repo.root).await;
    hook(
        &repo,
        &mut app,
        "2",
        "SessionStart",
        json!({"session_id": "b", "cwd": root}),
    )
    .await;
    hook(
        &repo,
        &mut app,
        "1",
        "SessionStart",
        json!({"session_id": "a", "cwd": root}),
    )
    .await;
    // One without a cwd cannot be resumed anywhere.
    app.open_terminal(3, &repo.root).await;
    hook(
        &repo,
        &mut app,
        "3",
        "SessionStart",
        json!({"session_id": "c"}),
    )
    .await;
    drop(app);
    assert!(daemon.wait_exit().success());
    let kept = repo.env.path("data/hive/open-sessions.json");
    assert!(kept.exists());

    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let open = |id: &str| OpenSession {
        id: id.into(),
        cwd: root.clone(),
        config_dir: None,
    };
    assert_eq!(
        app.control().await,
        (
            0,
            Control::RestoreSessions {
                sessions: vec![open("a"), open("b")]
            }
        )
    );
    assert!(!kept.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
    // Nothing ran this time: the next app resumes nothing.
    assert!(!kept.exists());
}

/// The `pending`, `alert` and `remind_at` of an `agent_state`.
fn asked_of(message: &Control) -> (bool, Option<Alert>, Option<u64>) {
    let Control::AgentState {
        pending,
        alert,
        remind_at,
        ..
    } = message
    else {
        panic!("{message:?}")
    };
    (*pending, *alert, *remind_at)
}

#[tokio::test]
async fn a_reminder_due_while_the_service_was_down_alerts_once_when_its_session_is_resumed() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let start = json!({"session_id": "a", "cwd": root});
    let mark = |mark| Control::MarkAgent {
        id: "a".into(),
        mark,
    };
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    hook(&repo, &mut app, "1", "SessionStart", start.clone()).await;
    let stop = json!({"session_id": "a"});
    hook(&repo, &mut app, "1", "Stop", stop).await;
    // Kept pending, then reminded of instead.
    app.send(0, mark(AgentMark::Keep)).await;
    assert_eq!(asked_of(&next_state(&mut app).await), (true, None, None));
    let at_ms = hive::hook::now_ms() + 2000;
    app.send(0, mark(AgentMark::Remind { at_ms })).await;
    let reminded = (false, None, Some(at_ms));
    assert_eq!(asked_of(&next_state(&mut app).await), reminded);
    // The service ends with its app, before the time: the session ends with it, not the reminder.
    drop(app);
    assert!(daemon.wait_exit().success());
    let file = repo.env.path("data/hive/reminders.json");
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(kept.contains(&at_ms.to_string()), "{kept}");
    let left = at_ms.saturating_sub(hive::hook::now_ms()).min(2000);
    tokio::time::sleep(std::time::Duration::from_millis(left)).await;

    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let (_, restore) = app.control().await;
    assert!(
        matches!(restore, Control::RestoreSessions { .. }),
        "{restore:?}"
    );
    app.open_terminal(1, &repo.root).await;
    let sent = hook(&repo, &mut app, "1", "SessionStart", start).await;
    let mut states: Vec<_> = (sent.iter())
        .filter(|(_, m)| matches!(m, Control::AgentState { .. }))
        .map(|(_, m)| asked_of(m))
        .collect();
    // As it was, then the alert, on the terminals' next tick.
    if states.len() == 1 {
        states.push(asked_of(&next_state(&mut app).await));
    }
    assert_eq!(states, [reminded, (true, Some(Alert::Waiting), None)]);
    // Its session ends: nothing is left of it.
    let end = json!({"session_id": "a", "reason": "prompt_input_exit"});
    hook(&repo, &mut app, "1", "SessionEnd", end).await;
    let kept = std::fs::read_to_string(&file).unwrap();
    assert_eq!(kept, r#"{"marks":[]}"#);
    // An agent that does not run cannot be kept.
    app.send(0, mark(AgentMark::Keep)).await;
    let (_, refused) = app.control().await;
    assert!(matches!(refused, Control::Error { .. }), "{refused:?}");
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// A terminal closed with its agent sends no `SessionEnd`: the session ended all the same, and a
/// later resume of it is not reminded of what was asked before.
#[tokio::test]
async fn a_reminder_ends_with_its_agents_terminal_and_never_comes_back_with_the_session() {
    let repo = Repo::new();
    let start = json!({"session_id": "a", "cwd": repo.root.display().to_string()});
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    hook(&repo, &mut app, "1", "SessionStart", start.clone()).await;
    let stop = json!({"session_id": "a"});
    hook(&repo, &mut app, "1", "Stop", stop).await;
    let at_ms = hive::hook::now_ms() + 3_600_000;
    let mark = AgentMark::Remind { at_ms };
    app.send(
        0,
        Control::MarkAgent {
            id: "a".into(),
            mark,
        },
    )
    .await;
    let reminded = (false, None, Some(at_ms));
    assert_eq!(asked_of(&next_state(&mut app).await), reminded);
    let kept = || std::fs::read_to_string(repo.env.path("data/hive/reminders.json")).unwrap();
    assert!(kept().contains(&at_ms.to_string()), "{}", kept());

    app.send(1, Control::CloseTerminal).await;
    while !matches!(app.control().await, (1, Control::TerminalExited { .. })) {}
    assert_eq!(kept(), r#"{"marks":[]}"#);

    app.open_terminal(2, &repo.root).await;
    let sent = hook(&repo, &mut app, "2", "SessionStart", start).await;
    let states = sent.iter().map(|(_, message)| message);
    let states = states.filter(|m| matches!(m, Control::AgentState { .. }));
    let reminders: Vec<_> = states.map(|m| asked_of(m).2).collect();
    assert_eq!(reminders, [None]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn the_app_closes_even_when_the_open_sessions_cannot_be_kept() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    // A folder where the list goes: it cannot be written.
    let kept = repo.env.path("data/hive/open-sessions.json");
    std::fs::create_dir_all(&kept).unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    hook(
        &repo,
        &mut app,
        "1",
        "SessionStart",
        json!({"session_id": "a", "cwd": root}),
    )
    .await;
    drop(app);
    assert!(daemon.wait_exit().success());
    assert!(kept.is_dir());
}

#[tokio::test]
async fn an_agent_gets_its_session_name_and_its_renames() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let logs = repo.env.path("home/.claude/projects").join(
        root.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>(),
    );
    std::fs::create_dir_all(&logs).unwrap();
    let log = logs.join("s.jsonl");
    std::fs::write(&log, "{\"type\":\"ai-title\",\"aiTitle\":\"Fix it\"}\n").unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let title = |title: &str| {
        (
            1,
            Control::AgentTitle {
                id: "s".into(),
                title: title.into(),
            },
        )
    };
    let seen = hook(
        &repo,
        &mut app,
        "1",
        "SessionStart",
        json!({"session_id": "s", "cwd": root}),
    )
    .await;
    assert_eq!(seen.last(), Some(&title("Fix it")));
    // The same name is not sent again; a rename shows at the end of the turn.
    let turn = json!({"session_id": "s", "cwd": root});
    let seen = hook(&repo, &mut app, "1", "Stop", turn.clone()).await;
    assert!(!seen.contains(&title("Fix it")), "{seen:?}");
    let renamed = "{\"type\":\"ai-title\",\"aiTitle\":\"Fix it\"}\n{\"type\":\"custom-title\",\"customTitle\":\"Mine\"}\n";
    std::fs::write(&log, renamed).unwrap();
    // A subagent's end of turn does not read the log again.
    let sub = json!({"session_id": "s", "agent_id": "a", "agent_type": "Explore", "cwd": root});
    let seen = hook(&repo, &mut app, "1", "Stop", sub).await;
    assert!(!seen.contains(&title("Mine")), "{seen:?}");
    let seen = hook(&repo, &mut app, "1", "Stop", turn).await;
    assert!(seen.contains(&title("Mine")), "{seen:?}");
    // An agent without a folder has no log to name it.
    app.open_terminal(2, &repo.root).await;
    let seen = hook(
        &repo,
        &mut app,
        "2",
        "SessionStart",
        json!({"session_id": "t"}),
    )
    .await;
    assert!(
        !seen
            .iter()
            .any(|(_, m)| matches!(m, Control::AgentTitle { .. })),
        "{seen:?}"
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// The app's next `agent_usage`, skipping other messages.
/// The first `agent_usage` among a hook call's messages `seen`, else the app's next one: the
/// tick that reads the transcript may come before the call is settled.
pub(crate) async fn next_usage(app: &mut Conn, seen: Vec<(u32, Control)>) -> Control {
    let usage = |(channel, message): &(u32, Control)| {
        *channel == 1 && matches!(message, Control::AgentUsage { .. })
    };
    if let Some((_, message)) = seen.into_iter().find(usage) {
        return message;
    }
    loop {
        if let (1, message @ Control::AgentUsage { .. }) = app.control().await {
            return message;
        }
    }
}

#[tokio::test]
async fn an_agents_tokens_are_read_from_its_transcript_after_its_events() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let log = repo.env.path("home/.claude/projects/-repo/s.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let turn = |id: &str, input: u64, output: u64| {
        let usage =
            json!({"input_tokens": input, "cache_read_input_tokens": 1, "output_tokens": output});
        let record = json!({"type": "assistant", "message": {"id": id, "usage": usage}});
        format!("{record}\n")
    };
    std::fs::write(&log, turn("m1", 99, 10)).unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let start = json!({"session_id": "s", "cwd": root, "transcript_path": log});
    // The start has the transcript read at the next tick, and so has the tool's end: on a slow
    // machine the first tick falls before the second event, and nothing new is sent after it.
    let mut seen = hook(&repo, &mut app, "1", "SessionStart", start).await;
    let usage = |context_tokens, context_limit, output_tokens| Control::AgentUsage {
        id: "s".into(),
        context_tokens,
        context_limit,
        output_tokens,
        model: None,
        effort: None,
    };
    let tool = json!({"session_id": "s", "cwd": root, "tool_name": "Bash"});
    seen.extend(hook(&repo, &mut app, "1", "PostToolUse", tool).await);
    assert_eq!(next_usage(&mut app, seen).await, usage(100, 200_000, 10));
    // Another event with nothing new in the transcript sends nothing (the next usage below
    // is the appended one's).
    let tool = json!({"session_id": "s", "cwd": root, "tool_name": "Read"});
    hook(&repo, &mut app, "1", "PostToolUse", tool).await;
    tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
    // Past 200k, the window is taken as 1M; the output adds up.
    let mut file = std::fs::File::options().append(true).open(&log).unwrap();
    file.write_all(turn("m2", 250_000, 5).as_bytes()).unwrap();
    let stop = json!({"session_id": "s", "cwd": root});
    let seen = hook(&repo, &mut app, "1", "Stop", stop).await;
    assert_eq!(
        next_usage(&mut app, seen).await,
        usage(250_001, 1_000_000, 15)
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_stopped_by_one_limit_alert_once_and_share_a_group() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let cwd = repo.root.display().to_string();
    let mut groups = Vec::new();
    for (channel, id, quiet) in [(1, "s1", false), (2, "s2", true)] {
        app.open_terminal(channel, &repo.root).await;
        let terminal = channel.to_string();
        let start = json!({"session_id": id, "cwd": cwd});
        hook(&repo, &mut app, &terminal, "SessionStart", start).await;
        let failed = json!({"session_id": id, "error": "rate_limit"});
        let mut seen = hook(&repo, &mut app, &terminal, "StopFailure", failed).await;
        let mut want = state(id, Error, vec![]);
        if let [(_, Control::AgentState { stop, .. })] = &mut seen[..] {
            groups.extend(stop.take().map(|stop| (stop.reason, stop.group)));
        }
        if let Control::AgentState {
            notify, quiet: q, ..
        } = &mut want
        {
            (*notify, *q) = (!quiet, quiet);
        }
        assert_eq!(seen, vec![(channel, want)]);
    }
    assert_eq!((groups.len(), groups[0]), (2, groups[1]));
    assert_eq!(groups[0].0, hive_protocol::StopReason::RateLimit);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// 36.18: through `hive hook` (a `PostToolUse` is slimmed there), the model, its exact window and
/// the effort of the agent and of its subagent, sent again to a reloaded UI.
#[tokio::test]
async fn an_agents_hooks_say_its_model_window_and_effort() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let log = repo.env.path("home/.claude/projects/-repo/s.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let usage = json!({"input_tokens": 90_000, "output_tokens": 1});
    let turn = json!({"type": "assistant", "message": {"model": "claude-opus-5", "usage": usage}});
    std::fs::write(&log, format!("{turn}\n")).unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let start = json!({"session_id": "s", "cwd": root, "transcript_path": log});
    let seen = hook(&repo, &mut app, "1", "SessionStart", start).await;
    let usage = |context_limit, model: &str, effort| Control::AgentUsage {
        id: "s".into(),
        context_tokens: 90_000,
        context_limit,
        output_tokens: 1,
        model: Some(model.into()),
        effort,
    };
    // Until a hook says it: the transcript's model and the guess.
    let guess = usage(1_000_000, "claude-opus-5", None);
    assert_eq!(next_usage(&mut app, seen).await, guess);
    let call = |extra| {
        let tool = json!({"session_id": "s", "cwd": root, "tool_name": "Read", "tool_input": {},
                          "context_window": {"context_window_size": 300_000}});
        merged(tool, extra)
    };
    let runs = json!({"model": "claude-opus-5[x]", "effort": {"level": "max"}});
    let seen = hook(&repo, &mut app, "1", "PostToolUse", call(runs)).await;
    let exact = usage(300_000, "claude-opus-5[x]", Some(Effort::Max));
    assert_eq!(next_usage(&mut app, seen).await, exact);
    let mine = json!({"agent_id": "a", "agent_type": "Explore", "model": "claude-haiku-4-5",
                      "effort": {"level": "low"}});
    let seen = hook(&repo, &mut app, "1", "PreToolUse", call(mine)).await;
    let subagents = |message: &Control| match message {
        Control::AgentState { subagents, .. } => subagents.clone(),
        _ => vec![],
    };
    let named = SubagentState {
        model: Some("claude-haiku-4-5".into()),
        effort: Some(Effort::Low),
        activity: Some("Read".into()),
        ..sub("a", Working)
    };
    let shown = seen
        .iter()
        .map(|(_, m)| subagents(m))
        .find(|s| !s.is_empty());
    assert_eq!(shown, Some(vec![named.clone()]));
    // A reload gets all of it again.
    app.send(0, Control::Resync).await;
    let resynced = settled(&mut app).await;
    let subs = (resynced.iter()).flat_map(|(_, m)| subagents(m));
    assert_eq!(subs.collect::<Vec<_>>(), [named]);
    assert!(resynced.contains(&(1, exact.clone())), "{resynced:?}");
    // A compaction: the same agent, whose events around it carry the fields or not.
    let runs = json!({"model": "claude-opus-5[x]", "effort": {"level": "max"}});
    let bare = json!({"session_id": "s", "cwd": root});
    let compacted = json!({"session_id": "s", "cwd": root, "transcript_path": log,
                           "source": "compact", "model": "claude-haiku-4-5"});
    for (name, payload) in [
        ("PreCompact", call(runs)),
        ("PostCompact", bare.clone()),
        ("SessionStart", compacted),
    ] {
        hook(&repo, &mut app, "1", name, payload).await;
    }
    // Two ticks: what it runs with is read again meanwhile, if it is to change.
    tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
    app.send(0, Control::Resync).await;
    let resynced = settled(&mut app).await;
    let usages = |seen: Vec<(u32, Control)>| {
        let usages = seen.into_iter().map(|(_, message)| message);
        usages
            .filter(|m| matches!(m, Control::AgentUsage { .. }))
            .collect::<Vec<_>>()
    };
    assert_eq!(usages(resynced), std::slice::from_ref(&exact));
    // Resumed, it starts from its transcript again until a hook says more.
    let resumed = json!({"session_id": "s", "cwd": root, "transcript_path": log,
                         "source": "resume", "model": "claude-haiku-4-5"});
    let seen = hook(&repo, &mut app, "1", "SessionStart", resumed).await;
    assert_eq!(next_usage(&mut app, seen).await, guess);
    let runs = json!({"model": "claude-opus-5[x]", "effort": {"level": "max"}});
    let seen = hook(&repo, &mut app, "1", "Stop", call(runs)).await;
    assert_eq!(next_usage(&mut app, seen).await, exact);
    // `/clear`: another session, with nothing of the one before.
    let new = log.with_file_name("t.jsonl");
    std::fs::copy(&log, &new).unwrap();
    hook(&repo, &mut app, "1", "SessionEnd", bare).await;
    let cleared = json!({"session_id": "t", "cwd": root, "transcript_path": new,
                         "source": "clear"});
    let seen = hook(&repo, &mut app, "1", "SessionStart", cleared).await;
    let mut fresh = guess;
    if let Control::AgentUsage { id, .. } = &mut fresh {
        *id = "t".into();
    }
    assert_eq!(next_usage(&mut app, seen).await, fresh);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// `message` (an `agent_state`) with what the dialog shown asks (36.10).
fn asks(mut message: Control, what: &str) -> Control {
    if let Control::AgentState {
        asks,
        asks_since_ms,
        ..
    } = &mut message
    {
        (*asks, *asks_since_ms) = (Some(what.into()), Some(0));
    }
    message
}

/// `message` (an `agent_state`) with the agent's own `activity`.
fn doing(mut message: Control, what: &str) -> Control {
    if let Control::AgentState { activity, .. } = &mut message {
        *activity = Some(what.into());
    }
    message
}

/// The app's next `agent_state`, skipping other messages (usage).
async fn next_state(app: &mut Conn) -> Control {
    loop {
        if let (1, message @ Control::AgentState { .. }) = app.control().await {
            return message;
        }
    }
}

#[tokio::test]
async fn an_interrupt_in_the_transcript_waits_for_you_and_a_compaction_keeps_the_agent() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let log = repo.env.path("home/.claude/projects/-repo/s.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let said = |text: &str| {
        let record = json!({"type": "user", "message": {"role": "user", "content": text}});
        format!("{record}\n")
    };
    let append = |text: &str| {
        let mut file = std::fs::File::options().append(true).open(&log).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    };
    // A resumed session whose transcript already ends on an old interrupt.
    std::fs::write(&log, said("[Request interrupted by user]")).unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let start = json!({"session_id": "s", "cwd": root, "transcript_path": log, "source": "resume"});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    // The transcript is read once before anything new is written to it.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let main = |extra| merged(json!({"session_id": "s", "cwd": root}), extra);
    let ask = main(json!({
        "tool_name": "AskUserQuestion", "tool_use_id": "toolu_1",
        "tool_input": {"questions": [{"question": "Red or blue?", "header": "Colour",
                       "options": [{"label": "red"}, {"label": "blue"}], "multiSelect": false}]},
    }));
    let seen = hook(&repo, &mut app, "1", "PreToolUse", ask).await;
    let asking = doing(state("s", WaitingAnswer, vec![]), "Asking a question");
    let asking = asks(asking, "Red or blue?");
    assert_eq!(seen, [(1, asking)]);
    // The old interrupt was not news; the question stays past the silence.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    // Declined with Esc: Claude writes the refusal and the interrupt; nothing alerts.
    let declined = json!({"type": "user", "toolUseResult": "User rejected tool use", "message": {"role": "user", "content": [{
        "type": "tool_result", "tool_use_id": "toolu_1", "is_error": true,
        "content": "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed.",
    }]}});
    append(&format!(
        "{declined}\n{}",
        said("[Request interrupted by user for tool use]")
    ));
    let mut interrupted = state("s", WaitingYou, vec![]);
    if let Control::AgentState {
        pending,
        interrupted: quiet,
        alert,
        notify,
        ..
    } = &mut interrupted
    {
        (*pending, *quiet, *alert, *notify) = (false, true, None, false);
    }
    assert_eq!(next_state(&mut app).await, interrupted);

    // A compaction keeps the agent: its subagents stay, and nothing is sent again.
    hook(&repo, &mut app, "1", "UserPromptSubmit", main(json!({}))).await;
    let subagent = json!({"session_id": "s", "agent_id": "a", "agent_type": "Explore"});
    hook(&repo, &mut app, "1", "SubagentStart", subagent).await;
    let seen = hook(
        &repo,
        &mut app,
        "1",
        "PreCompact",
        main(json!({"trigger": "auto"})),
    )
    .await;
    let compacting = doing(
        state("s", WithSubagents, vec![sub("a", Working)]),
        "Compacting",
    );
    assert_eq!(seen, [(1, compacting)]);
    let seen = hook(
        &repo,
        &mut app,
        "1",
        "PostCompact",
        main(json!({"trigger": "auto"})),
    )
    .await;
    assert_eq!(
        seen,
        [(1, state("s", WithSubagents, vec![sub("a", Working)]))]
    );
    let again = main(json!({"transcript_path": log, "source": "compact"}));
    assert_eq!(hook(&repo, &mut app, "1", "SessionStart", again).await, []);
    // Its turn ends with the subagent still at work: not finished, nothing alerts or notifies
    // (13.3, 13.4).
    let seen = hook(&repo, &mut app, "1", "Stop", main(json!({}))).await;
    let mut quiet = state("s", WaitingYou, vec![sub("a", Working)]);
    if let Control::AgentState {
        pending,
        alert,
        notify,
        ..
    } = &mut quiet
    {
        (*pending, *alert, *notify) = (false, None, false);
    }
    assert_eq!(seen, [(1, quiet)]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// `hive` whose `git` waits, in a repository holding `.git/hang`, until that file is gone,
/// having made `.git/hung` (then it runs the real git). Not a pipe in the repository's config:
/// on macOS a reader that opens a FIFO already open by another reader and a writer never sees
/// its end once the writer closes, nor can a writer open it again, so that git hung on.
fn hanging_git(env: &crate::common::Env) -> std::process::Command {
    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let bin = env.path("hang-bin");
    std::fs::create_dir(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = -C ] && [ -e \"$2/.git/hang\" ]; then\n\
         \x20 : > \"$2/.git/hung\"\n\
         \x20 while [ -e \"$2/.git/hang\" ]; do sleep 0.01; done\n\
         fi\n\
         exec '{}' \"$@\"\n",
        real.display()
    );
    crate::program::write_program(&bin.join("git"), script);
    let mut dirs = vec![bin];
    dirs.extend(std::env::split_paths(&path));
    let mut hive = env.hive();
    hive.env("PATH", std::env::join_paths(dirs).unwrap());
    hive
}

#[tokio::test]
async fn terminals_echo_while_agents_are_being_placed() {
    // Placing an agent holds the agents lock while git lists the projects; another agent
    // starting meanwhile waits for that lock holding the terminals lock (the lock order).
    // Neither may hold up a terminal's input or output (9.13).
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let hang = repo.root.join(".git/hang");
    let mut daemon = repo.env.daemon_with(&mut hanging_git(&repo.env));
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    assert!(matches!(
        app.control().await,
        (0, Control::ProjectAdded { .. })
    ));
    let home = repo.env.path("home");
    app.open_terminal(1, &home).await;
    app.open_terminal(2, &home).await;
    // From now on git waits in the repository for as long as the test keeps `hang` (a hung
    // network drive).
    std::fs::write(&hang, "").unwrap();
    let start = |terminal: &str| {
        let mut child = repo
            .env
            .hive()
            .args(["hook", "SessionStart"])
            .env("HIVE_TERMINAL_ID", terminal)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = json!({"session_id": format!("s{terminal}"), "cwd": root});
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(payload.to_string().as_bytes()).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());
    };
    // Placing lists the worktrees only once they are forgotten (9.14): a worktree hook forgets
    // them and lists them again, and placing the first agent waits for that git.
    let mut hook = repo.env.connect(Role::Hook).await;
    let removed = Control::Hook {
        event: "WorktreeRemove".into(),
        terminal_id: None,
        payload: json!({"worktree_path": "/w"}),
        sent_ns: 0,
    };
    hook.send(0, removed).await;
    crate::common::wait_until(|| repo.root.join(".git/hung").exists());
    start("1");
    start("2");
    // The first agent is being placed, and the second `SessionStart` holds the terminals
    // lock, by now.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    app.input(1, "echo hive-(math 6 \\* 7)\r").await;
    let mut seen = String::new();
    while !seen.contains("hive-42") {
        let frame = app.next().await.expect("connection closed");
        if frame.kind == hive_protocol::FrameType::Terminal && frame.channel == 1 {
            seen.push_str(&String::from_utf8_lossy(&frame.payload));
        } else if let Ok(message) = frame.to_control() {
            assert!(
                !matches!(message, Control::AgentDetected { .. }),
                "placed before the echo: {message:?}"
            );
        }
    }
    // Git goes on: both agents are placed.
    std::fs::remove_file(&hang).unwrap();
    let mut detected = Vec::new();
    while detected.len() < 2 {
        if let (channel, Control::AgentDetected { id, .. }) = app.control().await {
            detected.push((channel, id));
        }
    }
    detected.sort();
    assert_eq!(detected, [(1, "s1".to_owned()), (2, "s2".to_owned())]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// `hive agents [--json]` in `repo`'s environment.
fn hive_agents(repo: &Repo, args: &[&str]) -> std::process::Output {
    repo.env.hive().arg("agents").args(args).output().unwrap()
}

#[tokio::test]
async fn hive_agents_lists_the_live_agents_without_touching_them() {
    let repo = Repo::new();
    assert!(repo.hive(&["create", "fix-a"]).status.success());
    let root = repo.root.display().to_string();
    let fix_a = format!("{root}/.claude/worktrees/fix-a");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    assert!(matches!(
        app.control().await,
        (0, Control::ProjectAdded { .. })
    ));
    // None yet.
    let out = hive_agents(&repo, &["--json"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "{\"agents\":[]}\n");
    let out = hive_agents(&repo, &[]);
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");

    app.open_terminal(1, &repo.root).await;
    app.open_terminal(2, &repo.root).await;
    let home = repo.env.path("home").display().to_string();
    // Detected in the other order: listed in terminal order.
    let outside = json!({"session_id": "s2", "cwd": home});
    hook(&repo, &mut app, "2", "SessionStart", outside).await;
    let start = json!({"session_id": "s1", "cwd": fix_a});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let prompt = json!({"session_id": "s1"});
    hook(&repo, &mut app, "1", "UserPromptSubmit", prompt).await;

    let out = hive_agents(&repo, &["--json"]);
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.ends_with("}\n") && stdout.lines().count() == 1,
        "{stdout}"
    );
    let mut listed: Value = serde_json::from_str(&stdout).unwrap();
    // Wall clock times: only checked to be there.
    for agent in listed["agents"].as_array_mut().unwrap() {
        assert!(agent["since_ms"].as_u64().unwrap() > 0, "{agent}");
        agent["since_ms"] = json!(0);
    }
    let agent = |id: &str, terminal: u32, place: Option<(&str, &str)>, cwd: &str, state: &str| {
        json!({
            "id": id, "terminal": terminal,
            "project": place.map(|p| p.0), "worktree": place.map(|p| p.1), "cwd": cwd,
            "title": null, "state": state, "pending": false, "since_ms": 0,
            "activity": null, "subagents": [], "usage": null,
        })
    };
    assert_eq!(
        listed,
        json!({"agents": [
            agent("s1", 1, Some((&root, &fix_a)), &fix_a, "working"),
            agent("s2", 2, None, &home, "idle"),
        ]})
    );
    let out = hive_agents(&repo, &[]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("1\tworking\t{fix_a}\t-\t-\t-\n2\tidle\t{home}\t-\t-\t-\n")
    );
    // Read only: the app heard nothing of it.
    assert_eq!(settled(&mut app).await, vec![]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// 37.6: the app is told which tool repeats and how often, never with what.
#[tokio::test]
async fn an_agent_that_repeats_a_command_is_sent_as_looking_stuck() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let mut seen = Vec::new();
    for n in 0..5 {
        let id = format!("toolu_{n}");
        let input = json!({"command": "make MARKER", "description": "Build"});
        let call = json!({"session_id": "s", "tool_name": "Bash", "tool_use_id": id,
                          "tool_input": input});
        seen.extend(hook(&repo, &mut app, "1", "PreToolUse", call.clone()).await);
        seen.extend(hook(&repo, &mut app, "1", "PostToolUse", call).await);
    }
    let again = Stuck::Repeating {
        tool: "Bash".into(),
        times: 5,
        secs: 180,
    };
    let working = doing(state("s", Working, vec![]), "Build");
    let mut looks = working.clone();
    if let Control::AgentState { stuck, .. } = &mut looks {
        *stuck = Some(again);
    }
    // Nothing alerts, and nothing is pending.
    assert_eq!(seen, [(1, working), (1, looks)]);
    let shown = String::from_utf8(hive_agents(&repo, &["--json"]).stdout).unwrap();
    assert!(
        shown.contains("Build") && !shown.contains("stuck"),
        "{shown}"
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// 37.8: the app that asked for an agent's timeline gets it again with each call, with the tools'
/// names and nothing else of them, until it lets it go.
#[tokio::test]
async fn an_agents_timeline_is_sent_while_an_app_shows_it() {
    let repo = Repo::new();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let prompt = json!({"session_id": "s", "prompt": "MARKER"});
    hook(&repo, &mut app, "1", "UserPromptSubmit", prompt).await;
    let watch = Control::WatchTimeline {
        id: "s".into(),
        turn: None,
    };
    app.send(0, watch).await;
    let call = json!({"session_id": "s", "tool_name": "Bash", "tool_use_id": "a",
                      "tool_input": {"command": "MARKER"}, "duration_ms": 0});
    let mut seen = hook(&repo, &mut app, "1", "PreToolUse", call.clone()).await;
    seen.extend(hook(&repo, &mut app, "1", "PostToolUse", call.clone()).await);
    // The answer had the turn alone; the tick after the call's end has it.
    let mut lanes = Vec::new();
    while !matches!(&lanes[..], [(LaneKind::Tool, Some(tool), 1, BarState::Ok)] if tool == "Bash") {
        let (channel, message) = match seen.is_empty() {
            true => app.control().await,
            false => seen.remove(0),
        };
        let Control::Timeline { id, timeline } = message else {
            continue;
        };
        assert!(!serde_json::to_string(&timeline).unwrap().contains("MARKER"));
        assert_eq!((channel, id.as_str(), timeline.turns.len()), (0, "s", 1));
        let shown = timeline.shown.unwrap();
        assert_eq!(shown.n, timeline.turns[0].n);
        let lane = shown.lanes.into_iter();
        lanes = lane
            .map(|lane| (lane.kind, lane.name, lane.calls, lane.bars[0].how))
            .collect();
    }
    app.send(0, Control::UnwatchTimeline).await;
    hook(&repo, &mut app, "1", "PreToolUse", call.clone()).await;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let later = settled(&mut app).await;
    let told = |(_, message): &(u32, Control)| matches!(message, Control::Timeline { .. });
    assert!(!later.iter().any(told), "{later:?}");
    // Its terminal closes right after a call: that is told before the agent goes.
    let watch = Control::WatchTimeline {
        id: "s".into(),
        turn: None,
    };
    app.send(0, watch).await;
    let mut calls = 0;
    let mut count = |message: &Control| {
        if let Control::Timeline { timeline, .. } = message {
            calls = timeline.turns[0].calls;
        }
        matches!(message, Control::AgentRemoved { .. })
    };
    let mut last = call;
    last["tool_use_id"] = json!("last");
    for (_, message) in hook(&repo, &mut app, "1", "PreToolUse", last).await {
        count(&message);
    }
    app.input(1, "exit\r").await;
    while !count(&app.control().await.1) {}
    assert_eq!(calls, 2);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn what_an_agent_asks_reaches_the_app_and_neither_the_log_nor_hive_agents() {
    let repo = Repo::new();
    let log = repo.env.path("daemon.log");
    let file = std::fs::File::create(&log).unwrap();
    // A warning at its start, so what is read below is its log.
    let data = repo.env.path("data/hive");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("themes"), "a file").unwrap();
    let mut service = repo.env.hive();
    service.stdout(file.try_clone().unwrap()).stderr(file);
    let mut daemon = repo.env.daemon_with(&mut service);
    let mut app = repo.env.connect(Role::App).await;
    app.open_terminal(1, &repo.root).await;
    let cwd = repo.root.display().to_string();
    let start = json!({"session_id": "s", "cwd": cwd});
    hook(&repo, &mut app, "1", "SessionStart", start).await;
    let command = "deploy --token MARKER";
    let ask = json!({"session_id": "s", "tool_name": "Bash",
        "tool_input": {"command": command, "description": "Deploy"}});
    let asking = asks(
        doing(state("s", WaitingPermission, vec![]), "Deploy"),
        command,
    );
    let sent = hook(&repo, &mut app, "1", "PermissionRequest", ask).await;
    assert_eq!(sent, [(1, asking)]);
    // A reloaded app is told again.
    app.send(0, Control::Resync).await;
    assert!(matches!(
        next_state(&mut app).await,
        Control::AgentState { asks: Some(asks), .. } if asks == command
    ));
    for args in [&["--json"][..], &[]] {
        let out = hive_agents(&repo, args);
        let shown = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            shown.contains("Deploy") && !shown.contains("MARKER"),
            "{shown}"
        );
    }
    drop(app);
    assert!(daemon.wait_exit().success());
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(
        logged.contains("hive: warning: cannot make the themes folder"),
        "{logged}"
    );
    assert!(!logged.contains("MARKER"), "{logged}");
}

#[test]
fn hive_agents_without_a_service_exits_3() {
    let repo = Repo::new();
    for args in [&[][..], &["--json"]] {
        let out = hive_agents(&repo, args);
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(out.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.starts_with("hive: no Hive service is running ("),
            "{stderr}"
        );
    }
}

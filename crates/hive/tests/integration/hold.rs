//! Undo of a closed terminal (36.20): the service holds it for some seconds, then it ends as
//! any closed one does.

use std::time::{Duration, Instant};

use hive::terminal::HIGH_WATER;
use hive_protocol::{Control, Role};

use crate::common::{Conn, Env, stop, wait_until};
use crate::keep;
use crate::terminal::{gone, printed_pid, read_output};
use crate::worktree::Repo;

/// How long a closed terminal is held.
const HOLD: Duration = Duration::from_secs(8);

/// Opens terminal `channel` in `cwd` and waits for its prompt (fish's queries answered).
async fn open(app: &mut Conn, channel: u32, cwd: &std::path::Path) {
    app.open_terminal(channel, cwd).await;
    app.input(channel, "echo rea''dy\r").await;
    app.output_until(channel, "ready\r\n").await;
}

/// Runs in terminal `channel` a script that waits for the file `go`, then does `then`; returns
/// once it waits.
async fn waiting(app: &mut Conn, channel: u32, go: &std::path::Path, then: &str) {
    let go = go.display();
    let script = format!("echo wai''ting; until [ -e {go} ]; do sleep 0.05; done; {then}");
    app.input(channel, &format!("sh -c \"{script}\"\r")).await;
    app.output_until(channel, "waiting\r\n").await;
}

async fn hold(app: &mut Conn, channel: u32) {
    app.send(channel, Control::HoldTerminal).await;
    let held = Control::TerminalHeld { held: true };
    assert_eq!(app.control().await, (channel, held));
}

/// The next two messages: `channel` can no longer be taken back, then its exit.
async fn over(app: &mut Conn, channel: u32) {
    let held = Control::TerminalHeld { held: false };
    assert_eq!(app.control().await, (channel, held));
    let exited = app.control().await;
    assert!(
        matches!(exited, (at, Control::TerminalExited { .. }) if at == channel),
        "{exited:?}"
    );
}

#[tokio::test]
async fn a_closed_terminal_taken_back_in_time_goes_on_with_its_output() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    open(&mut app, 1, &env.path("home")).await;
    let go = env.path("go");
    waiting(&mut app, 1, &go, "echo lat''er").await;
    hold(&mut app, 1).await;
    // What it prints meanwhile still arrives; taken back, none of it comes again.
    std::fs::write(&go, "").unwrap();
    app.output_until(1, "later\r\n").await;
    app.send(1, Control::AttachTerminal { from: 0 }).await;
    app.input(1, "echo ba''ck\r").await;
    let seen = app.output_until(1, "back\r\n").await;
    assert!(!seen.contains("later\r\n"), "{seen:?}");
    // Closed for good.
    app.send(1, Control::CloseTerminal).await;
    let exited = app.control().await;
    assert!(
        matches!(exited, (1, Control::TerminalExited { .. })),
        "{exited:?}"
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn once_its_time_is_over_every_process_of_a_closed_terminal_ends() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    open(&mut app, 1, &env.path("home")).await;
    // A job in the background, and one in front that ignores the hangup.
    app.input(1, "sh -c 'echo pid=$$; exec sleep 300' &\r")
        .await;
    let background = printed_pid(&mut app, 1).await;
    app.input(1, "sh -c 'trap \"\" HUP; echo pid=$$; exec sleep 300'\r")
        .await;
    let front = printed_pid(&mut app, 1).await;
    let closed = Instant::now();
    hold(&mut app, 1).await;
    tokio::time::sleep(HOLD - Duration::from_secs(2)).await;
    assert!(!gone(background) && !gone(front), "held, it runs on");
    over(&mut app, 1).await;
    assert!(closed.elapsed() >= HOLD, "{:?}", closed.elapsed());
    // Its shell too: only the service is left.
    wait_until(|| gone(background) && gone(front) && env.processes().len() == 1);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn quitting_waits_for_no_held_terminal() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    open(&mut app, 1, &env.path("home")).await;
    hold(&mut app, 1).await;
    let quit = Instant::now();
    app.send(0, Control::Bye { end: true }).await;
    assert!(daemon.wait_exit().success());
    assert!(quit.elapsed() < HOLD - Duration::from_secs(2));
    wait_until(|| env.processes().is_empty());
}

#[tokio::test]
async fn a_dropped_link_ends_its_held_terminals_and_keeps_the_open_ones() {
    let env = Env::new();
    let daemon = env.daemon();
    let mut app = keep::app(&env, Some(60), Some("a")).await;
    let home = env.path("home");
    open(&mut app, 1, &home).await;
    open(&mut app, 2, &home).await;
    let both = env.processes().len();
    hold(&mut app, 1).await;
    drop(app);
    let dropped = Instant::now();
    wait_until(|| env.processes().len() < both);
    assert!(dropped.elapsed() < HOLD - Duration::from_secs(2));
    let mut app = keep::welcomed(&env, Some(60), Some("a")).await;
    // First, whatever else is on its way (its exit, when it was still ending).
    let first = app.control().await;
    let (0, Control::TerminalsKept { terminals: kept }) = first else {
        panic!("{first:?}")
    };
    let kept: Vec<u32> = kept.iter().map(|t| t.channel).collect();
    assert_eq!(kept, [2]);
    stop(daemon);
}

#[tokio::test]
async fn a_shell_that_exits_while_held_comes_back_exited() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    open(&mut app, 1, &env.path("home")).await;
    let go = env.path("go");
    let script = format!("until [ -e {} ]; do sleep 0.05; done", go.display());
    let exits = format!("echo wai''ting; sh -c '{script}'; exit 3\r");
    app.input(1, &exits).await;
    app.output_until(1, "waiting\r\n").await;
    hold(&mut app, 1).await;
    std::fs::write(&go, "").unwrap();
    wait_until(|| env.processes().len() == 1);
    // Past the time a shell's exit takes to be told (`pump`'s drain).
    tokio::time::sleep(Duration::from_millis(500)).await;
    app.send(1, Control::AttachTerminal { from: 0 }).await;
    let exited = Control::TerminalExited { code: Some(3) };
    assert_eq!(app.control().await, (1, exited));
    // Its channel is free again.
    app.open_terminal(1, &env.path("home")).await;
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn past_ten_held_terminals_the_oldest_ends() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    for channel in 1..=11 {
        app.open_terminal(channel, &env.path("home")).await;
    }
    let closed = Instant::now();
    for channel in 1..=11 {
        hold(&mut app, channel).await;
    }
    over(&mut app, 1).await;
    assert!(closed.elapsed() < HOLD, "{:?}", closed.elapsed());
    // The second one is still held.
    app.send(2, Control::AttachTerminal { from: 0 }).await;
    app.input(2, "echo ba''ck\r").await;
    app.output_until(2, "back\r\n").await;
    app.send(0, Control::Bye { end: true }).await;
    assert!(daemon.wait_exit().success());
}

/// 9.19's flow control goes on: a flood in a held terminal waits for its app.
#[tokio::test]
async fn a_held_terminals_flood_waits_for_its_app_to_acknowledge_it() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    app.open_terminal(1, &env.path("home")).await;
    app.send(1, Control::HoldTerminal).await;
    app.input(1, "yes\r").await;
    // No more than the high water mark and one read, as in an open tab; a flood that never waits
    // stops at the 1 MiB.
    let behind = HIGH_WATER + 1..=HIGH_WATER + 64 * 1024;
    let bytes = read_output(&mut app, 1, 1024 * 1024).await;
    assert!(behind.contains(&bytes), "{bytes}");
    // Taken back and acknowledged, it goes on, until the app is behind again.
    app.send(1, Control::AttachTerminal { from: 0 }).await;
    let acked = u32::try_from(bytes).unwrap();
    app.send(1, Control::Ack { bytes: acked }).await;
    let more = read_output(&mut app, 1, 1024 * 1024).await;
    assert!(behind.contains(&more), "{more}");
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// A removal always refused (the main worktree) ends none: its Undo stays.
#[tokio::test]
async fn a_refused_removal_leaves_the_held_terminals() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    let added = app.control().await.1;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
    open(&mut app, 1, &repo.root).await;
    hold(&mut app, 1).await;
    let requests = [
        Control::RemoveWorktree {
            path: root.clone(),
            force: true,
        },
        Control::RenameWorktree {
            path: root.clone(),
            name: "c".into(),
        },
        Control::DiscardReview {
            path: root.clone(),
            force: true,
        },
        Control::RemoveProject {
            id: format!("{root}/none"),
        },
    ];
    for request in requests {
        app.send(0, request).await;
        loop {
            match app.control().await {
                (
                    0,
                    Control::RemoveWorktreeFailed { .. }
                    | Control::RenameWorktreeFailed { .. }
                    | Control::RemoveProjectFailed { .. },
                ) => break,
                (1, ended) => panic!("{ended:?}"),
                _ => {}
            }
        }
    }
    app.send(1, Control::AttachTerminal { from: 0 }).await;
    app.input(1, "echo ba''ck\r").await;
    app.output_until(1, "back\r\n").await;
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_held_terminal_never_keeps_its_worktree_or_project_from_going() {
    let repo = Repo::new();
    for name in ["a", "b"] {
        assert!(repo.hive(&["create", name]).status.success());
    }
    let root = repo.root.display().to_string();
    let worktree = |name: &str| repo.root.join(".claude/worktrees").join(name);
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    app.send(0, Control::AddProject { path: root.clone() })
        .await;
    let added = app.control().await.1;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
    // Removed, renamed, and its project unfollowed: each would be refused with it open.
    let path = |name: &str| worktree(name).display().to_string();
    let going = [
        (
            worktree("a"),
            Control::RemoveWorktree {
                path: path("a"),
                force: false,
            },
        ),
        (
            worktree("b"),
            Control::RenameWorktree {
                path: path("b"),
                name: "c".into(),
            },
        ),
        (repo.root.clone(), Control::RemoveProject { id: root }),
    ];
    for ((cwd, request), channel) in going.into_iter().zip(1..) {
        open(&mut app, channel, &cwd).await;
        hold(&mut app, channel).await;
        app.send(0, request).await;
        over(&mut app, channel).await;
        loop {
            match app.control().await.1 {
                Control::WorktreeRemoved { .. }
                | Control::WorktreeRenamed { .. }
                | Control::ProjectRemoved { .. } => break,
                refused @ (Control::RemoveWorktreeFailed { .. }
                | Control::RenameWorktreeFailed { .. }
                | Control::RemoveProjectFailed { .. }) => panic!("{refused:?}"),
                _ => {}
            }
        }
    }
    drop(app);
    assert!(daemon.wait_exit().success());
}

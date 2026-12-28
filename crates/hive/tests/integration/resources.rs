//! The resources view (37.7) through the real service: a terminal's processes, those one leaves
//! behind once closed, and ending them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use hive_protocol::{Control, LeftProcess, Role, TERMINAL_KEY, TerminalUse};

use crate::common::{Conn, Env, stop, wait_until};
use crate::terminal::{gone, printed_pid};

/// The program that leaves a process behind (`detached.c`), as `<env>/<name>`.
fn detached(env: &Env, name: &str) -> PathBuf {
    let path = env.path(name);
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/detached.c");
    let cc = Command::new("cc").arg("-o").arg(&path).arg(source).status();
    assert!(cc.unwrap().success());
    path
}

/// Opens terminal `channel` and runs `command` in it; the pid it prints.
async fn run(app: &mut Conn, channel: u32, home: &Path, command: &str) -> i32 {
    app.open_terminal(channel, home).await;
    app.input(channel, &format!("{command}\r")).await;
    printed_pid(app, channel).await
}

/// The next `resources` where `ready` holds, of at most 20.
async fn resources(
    app: &mut Conn,
    ready: impl Fn(&[TerminalUse], &[LeftProcess]) -> bool,
) -> (Vec<TerminalUse>, Vec<LeftProcess>) {
    for _ in 0..20 {
        let sent = loop {
            if let (0, sent @ Control::Resources { .. }) = app.control().await {
                break sent;
            }
        };
        let Control::Resources {
            available,
            terminals,
            left,
            ..
        } = sent
        else {
            unreachable!()
        };
        assert!(available);
        if ready(&terminals, &left) {
            return (terminals, left);
        }
    }
    panic!("never as expected")
}

/// Ends `process` and returns why it could not be.
async fn end(app: &mut Conn, (pid, started): (u32, u64)) -> Option<String> {
    app.send(0, Control::EndProcess { pid, started }).await;
    loop {
        if let (0, Control::ProcessEnded { pid: of, error, .. }) = app.control().await {
            assert_eq!(of, pid);
            return error;
        }
    }
}

/// How many `resources` came before the answer to ending `process`, which is gone already.
async fn sent_until_ended(app: &mut Conn, (pid, started): (u32, u64)) -> usize {
    app.send(0, Control::EndProcess { pid, started }).await;
    let mut sent = 0;
    loop {
        match app.control().await {
            (0, Control::Resources { .. }) => sent += 1,
            (0, Control::ProcessEnded { .. }) => return sent,
            _ => {}
        }
    }
}

/// A service started in a Hive terminal: what it runs does not have that terminal's key, or it
/// would pass for a process that terminal left behind.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_service_runs_has_no_key_of_the_terminal_it_was_started_in() {
    let repo = crate::worktree::Repo::new();
    let env = &repo.env;
    // A git that notes the key it was given, then is the real one.
    let (fake, log) = (env.path("fake-git"), env.path("git.log"));
    std::fs::create_dir(&fake).unwrap();
    let path = std::env::var("PATH").unwrap();
    let script = format!(
        "#!/bin/sh\necho \"key=$HIVE_TERMINAL_KEY\" >> '{}'\nPATH='{path}' exec git \"$@\"\n",
        log.display()
    );
    crate::program::write_program(&fake.join("git"), script);
    let path = format!("{}:{path}", fake.display());
    let mut hive = env.hive();
    hive.env("PATH", path).env(TERMINAL_KEY, "7.7:1:/b");
    let daemon = env.daemon_with(&mut hive);
    let mut app = env.connect(Role::App).await;
    let path = repo.root.display().to_string();
    app.send(0, Control::AddProject { path }).await;
    let (_, added) = app.control().await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
    let keys = std::fs::read_to_string(log).unwrap();
    assert!(
        !keys.is_empty() && keys.lines().all(|key| key == "key="),
        "{keys}"
    );
    drop(app);
    stop(daemon);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_closed_terminal_leaves_is_listed_and_ended_and_an_open_ones_is_not() {
    let env = Env::new();
    let (server, stubborn) = (detached(&env, "server"), detached(&env, "stubborn"));
    let mux = detached(&env, "any-mux");
    let daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    let home = env.path("home");
    let open = run(&mut app, 1, &home, &server.display().to_string()).await;
    let asked = run(&mut app, 2, &home, &server.display().to_string()).await;
    let killed = run(&mut app, 3, &home, &format!("{} x", stubborn.display())).await;
    // One that runs terminals of its own, from the terminal the other server is in.
    app.input(2, &format!("{} t\r", mux.display())).await;
    let working = printed_pid(&mut app, 2).await;
    app.send(0, Control::WatchResources).await;

    // All of them are their terminals', detached as they are; CPU is known from the second on.
    let has = |of: &TerminalUse, pid: i32| of.processes.iter().any(|p| p.pid as i32 == pid);
    let (terminals, left) = resources(&mut app, |terminals, _| {
        terminals.len() == 3 && terminals.iter().all(|t| t.cpu.is_some())
    })
    .await;
    for (id, pid) in [(1, open), (2, asked), (3, killed)] {
        let of = terminals.iter().find(|t| t.id == id).unwrap();
        assert!(has(of, pid), "{of:?}");
        assert!(of.memory > 0);
    }
    assert!(left.is_empty(), "{left:?}");
    let two = terminals.iter().find(|t| t.id == 2).unwrap();
    let mux = two.processes.iter().find(|p| p.pid as i32 == working);
    let mux = mux.map(|p| (p.pid, p.started)).unwrap();
    let mine = &terminals.iter().find(|t| t.id == 1).unwrap().processes;
    let mine = mine.iter().find(|p| p.pid as i32 == open).unwrap();
    let not = "It is not a process that a closed terminal left behind";
    let refused = end(&mut app, (mine.pid, mine.started)).await;
    assert_eq!(refused.as_deref(), Some(not));

    app.send(2, Control::CloseTerminal).await;
    app.send(3, Control::CloseTerminal).await;
    let (terminals, left) = resources(&mut app, |_, left| left.len() == 2).await;
    assert!(terminals.len() == 1 && has(&terminals[0], open));
    // Not the one with a process at work in a terminal it holds.
    assert_eq!(end(&mut app, mux).await.as_deref(), Some(not));
    assert!(!gone(working));
    let canonical = home.canonicalize().unwrap().display().to_string();
    for (pid, name) in [(asked, "server"), (killed, "stubborn")] {
        let found = left.iter().find(|p| p.process.pid as i32 == pid).unwrap();
        assert_eq!(found.process.name, name);
        assert_eq!(found.cwd.as_deref(), Some(canonical.as_str()));
        assert!(!gone(pid));
        let process = (found.process.pid, found.process.started);
        // Another start is another process: this one stays.
        assert_eq!(end(&mut app, (process.0, process.1 + 1)).await, None);
        assert!(!gone(pid));
        assert_eq!(end(&mut app, process).await, None);
        assert!(gone(pid));
    }
    assert!(!gone(open));
    let (_, left) = resources(&mut app, |_, left| left.is_empty()).await;
    assert!(left.is_empty());

    // Left by a service that ended, it is the next one's to show.
    drop(app);
    stop(daemon);
    assert!(!gone(open));
    let daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    app.send(0, Control::WatchResources).await;
    let (_, left) = resources(&mut app, |_, left| left.len() == 1).await;
    assert_eq!(left[0].process.pid as i32, open);
    let process = (left[0].process.pid, left[0].process.started);
    assert_eq!(end(&mut app, process).await, None);
    wait_until(|| gone(open));

    // Shown no more, they are read no more. One being read as it is asked may still come; then
    // none does, for longer than the two seconds between two.
    app.send(0, Control::UnwatchResources).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    sent_until_ended(&mut app, process).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(sent_until_ended(&mut app, process).await, 0);
    drop(app);
    stop(daemon);
}

//! Claude's prompt in Hive (38.11): `hive-edit`, as Claude's Ctrl+G runs it in a Hive terminal,
//! against the service and an app. A `claude` is never run.

use std::path::{Path, PathBuf};

use hive::procs::Source::System;
use hive_protocol::{Control, Role};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use crate::common::{Conn, Env, stop, wait_until};

/// A prompt's file holding `text`, in Claude's own folder.
fn prompt(env: &Env, text: &str) -> PathBuf {
    let path = env.path("home/claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fb5.md");
    std::fs::write(&path, text).unwrap();
    path
}

/// The user's own editor: it says so in the file it is given, and shows the `VISUAL` it has.
fn editor(env: &Env) -> PathBuf {
    let path = env.path("home/my editor");
    crate::program::write_program(
        &path,
        "#!/bin/sh\nprintf 'own %s|%s' \"$VISUAL\" \"$HIVE_USER_VISUAL\" > \"$1\"\n",
    );
    path
}

/// A service whose user has `EDITOR` set, started by a `claude` of Hive's (its `VISUAL`), and its
/// app with terminal 3 open.
async fn started(env: &Env) -> (crate::common::Daemon, Conn) {
    let mut hive = env.hive();
    hive.env("EDITOR", editor(env))
        .env("VISUAL", "hive-edit")
        .env("HIVE_USER_VISUAL", "ed-of-mine");
    let daemon = env.daemon_with(&mut hive);
    let mut app = env.app().await;
    app.open_terminal(3, &env.path("home")).await;
    (daemon, app)
}

/// Runs `hive-edit <path>` in terminal 3, as `claude` there would: Hive's `VISUAL`, and the user's.
async fn edit(app: &mut Conn, path: &Path) {
    let line = format!(
        "VISUAL=hive-edit HIVE_USER_VISUAL=\"$EDITOR\" hive-edit '{}'; echo ended-$status\r",
        path.display()
    );
    app.input(3, &line).await;
}

/// The prompt the app is shown on terminal 3, which holds `text`.
async fn shown(app: &mut Conn, text: &str) -> String {
    let (channel, message) = app.control().await;
    let Control::PromptOpened { prompt, content } = message else {
        panic!("{message:?}");
    };
    assert_eq!((channel, content.as_str()), (3, text));
    prompt
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[tokio::test]
async fn a_prompt_is_edited_in_the_app_and_claude_goes_on_with_it() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    edit(&mut app, &path).await;
    let id = shown(&mut app, "first").await;
    app.output_until(3, "Close its tab").await;
    // A page reloaded meanwhile is shown it again, with what was typed.
    let content = "typed".to_owned();
    let prompt = id.clone();
    app.send(0, Control::SetPrompt { prompt, content }).await;
    app.send(0, Control::Resync).await;
    loop {
        match app.control().await {
            (3, Control::PromptOpened { prompt, content }) => {
                assert_eq!((prompt, content.as_str()), (id.clone(), "typed"));
                break;
            }
            (_, Control::PromptOpened { .. }) => panic!("on another channel"),
            _ => {}
        }
    }
    let close = Control::ClosePrompt {
        prompt: id.clone(),
        content: Some("typed on".into()),
    };
    app.send(0, close).await;
    app.output_until(3, "ended-0").await;
    assert_eq!(read(&path), "typed on");
    stop(daemon);
}

#[tokio::test]
async fn ctrl_c_stops_waiting_and_the_app_is_told() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    edit(&mut app, &path).await;
    let prompt = shown(&mut app, "first").await;
    app.output_until(3, "Close its tab").await;
    app.input(3, "\x03").await;
    let ended = Control::PromptEnded { prompt };
    assert_eq!(app.control().await, (0, ended));
    app.output_until(3, "ended-0").await;
    assert_eq!(read(&path), "first");
    stop(daemon);
}

/// A `claude` of a kind: it runs `hive-edit` on the prompt, dies of a Ctrl+C, and then says whether
/// the terminal is as it was (but for `pendin`, which macOS sets and clears by itself) and what was
/// typed that it has not read. It first waits while there is a file `hold`.
fn parent(env: &Env, path: &Path) -> PathBuf {
    let parent = env.path("home/parent");
    let script = format!(
        "#!/bin/sh\n\
         trap 'echo hit-by-ctrl-c; exit 9' INT\n\
         echo $$ > parent.pid\n\
         mode() {{ stty -a | sed 's/-*pendin//'; }}\n\
         mode=$(mode); before=$(stty -g)\n\
         while [ -e hold ]; do echo held; sleep 0.2; done\n\
         VISUAL=hive-edit EDITOR=/nonexistent/ed hive-edit '{}'\n\
         echo went-on-$?\n\
         [ \"$mode\" = \"$(mode)\" ] && echo same-terminal\n\
         stty -icanon min 0 time 3\n\
         echo \"typed[$(dd bs=100 count=1 2>/dev/null)]\"\n\
         stty \"$before\"\n",
        path.display()
    );
    crate::program::write_program(&parent, &script);
    parent
}

/// Runs [`parent`] in terminal 3, up to its prompt shown in the app: its id.
async fn under_a_parent(env: &Env, app: &mut Conn, path: &Path) -> String {
    let line = format!("{}\r", parent(env, path).display());
    app.input(3, &line).await;
    let prompt = shown(app, "first").await;
    app.output_until(3, "Close its tab").await;
    prompt
}

/// The `hive edit` that waits.
fn editing(env: &Env) -> Option<i32> {
    let edits = |pid: &i32| {
        let args = hive::procs::args(System, *pid).unwrap_or_default();
        args.get(1).is_some_and(|arg| arg == "edit")
    };
    env.processes().iter().map(|p| p.pid).find(edits)
}

#[tokio::test]
async fn ctrl_c_and_keys_typed_while_waiting_never_reach_claude() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    under_a_parent(&env, &mut app, &path).await;
    // An Enter here must not send the prompt afterwards.
    app.input(3, "yes\r").await;
    app.input(3, "\x03").await;
    let said = app.output_until(3, "typed[]").await;
    assert!(said.contains("went-on-0"), "{said}");
    assert!(said.contains("same-terminal"), "{said}");
    assert!(!said.contains("hit-by-ctrl-c"), "{said}");
    stop(daemon);
}

#[tokio::test]
async fn keys_typed_before_the_tab_closes_are_thrown_away() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    let prompt = under_a_parent(&env, &mut app, &path).await;
    app.input(3, "yes\r").await;
    let content = Some("typed".to_owned());
    app.send(0, Control::ClosePrompt { prompt, content }).await;
    let said = app.output_until(3, "typed[]").await;
    assert!(said.contains("same-terminal"), "{said}");
    // Not even echoed.
    assert!(!said.contains("yes"), "{said}");
    assert_eq!(read(&path), "typed");
    stop(daemon);
}

#[tokio::test]
async fn one_not_shown_gives_the_terminal_back_with_what_was_typed() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    let mut settings = hive::settings::new_install();
    settings.agents.prompt_in_hive = false;
    app.send(0, Control::SetSettings { settings }).await;
    let mark = env.path("data/hive/bin/own-editor");
    wait_until(|| mark.exists());
    // Typed ahead, for the editor: still there after `hive edit`, which starts none here.
    let hold = env.path("home/hold");
    std::fs::write(&hold, "").unwrap();
    let line = format!("{}\r", parent(&env, &path).display());
    app.input(3, &line).await;
    app.output_until(3, "held\r\n").await;
    app.input(3, "ahead\r").await;
    app.output_until(3, "ahead\r\n").await;
    std::fs::remove_file(hold).unwrap();
    let said = app.output_until(3, "typed[ahead]").await;
    let why = "cannot run your editor /nonexistent/ed";
    assert!(said.contains(why), "{said}");
    assert!(said.contains("went-on-1"), "{said}");
    assert!(said.contains("same-terminal"), "{said}");
    stop(daemon);
}

#[tokio::test]
async fn a_signal_gives_the_terminal_back() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    under_a_parent(&env, &mut app, &path).await;
    let waiting = Pid::from_raw(editing(&env).unwrap());
    kill(waiting, Signal::SIGTERM).unwrap();
    let said = app.output_until(3, "typed[]").await;
    assert!(said.contains("went-on-0"), "{said}");
    assert!(said.contains("same-terminal"), "{said}");
    stop(daemon);
}

#[tokio::test]
async fn hive_edit_ends_with_the_claude_that_ran_it() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    let prompt = under_a_parent(&env, &mut app, &path).await;
    let pid = read(&env.path("home/parent.pid")).trim().parse().unwrap();
    kill(Pid::from_raw(pid), Signal::SIGKILL).unwrap();
    loop {
        let (_, message) = app.control().await;
        if let Control::PromptEnded { prompt: ended } = message {
            assert_eq!(ended, prompt);
            break;
        }
    }
    // The shell has its terminal, as it wants it.
    app.input(3, "echo back | string upper\r").await;
    app.output_until(3, "BACK").await;
    wait_until(|| editing(&env).is_none());
    stop(daemon);
}

#[tokio::test]
async fn one_in_the_background_leaves_the_terminal_alone() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    let path = prompt(&env, "first");
    let line = format!("VISUAL=hive-edit hive-edit '{}' &\r", path.display());
    app.input(3, &line).await;
    // Changing it would have stopped it before it asked.
    let prompt = shown(&mut app, "first").await;
    let content = None;
    app.send(0, Control::ClosePrompt { prompt, content }).await;
    let (_, closed) = app.control().await;
    assert!(matches!(closed, Control::PromptClosed { .. }), "{closed:?}");
    stop(daemon);
}

#[tokio::test]
async fn any_other_file_opens_in_the_users_own_editor() {
    let env = Env::new();
    let (daemon, mut app) = started(&env).await;
    // What `git commit` has edited, from Claude's Bash tool.
    let message = env.path("home/COMMIT_EDITMSG");
    std::fs::write(&message, "").unwrap();
    edit(&mut app, &message).await;
    let theirs = format!("own {}|", env.path("home/my editor").display());
    app.output_until(3, "ended-0").await;
    assert_eq!(read(&message), theirs);
    // The service, and its terminals, have the user's `VISUAL`, not that of the `claude` around it.
    let line = "echo \"[$VISUAL]\" | string upper\r";
    app.input(3, line).await;
    app.output_until(3, "[ED-OF-MINE]").await;
    stop(daemon);
}

#[tokio::test]
async fn a_prompt_no_app_can_show_opens_in_the_users_own_editor() {
    let env = Env::new();
    let path = prompt(&env, "first");
    let run_on = |file: &Path, editor: PathBuf| {
        let mut hive = env.hive();
        hive.args(["edit", "--"])
            .arg(file)
            .env("HIVE_TERMINAL_ID", "3")
            .env("VISUAL", editor)
            .output()
            .unwrap()
    };
    let run = |editor| run_on(&path, editor);
    // No service.
    let mine = editor(&env);
    assert!(run(mine.clone()).status.success());
    let theirs = format!("own {}|", mine.display());
    assert_eq!(read(&path), theirs);
    // One whose app does not have the terminal.
    let daemon = env.daemon();
    let mut app = env.app().await;
    std::fs::write(&path, "again").unwrap();
    assert!(run(mine.clone()).status.success());
    assert_eq!(read(&path), theirs);
    // One whose app has it, but which this process does not run in.
    app.open_terminal(3, &env.path("home")).await;
    std::fs::write(&path, "again").unwrap();
    assert!(run(mine).status.success());
    assert_eq!(read(&path), theirs);
    // An editor that is not there: said, not hidden.
    let out = run("/nonexistent/ed".into());
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        said.contains("cannot run your editor /nonexistent/ed"),
        "{said}"
    );
    // The same of a file that is no prompt.
    let other = run_on(&env.path("home/x"), "/nonexistent/ed".into());
    assert!(!other.status.success());
    // With no editor named, the system's: none is on this `PATH`.
    let mut unnamed = env.hive();
    unnamed.env_remove("VISUAL").env_remove("EDITOR");
    let out = unnamed
        .arg("edit")
        .env("PATH", env.path("nowhere"))
        .output();
    let said = String::from_utf8_lossy(&out.unwrap().stderr).into_owned();
    assert!(said.contains("cannot run your editor vi: "), "{said}");
    // With no file at all, it is still the user's own that runs.
    let none = env.hive().arg("edit").env("VISUAL", "false").output();
    assert_eq!(none.unwrap().status.code(), Some(1));
    stop(daemon);
}

#[tokio::test]
async fn a_mark_that_cannot_be_removed_is_a_warning_and_hive_serves_on() {
    let env = Env::new();
    // A folder where the wrapper's mark goes.
    std::fs::create_dir_all(env.path("data/hive/bin/own-editor")).unwrap();
    let log = env.path("service.log");
    let mut hive = env.hive();
    hive.stderr(std::fs::File::create(&log).unwrap());
    let daemon = env.daemon_with(&mut hive);
    let mut app = env.app().await;
    app.open_terminal(3, &env.path("home")).await;
    let warned = "hive: warning: cannot set the editor of Claude's prompts: ";
    assert!(read(&log).contains(warned), "{}", read(&log));
    stop(daemon);
}

#[tokio::test]
async fn the_wrapper_follows_the_setting() {
    let env = Env::new();
    let daemon = env.daemon();
    let mut app = env.app().await;
    let mark = env.path("data/hive/bin/own-editor");
    assert!(!mark.exists());
    let mut settings = hive::settings::new_install();
    settings.agents.prompt_in_hive = false;
    app.send(0, Control::SetSettings { settings }).await;
    wait_until(|| mark.exists());
    stop(daemon);
    // Read again when the service starts.
    std::fs::remove_file(&mark).unwrap();
    let daemon = env.daemon();
    // Its socket takes connections a little before it serves one, which is after its settings.
    let _app = env.handshake(Role::App).await;
    assert!(mark.exists());
    stop(daemon);
}

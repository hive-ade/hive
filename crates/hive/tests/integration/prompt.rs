//! Claude's prompt in Hive (38.11): `hive-edit`, as Claude's Ctrl+G runs it in a Hive terminal,
//! against the service and an app. A `claude` is never run.

use std::path::{Path, PathBuf};

use hive_protocol::{Control, Role};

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
    assert_eq!(read(&path), "first");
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
    let _app = env.app().await;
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

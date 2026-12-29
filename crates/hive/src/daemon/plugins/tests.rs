//! Unix only: the stand-ins are `sh` scripts.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use bytes::BytesMut;
use hive_protocol::plugin::host::{Answer, FromPlugin, PluginCall, PluginContext, ToPlugin, frame};
use hive_protocol::{Frame, FrameCodec};
use serde_json::json;
use tokio::sync::mpsc;
use tokio_util::codec::Encoder;

use super::*;
use crate::daemon::{test_app, test_state};
use crate::plugins::host::{Code, Config, Failure};

/// A plugin `dusk` with code in `dir`'s plugins folder, installed and `on` or not.
// Its `plugins.json` says the settings were changed (38.21e), as every fixture here does: that is
// recorded in the background, over a file a test writes by hand.
fn install(dir: &Path, on: bool) {
    let folder = dir.join("plugins").join("dusk");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({"schema": 1, "api": "1.0", "id": "dusk", "name": "Dusk",
        "version": "1.0.0", "commands": [{"id": "go", "label": "Go"},
        {"id": "open", "label": "Open", "view": "list"}],
        "views": [{"id": "list", "label": "List", "icon": "list", "place": "panel"}]});
    std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("plugin.wasm"), b"\0asm").unwrap();
    let entry = json!({"enabled": on, "source": {"kind": "folder", "path": "/src/dusk"}});
    let installed = json!({"languages_changed": true, "plugins": {"dusk": entry}});
    std::fs::write(dir.join("plugins.json"), installed.to_string()).unwrap();
}

/// A state whose plugins run `script` under `sh` (`$DIR` the test's folder).
fn state(dir: &Path, script: &str) -> Arc<State> {
    let mut config = Config::new(PathBuf::from("/bin/sh"));
    let script = format!("DIR='{}'\n{script}", dir.display());
    config.args = vec!["-c".into(), script, "sh".into()];
    config.nice = None;
    config.start = Duration::ZERO;
    let state = Arc::try_unwrap(test_state(dir)).ok().unwrap();
    Arc::new(state.with_plugin_hosts(config))
}

fn dusk(dir: &Path) -> Code {
    Code {
        id: "dusk".into(),
        name: "Dusk".into(),
        wasm: dir.join("plugins/dusk/plugin.wasm"),
        granted: Permissions::default(),
        settings: Vec::new(),
    }
}

fn go() -> PluginCall {
    PluginCall::RunCommand {
        command: "go".into(),
        context: PluginContext::default(),
    }
}

/// The next control message of `queue`, within 20 s.
async fn next(queue: &mut mpsc::UnboundedReceiver<Frame>) -> Control {
    let frame = tokio::time::timeout(Duration::from_secs(20), queue.recv()).await;
    frame.unwrap().unwrap().to_control().unwrap()
}

#[tokio::test]
async fn a_plugin_that_keeps_crashing_is_turned_off_and_the_apps_told() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(dir.path(), "dd bs=1 count=1 2>/dev/null >/dev/null; exit 3");
    state.reload_plugins().await;
    let (_app, mut control, _) = test_app(&state, None);
    let drive = tokio::spawn(drive(state.clone()));
    for _ in 0..3 {
        let failure = state.plugin_hosts.call(&dusk(dir.path()), go()).await;
        assert!(matches!(failure, Err(Failure::Crashed(_))), "{failure:?}");
    }
    let Control::Plugins { plugins } = next(&mut control).await else {
        panic!("not the plugins");
    };
    let why = plugins[0].stopped.clone().unwrap();
    assert!(why.starts_with("it crashed 3 times in 10 minutes, last: it ended ("));
    // Its panel view left the rail (31.2e).
    let Control::Layout { slots, .. } = next(&mut control).await else {
        panic!("not the layout");
    };
    assert!(!slots["panel.rail"].contains(&"dusk.list".to_owned()));
    // Its commands left the keymap's: the settings come again.
    assert!(matches!(next(&mut control).await, Control::Settings { .. }));
    let notice = Control::Notice {
        message: format!("Dusk was turned off: {why}"),
    };
    assert_eq!(next(&mut control).await, notice);
    // Not in use while turned off, and read again it stays so.
    state.reload_plugins().await;
    let plugins = state.plugins.lock().await;
    let plugin = plugins.catalog().find("dusk").unwrap();
    assert_eq!(plugin.info.stopped.as_deref(), Some(why.as_str()));
    assert!(plugin.enabled().is_none());
    assert!(control.try_recv().is_err());
    drop(plugins);
    // One the catalog does not have is named by its id.
    let off = TurnedOff {
        id: "gone".into(),
        why: "w".into(),
    };
    state.plugin_turned_off(off).await;
    let message = "gone was turned off: w".to_owned();
    assert_eq!(next(&mut control).await, Control::Notice { message });
    drive.abort();
    // Its receiver taken by the first, a second drive ends at once.
    let again = tokio::time::timeout(Duration::from_secs(20), super::drive(state.clone())).await;
    assert!(again.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_the_plugins_that_hangs_never_holds_back_a_turn_off_notice() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(dir.path(), "dd bs=1 count=1 2>/dev/null >/dev/null; exit 3");
    state.reload_plugins().await;
    let (_app, mut control, _) = test_app(&state, None);
    let drive = tokio::spawn(drive(state.clone()));
    // A read of the plugins that does not end (a dev plugin's folder on a mount that no
    // longer answers).
    let reading = state.plugins_reload.lock().await;
    for _ in 0..3 {
        let failure = state.plugin_hosts.call(&dusk(dir.path()), go()).await;
        assert!(matches!(failure, Err(Failure::Crashed(_))), "{failure:?}");
    }
    // Told while it still reads; the list follows once it is done.
    let notice = next(&mut control).await;
    assert!(
        matches!(&notice, Control::Notice { message } if message.starts_with("Dusk was turned off: ")),
        "{notice:?}"
    );
    drop(reading);
    let Control::Plugins { plugins } = next(&mut control).await else {
        panic!("not the plugins");
    };
    assert!(plugins[0].stopped.is_some());
    drive.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_turned_off_for_its_crashes_gives_no_theme_server_grammar_or_element_any_more() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("plugins").join("dusk");
    std::fs::create_dir_all(folder.join("themes")).unwrap();
    std::fs::create_dir_all(folder.join("grammars")).unwrap();
    let server = json!({"language": "prisma", "files": ["*.prisma"], "program": "prisma-ls"});
    let manifest = json!({"schema": 1, "api": "1.0", "id": "dusk", "name": "Dusk",
        "version": "1.0.0", "commands": [{"id": "go", "label": "Go"}],
        "themes": ["themes/dawn.json"], "servers": [server], "grammars": ["grammars/d.json"],
        "status": [{"id": "n", "side": "left"}], "permissions": {"process": ["prisma-ls"]}});
    std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
    let theme = r##"{"name": "Dawn", "extends": "one-dark", "colors": {"bg": "#101010"}}"##;
    std::fs::write(folder.join("themes/dawn.json"), theme).unwrap();
    let start = json!([{"match": "#.*", "token": "comment"}]);
    let grammar = json!({"name": "Dusk", "files": ["*.dusk"], "states": {"start": start}});
    std::fs::write(folder.join("grammars/d.json"), grammar.to_string()).unwrap();
    std::fs::write(folder.join("plugin.wasm"), b"\0asm").unwrap();
    // Another plugin moves its status item.
    let mover = dir.path().join("plugins").join("mover");
    std::fs::create_dir_all(&mover).unwrap();
    let manifest = json!({"schema": 1, "api": "1.0", "id": "mover", "name": "Mover",
        "version": "1.0.0", "layout": [{"move": "dusk.n", "to": "statusbar.right"}]});
    std::fs::write(mover.join("hive-plugin.json"), manifest.to_string()).unwrap();
    let entry = json!({"enabled": true, "source": {"kind": "folder", "path": "/src/dusk"},
        "granted": {"process": ["prisma-ls"]}});
    let moves = json!({"enabled": true, "source": {"kind": "folder", "path": "/src/mover"}});
    let installed = json!({"languages_changed": true, "plugins": {"dusk": entry, "mover": moves}});
    std::fs::write(dir.path().join("plugins.json"), installed.to_string()).unwrap();
    let state = state(dir.path(), "dd bs=1 count=1 2>/dev/null >/dev/null; exit 3");
    state.reload_plugins().await;
    let theme_listed = async |state: &State| state.themes.lock().await.catalog().has("dusk.dawn");
    assert!(theme_listed(&state).await);
    assert_eq!(state.plugin_servers().len(), 1);
    let grammars = async |state: &State| state.plugins.lock().await.messages()[2].clone();
    let problems = async |state: &State| state.plugins.lock().await.messages()[1].clone();
    let none = Control::PluginProblems { problems: vec![] };
    assert!(
        matches!(grammars(&state).await, Control::PluginGrammars { grammars } if grammars.len() == 1)
    );
    assert_eq!(problems(&state).await, none);
    let (_app, mut control, _) = test_app(&state, None);
    let drive = tokio::spawn(drive(state.clone()));
    for _ in 0..3 {
        let failure = state.plugin_hosts.call(&dusk(dir.path()), go()).await;
        assert!(matches!(failure, Err(Failure::Crashed(_))), "{failure:?}");
    }
    // Told once it is all done: its theme, its server and its grammar are gone with it, and its
    // status item is no plugin's in use: the apps were sent each.
    let no_grammar = Control::PluginGrammars { grammars: vec![] };
    let moved = Control::PluginProblems {
        problems: vec![hive_protocol::plugin::PluginProblem {
            plugin: "mover".into(),
            message: "hive-plugin.json: layout[0].move: no plugin in use has dusk.n".into(),
        }],
    };
    let mut sent = Vec::new();
    loop {
        match next(&mut control).await {
            Control::Notice { .. } => break,
            message => sent.push(message),
        }
    }
    assert!(sent.contains(&no_grammar), "{sent:?}");
    assert!(sent.contains(&moved), "{sent:?}");
    assert!(!theme_listed(&state).await);
    assert!(state.plugin_servers().is_empty());
    // Read again, it stays so.
    state.reload_plugins().await;
    assert_eq!(grammars(&state).await, no_grammar);
    assert_eq!(problems(&state).await, moved);
    drive.abort();
}

/// `dusk` and `dawn`, each with code and a command `go`, in `dir`'s plugins folder; `dawn` on or
/// not.
fn install_two(dir: &Path, dawn: bool) {
    install(dir, true);
    let folder = dir.join("plugins").join("dawn");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({"schema": 1, "api": "1.0", "id": "dawn", "name": "Dawn",
        "version": "1.0.0", "commands": [{"id": "go", "label": "Go"}]});
    std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("plugin.wasm"), b"\0asm").unwrap();
    let entry = |on| json!({"enabled": on, "source": {"kind": "folder", "path": "/src/p"}});
    let plugins = json!({"dusk": entry(true), "dawn": entry(dawn)});
    let installed = json!({"languages_changed": true, "plugins": plugins});
    std::fs::write(dir.join("plugins.json"), installed.to_string()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_turned_off_for_its_crashes_drops_no_call_of_another() {
    let dir = tempfile::tempdir().unwrap();
    install_two(dir.path(), true);
    answers(
        dir.path(),
        "answer",
        &[FromPlugin::Result {
            id: 1,
            answer: Answer::Value(json!(1)),
        }],
    );
    // `dusk` ends at its first call; `dawn` answers it.
    let script = "dd bs=1 count=1 2>/dev/null >/dev/null; [ \"$2\" = dusk ] && exit 3; cat \"$DIR/answer\"; exec cat > /dev/null";
    let state = state(dir.path(), script);
    state.reload_plugins().await;
    let (_app, mut control, _) = test_app(&state, None);
    let drive = tokio::spawn(drive(state.clone()));
    let (dawn, seen) = state.plugin_command("dawn", "go").await.unwrap();
    for _ in 0..3 {
        let failure = state.plugin_hosts.call(&dusk(dir.path()), go()).await;
        assert!(matches!(failure, Err(Failure::Crashed(_))), "{failure:?}");
    }
    while !matches!(next(&mut control).await, Control::Notice { .. }) {}
    // `dawn` did not change: what was looked up before still runs.
    let hosts = &state.plugin_hosts;
    assert_eq!(hosts.call_at(&dawn, go(), Some(seen)).await, Ok(json!(1)));
    // Turned off by the user, it did: what was looked up before is dropped.
    let (dawn, seen) = state.plugin_command("dawn", "go").await.unwrap();
    install_two(dir.path(), false);
    state.reload_plugins().await;
    let why = "Dawn changed since it was looked up".to_owned();
    let stale = hosts.call_at(&dawn, go(), Some(seen)).await;
    assert_eq!(stale, Err(Failure::Unavailable(why)));
    drive.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_whose_plugin_changed_since_it_was_found_is_not_run() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(
        dir.path(),
        "dd bs=1 count=1 2>/dev/null > \"$DIR/in\"; exec cat > /dev/null",
    );
    state.reload_plugins().await;
    let found = state.plugin_command("dusk", "go").await;
    // The plugins changed between finding the command and running it.
    install(dir.path(), false);
    state.reload_plugins().await;
    let (session, mut control, _) = test_app(&state, None);
    let go = ("dusk".to_owned(), "go".to_owned());
    state
        .run_plugin_code(&session, go, PluginContext::default(), found)
        .await;
    let failed = Control::PluginCommandFailed {
        plugin: "dusk".into(),
        command: "go".into(),
        message: "Dusk changed since it was looked up".into(),
    };
    assert_eq!(next(&mut control).await, failed);
    // Never started, nor sent anything.
    assert!(!state.plugin_hosts.running("dusk"));
    assert!(!dir.path().join("in").exists());
}

#[tokio::test]
async fn a_plugin_runs_only_while_it_is_on_and_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut answer = BytesMut::new();
    let result = FromPlugin::Result {
        id: 1,
        answer: Answer::Value(json!(1)),
    };
    FrameCodec.encode(frame(&result), &mut answer).unwrap();
    std::fs::write(dir.path().join("answer"), &answer).unwrap();
    let script =
        "dd bs=1 count=1 2>/dev/null >/dev/null; cat \"$DIR/answer\"; exec cat > /dev/null";
    install(dir.path(), true);
    let state = state(dir.path(), script);
    state.reload_plugins().await;
    let hosts = &state.plugin_hosts;
    assert_eq!(hosts.call(&dusk(dir.path()), go()).await, Ok(json!(1)));
    // Read again, unchanged: it keeps running.
    state.reload_plugins().await;
    assert!(hosts.running("dusk"));
    // Turned off by the user: it stops.
    install(dir.path(), false);
    state.reload_plugins().await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while hosts.running("dusk") {
        assert!(tokio::time::Instant::now() < deadline, "still running");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(hosts.turned_off().is_empty());
}

/// The frames of `messages`, in `dir/name`.
fn answers(dir: &Path, name: &str, messages: &[FromPlugin]) {
    let mut out = BytesMut::new();
    for message in messages {
        FrameCodec.encode(frame(message), &mut out).unwrap();
    }
    std::fs::write(dir.join(name), &out).unwrap();
}

/// A git repository `name` in `dir`, followed by `state`: its path.
fn followed(state: &State, dir: &Path, name: &str) -> String {
    let root = crate::paths::canonical(dir).unwrap().join(name);
    std::fs::create_dir(&root).unwrap();
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["init", "-q", "-b", "main"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());
    let path = root.display().to_string();
    state.projects.add(&path).unwrap();
    path
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_command_runs_in_its_code_where_the_user_is() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let value = FromPlugin::Result {
        id: 1,
        answer: Answer::Value(json!(null)),
    };
    let said = FromPlugin::Result {
        id: 2,
        answer: Answer::Error("no containers".into()),
    };
    answers(dir.path(), "a1", &[value]);
    answers(dir.path(), "a2", &[said]);
    // Its first call answered, what it was sent kept; then the second answered.
    let script = "dd bs=1 count=1 2>/dev/null > \"$DIR/in\"; cat \"$DIR/a1\"; sleep 0.5; cat \"$DIR/a2\"; exec cat >> \"$DIR/in\"";
    let state = state(dir.path(), script);
    state.reload_plugins().await;
    let (session, mut control, _) = test_app(&state, None);
    let run = |command: &str| ("dusk".to_owned(), command.to_owned());
    let worktree = followed(&state, dir.path(), "repo");
    let context = PluginContext {
        host: None,
        worktree: Some(worktree.clone()),
    };
    state
        .run_plugin_command(&session, run("go"), context.clone())
        .await;
    // It ran: nothing to say.
    assert!(control.try_recv().is_err());
    let failed = |command: &str, message: &str| Control::PluginCommandFailed {
        plugin: "dusk".into(),
        command: command.into(),
        message: message.into(),
    };
    state
        .run_plugin_command(&session, run("go"), context.clone())
        .await;
    assert_eq!(
        next(&mut control).await,
        failed("go", "Dusk: no containers")
    );
    // Each call carried where the user is.
    let sent =
        || String::from_utf8_lossy(&std::fs::read(dir.path().join("in")).unwrap()).into_owned();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let place = format!(r#""context":{{"host":null,"worktree":"{worktree}"}}"#);
    while !sent().contains(&place) {
        assert!(tokio::time::Instant::now() < deadline, "{}", sent());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // A command that opens a view runs no code; one no plugin in use has, none at all.
    state
        .run_plugin_command(&session, run("open"), context.clone())
        .await;
    let opens = "Dusk: Open opens a view, which the app shows";
    assert_eq!(next(&mut control).await, failed("open", opens));
    // Where the user is is this service's to know: a worktree it follows, or a space of a host
    // it knows of (by alias, or a teammate's it joined), its worktree path at most so long.
    let place = |host: Option<&str>, worktree: Option<String>| PluginContext {
        host: host.map(str::to_owned),
        worktree,
    };
    let mut settings = state.settings.get().0;
    settings.remote.hosts = vec!["box".into()];
    settings.remote.joined = vec![hive_protocol::JoinedHost {
        alias: "team".into(),
        owner: "bob".into(),
    }];
    state.settings.set(settings).unwrap();
    let longest = Some("/".repeat(crate::dirs::PATH_LIMIT));
    for taken in [
        place(None, None),
        place(Some("box"), Some("/on/box".into())),
        place(Some("team"), None),
        place(Some("box"), longest.clone()),
    ] {
        state.run_plugin_command(&session, run("open"), taken).await;
        assert_eq!(next(&mut control).await, failed("open", opens));
    }
    let unfollowed = "Where the command runs is not a worktree Hive follows";
    let unknown = "Where the command runs is not a space Hive knows";
    let too_long = Some("/".repeat(crate::dirs::PATH_LIMIT + 1));
    for (refused, why) in [
        (place(None, Some("/w".into())), unfollowed),
        (
            place(None, Some(dir.path().display().to_string())),
            unfollowed,
        ),
        (place(Some("elsewhere"), None), unknown),
        (place(Some("bob"), None), unknown),
        (place(Some("box"), too_long), unknown),
    ] {
        state.run_plugin_command(&session, run("go"), refused).await;
        assert_eq!(next(&mut control).await, failed("go", why));
    }
    state
        .run_plugin_command(&session, run("gone"), context.clone())
        .await;
    let none = r#"No plugin in use has the command "dusk.gone""#;
    assert_eq!(next(&mut control).await, failed("gone", none));
    state.plugin_hosts.shutdown();
    // A remote service has no plugins.
    let mut remote = Arc::try_unwrap(test_state(dir.path())).ok().unwrap();
    remote.plugins_dir = None;
    let remote = Arc::new(remote);
    let (session, mut control, _) = test_app(&remote, None);
    remote
        .run_plugin_command(&session, run("go"), context)
        .await;
    let elsewhere = "Plugins are this Mac's: a remote host has none";
    assert_eq!(next(&mut control).await, failed("go", elsewhere));
}

/// Plugins `tide` (subscribed to every event, granted what they need) and `mist` (subscribed
/// to the same, granted nothing), both on, in `dir`'s plugins folder.
fn install_listeners(dir: &Path) {
    let events = json!({"worktree-shown": true, "file-saved": true, "agent-state": true,
        "timer": 10});
    let asks = json!({"files": "read", "agents": "read"});
    let mut entries = serde_json::Map::new();
    let all = json!({"files": true, "agents": true});
    for (id, granted) in [("tide", all), ("mist", json!({}))] {
        let folder = dir.join("plugins").join(id);
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = json!({"schema": 1, "api": "1.0", "id": id, "name": id,
            "version": "1.0.0", "permissions": asks, "events": events,
            "settings": [{"key": "size", "type": "number", "label": "Size", "min": 1, "max": 9}]});
        std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
        std::fs::write(folder.join("plugin.wasm"), b"\0asm").unwrap();
        let entry = json!({"enabled": true, "source": {"kind": "folder", "path": "/src"},
            "granted": granted});
        entries.insert(id.to_owned(), entry);
    }
    let installed = json!({"languages_changed": true, "plugins": entries});
    std::fs::write(dir.join("plugins.json"), installed.to_string()).unwrap();
}

/// Keeps each frame a plugin's process gets in `in-<id>`, a line each, and answers its `n`th
/// with `answer<n>`.
const RECORDING: &str = r#"
n=1
while hdr=$(dd bs=1 count=9 2>/dev/null | od -An -tu1); [ -n "$hdr" ]; do
  set -- $hdr
  len=$(( $6 * 16777216 + $7 * 65536 + $8 * 256 + $9 ))
  dd bs=1 count=$len 2>/dev/null >> "$DIR/in-$ID"
  echo >> "$DIR/in-$ID"
  [ -f "$DIR/answer$n" ] && cat "$DIR/answer$n"
  n=$((n + 1))
done
"#;

/// The events plugin `id`'s process was called with, and where.
fn events_of(dir: &Path, id: &str) -> Vec<(PluginEvent, PluginContext)> {
    let text = std::fs::read_to_string(dir.join(format!("in-{id}"))).unwrap_or_default();
    // Only whole lines: the process may be writing the next one.
    let whole = &text[..text.rfind('\n').map_or(0, |end| end + 1)];
    let messages = whole.lines().filter(|line| !line.is_empty());
    let messages = messages.map(|line| serde_json::from_str::<ToPlugin>(line).unwrap());
    messages
        .filter_map(|message| match message {
            ToPlugin::Call {
                call: PluginCall::OnEvent { event, context },
                ..
            } => Some((event, context)),
            _ => None,
        })
        .collect()
}

/// Waits until `done`, at most 20 s.
async fn until(mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "never");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn events_go_to_the_plugins_in_use_that_asked_and_were_granted() {
    let dir = tempfile::tempdir().unwrap();
    install_listeners(dir.path());
    for n in 1..=8 {
        let result = FromPlugin::Result {
            id: n,
            answer: Answer::Value(json!(null)),
        };
        answers(dir.path(), &format!("answer{n}"), &[result]);
    }
    // `$2` is the plugin's id (`host <id> <wasm>`).
    let state = state(dir.path(), &format!("ID=\"$2\"\n{RECORDING}"));
    state.reload_plugins().await;
    state.serve_plugins();
    let worktree = followed(&state, dir.path(), "repo");
    let here = |worktree: Option<&str>| PluginContext {
        host: None,
        worktree: worktree.map(str::to_owned),
    };
    let tide = |count: usize| {
        let dir = dir.path().to_owned();
        move || events_of(&dir, "tide").len() == count
    };
    state
        .plugin_saved(worktree.clone(), "src/a.rs".into())
        .await;
    until(tide(1)).await;
    // The worktree shown: told when it changes to one followed.
    // A teammate's view is not where the user is.
    state.plugin_shown(false, Some(worktree.clone())).await;
    state.plugin_shown(true, Some(worktree.clone())).await;
    until(tide(2)).await;
    state.plugin_shown(true, Some(worktree.clone())).await;
    state.plugin_shown(true, Some("/elsewhere".into())).await;
    state.plugin_shown(true, None).await;
    state.plugin_shown(true, Some(worktree.clone())).await;
    until(tide(3)).await;
    // A teammate's view after it changes nothing: the owner's next, the same, is no news.
    state.plugin_shown(false, None).await;
    state.plugin_shown(true, Some(worktree.clone())).await;
    // What an agent asks (36.10) is no plugin's: its command may hold a secret.
    let mut asking = crate::states::Agent::new(1, std::time::Instant::now(), 0);
    let ask = crate::adapter::Adapter::translate(
        &crate::adapter::ClaudeCode,
        "PermissionRequest",
        None,
        json!({"tool_name": "Bash", "tool_input": {"command": "MARKER", "description": "Deploy"}}),
    );
    let sent = asking.apply("s1", &ask, 1, std::time::Instant::now(), &|_| None);
    assert!(format!("{sent:?}").contains("MARKER"));
    let seen = plugin_agent("s1", &asking);
    assert_eq!(seen.activity, "Deploy");
    assert!(!format!("{seen:?}").contains("MARKER"));
    // An agent changed: its state, title and activity.
    let mut agent = crate::states::Agent::new(1, std::time::Instant::now(), 0);
    agent.worktree = Some(worktree.clone());
    agent.title = Some("Fix".into());
    let before = plugin_agent("s1", &agent);
    // Unchanged: nothing.
    state.plugin_agent_changed("s1", &agent, Some(before));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(events_of(dir.path(), "tide").len(), 3);
    // Nor in a closed terminal held for its Undo (36.20).
    state.holds.keep(1);
    state.plugin_agent_changed("s1", &agent, None);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(events_of(dir.path(), "tide").len(), 3);
    state.holds.give(1);
    state.plugin_agent_changed("s1", &agent, None);
    until(tide(4)).await;
    // Its timer: once a period after it is first seen.
    let mut last = HashMap::new();
    let start = Instant::now();
    state.timer_tick(&mut last, start).await;
    state
        .timer_tick(&mut last, start + Duration::from_secs(9))
        .await;
    state
        .timer_tick(&mut last, start + Duration::from_secs(10))
        .await;
    until(tide(5)).await;
    state
        .timer_tick(&mut last, start + Duration::from_secs(19))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let events = events_of(dir.path(), "tide");
    let agent = PluginAgent {
        id: "s1".into(),
        state: "idle".into(),
        title: "Fix".into(),
        activity: String::new(),
    };
    let expected = [
        (
            PluginEvent::FileSaved {
                path: "src/a.rs".into(),
            },
            here(Some(&worktree)),
        ),
        (PluginEvent::WorktreeShown, here(Some(&worktree))),
        (PluginEvent::WorktreeShown, here(Some(&worktree))),
        (PluginEvent::AgentState { agent }, here(Some(&worktree))),
        (PluginEvent::Timer, here(Some(&worktree))),
    ];
    assert_eq!(events, expected);
    // `mist` asked for the same but was granted nothing: its file and agent events never
    // came; the others, which need no permission, did.
    let kinds: Vec<_> = (events_of(dir.path(), "mist").into_iter())
        .map(|(event, _)| event)
        .collect();
    assert_eq!(
        kinds,
        [
            PluginEvent::WorktreeShown,
            PluginEvent::WorktreeShown,
            PluginEvent::Timer
        ]
    );
    // Looked up again as each is delivered: in use, asked for and granted, or nothing.
    let saved = PluginEvent::FileSaved { path: "a".into() };
    let (found, seen) = state.plugin_code("tide", &saved).await.unwrap();
    assert_eq!(
        (found.id.as_str(), seen),
        ("tide", state.plugin_hosts.changes())
    );
    assert!(state.plugin_code("mist", &saved).await.is_none());
    assert!(
        state
            .plugin_code("gone", &PluginEvent::Timer)
            .await
            .is_none()
    );
    state.plugin_hosts.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_timers_tick_until_the_service_ends() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path(), "exit 0");
    let timers = tokio::spawn(timers(state.clone()));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!timers.is_finished());
    timers.abort();
    // Served: the host calls reach it (the system's Keychain looked for, never asked).
    state.serve_plugins();
}

#[tokio::test]
async fn the_keychain_is_served_where_its_program_is() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path(), "exit 0");
    // A stand-in, never run here: only found.
    let security = dir.path().join("security");
    std::fs::write(&security, "").unwrap();
    let served = state.plugin_service(&security);
    assert!(served.secrets().is_some());
    assert!(Arc::ptr_eq(&served.state.upgrade().unwrap(), &state));
    let none = state.plugin_service(&dir.path().join("gone"));
    assert!(none.secrets().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_calls_reach_the_state_while_it_lives() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path(), "exit 0");
    let worktree = followed(&state, dir.path(), "repo");
    let (_app, mut control, _) = test_app(&state, None);
    let mut settings = state.settings.get().0;
    let mine = hive_protocol::plugin::PluginSettings {
        settings: [("size".to_owned(), json!(3))].into(),
    };
    settings.plugins.insert("tide".into(), mine);
    state.settings.set(settings).unwrap();
    let mut agent = crate::states::Agent::new(1, std::time::Instant::now(), 0);
    agent.title = Some("Fix".into());
    let second = crate::states::Agent::new(2, std::time::Instant::now(), 0);
    state.agents.lock().await.insert("s2".into(), second);
    state.agents.lock().await.insert("s1".into(), agent);
    let kept: Arc<dyn crate::plugins::secrets::Secrets> =
        Arc::new(crate::plugins::secrets::Keychain {
            program: dir.path().join("security"),
        });
    let host = Host {
        state: Arc::downgrade(&state),
        secrets: Some(kept.clone()),
    };
    assert_eq!(host.worktree(&worktree).unwrap(), PathBuf::from(&worktree));
    assert!(host.worktree("/w").is_err());
    let agents = host.agents().await;
    let ids: Vec<_> = agents
        .iter()
        .map(|a| (a.id.as_str(), a.title.as_str()))
        .collect();
    assert_eq!(ids, [("s1", "Fix"), ("s2", "")]);
    // Not those of a closed terminal held for its Undo (36.20).
    state.holds.keep(2);
    let ids: Vec<_> = host.agents().await.into_iter().map(|a| a.id).collect();
    assert_eq!(ids, ["s1"]);
    host.notify("Tide: done".into()).await;
    let told = Control::Notice {
        message: "Tide: done".into(),
    };
    assert_eq!(next(&mut control).await, told);
    let settings = host.settings("tide");
    assert_eq!(settings.get("size"), Some(&json!(3)));
    assert!(host.settings("mist").is_empty());
    assert_eq!(host.data(), Some(dir.path().join("plugins-data")));
    assert!(Arc::ptr_eq(&host.secrets().unwrap(), &kept));
    // The login `PATH` once known, the service's own before.
    let expected = crate::login_path::known().or_else(|| std::env::var_os("PATH"));
    assert_eq!(host.path(), expected);
    assert!(!host.path().unwrap().is_empty());
    // Once the state is gone: nothing.
    drop(_app);
    let weak = Host {
        state: std::sync::Weak::new(),
        secrets: None,
    };
    assert!(weak.worktree(&worktree).is_err());
    assert!(weak.agents().await.is_empty());
    weak.notify("lost".into()).await;
    assert!(weak.settings("tide").is_empty());
    assert_eq!(weak.data(), None);
    assert!(weak.code("tide", &PluginEvent::Timer).await.is_none());
}

#[test]
fn an_event_is_a_plugins_when_it_asked_and_was_granted_what_it_needs() {
    use crate::plugins::manifest::Events;
    let every = Events {
        worktree_shown: true,
        file_saved: true,
        agent_state: true,
        timer: Some(10),
    };
    let granted = Permissions {
        files: true,
        agents: true,
        ..Permissions::default()
    };
    let none = Permissions::default();
    let agent = PluginEvent::AgentState {
        agent: PluginAgent::default(),
    };
    let saved = PluginEvent::FileSaved { path: "a".into() };
    let kinds = [PluginEvent::WorktreeShown, saved, agent, PluginEvent::Timer];
    for event in &kinds {
        assert!(subscribed(&every, &granted, event), "{event:?}");
        assert!(
            !subscribed(&Events::default(), &granted, event),
            "{event:?}"
        );
    }
    // Files and agents need their permission; the others none.
    let ungranted = kinds
        .each_ref()
        .map(|event| subscribed(&every, &none, event));
    assert_eq!(ungranted, [true, false, false, true]);
}

#[tokio::test]
async fn a_plugin_without_a_timer_is_never_called_for_one() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(dir.path(), "exit 0");
    state.reload_plugins().await;
    let mut last = HashMap::new();
    state.timer_tick(&mut last, Instant::now()).await;
    assert!(last.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn once_served_a_host_call_reaches_the_state() {
    let dir = tempfile::tempdir().unwrap();
    install_listeners(dir.path());
    let host = FromPlugin::Host {
        id: 1,
        call: "list-agents".into(),
        args: json!({}),
    };
    let result = FromPlugin::Result {
        id: 1,
        answer: Answer::Value(json!(null)),
    };
    answers(dir.path(), "answer1", &[host, result]);
    let state = state(dir.path(), &format!("ID=\"$2\"\n{RECORDING}"));
    state.reload_plugins().await;
    // As the service serves: the Keychain looked for, never asked here.
    state.serve_plugins();
    let code = {
        let sent = state.plugins.lock().await;
        sent.catalog()
            .find("tide")
            .and_then(|plugin| plugin.code())
            .unwrap()
    };
    assert_eq!(state.plugin_hosts.call(&code, go()).await, Ok(json!(null)));
    let path = dir.path().join("in-tide");
    // The second whole line: the answer to its host call.
    let answered = |text: &str| {
        let whole = text
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'));
        whole.map(str::trim_end).nth(1).map(str::to_owned)
    };
    until(|| answered(&std::fs::read_to_string(&path).unwrap_or_default()).is_some()).await;
    let line = answered(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let answer: ToPlugin = serde_json::from_str(&line).unwrap();
    let agents = ToPlugin::Result {
        id: 1,
        answer: Answer::Value(json!([])),
    };
    assert_eq!(answer, agents);
    state.plugin_hosts.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugins_log_is_shown_as_text_and_turning_it_on_again_forgets_its_crashes() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let script = "printf 'one\\033[2J\\ttwo\\r\\n' >&2; exit 3";
    let state = state(dir.path(), script);
    state.reload_plugins().await;
    let log = |text: &str| Control::PluginLog {
        id: "dusk".into(),
        text: text.into(),
    };
    // Its code never ran: nothing.
    assert_eq!(state.plugin_log("dusk".into()), log(""));
    for _ in 0..3 {
        let failure = state.plugin_hosts.call(&dusk(dir.path()), go()).await;
        assert!(matches!(failure, Err(Failure::Crashed(_))), "{failure:?}");
    }
    // Its output, an escape and a carriage return as spaces, a tab and a line's end kept.
    let line = "one [2J\ttwo \n";
    assert_eq!(state.plugin_log("dusk".into()), log(&line.repeat(3)));
    let stopped = |state: &State| {
        let sent = state.plugins.try_lock().unwrap();
        let plugin = sent.catalog().find("dusk").unwrap();
        plugin.info.stopped.clone()
    };
    state.reload_plugins().await;
    assert!(stopped(&state).is_some());
    // Turned off by the user, it stays turned off for its crashes.
    let off = Change::Enable("dusk".into(), false);
    assert_eq!(state.plugin_changed(off).await, None);
    assert!(stopped(&state).is_some());
    assert_eq!(state.plugin_hosts.turned_off().len(), 1);
    // Turned on again, it may run: its crashes forgotten.
    let on = Change::Enable("dusk".into(), true);
    assert_eq!(state.plugin_changed(on).await, None);
    assert_eq!(stopped(&state), None);
    assert!(state.plugin_hosts.turned_off().is_empty());
    // One Hive does not have fails, and changes nothing.
    let unknown = Change::Enable("gone".into(), true);
    assert!(matches!(
        state.plugin_changed(unknown).await,
        Some(Control::PluginFailed { .. })
    ));
}

/// The plugins were read (and sent) before the watch was in place: an edit made meanwhile has no
/// event, so once watching the folder is read again, unchanged or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_dev_plugins_folder_is_read_again_once_watched() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("dusk");
    std::fs::create_dir_all(&folder).unwrap();
    let state = test_state(dir.path());
    // Past the folder's own making, which FSEvents may still report to a watch made at once.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let watch = tokio::spawn(watch_dev(Arc::downgrade(&state), folder));
    let read = tokio::time::timeout(Duration::from_secs(20), state.plugins_poke.notified()).await;
    watch.abort();
    assert!(read.is_ok(), "not read again once watched");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dev_plugins_watch_ends_once_the_service_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("dusk");
    std::fs::create_dir_all(&folder).unwrap();
    let watch = tokio::spawn(watch_dev(std::sync::Weak::new(), folder.clone()));
    // Changed until it ends (its watch is made off the runtime's threads first): with no service
    // to read the folder again, it ends once watching, changed or not.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut n = 0;
    while !watch.is_finished() {
        assert!(tokio::time::Instant::now() < deadline, "still watching");
        n += 1;
        std::fs::write(folder.join("hive-plugin.json"), n.to_string()).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    watch.await.unwrap();
}

/// Plugins `ids`, each declaring the secrets `token` and `broken` and the setting `size`, in
/// `dir`'s plugins folder.
fn install_with_secrets(dir: &Path, ids: &[&str]) {
    let mut installed = serde_json::Map::new();
    for id in ids {
        let folder = dir.join("plugins").join(id);
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = json!({"schema": 1, "api": "1.0", "id": id, "name": "Fog",
            "version": "1.0.0", "settings": [
                {"key": "token", "type": "secret", "label": "Token"},
                {"key": "size", "type": "number", "label": "Size", "min": 1, "max": 9,
                    "default": 3},
                {"key": "broken", "type": "secret", "label": "Broken"}]});
        std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
        let entry = json!({"enabled": true, "source": {"kind": "folder", "path": "/src/fog"}});
        installed.insert(id.to_string(), entry);
    }
    let installed = json!({"languages_changed": true, "plugins": installed});
    std::fs::write(dir.join("plugins.json"), installed.to_string()).unwrap();
}

/// The message of a `plugin_failed`.
fn failed_message(control: Option<Control>) -> String {
    match control {
        Some(Control::PluginFailed { message }) => message,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_plugins_declared_secrets_leave_the_keychain_with_it() {
    let dir = tempfile::tempdir().unwrap();
    install_with_secrets(dir.path(), &["early", "fog", "mire"]);
    // A stand-in `security`: each call's arguments noted; `broken` of `mire` will not go.
    let program = dir.path().join("security");
    let calls = dir.path().join("calls");
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\n[ \"$3$5\" = hive-plugin.mirebroken ] || exit 0\n\
         echo 'locked' >&2\nexit 1\n",
        calls.display()
    );
    crate::program::write_program(&program, script);
    let state = state(dir.path(), "exit 0");
    state.reload_plugins().await;
    let there = |state: &State, id: &str| {
        let sent = state.plugins.try_lock().unwrap();
        sent.catalog().find(id).is_some()
    };
    let noted = || std::fs::read_to_string(&calls).unwrap_or_default();
    assert!(there(&state, "early"));
    // Before the service serves, no secrets are kept anywhere: the plugin goes alone.
    let early = Change::Remove("early".into());
    assert_eq!(state.plugin_changed(early).await, None);
    assert!(!there(&state, "early"));
    assert_eq!(noted(), "");
    let host = state.plugin_service(&program);
    state.plugin_hosts.serve(Arc::new(host));
    // One not there fails, and deletes nothing.
    let gone = Change::Remove("gone".into());
    assert_eq!(
        failed_message(state.plugin_changed(gone).await),
        "No plugin gone"
    );
    assert_eq!(noted(), "");
    // Each of its secrets is deleted, and nothing else.
    let fog = Change::Remove("fog".into());
    assert_eq!(state.plugin_changed(fog).await, None);
    assert!(!there(&state, "fog"));
    assert_eq!(
        noted(),
        "delete-generic-password -s hive-plugin.fog -a broken\n\
         delete-generic-password -s hive-plugin.fog -a token\n"
    );
    // One that will not go is said; the plugin is removed all the same.
    let mire = Change::Remove("mire".into());
    let told = failed_message(state.plugin_changed(mire).await);
    let why = "mire is removed, but not its secrets in the Keychain: broken (the Keychain: locked)";
    assert_eq!(told, why);
    assert!(!there(&state, "mire"));
    assert!(!dir.path().join("plugins/mire").exists());
    assert!(noted().ends_with(
        "delete-generic-password -s hive-plugin.mire -a broken\n\
         delete-generic-password -s hive-plugin.mire -a token\n"
    ));
}

/// A stand-in `security` in `dir` noting each call's arguments in `dir/calls`, failing for the
/// secret `broken` of `mire`.
fn fake_security(dir: &Path) -> PathBuf {
    let program = dir.join("security");
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\n[ \"$3$5\" = hive-plugin.mirebroken ] || exit 0\n\
         echo 'locked' >&2\nexit 1\n",
        dir.join("calls").display()
    );
    crate::program::write_program(&program, script);
    program
}

/// Installs (or updates) plugin `id` from `dir/src/<id>`, declaring the secrets `keys`, as the
/// install dialog confirmed does; the answer.
async fn install_declaring(
    state: &Arc<State>,
    dir: &Path,
    id: &str,
    keys: &[&str],
) -> Option<Control> {
    let folder = dir.join("src").join(id);
    std::fs::create_dir_all(&folder).unwrap();
    let settings: Vec<Json> = (keys.iter())
        .map(|key| json!({"key": key, "type": "secret", "label": "Secret"}))
        .collect();
    let manifest = json!({"schema": 1, "api": "1.0", "id": id, "name": "Fog",
        "version": "1.0.0", "settings": settings});
    std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
    let (plugins, file, _) = state.plugin_places().unwrap();
    let from = PluginFrom::Folder {
        path: folder.to_string_lossy().into_owned(),
    };
    let Control::PluginReview { review } = state
        .plugin_review(&plugins, &file, Asked::Install(from))
        .await
    else {
        panic!("no review");
    };
    assert_eq!(review.problems, Vec::<String>::new());
    state.plugin_changed(Change::Confirm(review.review)).await
}

/// The keys `plugins.json` (in `dir`) records for plugin `id`.
fn recorded(dir: &Path, id: &str) -> Vec<String> {
    let (installed, _) = crate::plugins::Installed::load(&dir.join("plugins.json"));
    installed.plugins[id].secrets.iter().cloned().collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_an_update_drops_or_an_unusable_plugin_recorded_leave_the_keychain() {
    // R32.5.13: what is deleted is what `plugins.json` recorded, whatever the manifest says now.
    let dir = tempfile::tempdir().unwrap();
    let program = fake_security(dir.path());
    let noted = || std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
    let state = state(dir.path(), "exit 0");
    state
        .plugin_hosts
        .serve(Arc::new(state.plugin_service(&program)));
    // Installed: its secrets recorded, none deleted.
    assert_eq!(
        install_declaring(&state, dir.path(), "fog", &["token", "old"]).await,
        None
    );
    assert_eq!(recorded(dir.path(), "fog"), ["old", "token"]);
    assert_eq!(noted(), "");
    // An update that no longer declares `old`: deleted, and no longer recorded.
    assert_eq!(
        install_declaring(&state, dir.path(), "fog", &["token"]).await,
        None
    );
    assert_eq!(
        noted(),
        "delete-generic-password -s hive-plugin.fog -a old\n"
    );
    assert_eq!(recorded(dir.path(), "fog"), ["token"]);
    // Broken since (not usable, its manifest unread): its recorded secret goes with it.
    std::fs::write(dir.path().join("plugins/fog/hive-plugin.json"), "{").unwrap();
    state.reload_plugins().await;
    assert_eq!(
        state.plugin_changed(Change::Remove("fog".into())).await,
        None
    );
    assert!(noted().ends_with("delete-generic-password -s hive-plugin.fog -a token\n"));
    // One that will not go is said, and stays recorded: the removal tries it again.
    assert_eq!(
        install_declaring(&state, dir.path(), "mire", &["broken", "token"]).await,
        None
    );
    let told = failed_message(install_declaring(&state, dir.path(), "mire", &["token"]).await);
    let why = "mire is updated, but the Keychain still holds secrets it no longer declares: \
               broken (the Keychain: locked)";
    assert_eq!(told, why);
    assert_eq!(recorded(dir.path(), "mire"), ["broken", "token"]);
    let told = failed_message(state.plugin_changed(Change::Remove("mire".into())).await);
    assert!(told.ends_with("not its secrets in the Keychain: broken (the Keychain: locked)"));
    assert!(noted().ends_with(
        "delete-generic-password -s hive-plugin.mire -a broken\n\
         delete-generic-password -s hive-plugin.mire -a token\n"
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirm_that_fails_says_why_and_deletes_no_secret() {
    let dir = tempfile::tempdir().unwrap();
    let program = fake_security(dir.path());
    let state = state(dir.path(), "exit 0");
    let host = state.plugin_service(&program);
    state.plugin_hosts.serve(Arc::new(host));
    let folder = dir.path().join("src/bare");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({"schema": 1, "api": "1.0", "id": "bare", "name": "Bare",
        "version": "1.0.0"});
    std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
    let (plugins, file, _) = state.plugin_places().unwrap();
    let from = PluginFrom::Folder {
        path: folder.to_string_lossy().into_owned(),
    };
    let reviewed = state
        .plugin_review(&plugins, &file, Asked::Install(from))
        .await;
    let Control::PluginReview { review } = reviewed else {
        panic!("no review");
    };
    // A folder of its id copied there by hand meanwhile: never installed over.
    std::fs::create_dir_all(plugins.join("bare")).unwrap();
    let told = failed_message(state.plugin_changed(Change::Confirm(review.review)).await);
    assert_eq!(
        told,
        "~/.hive/plugins/bare exists and was not installed by Hive: remove it first"
    );
    assert!(!dir.path().join("calls").exists());
    // That review is over: confirming it again says so.
    let told = failed_message(state.plugin_changed(Change::Confirm(review.review)).await);
    assert_eq!(told, "This install is no longer waiting: start it again");
}

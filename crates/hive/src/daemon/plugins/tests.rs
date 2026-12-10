//! Unix only: the stand-ins are `sh` scripts.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use bytes::BytesMut;
use hive_protocol::plugin::host::{Answer, FromPlugin, PluginCall, PluginContext, frame};
use hive_protocol::{Frame, FrameCodec};
use serde_json::json;
use tokio::sync::mpsc;
use tokio_util::codec::Encoder;

use super::*;
use crate::daemon::{test_app, test_state};
use crate::plugins::host::{Code, Config, Failure};

/// A plugin `dusk` with code in `dir`'s plugins folder, installed and `on` or not.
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
    let installed = json!({"plugins": {"dusk": entry}});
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

#[tokio::test]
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
    let context = PluginContext {
        host: None,
        worktree: Some("/w".into()),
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
    while !sent().contains(r#""context":{"host":null,"worktree":"/w"}"#) {
        assert!(tokio::time::Instant::now() < deadline, "{}", sent());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // A command that opens a view runs no code; one no plugin in use has, none at all.
    state
        .run_plugin_command(&session, run("open"), context.clone())
        .await;
    let opens = "Dusk: Open: a plugin's views are not shown yet";
    assert_eq!(next(&mut control).await, failed("open", opens));
    // Where the user is, at its limits, is taken; a byte more is refused.
    let at = |host: usize, worktree: usize| PluginContext {
        host: Some("h".repeat(host)),
        worktree: Some("/".repeat(worktree)),
    };
    let limits = (hive_protocol::HOST_ALIAS_LIMIT, crate::dirs::PATH_LIMIT);
    state
        .run_plugin_command(&session, run("open"), at(limits.0, limits.1))
        .await;
    assert_eq!(next(&mut control).await, failed("open", opens));
    let long = "Where the command runs is too long: a host alias of at most 255 bytes, a worktree path of at most 4096 bytes";
    for context in [at(limits.0 + 1, 1), at(1, limits.1 + 1)] {
        state.run_plugin_command(&session, run("go"), context).await;
        assert_eq!(next(&mut control).await, failed("go", long));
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

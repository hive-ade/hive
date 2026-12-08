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
        "version": "1.0.0", "commands": [{"id": "go", "label": "Go"}]});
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

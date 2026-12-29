//! Unix only: the plugin's process is an `sh` stand-in answering each call in turn.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use bytes::BytesMut;
use hive_protocol::plugin::host::{Answer, FromPlugin, frame};
use hive_protocol::plugin::view::{StatusItem, TreeNode, ViewNode};
use hive_protocol::{Frame, FrameCodec};
use serde_json::{Value as Json, json};
use tokio::sync::mpsc;
use tokio_util::codec::Encoder;

use super::super::Host;
use super::*;
use crate::daemon::{test_app, test_state};
use crate::plugins::calls::Service;
use crate::plugins::host::Config;

/// A plugin `dusk` with code in `dir`'s plugins folder, on or not: a panel view `list`, a tab
/// view `logs`, a status item `count`, a command `go`.
fn install(dir: &Path, on: bool) {
    let folder = dir.join("plugins").join("dusk");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({"schema": 1, "api": "1.0", "id": "dusk", "name": "Dusk",
        "version": "1.0.0", "commands": [{"id": "go", "label": "Go"}],
        "views": [{"id": "list", "label": "List", "icon": "list", "place": "panel"},
            {"id": "logs", "label": "Logs", "icon": "terminal", "place": "tab"}],
        "status": [{"id": "count", "side": "right"}]});
    std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("plugin.wasm"), b"\0asm").unwrap();
    let entry = json!({"enabled": on, "source": {"kind": "folder", "path": "/src/dusk"}});
    let installed = json!({"languages_changed": true, "plugins": {"dusk": entry}});
    std::fs::write(dir.join("plugins.json"), installed.to_string()).unwrap();
}

/// A state whose plugin answers its calls with `answers`, the first to its first call, and so
/// on, each once that call reached it (and its `hold<n>` file, if any, is gone).
fn state(dir: &Path, answers: &[Answer]) -> Arc<State> {
    for (i, answer) in answers.iter().enumerate() {
        let id = i as u64 + 1;
        let mut out = BytesMut::new();
        let result = FromPlugin::Result {
            id,
            answer: answer.clone(),
        };
        FrameCodec.encode(frame(&result), &mut out).unwrap();
        std::fs::write(dir.join(format!("a{id}")), &out).unwrap();
    }
    // Its input copied to `in` in the background (whose input would be /dev/null but for fd 3).
    let script = r#"exec 3<&0
cat <&3 > "$DIR/in" &
i=1
while [ -e "$DIR/a$i" ]; do
  until grep -aq "\"id\":$i," "$DIR/in"; do sleep 0.02; done
  while [ -e "$DIR/hold$i" ]; do sleep 0.02; done
  cat "$DIR/a$i"
  i=$((i+1))
done
wait"#;
    let mut config = Config::new(PathBuf::from("/bin/sh"));
    let script = format!("DIR='{}'\n{script}", dir.display());
    config.args = vec!["-c".into(), script, "sh".into()];
    config.nice = None;
    config.start = Duration::ZERO;
    let state = Arc::try_unwrap(test_state(dir)).ok().unwrap();
    Arc::new(state.with_plugin_hosts(config))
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

/// The next control message of `queue`, within 20 s.
async fn next(queue: &mut mpsc::UnboundedReceiver<Frame>) -> Control {
    let frame = tokio::time::timeout(Duration::from_secs(20), queue.recv()).await;
    frame.unwrap().unwrap().to_control().unwrap()
}

/// `view` of Dusk at `worktree`.
fn at(view: &str, worktree: &str) -> ShownView {
    ShownView {
        plugin: "dusk".into(),
        view: view.into(),
        host: None,
        worktree: Some(worktree.into()),
    }
}

/// What the app is sent for `place`.
fn sent(place: &ShownView, content: ViewContent) -> Control {
    Control::PluginView {
        place: place.clone(),
        content,
    }
}

fn error(message: &str) -> ViewContent {
    ViewContent::Error {
        message: message.into(),
    }
}

fn value(value: Json) -> Answer {
    Answer::Value(value)
}

/// A render of one text node `text`.
fn text(text: &str) -> Answer {
    value(json!([{"parent": null, "node": {"kind": "text", "text": text}}]))
}

fn texts(text: &str) -> ViewContent {
    ViewContent::Tree {
        nodes: vec![TreeNode {
            node: ViewNode::Text { text: text.into() },
            children: Vec::new(),
        }],
    }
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
async fn a_view_shown_is_rendered_checked_and_sent_to_the_apps_showing_it() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let status = json!({"text": "3 up", "icon": "box", "tooltip": null, "state": "state.idle", "command": "go"});
    let state = state(
        dir.path(),
        &[
            value(json!([
                {"parent": null, "node": {"kind": "section", "title": "Box\u{202E}"}},
                {"parent": 0, "node": {"kind": "text", "text": "up"}},
            ])),
            value(status),
            text("again"),
        ],
    );
    state.reload_plugins().await;
    let worktree = followed(&state, dir.path(), "repo");
    let (session, mut control, _) = test_app(&state, None);
    let list = at("list", &worktree);
    state.show_plugin_views(&session, vec![list.clone()]).await;
    let tree = ViewContent::Tree {
        nodes: vec![TreeNode {
            node: ViewNode::Section {
                title: "Box ".into(),
            },
            children: vec![TreeNode {
                node: ViewNode::Text { text: "up".into() },
                children: Vec::new(),
            }],
        }],
    };
    assert_eq!(next(&mut control).await, sent(&list, tree));
    // Shown: its plugin is held, so it stays while idle.
    assert!(state.plugin_hosts.held("dusk"));
    // The status item too, once newly shown; the list, shown already, is not rendered again.
    let count = at("count", &worktree);
    state
        .show_plugin_views(&session, vec![list.clone(), count.clone()])
        .await;
    let item = StatusItem {
        text: "3 up".into(),
        icon: Some("box".into()),
        tooltip: None,
        state: Some("state.idle".into()),
        command: Some("go".into()),
    };
    let shown = ViewContent::Status { item };
    assert_eq!(next(&mut control).await, sent(&count, shown));
    // A second app showing it gets its own render; both apps get it.
    let (other, mut theirs, _) = test_app(&state, None);
    state.show_plugin_views(&other, vec![list.clone()]).await;
    assert_eq!(next(&mut theirs).await, sent(&list, texts("again")));
    assert_eq!(next(&mut control).await, sent(&list, texts("again")));
    // Gone, both: let go.
    state.plugin_views_gone(&other);
    assert!(state.plugin_hosts.held("dusk"));
    state.plugin_views_gone(&session);
    assert!(!state.plugin_hosts.held("dusk"));
    state.plugin_hosts.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_render_that_cannot_be_shown_says_why_in_the_view() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let bad_icon = json!([{"parent": null, "node": {"kind": "row", "label": "web",
        "detail": null, "icon": "rocketship", "badge": null, "state": null, "actions": []}}]);
    let bad_status =
        json!({"text": "x", "icon": null, "tooltip": null, "state": null, "command": "rm"});
    let state = state(
        dir.path(),
        &[
            value(bad_icon),
            value(bad_status),
            Answer::Error("no containers".into()),
        ],
    );
    state.reload_plugins().await;
    let worktree = followed(&state, dir.path(), "repo");
    let (session, mut control, _) = test_app(&state, None);
    let list = at("list", &worktree);
    state.show_plugin_views(&session, vec![list.clone()]).await;
    let why = "Dusk: node 0: the icon \"rocketship\" is not one of Hive's";
    assert_eq!(next(&mut control).await, sent(&list, error(why)));
    let count = at("count", &worktree);
    state.show_plugin_views(&session, vec![count.clone()]).await;
    let why = "Dusk: its status runs \"rm\", none of its commands";
    assert_eq!(next(&mut control).await, sent(&count, error(why)));
    let logs = at("logs", &worktree);
    state.show_plugin_views(&session, vec![logs.clone()]).await;
    assert_eq!(
        next(&mut control).await,
        sent(&logs, error("Dusk: no containers"))
    );
    // A view no plugin in use has; a place this service does not follow: no call made.
    let nope = at("nope", &worktree);
    state.show_plugin_views(&session, vec![nope.clone()]).await;
    let none = "No plugin in use has the view \"dusk.nope\"";
    assert_eq!(next(&mut control).await, sent(&nope, error(none)));
    let elsewhere = at("list", "/not/followed");
    state
        .show_plugin_views(&session, vec![elsewhere.clone()])
        .await;
    let unfollowed = "Where the view is shown is not a worktree Hive follows";
    assert_eq!(
        next(&mut control).await,
        sent(&elsewhere, error(unfollowed))
    );
    state.plugin_hosts.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_action_runs_then_the_view_is_rendered_again_or_says_why_it_failed() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(
        dir.path(),
        &[
            text("before"),
            value(Json::Null),
            text("after"),
            Answer::Error("boom".into()),
        ],
    );
    state.reload_plugins().await;
    let worktree = followed(&state, dir.path(), "repo");
    let (session, mut control, _) = test_app(&state, None);
    let list = at("list", &worktree);
    state.show_plugin_views(&session, vec![list.clone()]).await;
    assert_eq!(next(&mut control).await, sent(&list, texts("before")));
    let context = PluginContext {
        host: None,
        worktree: Some(worktree.clone()),
    };
    let act = |action: &str, view: &str| ("dusk".to_owned(), view.to_owned(), action.to_owned());
    state
        .plugin_action(&session, act("restart:web", "list"), context.clone())
        .await;
    assert_eq!(next(&mut control).await, sent(&list, texts("after")));
    // The plugin's own failure.
    let failed = |view: &str, message: &str| Control::PluginActionFailed {
        plugin: "dusk".into(),
        view: view.into(),
        message: message.into(),
    };
    state
        .plugin_action(&session, act("restart:web", "list"), context.clone())
        .await;
    assert_eq!(next(&mut control).await, failed("list", "Dusk: boom"));
    // Refused before any call: an action that is not one, a status item, a place not followed.
    state
        .plugin_action(&session, act("", "list"), context.clone())
        .await;
    let empty = "the action \"\" is not 1 to 256 bytes of visible text";
    assert_eq!(next(&mut control).await, failed("list", empty));
    state
        .plugin_action(&session, act("go", "count"), context.clone())
        .await;
    let none = "No plugin in use has the view \"dusk.count\"";
    assert_eq!(next(&mut control).await, failed("count", none));
    let unfollowed = PluginContext {
        host: None,
        worktree: Some("/w".into()),
    };
    state
        .plugin_action(&session, act("go", "list"), unfollowed)
        .await;
    let why = "Where the action runs is not a worktree Hive follows";
    assert_eq!(next(&mut control).await, failed("list", why));
    state.plugin_hosts.shutdown();
    // A remote service has no plugins: nothing shown, no action.
    let mut remote = Arc::try_unwrap(test_state(dir.path())).ok().unwrap();
    remote.plugins_dir = None;
    let remote = Arc::new(remote);
    let (session, mut control, _) = test_app(&remote, None);
    remote.show_plugin_views(&session, vec![list]).await;
    assert!(!remote.plugin_hosts.held("dusk"));
    remote
        .plugin_action(&session, act("go", "list"), context)
        .await;
    let elsewhere = "Plugins are this Mac's: a remote host has none";
    assert_eq!(next(&mut control).await, failed("list", elsewhere));
    assert!(control.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_asks_for_its_view_again_and_a_change_of_the_plugins_renders_it() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(dir.path(), &[text("first"), text("asked")]);
    state.reload_plugins().await;
    let worktree = followed(&state, dir.path(), "repo");
    let (session, mut control, _) = test_app(&state, None);
    let list = at("list", &worktree);
    state.show_plugin_views(&session, vec![list.clone()]).await;
    assert_eq!(next(&mut control).await, sent(&list, texts("first")));
    // `refresh-view` through the service the host calls reach.
    let host = Host {
        state: Arc::downgrade(&state),
        secrets: None,
    };
    assert!(host.refresh("dusk", "list").await);
    assert_eq!(next(&mut control).await, sent(&list, texts("asked")));
    assert!(!host.refresh("dusk", "nope").await);
    assert!(!host.refresh("tide", "list").await);
    // Turned off: its view says so, with no call made.
    install(dir.path(), false);
    state.reload_plugins().await;
    let Control::Plugins { .. } = next(&mut control).await else {
        panic!("not the plugins");
    };
    let mut views = None;
    until(|| {
        while let Ok(frame) = control.try_recv() {
            if let Ok(view @ Control::PluginView { .. }) = frame.to_control() {
                views = Some(view);
            }
        }
        views.is_some()
    })
    .await;
    let none = "No plugin in use has the view \"dusk.list\"";
    assert_eq!(views, Some(sent(&list, error(none))));
    // Once the state is gone, nothing is.
    let weak = Host {
        state: std::sync::Weak::new(),
        secrets: None,
    };
    assert!(!weak.refresh("dusk", "list").await);
    state.plugin_hosts.shutdown();
}

/// The next view `queue` is sent, past any other message.
async fn next_view(queue: &mut mpsc::UnboundedReceiver<Frame>) -> Control {
    loop {
        let message = next(queue).await;
        if matches!(message, Control::PluginView { .. }) {
            return message;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_turned_off_for_its_crashes_shows_it_in_its_views() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let trap = Answer::Trap("unreachable".into());
    let state = state(dir.path(), &[trap.clone(), trap.clone(), trap]);
    state.reload_plugins().await;
    let worktree = followed(&state, dir.path(), "repo");
    let (session, mut control, _) = test_app(&state, None);
    let drive = tokio::spawn(super::super::drive(state.clone()));
    let list = at("list", &worktree);
    state.show_plugin_views(&session, vec![list.clone()]).await;
    let crashed = sent(&list, error("Dusk crashed: unreachable"));
    assert_eq!(next_view(&mut control).await, crashed);
    state.refresh_views("dusk", Some("list"));
    assert_eq!(next_view(&mut control).await, crashed);
    state.refresh_views("dusk", None);
    assert_eq!(next_view(&mut control).await, crashed);
    // The third turned it off: its views are rendered again, and say so.
    let none = sent(&list, error("No plugin in use has the view \"dusk.list\""));
    assert_eq!(next_view(&mut control).await, none);
    assert!(!state.plugin_hosts.turned_off().is_empty());
    drive.abort();
    state.plugin_hosts.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_render_the_plugins_changed_under_is_made_again_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(dir.path(), &[text("stale"), text("fresh")]);
    state.reload_plugins().await;
    let worktree = followed(&state, dir.path(), "repo");
    let (session, mut control, _) = test_app(&state, None);
    // Its first answer waits until the plugins changed meanwhile.
    let hold = dir.path().join("hold1");
    std::fs::write(&hold, b"").unwrap();
    let list = at("list", &worktree);
    state.show_plugin_views(&session, vec![list.clone()]).await;
    let sent_in = || std::fs::read(dir.path().join("in")).unwrap_or_default();
    until(|| String::from_utf8_lossy(&sent_in()).contains("\"id\":1,")).await;
    state.plugin_hosts.retain(|_| true, true);
    std::fs::remove_file(&hold).unwrap();
    // Only the render made after the change is sent.
    assert_eq!(next(&mut control).await, sent(&list, texts("fresh")));
    state.plugin_hosts.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_plugin_the_catalog_has_is_held() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    let state = state(dir.path(), &[]);
    state.reload_plugins().await;
    let (session, mut control, _) = test_app(&state, None);
    let ghost = ShownView {
        plugin: "ghost".into(),
        ..at("list", "/w")
    };
    state.show_plugin_views(&session, vec![ghost.clone()]).await;
    assert!(!state.plugin_hosts.held("ghost"));
    let Control::PluginView { content, .. } = next(&mut control).await else {
        panic!("not a view");
    };
    assert!(matches!(content, ViewContent::Error { .. }));
    state.plugin_hosts.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_asked_again_past_its_passes_is_rendered_in_a_new_run() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), true);
    // Each render asked again while it runs: the last pass's ask is rendered by a new run.
    let renders = PASSES + 1;
    let answers: Vec<Answer> = (1..=renders).map(|n| text(&format!("r{n}"))).collect();
    let state = state(dir.path(), &answers);
    state.reload_plugins().await;
    let worktree = followed(&state, dir.path(), "repo");
    let (session, mut control, _) = test_app(&state, None);
    for n in 1..=PASSES {
        std::fs::write(dir.path().join(format!("hold{n}")), b"").unwrap();
    }
    let list = at("list", &worktree);
    state.show_plugin_views(&session, vec![list.clone()]).await;
    let sent_in = || std::fs::read(dir.path().join("in")).unwrap_or_default();
    for n in 1..=PASSES {
        let call = format!("\"id\":{n},");
        until(|| String::from_utf8_lossy(&sent_in()).contains(&call)).await;
        state.refresh_views("dusk", Some("list"));
        std::fs::remove_file(dir.path().join(format!("hold{n}"))).unwrap();
        assert_eq!(
            next(&mut control).await,
            sent(&list, texts(&format!("r{n}")))
        );
    }
    let last = format!("r{renders}");
    assert_eq!(next(&mut control).await, sent(&list, texts(&last)));
    state.plugin_hosts.shutdown();
}

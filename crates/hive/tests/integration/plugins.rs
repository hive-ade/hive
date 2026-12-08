//! Plugins in the service (31.2a): the folder made at start, the catalog and its problems sent
//! after the themes, nothing on a remote service, and `hive plugin check`.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use hive_protocol::plugin::{PluginInfo, PluginProblem, PluginSource};
use hive_protocol::{Control, Role};
use serde_json::json;

use crate::common::Env;

/// Writes a plugin folder `dir` whose manifest is `manifest`.
fn plugin(dir: &Path, manifest: serde_json::Value) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("hive-plugin.json"), manifest.to_string()).unwrap();
}

fn valid(id: &str) -> serde_json::Value {
    json!({"schema": 1, "api": "1.0", "id": id, "name": "Dusk", "version": "1.0.0",
           "permissions": {"process": ["docker"]}})
}

fn listed(message: Control) -> Vec<PluginInfo> {
    match message {
        Control::Plugins { plugins } => plugins,
        other => panic!("expected plugins, got {other:?}"),
    }
}

fn problems(message: Control) -> Vec<PluginProblem> {
    match message {
        Control::PluginProblems { problems } => problems,
        other => panic!("expected plugin_problems, got {other:?}"),
    }
}

#[tokio::test]
async fn the_plugins_are_sent_after_the_themes() {
    let env = Env::new();
    let dir = env.path("data/hive/plugins");
    plugin(&dir.join("dusk"), valid("dusk"));
    plugin(&dir.join("broken"), json!({}));
    let installed = json!({"plugins": {"dusk": {
        "enabled": true,
        "source": {"kind": "folder", "path": "/src/dusk"},
        "granted": {"process": ["docker", "rm"]},
    }}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    // In order: the themes, then the plugins and their problems.
    assert!(matches!(app.theme_control().await, Control::Themes { .. }));
    assert!(matches!(app.theme_control().await, Control::Theme { .. }));
    // The first read runs in the background: an app that connects before it ends gets none,
    // then what changed once read.
    let plugins = loop {
        let plugins = listed(app.plugin_control().await);
        if plugins.is_empty() {
            assert_eq!(problems(app.plugin_control().await), vec![]);
        } else {
            break plugins;
        }
    };
    let ids: Vec<&str> = plugins.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["broken", "dusk"]);
    let dusk = &plugins[1];
    assert!(dusk.enabled && dusk.usable);
    assert_eq!(
        dusk.source,
        Some(PluginSource::Folder {
            path: "/src/dusk".into()
        })
    );
    assert_eq!(dusk.granted.process, ["docker"]);
    assert!(!plugins[0].usable);
    let found = problems(app.plugin_control().await);
    // Its schema, api, id, name and version.
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(found.iter().all(|p| p.plugin == "broken"), "{found:?}");
    // A reloaded UI asks for the settings again: the plugins come with them.
    app.send(0, Control::GetSettings).await;
    assert_eq!(listed(app.plugin_control().await), plugins);
    assert_eq!(problems(app.plugin_control().await), found);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn the_plugins_folder_is_made_private_at_start() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    assert_eq!(listed(app.plugin_control().await), vec![]);
    assert_eq!(problems(app.plugin_control().await), vec![]);
    let dir = env.path("data/hive/plugins");
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_plugins_folder_that_cannot_be_made_leaves_none() {
    let env = Env::new();
    std::fs::create_dir_all(env.path("data/hive")).unwrap();
    std::os::unix::fs::symlink(env.path("nowhere"), env.path("data/hive/plugins")).unwrap();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    assert_eq!(listed(app.plugin_control().await), vec![]);
    drop(app);
    assert!(daemon.wait_exit().success());
    assert!(!env.path("nowhere").exists());
}

#[tokio::test]
async fn a_remote_service_has_no_plugins() {
    let env = Env::new();
    let mut hive = env.hive();
    hive.args(["daemon", "--remote"])
        .stdin(std::process::Stdio::null());
    let mut daemon = crate::common::Daemon(hive.spawn().unwrap());
    crate::common::wait_until(|| std::os::unix::net::UnixStream::connect(env.socket()).is_ok());
    let mut app = env.connect(Role::App).await;
    // Nothing of the plugins before the answer to a request sent after connecting, nor a layout
    // for saved settings that change it (31.2e).
    let mut settings = hive_protocol::Settings::default();
    settings.layout.0 = json!([{"hide": "titlebar.update"}]);
    app.send(0, Control::SetSettings { settings }).await;
    app.send(0, Control::ListThemes).await;
    loop {
        let frame = app.next().await.expect("connection closed");
        match frame.to_control() {
            Ok(Control::Themes { .. }) => break,
            Ok(
                message @ (Control::Plugins { .. }
                | Control::PluginProblems { .. }
                | Control::Layout { .. }),
            ) => {
                panic!("a remote service sent {message:?}")
            }
            _ => {}
        }
    }
    assert!(!env.path("data/hive/plugins").exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// A layout change as `(id, by, to)`.
type Change = (String, String, Option<String>);

/// A `layout`'s changes and its problems.
fn layout(message: Control) -> (Vec<Change>, Vec<String>) {
    match message {
        Control::Layout {
            changes, problems, ..
        } => {
            let changes = changes.into_iter().map(|c| (c.id, c.by, c.to)).collect();
            (changes, problems)
        }
        other => panic!("expected layout, got {other:?}"),
    }
}

fn change(id: &str, by: &str, to: Option<&str>) -> Change {
    (id.into(), by.into(), to.map(Into::into))
}

#[tokio::test]
async fn the_layout_merges_the_plugins_then_the_settings() {
    let env = Env::new();
    let mut tidy = valid("tidy");
    tidy["layout"] = json!([{"hide": "titlebar.update"}, {"hide": "panel.pulls"}]);
    plugin(&env.path("data/hive/plugins/tidy"), tidy);
    let installed = json!({"plugins": {"tidy": {
        "enabled": true,
        "source": {"kind": "folder", "path": "/src/tidy"},
    }}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    // The user's own, after the plugin's: the PRs view shown again, at the top.
    let user = json!({"layout": [
        {"move": "statusbar.version", "to": "statusbar.left"},
        {"move": "panel.pulls", "to": "panel.rail"},
        {"hide": "nowhere.x"},
    ]});
    std::fs::write(env.path("data/hive/settings.json"), user.to_string()).unwrap();
    let mut daemon = env.daemon();
    // Its settings are not the defaults `connect` expects: the layout's wait skips them.
    let mut app = env.handshake(Role::App).await;
    let mine = [
        change("statusbar.version", "", Some("statusbar.left")),
        change("panel.pulls", "", Some("panel.rail")),
    ];
    // The user's from the start; the plugin's once the plugins are read.
    let (changes, problems) = loop {
        let (changes, problems) = layout(app.layout_control().await);
        if changes.len() == 2 {
            assert_eq!(changes, mine);
        } else {
            break (changes, problems);
        }
    };
    assert_eq!(
        changes,
        [
            change("titlebar.update", "tidy", None),
            mine[0].clone(),
            mine[1].clone()
        ]
    );
    assert_eq!(problems, ["layout[2].hide: no plugin in use has nowhere.x"]);
    // A saved `layout` sends it again: the plugin's alone.
    let settings = hive_protocol::Settings::default();
    app.send(0, Control::SetSettings { settings }).await;
    // An app that connected while the plugins were read may get the merged one twice (on
    // connecting, and as what changed).
    let merged = changes;
    let (changes, problems) = loop {
        let (changes, problems) = layout(app.layout_control().await);
        if changes != merged {
            break (changes, problems);
        }
    };
    assert_eq!(
        changes,
        [
            change("titlebar.update", "tidy", None),
            change("panel.pulls", "tidy", None)
        ]
    );
    assert_eq!(problems, Vec::<String>::new());
    // A reloaded UI asks for the settings again: the layout comes with them.
    app.send(0, Control::GetSettings).await;
    assert_eq!(layout(app.layout_control().await).0.len(), 2);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[test]
fn hive_plugin_check_says_what_it_found() {
    let env = Env::new();
    let folder = env.path("src/dusk");
    plugin(&folder, valid("dusk"));
    let out = env
        .hive()
        .args(["plugin", "check"])
        .arg(&folder)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "dusk 1.0.0: Dusk\nadds: nothing\nasks: Run docker\nok\n"
    );
    plugin(
        &folder,
        json!({"schema": 2, "api": "1.0", "id": "dusk", "name": "Dusk", "version": "1.0.0"}),
    );
    std::os::unix::fs::symlink("/etc/passwd", folder.join("link")).unwrap();
    let out = env
        .hive()
        .args(["plugin", "check"])
        .arg(&folder)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "dusk 1.0.0: Dusk\nadds: nothing\nproblem: link: a link (a plugin holds no links)\nproblem: hive-plugin.json: schema must be 1, the only one this Hive reads (got 2)\n2 problems\n"
    );
    // Installed from elsewhere, read from the user's own `plugins.json`.
    plugin(&folder, valid("dusk"));
    std::fs::remove_file(folder.join("link")).unwrap();
    std::fs::create_dir_all(env.path("data/hive")).unwrap();
    let installed = json!({"plugins": {"dusk": {"enabled": true, "source": {"kind": "git", "url": "https://x.com/dusk", "ref": "v1", "commit": "c"}}}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    let out = env
        .hive()
        .args(["plugin", "check"])
        .arg(&folder)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.ends_with("problem: dusk is already installed from https://x.com/dusk: remove it first\n1 problem\n"),
        "{text}"
    );
}

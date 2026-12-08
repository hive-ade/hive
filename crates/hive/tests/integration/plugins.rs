//! Plugins in the service (31.2a): the folder made at start, the catalog and its problems sent
//! after the themes, nothing on a remote service, and `hive plugin check`; a plugin's theme
//! and language server in use (31.2c).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use hive_protocol::plugin::{PluginInfo, PluginProblem, PluginSource};
use hive_protocol::theme::{Appearance, Shown};
use hive_protocol::{CodeState, Control, Role, Settings};
use serde_json::json;

use crate::code::{fake_server, follow, open, reaches, wait_logged};
use crate::common::Env;
use crate::worktree::Repo;

#[tokio::test(flavor = "multi_thread")]
async fn a_plugins_theme_is_listed_and_shown_and_its_server_runs_in_an_allowed_project() {
    let repo = Repo::new();
    let env = &repo.env;
    let root = repo.root.to_string_lossy().into_owned();
    // The server is a program's name, found on the login `PATH`.
    let bin = env.path("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::rename(fake_server(env), bin.join("fake-lsp")).unwrap();
    let dir = env.path("data/hive/plugins/dusk-pack");
    let log = env.path("lsp.log");
    let server = json!({"language": "fake", "files": ["*.fk"], "program": "fake-lsp",
                        "args": [format!("log={}", log.display())]});
    plugin(
        &dir,
        json!({"schema": 1, "api": "1.0", "id": "dusk-pack", "name": "Dusk Pack",
               "version": "1.0.0", "themes": ["themes/dawn.json"], "servers": [server],
               "permissions": {"process": ["fake-lsp"]}}),
    );
    std::fs::create_dir(dir.join("themes")).unwrap();
    let dawn = json!({"name": "Dawn", "extends": "one-light", "colors": {"accent": "#a626a4"}});
    std::fs::write(dir.join("themes/dawn.json"), dawn.to_string()).unwrap();
    let installed = json!({"plugins": {"dusk-pack": {
        "enabled": true,
        "source": {"kind": "folder", "path": "/src/dusk-pack"},
        "granted": {"process": ["fake-lsp"]},
    }}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let mut daemon = env.daemon_with(env.hive().env("PATH", path));
    let mut app = env.connect(Role::App).await;
    // Read in the background: the plugin first, usable and in use…
    let plugins = loop {
        if let Control::Plugins { plugins } = app.plugin_control().await
            && !plugins.is_empty()
        {
            break plugins;
        }
    };
    assert!(plugins[0].enabled && plugins[0].usable, "{plugins:?}");
    // …then the themes list gains its theme (asked again until the themes are read again; at
    // most for TIMEOUT, so a service that never reads them again fails, not hangs).
    let deadline = std::time::Instant::now() + crate::common::TIMEOUT;
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "the plugin's theme was never listed"
        );
        app.send(0, Control::ListThemes).await;
        if let Control::Themes { themes, .. } = app.theme_control().await
            && let Some(dawn) = themes.iter().find(|t| t.id == "dusk-pack.dawn")
        {
            assert_eq!(dawn.plugin.as_deref(), Some("Dusk Pack"));
            assert_eq!(
                (dawn.name.as_str(), dawn.appearance),
                ("Dawn", Appearance::Light)
            );
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let mut settings = Settings::default();
    settings.appearance.theme = "dusk-pack.dawn".into();
    app.send(0, Control::SetSettings { settings }).await;
    assert!(matches!(app.control().await.1, Control::Settings { .. }));
    let shown = loop {
        if let Control::Theme {
            shown: Shown::Light,
            light: Some(light),
            ..
        } = app.theme_control().await
        {
            break light;
        }
    };
    assert_eq!(
        (shown.id.as_str(), shown.fallback),
        ("dusk-pack.dawn", false)
    );
    assert_eq!(shown.vars["--accent"], "#a626a4");
    // Settings lists its server, saying whose it is.
    app.send(0, Control::ListCodeServers).await;
    let Control::CodeServers { servers } = app.control().await.1 else {
        panic!("no servers");
    };
    let theirs = servers.iter().find(|s| s.program == "fake-lsp").unwrap();
    assert_eq!(theirs.note.as_deref(), Some("From the plugin Dusk Pack"));
    // Started only once the project is allowed (Q4), as any server.
    follow(&mut app, &root).await;
    app.send(0, open(&root, "a.fk", "hello\n")).await;
    reaches(&mut app, CodeState::Ask).await;
    let trust = Control::TrustProject {
        project: root.clone(),
        allowed: true,
    };
    app.send(0, trust).await;
    reaches(&mut app, CodeState::Ready).await;
    let opened = wait_logged(&log, "textDocument/didOpen", 1);
    assert_eq!(opened[0]["textDocument"]["text"], json!("hello\n"));
    drop(app);
    assert!(daemon.wait_exit().success());
}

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
    // Nothing of the plugins before the answer to a request sent after connecting.
    app.send(0, Control::ListThemes).await;
    loop {
        let frame = app.next().await.expect("connection closed");
        match frame.to_control() {
            Ok(Control::Themes { .. }) => break,
            Ok(message @ (Control::Plugins { .. } | Control::PluginProblems { .. })) => {
                panic!("a remote service sent {message:?}")
            }
            _ => {}
        }
    }
    assert!(!env.path("data/hive/plugins").exists());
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

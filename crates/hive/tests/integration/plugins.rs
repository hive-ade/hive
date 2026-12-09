//! Plugins in the service (31.2a): the folder made at start, the catalog, its problems and (31.2b)
//! its grammars sent after the themes, nothing on a remote service, and `hive plugin check`;
//! installing, updating and removing them through the app, and `hive plugin dev` (31.2i).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use hive_protocol::plugin::{
    PluginFrom, PluginGrammar, PluginInfo, PluginPermission, PluginProblem, PluginReview,
    PluginSource,
};
use hive_protocol::{Control, Role};
use serde_json::json;

use crate::common::{Conn, Env};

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

fn grammars(message: Control) -> Vec<PluginGrammar> {
    match message {
        Control::PluginGrammars { grammars } => grammars,
        other => panic!("expected plugin_grammars, got {other:?}"),
    }
}

#[tokio::test]
async fn the_plugins_are_sent_after_the_themes() {
    let env = Env::new();
    let dir = env.path("data/hive/plugins");
    let mut dusk = valid("dusk");
    dusk["grammars"] = json!(["grammars/dusk.json"]);
    plugin(&dir.join("dusk"), dusk);
    let grammar = json!({"name": "Dusk", "files": ["*.dusk"],
                         "states": {"start": [{"match": "#.*", "token": "comment"}]}});
    std::fs::create_dir_all(dir.join("dusk/grammars")).unwrap();
    std::fs::write(dir.join("dusk/grammars/dusk.json"), grammar.to_string()).unwrap();
    plugin(&dir.join("broken"), json!({}));
    let installed = json!({"plugins": {"dusk": {
        "enabled": true,
        "source": {"kind": "folder", "path": "/src/dusk"},
        "granted": {"process": ["docker", "rm"]},
    }}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    // In order: the themes, then the plugins, their problems and their grammars.
    assert!(matches!(app.theme_control().await, Control::Themes { .. }));
    assert!(matches!(app.theme_control().await, Control::Theme { .. }));
    // The first read runs in the background: an app that connects before it ends gets none,
    // then what changed once read.
    let plugins = loop {
        let plugins = listed(app.plugin_control().await);
        if plugins.is_empty() {
            assert_eq!(problems(app.plugin_control().await), vec![]);
            assert_eq!(grammars(app.plugin_control().await), vec![]);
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
    // The grammar of the plugin in use.
    let used = grammars(app.plugin_control().await);
    let names: Vec<(&str, &str)> = used
        .iter()
        .map(|g| (g.plugin.as_str(), g.name.as_str()))
        .collect();
    assert_eq!(names, [("dusk", "Dusk")]);
    // A reloaded UI asks for the settings again: the plugins come with them.
    app.send(0, Control::GetSettings).await;
    assert_eq!(listed(app.plugin_control().await), plugins);
    assert_eq!(problems(app.plugin_control().await), found);
    assert_eq!(grammars(app.plugin_control().await), used);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// The next `settings`' keymap and problems, skipping every other message.
async fn keymap_problems(app: &mut crate::common::Conn) -> (serde_json::Value, Vec<String>) {
    loop {
        if let (_, Control::Settings { settings, problems }) = app.control().await {
            return (settings.keymap.0, problems);
        }
    }
}

#[tokio::test]
async fn a_plugin_in_use_has_its_commands_bound_and_answered_until_its_code_runs() {
    let env = Env::new();
    let dir = env.path("data/hive/plugins");
    let commands = |id: &str| {
        let mut manifest = valid(id);
        manifest["name"] = json!(if id == "docker" { "Docker" } else { "Off" });
        manifest["commands"] = json!([{"id": "restart", "label": "Restart container"}]);
        manifest
    };
    for id in ["docker", "off"] {
        plugin(&dir.join(id), commands(id));
        // A command that is not a view's is the plugin's code.
        std::fs::write(dir.join(id).join("plugin.wasm"), b"\0asm").unwrap();
    }
    let entry = |enabled| json!({"enabled": enabled, "source": {"kind": "folder", "path": "/p"}});
    let installed = json!({"plugins": {"docker": entry(true), "off": entry(false)}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    let keymap = json!({"docker.restart": "ctrl+alt+r", "off.restart": "ctrl+alt+o"});
    let settings = json!({"keymap": keymap});
    std::fs::write(env.path("data/hive/settings.json"), settings.to_string()).unwrap();
    let mut daemon = env.daemon();
    let mut app = env.handshake(Role::App).await;
    // Read at start in the background: once read, the settings come again, a command of the
    // plugin in use no longer a problem; the disabled plugin's still is. The file's entries
    // stay as written until a save.
    let off = r#"keymap: Hive has no command "off.restart""#.to_owned();
    loop {
        let (read, problems) = keymap_problems(&mut app).await;
        assert_eq!(read, keymap);
        if problems == [off.clone()] {
            break;
        }
        // Before the plugins are read, every plugin's command is unknown.
        assert_eq!(problems.len(), 2, "{problems:?}");
    }
    // A save normalises the plugin in use's entry only.
    let saved = hive_protocol::Settings {
        keymap: hive_protocol::keymap::Keymap(keymap.clone()),
        ..Default::default()
    };
    app.send(0, Control::SetSettings { settings: saved }).await;
    let (read, problems) = keymap_problems(&mut app).await;
    let normalised = json!({"docker.restart": "Ctrl+Alt+R", "off.restart": "ctrl+alt+o"});
    assert_eq!((read, problems), (normalised, vec![off]));

    // Running a command: until `hive-plugins` (31.2f), why it did not run.
    let run = |plugin: &str| Control::RunPluginCommand {
        plugin: plugin.into(),
        command: "restart".into(),
        host: None,
        worktree: Some("/r".into()),
    };
    app.send(0, run("docker")).await;
    let failed = Control::PluginCommandFailed {
        plugin: "docker".into(),
        command: "restart".into(),
        message: "Docker: Restart container: the plugin is not running".into(),
    };
    assert_eq!(app.control().await, (0, failed));
    app.send(0, run("off")).await;
    let failed = Control::PluginCommandFailed {
        plugin: "off".into(),
        command: "restart".into(),
        message: r#"No plugin in use has the command "off.restart""#.into(),
    };
    assert_eq!(app.control().await, (0, failed));
    // An unknown one, quoted clipped and escaped.
    let long = format!("x\n{}", "y".repeat(100));
    app.send(0, run(&long)).await;
    let Control::PluginCommandFailed { message, .. } = app.control().await.1 else {
        panic!("expected plugin_command_failed");
    };
    assert!(message.starts_with(r#"No plugin in use has the command "x\nyyy"#));
    assert!(message.ends_with("y…\""), "{message}");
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
            Ok(
                message @ (Control::Plugins { .. }
                | Control::PluginProblems { .. }
                | Control::PluginGrammars { .. }),
            ) => {
                panic!("a remote service sent {message:?}")
            }
            _ => {}
        }
    }
    assert!(!env.path("data/hive/plugins").exists());
    // Nor runs a plugin's command (31.2d).
    let run = Control::RunPluginCommand {
        plugin: "docker".into(),
        command: "restart".into(),
        host: None,
        worktree: None,
    };
    app.send(0, run).await;
    let failed = Control::PluginCommandFailed {
        plugin: "docker".into(),
        command: "restart".into(),
        message: "Plugins are this Mac's: a remote host has none".into(),
    };
    assert_eq!(app.control().await, (0, failed));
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

/// A plugin folder of `id` at `version` with one grammar, asking `permissions`.
fn full(dir: &Path, id: &str, version: &str, permissions: serde_json::Value) {
    let manifest = json!({"schema": 1, "api": "1.0", "id": id, "name": "Dusk",
        "version": version, "grammars": ["grammars/prisma.json"], "permissions": permissions});
    plugin(dir, manifest);
    std::fs::create_dir_all(dir.join("grammars")).unwrap();
    let grammar = r#"{"name": "Hivetest", "files": ["*.hivetest"], "states": {"start": [{"match": "model", "token": "keyword"}]}}"#;
    std::fs::write(dir.join("grammars/prisma.json"), grammar).unwrap();
}

/// The next control that is not about the themes or the plugins' list.
async fn answer(app: &mut Conn) -> Control {
    app.control().await.1
}

fn reviewed(message: Control) -> PluginReview {
    match message {
        Control::PluginReview { review } => review,
        other => panic!("expected plugin_review, got {other:?}"),
    }
}

/// The next `plugins`, past the problems and grammars sent with it.
async fn next_list(app: &mut Conn) -> Vec<PluginInfo> {
    loop {
        if let Control::Plugins { plugins } = app.plugin_control().await {
            return plugins;
        }
    }
}

/// The plugins once a list holds `id`.
async fn plugins_with(app: &mut Conn, id: &str) -> Vec<PluginInfo> {
    loop {
        if let Control::Plugins { plugins } = app.plugin_control().await
            && plugins.iter().any(|p| p.id == id)
        {
            return plugins;
        }
    }
}

/// Waits for a list without `id`.
async fn plugins_without(app: &mut Conn, id: &str) {
    loop {
        if let Control::Plugins { plugins } = app.plugin_control().await
            && !plugins.iter().any(|p| p.id == id)
        {
            return;
        }
    }
}

#[tokio::test]
async fn a_folder_is_installed_switched_granted_and_removed_through_the_app() {
    let env = Env::new();
    let source = env.path("src/dusk");
    full(
        &source,
        "dusk",
        "1.0.0",
        json!({"process": ["docker"], "notify": true}),
    );
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    let from = PluginFrom::Folder {
        path: source.to_string_lossy().into_owned(),
    };
    app.send(0, Control::PluginInstall { from: from.clone() })
        .await;
    let review = reviewed(answer(&mut app).await);
    assert_eq!(review.asks, ["Run docker", "Show notifications"]);
    assert_eq!(review.problems, Vec::<String>::new());
    // Nothing installed before the answer; a cancelled one leaves nothing.
    let number = review.review;
    app.send(0, Control::PluginCancel { review: number }).await;
    app.send(0, Control::PluginConfirm { review: number }).await;
    let failed = Control::PluginFailed {
        message: "This install is no longer waiting: start it again".into(),
    };
    assert_eq!(answer(&mut app).await, failed);
    app.send(0, Control::PluginInstall { from }).await;
    let review = reviewed(answer(&mut app).await);
    let number = review.review;
    app.send(0, Control::PluginConfirm { review: number }).await;
    let plugins = plugins_with(&mut app, "dusk").await;
    let dusk = &plugins[0];
    assert!(dusk.enabled && dusk.usable);
    assert_eq!(dusk.granted.process, ["docker"]);
    assert!(
        env.path("data/hive/plugins/dusk/grammars/prisma.json")
            .is_file()
    );
    // A permission revoked, then the switch off.
    let revoke = Control::PluginGrant {
        id: "dusk".into(),
        permission: PluginPermission::Process,
        granted: false,
    };
    app.send(0, revoke).await;
    let plugins = next_list(&mut app).await;
    assert_eq!(plugins[0].granted.process, Vec::<String>::new());
    // Granted again: what its manifest asks.
    let grant = Control::PluginGrant {
        id: "dusk".into(),
        permission: PluginPermission::Process,
        granted: true,
    };
    app.send(0, grant).await;
    let plugins = next_list(&mut app).await;
    assert_eq!(plugins[0].granted.process, ["docker"]);
    let off = Control::PluginEnable {
        id: "dusk".into(),
        enabled: false,
    };
    app.send(0, off).await;
    assert!(!next_list(&mut app).await[0].enabled);
    // No plugin from Git: nothing to update.
    app.send(0, Control::PluginCheckUpdates).await;
    let none = Control::PluginUpdates {
        updates: vec![],
        problems: vec![],
    };
    assert_eq!(answer(&mut app).await, none);
    app.send(0, Control::PluginRemove { id: "dusk".into() })
        .await;
    plugins_without(&mut app, "dusk").await;
    assert!(!env.path("data/hive/plugins/dusk").exists());
    app.send(0, Control::PluginRemove { id: "dusk".into() })
        .await;
    let failed = Control::PluginFailed {
        message: "No plugin dusk".into(),
    };
    assert_eq!(answer(&mut app).await, failed);
    // A grant for a plugin no longer there says so too.
    let grant = Control::PluginGrant {
        id: "dusk".into(),
        permission: PluginPermission::Notify,
        granted: true,
    };
    app.send(0, grant).await;
    assert_eq!(answer(&mut app).await, failed);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// Git as the tests run it: no user or system config, a fixed identity.
fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

#[tokio::test]
async fn a_git_url_is_installed_at_a_tag_and_offers_the_next() {
    let env = Env::new();
    // A local bare repository served as `https://plugins.test/dusk` by the service's git config
    // (production allows `https` alone; the tests' config also allows `file`).
    let work = env.path("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    for tag in ["v1.0.0", "v1.1.0"] {
        full(&work, "dusk", tag.trim_start_matches('v'), json!({}));
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", tag]);
        git(&work, &["tag", tag]);
    }
    git(
        &env.path(""),
        &["clone", "-q", "--bare", "work", "dusk.git"],
    );
    let config = env.path("gitconfig");
    let text = format!(
        "[url \"file://{}\"]\n\tinsteadOf = https://plugins.test/dusk\n[protocol \"file\"]\n\tallow = always\n",
        env.path("dusk.git").display()
    );
    std::fs::write(&config, text).unwrap();
    let mut daemon = env.daemon_with(env.hive().env("GIT_CONFIG_GLOBAL", &config));
    let mut app = env.connect(Role::App).await;
    let url = "https://plugins.test/dusk".to_owned();
    let from = PluginFrom::Git {
        url: url.clone(),
        reference: Some("v1.0.0".into()),
    };
    app.send(0, Control::PluginInstall { from }).await;
    let review = reviewed(answer(&mut app).await);
    assert_eq!(review.version, "1.0.0");
    let number = review.review;
    app.send(0, Control::PluginConfirm { review: number }).await;
    let plugins = plugins_with(&mut app, "dusk").await;
    let tag = match &plugins[0].source {
        Some(PluginSource::Git { reference, .. }) => reference.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(tag, "v1.0.0");
    app.send(0, Control::PluginCheckUpdates).await;
    let Control::PluginUpdates { updates, problems } = answer(&mut app).await else {
        panic!("no plugin_updates")
    };
    assert_eq!(problems, Vec::<String>::new());
    let found: Vec<(&str, &str)> = updates
        .iter()
        .map(|u| (u.id.as_str(), u.reference.as_str()))
        .collect();
    assert_eq!(found, [("dusk", "v1.1.0")]);
    // The update's dialog says from which version.
    let from = PluginFrom::Git {
        url,
        reference: None,
    };
    app.send(0, Control::PluginInstall { from }).await;
    let review = reviewed(answer(&mut app).await);
    assert_eq!(review.version, "1.1.0");
    assert_eq!(review.update.map(|u| u.version), Some("1.0.0".to_owned()));
    // Updated: nothing newer.
    let number = review.review;
    app.send(0, Control::PluginConfirm { review: number }).await;
    loop {
        let plugins = next_list(&mut app).await;
        if plugins.first().is_some_and(|p| p.version == "1.1.0") {
            break;
        }
    }
    app.send(0, Control::PluginCheckUpdates).await;
    let none = Control::PluginUpdates {
        updates: vec![],
        problems: vec![],
    };
    assert_eq!(answer(&mut app).await, none);
    // A refused URL runs no git.
    let http = PluginFrom::Git {
        url: "http://plugins.test/dusk".into(),
        reference: None,
    };
    app.send(0, Control::PluginInstall { from: http }).await;
    let Control::PluginFailed { message } = answer(&mut app).await else {
        panic!("an http URL was fetched")
    };
    assert!(message.contains("only https://"), "{message}");
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn hive_plugin_dev_is_confirmed_in_the_app_and_read_again_on_each_edit() {
    let env = Env::new();
    let source = env.path("src/dusk");
    full(&source, "dusk", "1.0.0", json!({"notify": true}));
    let dev = |folder: &Path| {
        let mut hive = env.hive();
        hive.args(["plugin", "dev"]).arg(folder);
        hive.output().unwrap()
    };
    // No service: says so.
    assert_eq!(dev(&source).status.code(), Some(3));
    // A dev plugin whose folder is gone: listed with its problem, its folder not watched.
    std::fs::create_dir_all(env.path("data/hive")).unwrap();
    let gone = env.path("src/gone").to_string_lossy().into_owned();
    let installed = json!({"plugins": {"gone": {"enabled": true,
        "source": {"kind": "dev", "path": gone}}}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    let out = dev(&source);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let said = "dusk 1.0.0: Dusk\nadds: 1 grammar\nasks: Show notifications\nConfirm it in Hive";
    assert!(text.starts_with(said), "{text}");
    // The app gets the same review, and confirms it.
    let review = reviewed(answer(&mut app).await);
    let path = hive::paths::canonical(&source).unwrap();
    let path = path.to_string_lossy().into_owned();
    assert_eq!(review.source, PluginSource::Dev { path });
    let number = review.review;
    app.send(0, Control::PluginConfirm { review: number }).await;
    let plugins = plugins_with(&mut app, "dusk").await;
    assert!(plugins[0].granted.notify);
    // Each edit of its folder is read again.
    for version in ["1.1.0", "1.2.0"] {
        full(&source, "dusk", version, json!({"notify": true}));
        loop {
            let plugins = next_list(&mut app).await;
            if plugins.first().is_some_and(|p| p.version == version) {
                break;
            }
        }
    }
    // A folder with a problem: said, exit 1, nothing sent to the app.
    let bad = env.path("src/bad");
    let manifest = json!({"schema": 1, "api": "1.0", "id": "bad", "name": "Bad", "version": "x"});
    plugin(&bad, manifest);
    let out = dev(&bad);
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("problem: hive-plugin.json"), "{text}");
    let out = dev(&env.path("src/none"));
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stdout).unwrap().starts_with("hive: "));
    // Removed: its own folder stays.
    app.send(0, Control::PluginRemove { id: "dusk".into() })
        .await;
    plugins_without(&mut app, "dusk").await;
    assert!(source.join("hive-plugin.json").is_file());
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_remote_service_installs_no_plugin() {
    let env = Env::new();
    let mut hive = env.hive();
    hive.args(["daemon", "--remote"])
        .stdin(std::process::Stdio::null());
    let mut daemon = crate::common::Daemon(hive.spawn().unwrap());
    crate::common::wait_until(|| std::os::unix::net::UnixStream::connect(env.socket()).is_ok());
    let mut app = env.connect(Role::App).await;
    let failed = Control::PluginFailed {
        message: "Plugins are this Mac's: a remote host has none".into(),
    };
    app.send(0, Control::PluginCheckUpdates).await;
    assert_eq!(answer(&mut app).await, failed);
    app.send(0, Control::PluginRemove { id: "dusk".into() })
        .await;
    assert_eq!(answer(&mut app).await, failed);
    let from = PluginFrom::Folder { path: "/p".into() };
    app.send(0, Control::PluginInstall { from }).await;
    assert_eq!(answer(&mut app).await, failed);
    let out = env
        .hive()
        .args(["plugin", "dev"])
        .arg(env.path("src"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        text,
        "hive: Plugins are this Mac's: a remote host has none\n"
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

//! Plugins in the service (31.2a): the folder made at start, the catalog, its problems and (31.2b)
//! its grammars sent after the themes, nothing on a remote service, and `hive plugin check`; a
//! plugin's theme and language server in use (31.2c); installing, updating and removing them
//! through the app, and `hive plugin dev` (31.2i).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use hive_protocol::plugin::list::Withdrawal;
use hive_protocol::plugin::{
    PluginFrom, PluginGrammar, PluginInfo, PluginPermission, PluginProblem, PluginReview,
    PluginSource,
};
use hive_protocol::theme::{Appearance, Shown};
use hive_protocol::{CodeState, Control, Role};
use serde_json::json;

use crate::code::{fake_server, follow, open, reaches, wait_logged};
use crate::common::{Conn, Env};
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
    // The theme set already: an app that connects while the plugins are read at start gets it,
    // never its fallback (an error toast, One Dark kept as the launch look).
    let set = json!({"appearance": {"theme": "dusk-pack.dawn"}});
    std::fs::write(env.path("data/hive/settings.json"), set.to_string()).unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let mut daemon = env.daemon_with(env.hive().env("PATH", path));
    // Its settings are not the defaults: passed over with the frames before the themes.
    let mut app = env.handshake(Role::App).await;
    let Control::Themes { themes, .. } = app.theme_control().await else {
        panic!("no themes first");
    };
    let dawn = themes.iter().find(|t| t.id == "dusk-pack.dawn").unwrap();
    let plugin = dawn.plugin.as_ref().unwrap();
    assert_eq!(
        (plugin.id.as_str(), plugin.name.as_str()),
        ("dusk-pack", "Dusk Pack")
    );
    assert_eq!(
        (dawn.name.as_str(), dawn.appearance),
        ("Dawn", Appearance::Light)
    );
    let Control::Theme {
        shown: Shown::Light,
        light: Some(shown),
        ..
    } = app.theme_control().await
    else {
        panic!("not the light theme");
    };
    assert_eq!(
        (shown.id.as_str(), shown.fallback),
        ("dusk-pack.dawn", false)
    );
    assert_eq!(shown.vars["--accent"], "#a626a4");
    // Set again, it is a theme too (back to a new install's Hive Dark first).
    let mut settings = hive::settings::new_install();
    app.send(
        0,
        Control::SetSettings {
            settings: settings.clone(),
        },
    )
    .await;
    assert!(matches!(app.control().await.1, Control::Settings { .. }));
    settings.appearance.theme = "dusk-pack.dawn".into();
    app.send(0, Control::SetSettings { settings }).await;
    assert!(matches!(app.control().await.1, Control::Settings { .. }));
    // Settings lists its server, saying whose it is.
    app.send(0, Control::ListCodeServers).await;
    let Control::CodeServers { servers } = app.control().await.1 else {
        panic!("no servers");
    };
    let theirs = servers.iter().find(|s| s.program == "fake-lsp").unwrap();
    assert_eq!(
        theirs.note.as_deref(),
        Some("From the plugin Dusk Pack (dusk-pack)")
    );
    // Started only once the project is allowed (Q4), as any server.
    follow(&mut app, &root).await;
    app.send(0, open(&root, "a.fk", "hello\n")).await;
    reaches(&mut app, CodeState::Ask).await;
    let trust = Control::TrustProject {
        project: root.clone(),
        language: Some("fake".into()),
        allowed: true,
    };
    app.send(0, trust).await;
    reaches(&mut app, CodeState::Ready).await;
    let opened = wait_logged(&log, "textDocument/didOpen", 1);
    assert_eq!(opened[0]["textDocument"]["text"], json!("hello\n"));
    // Its program no longer granted (31.2i): the plugins are read again and the server stops,
    // its file of no language.
    let grant = |granted| Control::PluginGrant {
        id: "dusk-pack".into(),
        permission: PluginPermission::Process,
        granted,
    };
    app.send(0, grant(false)).await;
    reaches(&mut app, CodeState::Unsupported).await;
    wait_logged(&log, "exit", 1);
    // Granted again, the file opened again starts it; the plugin turned off stops it again.
    app.send(0, grant(true)).await;
    app.send(0, open(&root, "a.fk", "hello\n")).await;
    reaches(&mut app, CodeState::Ready).await;
    wait_logged(&log, "initialize", 2);
    let off = Control::PluginEnable {
        id: "dusk-pack".into(),
        enabled: false,
    };
    app.send(0, off).await;
    reaches(&mut app, CodeState::Unsupported).await;
    wait_logged(&log, "exit", 2);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugins_language_serves_the_folders_its_marker_names_and_stops_with_its_grant() {
    let repo = Repo::new();
    let env = &repo.env;
    let root = repo.root.to_string_lossy().into_owned();
    let bin = env.path("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::rename(fake_server(env), bin.join("fake-lsp")).unwrap();
    let log = env.path("lsp.log");
    let language = json!({
        "id": "fake", "name": "Fake", "files": ["*.fk"], "markers": ["fake.json"],
        "server": {"name": "fake-lsp", "access": "project", "existing": ["fake-lsp"],
                   "args": [format!("log={}", log.display())]},
    });
    plugin(
        &env.path("data/hive/plugins/faker"),
        json!({"schema": 1, "api": "1.1", "id": "faker", "name": "Faker", "version": "1.0.0",
               "languages": [language], "permissions": {"process": ["fake-lsp"]}}),
    );
    let installed = json!({"plugins": {"faker": {
        "enabled": true,
        "source": {"kind": "folder", "path": "/src/faker"},
        "granted": {"process": ["fake-lsp"]},
    }}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    std::fs::create_dir(repo.root.join("sub")).unwrap();
    std::fs::write(repo.root.join("sub/fake.json"), "{}").unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let mut daemon = env.daemon_with(env.hive().env("PATH", path));
    let mut app = env.handshake(Role::App).await;
    follow(&mut app, &root).await;
    app.send(0, open(&root, "a.fk", "x")).await;
    reaches(&mut app, CodeState::Unsupported).await;
    app.send(0, open(&root, "sub/a.fk", "x")).await;
    reaches(&mut app, CodeState::Ask).await;
    let trust = Control::TrustProject {
        project: root.clone(),
        language: Some("fake".into()),
        allowed: true,
    };
    app.send(0, trust).await;
    reaches(&mut app, CodeState::Ready).await;
    app.send(0, Control::ListCodeServers).await;
    let servers = loop {
        if let Control::CodeServers { servers } = app.control().await.1 {
            break servers;
        }
    };
    let theirs = servers.iter().find(|s| s.program == "fake-lsp").unwrap();
    let from = Some("From the plugin Faker (faker)");
    assert_eq!((&*theirs.name, theirs.note.as_deref()), ("Fake", from));
    let revoked = Control::PluginGrant {
        id: "faker".into(),
        permission: PluginPermission::Process,
        granted: false,
    };
    app.send(0, revoked).await;
    reaches(&mut app, CodeState::Unsupported).await;
    wait_logged(&log, "exit", 1);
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
    let normalised = json!({"docker.restart": "Ctrl+Alt+R", "off.restart": "ctrl+alt+o"});
    loop {
        let (read, problems) = keymap_problems(&mut app).await;
        if read == normalised {
            assert_eq!(problems, [off]);
            break;
        }
        // The catalog's own `settings` (the handshake's already had it read) can come after
        // the loop above left: the file as written, with the same problem, before the save's.
        assert_eq!((read, problems), (keymap.clone(), vec![off.clone()]));
    }

    // Running a command: its code runs in `hive-plugins` beside `hive` (31.2f). Built there
    // (a test of the whole workspace builds it), it crashes on this `plugin.wasm` (no
    // component), saying why; not built (a test of `hive` alone), it is not installed.
    // Where the user is: no worktree (one the service does not follow is refused, below).
    let run = |plugin: &str| Control::RunPluginCommand {
        plugin: plugin.into(),
        command: "restart".into(),
        host: None,
        worktree: None,
    };
    app.send(0, run("docker")).await;
    let (channel, reply) = app.control().await;
    let Control::PluginCommandFailed {
        plugin,
        command,
        message,
    } = reply
    else {
        panic!("expected plugin_command_failed, got {reply:?}");
    };
    assert_eq!(
        (channel, plugin.as_str(), command.as_str()),
        (0, "docker", "restart")
    );
    let beside = Path::new(env!("CARGO_BIN_EXE_hive")).with_file_name("hive-plugins");
    match beside.is_file() {
        true => {
            let crashed = "Docker crashed: it ended (exit status: 1): hive-plugins: docker: it is not a WebAssembly component: ";
            assert!(message.starts_with(crashed), "{message}");
        }
        false => {
            let missing = format!(
                "Docker cannot start: hive-plugins is not installed at {}",
                beside.display()
            );
            assert_eq!(message, missing);
        }
    }
    let unfollowed = Control::RunPluginCommand {
        plugin: "docker".into(),
        command: "restart".into(),
        host: None,
        worktree: Some("/r".into()),
    };
    app.send(0, unfollowed).await;
    let refused = Control::PluginCommandFailed {
        plugin: "docker".into(),
        command: "restart".into(),
        message: "Where the command runs is not a worktree Hive follows".into(),
    };
    assert_eq!(app.control().await, (0, refused));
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
    // Nothing of the plugins before the answer to a request sent after connecting, nor a layout
    // for saved settings that change it (31.2e).
    let mut settings = hive::settings::new_install();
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
                | Control::PluginGrammars { .. }
                | Control::PluginWithdrawals { .. }
                | Control::Layout { .. }),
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
    // Nor shows a plugin's view, nor acts on one (31.2h): the views shown are taken, nothing
    // rendered; the action answered first.
    let shown = hive_protocol::plugin::view::ShownView {
        plugin: "docker".into(),
        view: "list".into(),
        host: None,
        worktree: None,
    };
    let shown = vec![shown];
    app.send(0, Control::ShowPluginViews { shown }).await;
    let act = Control::PluginAction {
        plugin: "docker".into(),
        view: "list".into(),
        action: "stop".into(),
        host: None,
        worktree: None,
    };
    app.send(0, act).await;
    let failed = Control::PluginActionFailed {
        plugin: "docker".into(),
        view: "list".into(),
        message: "Plugins are this Mac's: a remote host has none".into(),
    };
    assert_eq!(app.control().await, (0, failed));
    // It reads no list, so the app tells it what is withdrawn (39.12f): its servers are said anew.
    let withdrawals = vec![Withdrawal {
        id: "rust".into(),
        versions: None,
        why: "Withdrawn from Hive's list on 2026-12-30: Bad.".into(),
    }];
    let told = Control::PluginWithdrawals {
        serial: 1 << 40,
        withdrawals,
    };
    app.send(0, told).await;
    let rust = loop {
        if let Control::StoredServer { server } = app.control().await.1
            && server.plugin == "rust"
        {
            break server;
        }
    };
    assert_eq!((rust.offered, rust.installed), (None, None));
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
    tidy["layout"] = json!([{"hide": "titlebar.pending"}, {"hide": "panel.pulls"}]);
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
            change("titlebar.pending", "tidy", None),
            mine[0].clone(),
            mine[1].clone()
        ]
    );
    assert_eq!(problems, ["layout[2].hide: no plugin in use has nowhere.x"]);
    // A saved `layout` sends it again: the plugin's alone.
    let settings = hive::settings::new_install();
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
            change("titlebar.pending", "tidy", None),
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

#[tokio::test]
async fn saved_settings_that_leave_the_layout_as_it_was_send_no_layout() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    assert_eq!(layout(app.layout_control().await), (vec![], vec![]));
    // Another setting saved: its answer, and no layout before the answer to a later request.
    let mut settings = hive::settings::new_install();
    settings.agents.silence_secs = 9;
    app.send(0, Control::SetSettings { settings }).await;
    app.send(0, Control::ListThemes).await;
    loop {
        let frame = app.next().await.expect("connection closed");
        match frame.to_control() {
            Ok(Control::Themes { .. }) => break,
            Ok(message @ Control::Layout { .. }) => panic!("the layout was sent: {message:?}"),
            _ => {}
        }
    }
    // The layout changed: it is sent.
    let mut settings = hive::settings::new_install();
    settings.layout.0 = json!([{"hide": "titlebar.update"}]);
    app.send(0, Control::SetSettings { settings }).await;
    let (changes, _) = layout(app.layout_control().await);
    assert_eq!(changes, [change("titlebar.update", "", None)]);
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
        "dusk 1.0.0: Dusk\nadds: nothing\nasks: Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can\nok\n"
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

/// As `hive-ade/plugins` checks what it is about to sign (39.12f): a folder may say what only a
/// listed plugin may, and a file is the list itself.
#[test]
fn hive_plugin_check_listed_takes_what_only_the_list_may_say() {
    let env = Env::new();
    let folder = env.path("src/zig");
    let server = json!({"name": "zls", "access": "read", "existing": ["zls"]});
    let language = json!({"id": "zig", "name": "Zig", "files": ["*.zig"], "server": server});
    let manifest = json!({"schema": 1, "api": "1.1", "id": "zig", "name": "Zig",
        "version": "1.0.0", "languages": [language], "permissions": {"process": ["zls"]}});
    plugin(&folder, manifest.clone());
    let check = |args: &[&str], path: &Path| {
        let out = (env.hive().args(["plugin", "check"]).args(args).arg(path)).output();
        let out = out.unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap())
    };
    let (code, said) = check(&["--listed"], &folder);
    assert_eq!((code, said.ends_with("\nok\n")), (Some(0), true), "{said}");
    let (code, said) = check(&[], &folder);
    assert_eq!(code, Some(1), "{said}");
    let list = env.path("index.json");
    let entry = json!({"id": "zig", "kind": "language", "added": "2026-12-01", "notes": "",
        "manifest": manifest.to_string()});
    let whole =
        |plugins| json!({"schema": 1, "serial": 1, "made": "2026-12-30", "plugins": plugins});
    std::fs::write(&list, whole(vec![entry.clone()]).to_string()).unwrap();
    let (code, said) = check(&["--listed"], &list);
    assert_eq!((code, said.ends_with("\nok\n")), (Some(0), true), "{said}");
    std::fs::write(&list, whole(vec![entry.clone(), entry]).to_string()).unwrap();
    let (code, said) = check(&["--listed"], &list);
    assert_eq!(
        (code, said.ends_with("\n1 problem\n")),
        (Some(1), true),
        "{said}"
    );
}

/// Hive's example plugin (31.2k) passes `hive plugin check` as it is in the repository: CI runs
/// this through the built `hive`, so an example that stops passing fails the gates.
#[test]
fn hive_plugin_check_passes_the_example_plugin() {
    let env = Env::new();
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plugins/example-prisma-dusk"
    );
    let out = env
        .hive()
        .args(["plugin", "check", folder])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "prisma-dusk 1.0.0: Prisma Dusk\nadds: 1 grammar, 1 theme, 1 layout change\nok\n"
    );
    assert_eq!(out.status.code(), Some(0));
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
    assert_eq!(
        review.asks,
        [
            "Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can",
            "Show notifications"
        ]
    );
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
    // On again, and off for the rest.
    let switch = |enabled| Control::PluginEnable {
        id: "dusk".into(),
        enabled,
    };
    app.send(0, switch(true)).await;
    assert!(next_list(&mut app).await[0].enabled);
    app.send(0, switch(false)).await;
    assert!(!next_list(&mut app).await[0].enabled);
    // No plugin from Git: nothing to update.
    app.send(0, Control::PluginCheckUpdates).await;
    let none = Control::PluginUpdates {
        updates: vec![],
        problems: vec![],
    };
    assert_eq!(answer(&mut app).await, none);
    // Its code never ran: an empty log.
    app.send(0, Control::GetPluginLog { id: "dusk".into() })
        .await;
    let log = Control::PluginLog {
        id: "dusk".into(),
        text: String::new(),
    };
    assert_eq!(answer(&mut app).await, log);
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

/// `hive`, a copy of it, as the program of the tests' environment.
fn copied(env: &Env, hive: &Path) -> std::process::Command {
    let mut copied = std::process::Command::new(hive);
    for (key, value) in env.hive().get_envs() {
        match value {
            Some(value) => copied.env(key, value),
            None => copied.env_remove(key),
        };
    }
    copied
}

/// Hive's list of plugins (39.12f) by the service itself: what came with it at once, read by the
/// `hive-plugins` beside it, and nobody's unsigned list in its place. No network: the child is a
/// stand-in.
#[tokio::test]
async fn an_unsigned_list_is_refused_and_nothing_is_installed_with_it() {
    use hive_protocol::plugin::list::ListRead;
    let env = Env::new();
    let bin = env.path("installed/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let hive = bin.join("hive");
    let built = std::fs::read(env!("CARGO_BIN_EXE_hive")).unwrap();
    crate::program::write_program(&hive, built);
    let list = r#"{"schema":1,"serial":9,"made":"2026-12-30","plugins":[]}"#;
    // Read at once, or once the file `wait` is gone.
    let wait = bin.join("wait");
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = list ] || exit 1\n\
         while [ -e '{}' ]; do /bin/sleep 0.05; done\n\
         printf '%s\\n' signature '{list}'\n",
        wait.display()
    );
    crate::program::write_program(&bin.join("hive-plugins"), script);
    let mut daemon = env.daemon_with(&mut copied(&env, &hive));
    let mut app = env.connect(Role::App).await;
    app.send(
        0,
        Control::ReadPluginList {
            why: ListRead::Again,
        },
    )
    .await;
    let refused = loop {
        if let (0, Control::PluginList { list }) = app.control().await {
            // Never the one read.
            let ids: Vec<_> = list.plugins.iter().map(|p| p.id.clone()).collect();
            assert_eq!(ids, ["deno", "go", "python", "rust", "typescript"]);
            if let Some(why) = list.problem.clone().filter(|_| !list.reading) {
                break (list, why.message);
            }
        }
    };
    assert_eq!(
        refused.1,
        "The new list is not signed by Hive, so it was not used."
    );
    assert!(!env.path("data/hive/plugin-list.json").exists());
    let rust = refused.0.plugins.into_iter().find(|p| p.id == "rust");
    let shown = rust.unwrap().shown;
    let install = || Control::InstallListed {
        id: "rust".into(),
        shown: shown.clone(),
    };
    app.send(0, install()).await;
    let failed = loop {
        if let (0, Control::ListedPlugin { plugin }) = app.control().await
            && let Some(why) = plugin.failed
        {
            break why.message;
        }
    };
    let why = "Hive could not check that Rust is still in its list. ";
    assert!(failed.starts_with(why), "{failed}");

    // Cancelled while the list is read: over at once, with no failure.
    std::fs::write(&wait, "").unwrap();
    app.send(0, install()).await;
    let cancel = Control::CancelListed { id: "rust".into() };
    let mut begun = false;
    let ended = loop {
        if let (0, Control::ListedPlugin { plugin }) = app.control().await {
            if begun && !plugin.installing {
                break plugin;
            }
            if plugin.installing && !begun {
                begun = true;
                app.send(0, cancel.clone()).await;
            }
        }
    };
    assert_eq!((ended.failed, ended.installed), (None, None));
    std::fs::remove_file(&wait).unwrap();
    assert!(!env.path("data/hive/servers/rust").exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// The installed layout (31.2f): the app's bridge copies `hive` and `hive-plugins` into Hive's
/// `bin` folder, and the service runs from that copy; it finds `hive-plugins` beside it there.
#[tokio::test]
async fn a_service_run_from_its_installed_copy_runs_hive_plugins_beside_it() {
    use bytes::BytesMut;
    use hive_protocol::FrameCodec;
    use hive_protocol::plugin::host::{Answer, FromPlugin, frame};
    use tokio_util::codec::Encoder;

    let env = Env::new();
    let bin = env.path("installed/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let hive = bin.join("hive");
    let built = std::fs::read(env!("CARGO_BIN_EXE_hive")).unwrap();
    crate::program::write_program(&hive, built);
    // A stand-in for `hive-plugins`: it answers the first call with its own error.
    let mut answer = BytesMut::new();
    let said = FromPlugin::Result {
        id: 1,
        answer: Answer::Error("answered from beside hive".into()),
    };
    FrameCodec.encode(frame(&said), &mut answer).unwrap();
    std::fs::write(bin.join("answer"), &answer).unwrap();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = host ] || exit 3\ndd bs=1 count=1 2>/dev/null >/dev/null\ncat '{}'\nexec cat > /dev/null\n",
        bin.join("answer").display()
    );
    crate::program::write_program(&bin.join("hive-plugins"), script);
    let dir = env.path("data/hive/plugins");
    let mut manifest = valid("docker");
    manifest["name"] = json!("Docker");
    manifest["commands"] = json!([{"id": "restart", "label": "Restart container"}]);
    plugin(&dir.join("docker"), manifest);
    std::fs::write(dir.join("docker/plugin.wasm"), b"\0asm").unwrap();
    let entry = json!({"enabled": true, "source": {"kind": "folder", "path": "/p"}});
    let installed = json!({"plugins": {"docker": entry}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    let mut daemon = env.daemon_with(&mut copied(&env, &hive));
    let mut app = env.handshake(Role::App).await;
    let run = Control::RunPluginCommand {
        plugin: "docker".into(),
        command: "restart".into(),
        host: None,
        worktree: None,
    };
    // Read at start in the background: until then, no plugin is in use.
    let failed = Control::PluginCommandFailed {
        plugin: "docker".into(),
        command: "restart".into(),
        message: "Docker: answered from beside hive".into(),
    };
    loop {
        app.send(0, run.clone()).await;
        let reply = loop {
            if let (0, reply @ Control::PluginCommandFailed { .. }) = app.control().await {
                break reply;
            }
        };
        if reply == failed {
            break;
        }
        let not_yet = Control::PluginCommandFailed {
            plugin: "docker".into(),
            command: "restart".into(),
            message: r#"No plugin in use has the command "docker.restart""#.into(),
        };
        assert_eq!(reply, not_yet);
    }
    drop(app);
    assert!(daemon.wait_exit().success());
}

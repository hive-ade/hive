//! Plugins in the service (31.2a): the folder made at start, the catalog, its problems and (31.2b)
//! its grammars sent after the themes, nothing on a remote service, and `hive plugin check`.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use hive_protocol::plugin::{PluginGrammar, PluginInfo, PluginProblem, PluginSource};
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

    // Running a command: its code runs in `hive-plugins` beside `hive` (31.2f). Built there
    // (a test of the whole workspace builds it), it crashes on this `plugin.wasm` (no
    // component), saying why; not built (a test of `hive` alone), it is not installed.
    let run = |plugin: &str| Control::RunPluginCommand {
        plugin: plugin.into(),
        command: "restart".into(),
        host: None,
        worktree: Some("/r".into()),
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
                | Control::PluginGrammars { .. }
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

#[tokio::test]
async fn saved_settings_that_leave_the_layout_as_it_was_send_no_layout() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    assert_eq!(layout(app.layout_control().await), (vec![], vec![]));
    // Another setting saved: its answer, and no layout before the answer to a later request.
    let mut settings = hive_protocol::Settings::default();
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
    let mut settings = hive_protocol::Settings::default();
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
    std::fs::copy(env!("CARGO_BIN_EXE_hive"), &hive).unwrap();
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
    std::fs::write(bin.join("hive-plugins"), script).unwrap();
    std::fs::set_permissions(
        bin.join("hive-plugins"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let dir = env.path("data/hive/plugins");
    let mut manifest = valid("docker");
    manifest["name"] = json!("Docker");
    manifest["commands"] = json!([{"id": "restart", "label": "Restart container"}]);
    plugin(&dir.join("docker"), manifest);
    std::fs::write(dir.join("docker/plugin.wasm"), b"\0asm").unwrap();
    let entry = json!({"enabled": true, "source": {"kind": "folder", "path": "/p"}});
    let installed = json!({"plugins": {"docker": entry}});
    std::fs::write(env.path("data/hive/plugins.json"), installed.to_string()).unwrap();
    // The tests' environment, the copy as the program.
    let mut copied = std::process::Command::new(&hive);
    for (key, value) in env.hive().get_envs() {
        match value {
            Some(value) => copied.env(key, value),
            None => copied.env_remove(key),
        };
    }
    let mut daemon = env.daemon_with(&mut copied);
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

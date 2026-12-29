//! The editor's line (38.21d) through a running service: Rust's server offered once on this Mac,
//! one already installed asked about, started and stopped with its removal, the projects'
//! answers, and a remote service, which offers nothing. Nothing here installs one: that would
//! download it.

use std::os::unix::net::UnixStream;

use hive_protocol::{CodeAnswer, CodeHelp, CodeLanguage, CodeProject, CodeState, Control, Role};
use serde_json::{Value, json};

use crate::code::{fake_server, follow, open, reaches};
use crate::common::{Conn, Daemon, Env, wait_until};
use crate::worktree::Repo;

/// Starts `env`'s service with only the system's programs on the `PATH`, and an app.
async fn start(env: &Env) -> (Daemon, Conn) {
    start_on(env, "/usr/bin:/bin").await
}

/// [`start`], on the `PATH` `path`.
async fn start_on(env: &Env, path: &str) -> (Daemon, Conn) {
    let daemon = env.daemon_with(env.hive().env("PATH", path));
    (daemon, env.handshake(Role::App).await)
}

/// The next `code_languages`.
async fn languages(app: &mut Conn) -> (Vec<CodeLanguage>, Vec<CodeProject>) {
    app.send(0, Control::ListCodeLanguages).await;
    loop {
        if let Control::CodeLanguages {
            available,
            projects,
        } = app.control().await.1
        {
            return (available, projects);
        }
    }
}

/// Whether Hive can install Rust's server here: it has a build for this computer, and
/// `hive-plugins`, which downloads it, is built beside `hive`.
async fn installable(app: &mut Conn) -> bool {
    app.send(0, Control::ListStoredServers).await;
    loop {
        if let Control::StoredServers { servers } = app.control().await.1 {
            let rust = servers.iter().find(|s| s.plugin == "rust").unwrap();
            return rust.offered.is_some();
        }
    }
}

fn message(status: Control) -> (Option<String>, Option<CodeHelp>) {
    match status {
        Control::CodeStatus { message, help, .. } => (message, help),
        other => panic!("{other:?}"),
    }
}

fn trust(root: &str, language: Option<&str>, allowed: bool) -> Control {
    Control::TrustProject {
        project: root.into(),
        language: language.map(str::to_owned),
        allowed,
    }
}

/// `project`'s answers for Rust and Go, and whether it is refused.
fn answers(project: &CodeProject) -> (bool, Option<bool>, Option<bool>) {
    let of = |id: &str| {
        let mut all = project.languages.iter();
        let answer: &CodeAnswer = all.find(|l| l.language == id).unwrap();
        answer.allowed
    };
    (project.refused, of("rust"), of("go"))
}

#[tokio::test(flavor = "multi_thread")]
async fn rusts_server_is_offered_once_on_this_mac_and_the_projects_answers_are_kept() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let recorded = || {
        let file = std::fs::read(repo.env.path("data/hive/plugins.json")).ok()?;
        serde_json::from_slice::<Value>(&file)
            .ok()?
            .get("offered")
            .cloned()
    };
    let (mut daemon, mut app) = start(&repo.env).await;
    follow(&mut app, &root).await;
    let installable = installable(&mut app).await;
    let first = open(&root, "a.rs", "fn main() {}");
    // The line of a language not offered: nothing once it was, else that there is no server.
    let quiet = (!installable).then(|| "No Rust server: rust-analyzer not found on PATH".into());
    if installable {
        app.send(0, first).await;
        let (text, help) = message(reaches(&mut app, CodeState::Offer).await);
        assert_eq!(
            text.as_deref(),
            Some("Rust can show definitions, references and errors here.")
        );
        let Some(CodeHelp::Server { plugin, size, .. }) = help else {
            panic!("{help:?}");
        };
        assert_eq!(plugin, "rust");
        wait_until(|| recorded() == Some(json!(["rust"])));
        let (available, _) = languages(&mut app).await;
        let rust = available.iter().find(|l| l.plugin == "rust").unwrap();
        assert_eq!((&*rust.name, rust.size), ("Rust", size));
        let dismiss = Control::DismissCodeOffer {
            language: "rust".into(),
        };
        app.send(0, dismiss).await;
        let (text, _) = message(reaches(&mut app, CodeState::Missing).await);
        assert_eq!(text, None);
    } else {
        app.send(0, first).await;
        let missing = message(reaches(&mut app, CodeState::Missing).await);
        assert_eq!(missing, (quiet.clone(), None));
        assert_eq!(languages(&mut app).await.0, []);
    }
    let (_, projects) = languages(&mut app).await;
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].id, root);
    assert_eq!(answers(&projects[0]), (false, None, None));

    // Checked again on the `PATH`: still none, and still quiet.
    let again = Control::RestartCodeServer {
        worktree: root.clone(),
        language: "rust".into(),
    };
    app.send(0, again).await;
    let (text, _) = message(reaches(&mut app, CodeState::Missing).await);
    assert_eq!(text, quiet);

    // Refused as a whole; then one language allowed, for it alone.
    app.send(0, trust(&root, None, false)).await;
    let (text, _) = message(reaches(&mut app, CodeState::NotTrusted).await);
    assert_eq!(text, None);
    let (_, projects) = languages(&mut app).await;
    assert_eq!(answers(&projects[0]), (true, Some(false), Some(false)));
    app.send(0, trust(&root, Some("rust"), true)).await;
    reaches(&mut app, CodeState::Missing).await;
    let (_, projects) = languages(&mut app).await;
    assert_eq!(answers(&projects[0]), (false, Some(true), Some(false)));
    drop(app);
    assert!(daemon.wait_exit().success());

    // The service started again: not offered again.
    let (mut daemon, mut app) = start(&repo.env).await;
    app.send(0, open(&root, "b.rs", "")).await;
    let (text, _) = message(reaches(&mut app, CodeState::Missing).await);
    assert_eq!(text, quiet);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_hive_installed_asks_starts_once_allowed_and_stops_when_removed() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let folder = repo
        .env
        .path("data/hive/servers/rust/darwin-arm64-000000000000");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::rename(fake_server(&repo.env), folder.join("rust-analyzer")).unwrap();
    let old = json!({"name": "rust-analyzer", "version": "2026-01-01", "folder": "darwin-arm64-000000000000",
                     "program": "rust-analyzer", "bytes": 3});
    let record = json!({"servers": {"rust": old}}).to_string();
    let store = repo.env.path("data/hive/servers/installed.json");
    std::fs::write(store, record).unwrap();

    // What it needs (38.21e): looked for, never run by Hive.
    let bin = repo.env.path("bin");
    std::fs::create_dir(&bin).unwrap();
    for tool in ["cargo", "rustc"] {
        crate::program::write_program(&bin.join(tool), "#!/bin/sh\nexit 1\n");
    }
    let (mut daemon, mut app) =
        start_on(&repo.env, &format!("{}:/usr/bin:/bin", bin.display())).await;
    follow(&mut app, &root).await;
    let after = match installable(&mut app).await {
        true => CodeState::Offer,
        false => CodeState::Missing,
    };
    app.send(0, open(&root, "a.rs", "fn main() {}")).await;
    let (text, help) = message(reaches(&mut app, CodeState::Ask).await);
    let name = repo
        .root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        text,
        Some(format!(
            "Rust's server can run this project's code and any program, as you. Allow it in {name}?"
        ))
    );
    assert_eq!(help, None);
    let (available, _) = languages(&mut app).await;
    assert!(available.iter().all(|l| l.plugin != "rust"));
    app.send(0, trust(&root, Some("rust"), true)).await;
    reaches(&mut app, CodeState::Ready).await;
    let remove = Control::RemoveServer {
        plugin: "rust".into(),
    };
    app.send(0, remove).await;
    reaches(&mut app, after).await;
    wait_until(|| !folder.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_service_offers_nothing_and_says_what_it_refused() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let mut hive = repo.env.hive();
    hive.args(["daemon", "--remote"])
        .env("PATH", "/usr/bin:/bin")
        .stdin(std::process::Stdio::null());
    let mut daemon = Daemon(hive.spawn().unwrap());
    wait_until(|| UnixStream::connect(repo.env.socket()).is_ok());
    let mut app = repo.env.connect(Role::App).await;
    follow(&mut app, &root).await;
    app.send(0, open(&root, "a.rs", "")).await;
    let missing = message(reaches(&mut app, CodeState::Missing).await);
    let text = "No Rust server: rust-analyzer not found on PATH".to_owned();
    assert_eq!(missing, (Some(text), None));
    let (available, _) = languages(&mut app).await;
    assert_eq!(available, []);
    app.send(0, trust(&root, Some("rust"), false)).await;
    let (text, _) = message(reaches(&mut app, CodeState::NotTrusted).await);
    assert_eq!(text.as_deref(), Some("Not allowed for this project"));
    assert!(!repo.env.path("data/hive/plugins.json").exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_on_the_path_in_a_worktree_of_the_project_does_not_run_unasked() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let other = repo.env.path("home/other");
    repo.commit("a.rs", "");
    repo.git(&["worktree", "add", "-q", &other.to_string_lossy()]);
    let (bin, ran) = (other.join("bin"), repo.env.path("ran"));
    std::fs::create_dir(&bin).unwrap();
    let script = format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", ran.display());
    crate::program::write_program(&bin.join("rust-analyzer"), script);
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let (mut daemon, mut app) = start_on(&repo.env, &path).await;
    follow(&mut app, &root).await;
    // From the main checkout, where the program is not; nor for the palette.
    app.send(0, open(&root, "a.rs", "")).await;
    reaches(&mut app, CodeState::Ask).await;
    let (available, _) = languages(&mut app).await;
    assert!(available.iter().all(|l| l.plugin != "rust"));
    assert!(!ran.exists());
    // Allowed, it is checked, and does not pass.
    app.send(0, trust(&root, Some("rust"), true)).await;
    wait_until(|| ran.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// Where the change of the settings (38.21e) could not be made: `plugins.json` cannot be read.
#[tokio::test(flavor = "multi_thread")]
async fn a_language_refused_leaves_the_others_as_the_old_answer_had_them() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let file = repo.env.path("data/hive/settings.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let old = json!({"projects": {root.clone(): {"code": true}}});
    std::fs::write(&file, old.to_string()).unwrap();
    std::fs::write(file.with_file_name("plugins.json"), "{").unwrap();
    let (mut daemon, mut app) = start(&repo.env).await;
    follow(&mut app, &root).await;
    app.send(0, trust(&root, Some("go"), false)).await;
    let (_, projects) = languages(&mut app).await;
    assert_eq!(answers(&projects[0]), (false, None, Some(false)));
    let before = |id: &str| {
        let mut all = projects[0].languages.iter();
        all.find(|l| l.language == id).unwrap().before
    };
    assert_eq!((before("rust"), before("go")), (true, false));
    let written: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let project = &written["projects"][&root];
    assert_eq!(project["code"], Value::Null);
    let kept = &project["code_languages"];
    assert_eq!(
        (&kept["rust"], &kept["go"]),
        (&json!("before"), &json!(false))
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// The change of the settings from before (38.21e): in a project allowed before, a plugin's
/// `servers` entry and a language of Hive's go on without a question; what comes later asks.
#[tokio::test(flavor = "multi_thread")]
async fn what_ran_under_the_old_answer_goes_on_and_what_comes_later_asks() {
    let repo = Repo::new();
    let env = &repo.env;
    let root = repo.root.to_string_lossy().into_owned();
    let bin = env.path("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::rename(fake_server(env), bin.join("fake-lsp")).unwrap();
    // The user's shell, which says the `PATH` it has.
    let shell = "#!/bin/sh\nprintf '%s\\n' \"$PATH\"\n";
    crate::program::write_program(&bin.join("fish"), shell);
    let plugin = env.path("data/hive/plugins/fakes");
    std::fs::create_dir_all(&plugin).unwrap();
    let manifest = json!({
        "schema": 1, "api": "1.0", "id": "fakes", "name": "Fakes", "version": "1.0.0",
        "permissions": {"process": ["fake-lsp"]},
        "servers": [{"language": "fake", "files": ["*.fk"], "program": "fake-lsp"}],
    });
    std::fs::write(plugin.join("hive-plugin.json"), manifest.to_string()).unwrap();
    let entry = json!({
        "enabled": true, "source": {"kind": "folder", "path": "/src/fakes"},
        "granted": {"process": ["fake-lsp"]},
    });
    let plugins = env.path("data/hive/plugins.json");
    let installed = json!({"plugins": {"fakes": entry}});
    std::fs::write(&plugins, installed.to_string()).unwrap();
    let file = env.path("data/hive/settings.json");
    let old = json!({"projects": {root.clone(): {"code": true}}});
    std::fs::write(&file, old.to_string()).unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let read = |file: &std::path::Path| -> Value {
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    };
    // Again at the second start, which writes neither file.
    let mut settled = None;
    for _ in 0..2 {
        let (mut daemon, mut app) = start_on(env, &path).await;
        follow(&mut app, &root).await;
        app.send(0, open(&root, "a.fk", "x")).await;
        loop {
            if let Control::CodeStatus { state, .. } = app.control().await.1 {
                assert!(!matches!(state, CodeState::Ask | CodeState::NotTrusted));
                if state == CodeState::Ready {
                    break;
                }
            }
        }
        let kept = &read(&file)["projects"][&root];
        assert_eq!(kept["code"], json!(true));
        let answers = json!({"fake": true, "typescript": "before"});
        assert_eq!(kept["code_languages"], answers);
        assert_eq!(read(&plugins)["languages_changed"], json!(true));
        // Go's server came since.
        std::fs::copy(bin.join("fake-lsp"), bin.join("gopls")).unwrap();
        app.send(0, open(&root, "a.go", "x")).await;
        reaches(&mut app, CodeState::Ask).await;
        drop(app);
        assert!(daemon.wait_exit().success());
        let written = (
            std::fs::read(&file).unwrap(),
            std::fs::read(&plugins).unwrap(),
        );
        assert_eq!(settled.get_or_insert(written.clone()), &written);
        std::fs::remove_file(bin.join("gopls")).unwrap();
    }
}

/// The next `code_diagnostics`: how many, and why they are hidden.
async fn errors(app: &mut Conn) -> (usize, Option<String>) {
    loop {
        if let Control::CodeDiagnostics { items, hidden, .. } = app.control().await.1 {
            return (items.len(), hidden);
        }
    }
}

/// Hive's copy of TypeScript's server (a fake one) in a project whose own TypeScript is older
/// (38.21c).
#[tokio::test(flavor = "multi_thread")]
async fn an_older_projects_errors_are_shown_once_the_user_asks() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let folder = (repo.env).path("data/hive/servers/typescript/darwin-arm64-000000000000");
    std::fs::create_dir_all(&folder).unwrap();
    let fake = fake_server(&repo.env);
    let script = format!("#!/bin/sh\nexec '{}' push=2\n", fake.display());
    crate::program::write_program(&folder.join("tsc"), script);
    let copy = json!({"name": "TypeScript", "version": "7.0.0", "folder": "darwin-arm64-000000000000",
                      "program": "tsc", "bytes": 3});
    let record = json!({"servers": {"typescript": copy}}).to_string();
    std::fs::write(repo.env.path("data/hive/servers/installed.json"), record).unwrap();
    let package = repo.root.join("node_modules/typescript");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"version": "5.9.3"}"#).unwrap();

    let (mut daemon, mut app) = start(&repo.env).await;
    follow(&mut app, &root).await;
    app.send(0, trust(&root, Some("typescript"), true)).await;
    app.send(0, open(&root, "a.ts", "abc\ndef\n")).await;
    let why = "Read with TypeScript 7; this project uses 5.9, so its errors are hidden.";
    assert_eq!(errors(&mut app).await, (0, Some(why.into())));
    let show = Control::ShowCodeErrors {
        worktree: root.clone(),
        language: "typescript".into(),
    };
    app.send(0, show).await;
    assert_eq!(errors(&mut app).await, (2, None));
    drop(app);
    assert!(daemon.wait_exit().success());
}

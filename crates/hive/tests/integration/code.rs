//! Code intelligence's language servers through the service (30.2a): a fake server
//! (`tests/fixtures/fake_lsp.c`) started for an allowed project, fed the editor's buffer and
//! ended with the service; TypeScript 7's own server on a temp project when it is installed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hive_protocol::{
    CodeChange, CodeRange, CodeServerSetting, CodeSource, CodeState, CompletionItem, Control,
    DefinitionLocation, DiffBase, ProjectSettings, ReferenceFile, ReferenceMatch,
};
use serde_json::{Value, json};

use crate::common::{Conn, Env, TIMEOUT, stop, wait_until};
use crate::worktree::Repo;

/// The fake language server, built with `cc` at `<env>/fake-lsp`.
pub(crate) fn fake_server(env: &Env) -> PathBuf {
    let path = env.path("fake-lsp");
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fake_lsp.c");
    let cc = std::process::Command::new("cc")
        .arg("-o")
        .arg(&path)
        .arg(source)
        .status();
    assert!(cc.unwrap().success());
    path
}

/// Every message the fake server logged.
fn logged(log: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// The params of each `method` the fake server logged, once there are `count`.
pub(crate) fn wait_logged(log: &Path, method: &str, count: usize) -> Vec<Value> {
    let of = || -> Vec<Value> {
        (logged(log).into_iter())
            .filter(|l| l["method"] == method)
            .map(|l| l["params"].clone())
            .collect()
    };
    wait_until(|| of().len() >= count);
    of()
}

/// The next `code_status`, skipping other messages; with `path` when it answers `code_open`.
async fn status(app: &mut Conn) -> Control {
    loop {
        let message = app.control().await.1;
        if matches!(message, Control::CodeStatus { .. }) {
            return message;
        }
    }
}

/// Waits for a status of `state` (the one every app is sent, or an answer).
pub(crate) async fn reaches(app: &mut Conn, state: CodeState) -> Control {
    loop {
        let message = status(app).await;
        if matches!(&message, Control::CodeStatus { state: got, .. } if *got == state) {
            return message;
        }
    }
}

pub(crate) async fn follow(app: &mut Conn, root: &str) {
    app.send(0, Control::AddProject { path: root.into() }).await;
    loop {
        if let Control::ProjectAdded { .. } = app.control().await.1 {
            return;
        }
    }
}

pub(crate) fn open(root: &str, path: &str, text: &str) -> Control {
    Control::CodeOpen {
        worktree: root.into(),
        path: path.into(),
        text: text.into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_opened_in_an_allowed_project_gets_its_server_which_ends_with_the_service() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let log = repo.env.path("lsp.log");
    let daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    // Not followed: nothing is started.
    app.send(0, open(&root, "a.fk", "hello\nworld\n")).await;
    let refused = format!("{root} is not a worktree of a followed project");
    assert_eq!(app.control().await.1, Control::Error { message: refused });
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec!["progress-end".into(), format!("log={}", log.display())],
        ..Default::default()
    }];
    app.send(
        0,
        Control::SetSettings {
            settings: settings.clone(),
        },
    )
    .await;
    assert!(matches!(app.control().await.1, Control::Settings { .. }));
    // Never asked: the app asks.
    app.send(0, open(&root, "a.fk", "hello\nworld\n")).await;
    let asked = status(&mut app).await;
    assert_eq!(
        asked,
        Control::CodeStatus {
            worktree: root.clone(),
            project: root.clone(),
            path: Some("a.fk".into()),
            language: Some("fake".into()),
            state: CodeState::Ask,
            message: Some(format!(
                "fake's server can run this project's code and any program, as you. Allow it in {}?",
                repo.root.file_name().unwrap().to_string_lossy()
            )),
            progress: None,
            help: None,
        }
    );
    // An unfollowed project's answer is refused.
    let trust = |project: &str, allowed| Control::TrustProject {
        project: project.into(),
        language: Some("fake".into()),
        allowed,
    };
    app.send(0, trust("/nowhere", true)).await;
    assert!(matches!(
        app.control().await.1,
        Control::SettingsFailed { .. }
    ));
    app.send(0, trust(&root, true)).await;
    let Control::Settings {
        settings: saved, ..
    } = app.control().await.1
    else {
        panic!("no settings");
    };
    assert_eq!(saved.projects[&root].code, None);
    assert_eq!(saved.projects[&root].answer("fake"), Some(true));
    reaches(&mut app, CodeState::Indexing).await;
    reaches(&mut app, CodeState::Ready).await;
    let opened = wait_logged(&log, "textDocument/didOpen", 1);
    assert_eq!(opened[0]["textDocument"]["text"], json!("hello\nworld\n"));
    assert_eq!(
        logged(&log)[0]["params"]["rootUri"],
        json!(format!("file://{root}"))
    );
    let edit = Control::CodeEdit {
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 1,
        changes: vec![CodeChange {
            from: 6,
            to: 11,
            text: "there".into(),
        }],
    };
    app.send(0, edit).await;
    let changed = wait_logged(&log, "textDocument/didChange", 1);
    let range = &changed[0]["contentChanges"][0]["range"];
    assert_eq!(range["start"], json!({"line": 1, "character": 0}));
    // A buffer that is not text is never handed over, nor is a server started for it.
    app.send(0, open(&root, "b.fk", "x\0y")).await;
    reaches(&mut app, CodeState::Unsupported).await;
    app.send(0, open(&root, "new.fk", "")).await;
    reaches(&mut app, CodeState::Ready).await;
    let opened = wait_logged(&log, "textDocument/didOpen", 2);
    assert_eq!(opened[1]["textDocument"]["text"], json!(""));
    app.send(0, open(&root, "../x.fk", "")).await;
    let outside = "not a relative path inside the worktree".to_owned();
    assert_eq!(app.control().await.1, Control::Error { message: outside });
    app.send(
        0,
        Control::CodeClose {
            worktree: root.clone(),
            path: "b.fk".into(),
        },
    )
    .await;
    let log_request = Control::GetCodeLog {
        worktree: root.clone(),
        language: "fake".into(),
    };
    app.send(0, log_request).await;
    let Control::CodeLog { text, language, .. } = app.control().await.1 else {
        panic!("no log");
    };
    assert_eq!((text.as_str(), language.as_str()), ("", "fake"));
    app.send(0, Control::ListCodeServers).await;
    let Control::CodeServers { servers } = app.control().await.1 else {
        panic!("no servers");
    };
    assert_eq!(servers[0].program, fake.to_string_lossy());
    assert_eq!(servers[0].path.as_deref(), Some(&*fake.to_string_lossy()));
    assert!(servers.iter().any(|s| s.program == "rust-analyzer"));
    // No server or file of that language: nothing to start again, and no answer.
    let nothing = Control::RestartCodeServer {
        worktree: root.clone(),
        language: "nothing".into(),
    };
    app.send(0, nothing).await;
    let restart = Control::RestartCodeServer {
        worktree: root.clone(),
        language: "fake".into(),
    };
    app.send(0, restart).await;
    let Control::CodeStatus { language, .. } = status(&mut app).await else {
        unreachable!()
    };
    assert_eq!(language.as_deref(), Some("fake"));
    reaches(&mut app, CodeState::Starting).await;
    reaches(&mut app, CodeState::Ready).await;
    wait_logged(&log, "initialize", 2);
    // Not allowed any more: it stops.
    settings.projects.insert(
        root.clone(),
        ProjectSettings {
            code: Some(false),
            ..Default::default()
        },
    );
    app.send(0, Control::SetSettings { settings }).await;
    reaches(&mut app, CodeState::NotTrusted).await;
    wait_logged(&log, "exit", 2);
    app.send(0, trust(&root, true)).await;
    reaches(&mut app, CodeState::Ready).await;
    let initialized = wait_logged(&log, "initialize", 3).len();
    stop(daemon);
    // The service's end ended it.
    wait_logged(&log, "exit", 3);
    assert_eq!(wait_logged(&log, "initialize", 3).len(), initialized);
    wait_until(|| repo.env.processes().is_empty());
}

/// A server in a project the user allowed starts and is told as ever: Hive watches files only for
/// one in the sandbox (38.21b2), so nothing it registers is watched for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_outside_the_sandbox_is_told_of_no_change_on_disk() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let (log, register) = (repo.env.path("lsp.log"), repo.env.path("register.json"));
    let registration = json!({
        "id": "r", "method": "workspace/didChangeWatchedFiles",
        "registerOptions": {"watchers": [{"globPattern": "**/*.fk"}]},
    });
    let message = json!({
        "jsonrpc": "2.0", "id": 9, "method": "client/registerCapability",
        "params": {"registrations": [registration]},
    });
    std::fs::write(&register, message.to_string()).unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec![
            format!("send={}", register.display()),
            format!("log={}", log.display()),
        ],
        plugin: false,
    }];
    let allowed = ProjectSettings {
        code_languages: [("fake".to_owned(), true.into())].into(),
        ..Default::default()
    };
    settings.projects.insert(root.clone(), allowed);
    app.send(0, Control::SetSettings { settings }).await;
    app.send(0, open(&root, "a.fk", "x")).await;
    reaches(&mut app, CodeState::Ready).await;
    let asked = wait_logged(&log, "initialize", 1);
    assert_eq!(
        asked[0]["capabilities"]["workspace"],
        json!({"configuration": true, "workspaceFolders": true})
    );
    // Its registration is answered, and that is all.
    wait_until(|| logged(&log).iter().any(|l| l["id"] == 9));
    repo.write("b.fk", "x");
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    let changed = "workspace/didChangeWatchedFiles";
    assert!(!logged(&log).iter().any(|l| l["method"] == changed));
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// The caches of the servers in the sandbox (38.21b2, macOS) go when the service starts without
/// their project, and with a project removed.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_servers_cache_goes_with_its_project() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let dir = repo.env.path("data/hive/cache/servers");
    let caches = hive::code::sandbox::caches::Caches::new(dir);
    let plugin = hive::code::languages::Languages::default();
    let plugin = plugin.iter().next().unwrap().plugin.clone();
    let stale = caches.open("/not/followed", &plugin, "x").unwrap();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    wait_until(|| !stale.exists());
    follow(&mut app, &root).await;
    let own = caches.open(&root, &plugin, "x").unwrap();
    let left = caches.open("/not/followed", &plugin, "x").unwrap();
    // The service started again keeps a followed project's.
    drop(app);
    assert!(daemon.wait_exit().success());
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(hive_protocol::Role::App).await;
    wait_until(|| !left.exists());
    assert!(own.is_dir());
    app.send(0, Control::RemoveProject { id: root }).await;
    wait_until(|| !own.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_apps_files_are_closed_at_their_server_when_it_drops() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let log = repo.env.path("lsp.log");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec![format!("log={}", log.display())],
        ..Default::default()
    }];
    let allowed = ProjectSettings {
        code_languages: [("fake".to_owned(), true.into())].into(),
        ..Default::default()
    };
    settings.projects.insert(root.clone(), allowed);
    app.send(0, Control::SetSettings { settings }).await;
    app.send(0, open(&root, "a.fk", "x")).await;
    reaches(&mut app, CodeState::Ready).await;
    wait_logged(&log, "textDocument/didOpen", 1);
    // The app is gone (it quit, or its link dropped): its files are its no more.
    drop(app);
    let closed = wait_logged(&log, "textDocument/didClose", 1);
    let uri = format!("file://{root}/a.fk");
    assert_eq!(closed[0]["textDocument"]["uri"], json!(uri));
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_files_outline_is_its_servers_symbols() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec!["symbols".into(), "symbols-slow".into()],
        ..Default::default()
    }];
    let allowed = ProjectSettings {
        code_languages: [("fake".to_owned(), true.into())].into(),
        ..Default::default()
    };
    settings.projects.insert(root.clone(), allowed);
    app.send(0, Control::SetSettings { settings }).await;
    let outline = |id, path: &str| Control::Outline {
        id,
        worktree: root.clone(),
        path: path.into(),
        seq: 0,
    };
    // Not open: no server answers for it.
    app.send(0, outline(1, "a.fk")).await;
    let none = loop {
        if let (_, Control::Symbols { id: 1, error, .. }) = app.control().await {
            break error;
        }
    };
    assert_eq!(none.as_deref(), Some("No language server for this file"));
    // Lines of 10 characters: `line`:`character` is at `line * 11 + character`.
    app.send(0, open(&root, "a.fk", &"0123456789\n".repeat(5)))
        .await;
    reaches(&mut app, CodeState::Ready).await;
    app.send(0, outline(2, "a.fk")).await;
    let (items, error) = loop {
        if let (
            _,
            Control::Symbols {
                id: 2,
                items,
                error,
                ..
            },
        ) = app.control().await
        {
            break (items, error);
        }
    };
    assert_eq!(error, None);
    let places: Vec<(&str, u32, u32)> = (items.iter())
        .map(|s| (s.name.as_str(), s.at, s.depth))
        .collect();
    assert_eq!(places, [("Outer", 6, 0), ("inner", 15, 1), ("free", 42, 0)]);
    // One cancelled (`cancel_query`) while its server answers is never answered: the next
    // `symbols` is the following outline's.
    app.send(0, outline(3, "a.fk")).await;
    app.send(0, Control::CancelQuery { id: 3 }).await;
    app.send(0, outline(4, "a.fk")).await;
    let next = loop {
        if let (_, Control::Symbols { id, .. }) = app.control().await {
            break id;
        }
    };
    assert_eq!(next, 4);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn typescript_7s_own_server_answers_on_a_temp_project_when_installed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let package = format!(
        "{}/../../node_modules/@typescript",
        env!("CARGO_MANIFEST_DIR")
    );
    let installed = std::fs::read_dir(&package).ok().and_then(|mut entries| {
        entries.find_map(|e| {
            let path = e.ok()?.path();
            let name = path.file_name()?.to_str()?.to_owned();
            (name.starts_with("typescript-") && path.join("lib/tsc").is_file()).then_some(path)
        })
    });
    let settings = hive::settings::new_install();
    let empty = std::ffi::OsStr::new("");
    let languages = hive::code::languages::Languages::default();
    let Some(installed) = installed else {
        // Not installed: no server is found in a project without it either.
        let found = languages.look(&settings.code, ("typescript", Some(&root)), empty, &|_| {
            true
        });
        assert_eq!(found, None);
        eprintln!("TypeScript 7 is not installed: its server was not started");
        return;
    };
    let modules = root.join("node_modules/@typescript");
    std::fs::create_dir_all(&modules).unwrap();
    let name = installed.file_name().unwrap();
    std::os::unix::fs::symlink(&installed, modules.join(name)).unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions": {"strict": true}}"#,
    )
    .unwrap();
    let text = "export function hello() {}\nhello();\nhello();\n";
    std::fs::write(root.join("a.ts"), text).unwrap();
    let found = languages.look(&settings.code, ("typescript", Some(&root)), empty, &|_| {
        true
    });
    assert!(found.is_some_and(|f| f.args == ["--lsp", "--stdio"]));
    let (tx, mut statuses) = tokio::sync::mpsc::unbounded_channel();
    let (manager, driver) = hive::code::Manager::system(tx);
    let running = manager.clone();
    let driving = tokio::spawn(async move { running.run(driver).await });
    let worktree = root.to_string_lossy().into_owned();
    let mut allowed = hive::settings::new_install();
    allowed.projects.insert(
        worktree.clone(),
        ProjectSettings {
            code_languages: [("typescript".to_owned(), true.into())].into(),
            ..Default::default()
        },
    );
    let place = (worktree.as_str(), worktree.as_str(), "a.ts");
    let opening = manager
        .open(1, place, Some(text.into()), &manager.read(|| allowed))
        .unwrap();
    let opened = manager.start(opening, empty.into());
    assert!(matches!(
        opened,
        Control::CodeStatus {
            state: CodeState::Starting,
            ..
        }
    ));
    let start = Instant::now();
    loop {
        let next = tokio::time::timeout(TIMEOUT * 6, statuses.recv())
            .await
            .unwrap();
        if let Some((
            None,
            Control::CodeStatus {
                state: CodeState::Ready,
                ..
            },
        )) = next
        {
            break;
        }
        assert!(start.elapsed() < TIMEOUT * 6, "never ready: {next:?}");
    }
    // The three places `hello` is named, by the real server.
    let at = json!({"position": {"line": 1, "character": 1}});
    let mut answer = Value::Null;
    for _ in 0..50 {
        let asked = manager.request(
            (1, 0),
            (&worktree, "a.ts"),
            "textDocument/documentHighlight",
            at.as_object().cloned().unwrap(),
            None,
        );
        answer = asked.await.unwrap();
        if answer.as_array().is_some_and(|a| a.len() == 3) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let lines: Vec<u64> = (answer.as_array().unwrap().iter())
        .filter_map(|h| h["range"]["start"]["line"].as_u64())
        .collect();
    assert_eq!(lines, [0, 1, 2]);
    // As offsets of the text (30.2b): `hello` at 16, 27 and 36.
    let found = manager
        .occurrences((1, 0), (&worktree, "a.ts"), 28, 1)
        .await;
    let Some(Control::Occurrences { ranges, source, .. }) = found else {
        panic!("{found:?}");
    };
    assert_eq!(source, CodeSource::Server);
    let starts: Vec<u32> = ranges.iter().map(|r| r.from).collect();
    assert_eq!(starts, [16, 27, 36]);
    assert!(ranges.iter().all(|r| r.to == r.from + 5));
    manager.shutdown().await;
    driving.abort();
}

/// The published server the app carries, in macOS's own sandbox (38.21c): it starts in a project
/// never asked about, under Hive's profile, and says that project's errors. The same package as the
/// repository's own dependency, which macos.yml installs.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn typescript_7s_own_server_reports_errors_in_the_real_sandbox_when_installed() {
    let platform = hive::servers::Platform::here().unwrap();
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../node_modules/@typescript/typescript-{}",
        platform.name()
    ));
    if !package.join("lib/tsc").is_file() {
        eprintln!("TypeScript 7 is not installed: its server was not started");
        return;
    }
    let json = std::fs::read(package.join("package.json")).unwrap();
    let json: Value = serde_json::from_slice(&json).unwrap();
    let pins = hive::servers::pins();
    let pin = pins.iter().find(|pin| pin.plugin == "typescript").unwrap();
    assert_eq!(json["version"], *pin.version);

    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().canonicalize().unwrap();
    let copied = std::process::Command::new("/bin/cp")
        .args(["-R", "--"])
        .args([&package, &dir.join("package")])
        .status();
    assert!(copied.unwrap().success());
    let [home, root] = ["home", "shop"].map(|name| dir.join(name));
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("tsconfig.json"), "{}").unwrap();
    let text = "const n: number = \"one\";\n";
    std::fs::write(root.join("a.ts"), text).unwrap();

    let (tx, mut told) = tokio::sync::mpsc::unbounded_channel();
    let (manager, driver) = hive::code::Manager::system(tx);
    let folder = dir.join("package");
    manager.set_host(hive::code::Host {
        stored: Box::new(move |plugin| {
            assert_eq!(plugin, "typescript");
            Ok(hive::code::Stored {
                name: "TypeScript".into(),
                program: folder.join("lib/tsc"),
                folder: folder.clone(),
                held: Box::new(()),
            })
        }),
        sandbox: Some(hive::code::sandbox::Sandbox::new(
            "/usr/bin/sandbox-exec".into(),
            dir.join("cache"),
            Some(home),
        )),
        ..Default::default()
    });
    let running = manager.clone();
    let driving = tokio::spawn(async move { running.run(driver).await });
    let worktree = root.to_string_lossy().into_owned();
    let place = (worktree.as_str(), worktree.as_str(), "a.ts");
    let never_asked = manager.read(hive::settings::new_install);
    let opening = manager.open(1, place, Some(text.into()), &never_asked);
    manager.start(opening.unwrap(), std::ffi::OsString::new());
    let errors = tokio::time::timeout(TIMEOUT * 6, async {
        loop {
            match told.recv().await.unwrap().1 {
                Control::CodeDiagnostics { items, hidden, .. } if !items.is_empty() => {
                    break (items, hidden);
                }
                // Only a server in the sandbox runs here: any trouble with it asks.
                Control::CodeStatus { state, message, .. } => {
                    assert_ne!(state, CodeState::Ask, "{message:?}");
                }
                _ => {}
            }
        }
    });
    let (items, hidden) = errors.await.unwrap();
    assert_eq!((items.len(), hidden), (1, None));
    assert_eq!(items[0].code.as_deref(), Some("2322"));
    manager.shutdown().await;
    driving.abort();
}

/// The next `hover_info`, skipping other messages.
async fn hover_info(app: &mut Conn) -> Control {
    loop {
        let message = app.control().await.1;
        if matches!(message, Control::HoverInfo { .. }) {
            return message;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hover_is_answered_with_the_servers_markdown_or_nothing() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let log = repo.env.path("lsp.log");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec!["hover".into(), format!("log={}", log.display())],
        ..Default::default()
    }];
    let allowed = ProjectSettings {
        code_languages: [("fake".to_owned(), true.into())].into(),
        ..Default::default()
    };
    settings.projects.insert(root.clone(), allowed);
    app.send(0, Control::SetSettings { settings }).await;
    let hover = |id, at| Control::Hover {
        id,
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 0,
        at,
    };
    // A file not open: nothing to show.
    app.send(0, hover(1, 0)).await;
    let nothing = Control::HoverInfo {
        id: 1,
        markdown: String::new(),
        range: None,
    };
    assert_eq!(hover_info(&mut app).await, nothing);
    app.send(0, open(&root, "a.fk", "x0\nx1y\n")).await;
    reaches(&mut app, CodeState::Ready).await;
    wait_logged(&log, "textDocument/didOpen", 1);
    app.send(0, hover(2, 4)).await;
    let answer = Control::HoverInfo {
        id: 2,
        markdown: "A *value*\n\n```rust\nlet x: u8\n```".into(),
        range: Some(CodeRange { from: 4, to: 6 }),
    };
    assert_eq!(hover_info(&mut app).await, answer);
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// The next `completions` or `completion_doc`, skipping other messages.
async fn completed(app: &mut Conn) -> Control {
    loop {
        let message = app.control().await.1;
        if matches!(
            message,
            Control::Completions { .. } | Control::CompletionDoc { .. }
        ) {
            return message;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn completions_and_an_items_docs_are_answered_from_the_server() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let log = repo.env.path("lsp.log");
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec!["complete".into(), format!("log={}", log.display())],
        ..Default::default()
    }];
    let allowed = ProjectSettings {
        code_languages: [("fake".to_owned(), true.into())].into(),
        ..Default::default()
    };
    settings.projects.insert(root.clone(), allowed);
    app.send(0, Control::SetSettings { settings }).await;
    let complete = |id, at| Control::Complete {
        id,
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 0,
        at,
        explicit: false,
    };
    // A file not open: nothing to offer.
    app.send(0, complete(1, 0)).await;
    let nothing = Control::Completions {
        id: 1,
        from: 0,
        items: Vec::new(),
        incomplete: false,
    };
    assert_eq!(completed(&mut app).await, nothing);
    app.send(0, open(&root, "a.fk", "x cons\nab.\n")).await;
    reaches(&mut app, CodeState::Ready).await;
    wait_logged(&log, "textDocument/didOpen", 1);
    app.send(0, complete(2, 10)).await;
    let len = Control::Completions {
        id: 2,
        from: 10,
        items: vec![CompletionItem {
            label: "len".into(),
            detail: Some("usize".into()),
            edit: CodeChange {
                from: 10,
                to: 10,
                text: "len".into(),
            },
            edits: Vec::new(),
        }],
        incomplete: false,
    };
    assert_eq!(completed(&mut app).await, len);
    let resolve = Control::ResolveCompletion {
        id: 3,
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 0,
        completion: 2,
        index: 0,
    };
    app.send(0, resolve).await;
    let doc = Control::CompletionDoc {
        id: 3,
        markdown: "```fake\nresolved len\n```\n\nDocs of *len*".into(),
        edits: Vec::new(),
    };
    assert_eq!(completed(&mut app).await, doc);
    // The text moved on: a completion asked about the older one is not answered; the next is.
    let edit = Control::CodeEdit {
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 1,
        changes: vec![CodeChange {
            from: 11,
            to: 11,
            text: "c".into(),
        }],
    };
    app.send(0, edit).await;
    app.send(0, complete(4, 10)).await;
    let stale = Control::ResolveCompletion {
        id: 5,
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 0,
        completion: 2,
        index: 0,
    };
    app.send(0, stale).await;
    // Docs are no text's: answered all the same, without the imports of a text gone.
    let docs_only = Control::CompletionDoc {
        id: 5,
        markdown: "```fake\nresolved len\n```\n\nDocs of *len*".into(),
        edits: Vec::new(),
    };
    assert_eq!(completed(&mut app).await, docs_only);
    // Cancelled before it started: not answered.
    app.send(0, Control::CancelQuery { id: 7 }).await;
    let cancelled = Control::ResolveCompletion {
        id: 7,
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 1,
        completion: 2,
        index: 0,
    };
    app.send(0, cancelled).await;
    let now = Control::Complete {
        id: 6,
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 1,
        at: 12,
        explicit: false,
    };
    app.send(0, now).await;
    let answered = completed(&mut app).await;
    assert!(
        matches!(answered, Control::Completions { id: 6, .. }),
        "{answered:?}"
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// The next `occurrences`, skipping other messages.
async fn occurrences(app: &mut Conn) -> Control {
    loop {
        let message = app.control().await.1;
        if matches!(message, Control::Occurrences { .. }) {
            return message;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn occurrences_are_asked_of_the_server_and_cancelled_by_their_id() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let log = repo.env.path("lsp.log");
    let daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec!["highlight-slow".into(), format!("log={}", log.display())],
        ..Default::default()
    }];
    let allowed = ProjectSettings {
        code_languages: [("fake".to_owned(), true.into())].into(),
        ..Default::default()
    };
    settings.projects.insert(root.clone(), allowed);
    app.send(0, Control::SetSettings { settings }).await;
    app.send(0, open(&root, "a.fk", "ab\ncd")).await;
    reaches(&mut app, CodeState::Ready).await;
    wait_logged(&log, "textDocument/didOpen", 1);
    let find = |id, path: &str, seq| Control::FindOccurrences {
        id,
        worktree: root.clone(),
        path: path.into(),
        seq,
        at: 4,
    };
    // About a text the service never had: never answered.
    app.send(0, find(1, "a.fk", 5)).await;
    app.send(0, find(2, "a.fk", 0)).await;
    let asked = wait_logged(&log, "textDocument/documentHighlight", 1);
    assert_eq!(asked[0]["position"], json!({"line": 1, "character": 1}));
    app.send(0, Control::CancelQuery { id: 2 }).await;
    let text = |id| Control::Occurrences {
        id,
        ranges: vec![],
        source: CodeSource::Text,
    };
    let cancelled = wait_logged(&log, "$/cancelRequest", 1);
    assert!(cancelled[0]["id"].is_u64());
    // Cancelled as it was sent: never answered. Its query starts off the frame loop, its cancel
    // on it: asked of the server only if it started first, and then the server is told.
    app.send(0, find(4, "a.fk", 0)).await;
    app.send(0, Control::CancelQuery { id: 4 }).await;
    // A file not open: the editor finds text matches. The first answer: neither the stale
    // query nor a cancelled one is answered.
    app.send(0, find(3, "b.md", 0)).await;
    assert_eq!(occurrences(&mut app).await, text(3));
    let count = |method: &str| {
        (logged(&log).iter())
            .filter(|l| l["method"] == method)
            .count()
    };
    wait_until(|| count("textDocument/documentHighlight") == count("$/cancelRequest"));
    assert!(count("textDocument/documentHighlight") <= 2);
    stop(daemon);
}

/// The next message `pick` takes, skipping the others.
async fn next<T>(app: &mut Conn, pick: impl Fn(Control) -> Option<T>) -> T {
    loop {
        if let Some(found) = pick(app.control().await.1) {
            return found;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn references_and_definitions_come_from_the_server_or_the_worktrees_text() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    let fake = fake_server(&repo.env);
    let log = repo.env.path("lsp.log");
    std::fs::write(repo.root.join("a.fk"), "ab\ncdef\nx\n").unwrap();
    std::fs::write(repo.root.join("b.fk"), "xy\n").unwrap();
    let out = repo.root.join("../out.fk");
    std::fs::write(&out, "pub out\n").unwrap();
    std::fs::write(repo.root.join("../other.fk"), "other\n").unwrap();
    let daemon = repo.env.daemon();
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let mut settings = hive::settings::new_install();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake.to_string_lossy().into_owned(),
        args: vec!["references".into(), format!("log={}", log.display())],
        ..Default::default()
    }];
    let allowed = ProjectSettings {
        code_languages: [("fake".to_owned(), true.into())].into(),
        ..Default::default()
    };
    settings.projects.insert(root.clone(), allowed);
    app.send(0, Control::SetSettings { settings }).await;
    app.send(0, open(&root, "a.fk", "ab\ncdef\nx\n")).await;
    reaches(&mut app, CodeState::Ready).await;
    wait_logged(&log, "textDocument/didOpen", 1);
    let find = |id, path: &str, symbol: &str| Control::FindReferences {
        id,
        worktree: root.clone(),
        path: path.into(),
        seq: 0,
        at: 4,
        symbol: symbol.into(),
    };
    let references = |m| match m {
        Control::References { .. } => Some(m),
        _ => None,
    };
    // The server's, inside the worktree, each on its line: `../out.fk` and line 99 left out.
    app.send(0, find(1, "a.fk", "cdef")).await;
    let found = |path: &str, (line, character, length), text: &str| ReferenceFile {
        path: path.into(),
        matches: vec![ReferenceMatch {
            line,
            character,
            length,
            text: text.into(),
        }],
    };
    let answer = |id, symbol: &str, files, source| Control::References {
        id,
        symbol: symbol.into(),
        files,
        source,
        truncated: false,
        error: None,
    };
    let server = vec![
        found("a.fk", (1, 1, 3), "cdef"),
        found("b.fk", (0, 0, 2), "xy"),
    ];
    let expected = answer(1, "cdef", server, CodeSource::Server);
    assert_eq!(next(&mut app, references).await, expected);
    // No server for the file: the worktree's whole words, by git.
    app.send(0, find(2, "c.md", "xy")).await;
    let text = vec![found("b.fk", (0, 0, 2), "xy")];
    let expected = answer(2, "xy", text, CodeSource::Text);
    assert_eq!(next(&mut app, references).await, expected);
    // A word that cannot be searched for, with or without a server: said so.
    let error = |m| match m {
        Control::References { id, error, .. } => Some((id, error)),
        _ => None,
    };
    let bad = Some("search for 1 to 256 bytes on one line".to_owned());
    app.send(0, find(4, "c.md", "")).await;
    assert_eq!(next(&mut app, error).await, (4, bad.clone()));
    app.send(0, find(3, "a.fk", "a\0b")).await;
    assert_eq!(next(&mut app, error).await, (3, bad));
    // A worktree not followed: why nothing could be searched.
    let nowhere = Control::FindReferences {
        id: 9,
        worktree: "/nowhere".into(),
        path: "c.md".into(),
        seq: 0,
        at: 0,
        symbol: "xy".into(),
    };
    app.send(0, nowhere).await;
    let unfollowed = Some("/nowhere is not a worktree of a followed project".to_owned());
    assert_eq!(next(&mut app, error).await, (9, unfollowed));
    // About a text the service never had: the panel is told to search again.
    let stale = Control::FindReferences {
        id: 8,
        worktree: root.clone(),
        path: "a.fk".into(),
        seq: 5,
        at: 4,
        symbol: "cdef".into(),
    };
    app.send(0, stale).await;
    let outdated = Some("The file changed while searching; search again".to_owned());
    assert_eq!(next(&mut app, error).await, (8, outdated));

    // A definition outside the worktree is named by its resolved path, which this app alone
    // may then open, read-only.
    app.send(
        0,
        Control::FindDefinition {
            id: 5,
            worktree: root.clone(),
            path: "a.fk".into(),
            seq: 0,
            at: 4,
        },
    )
    .await;
    let definition = |m| match m {
        Control::Definition { id, locations } => Some((id, locations)),
        _ => None,
    };
    let real = std::fs::canonicalize(&out).unwrap();
    let real = real.to_string_lossy().into_owned();
    let place = |path: &str, character, external| DefinitionLocation {
        path: path.into(),
        line: 0,
        character,
        external,
    };
    let expected = vec![place(&real, 3, true), place("b.fk", 0, false)];
    assert_eq!(next(&mut app, definition).await, (5, expected));
    // About a text the service never had: never answered. No server for the file: none.
    let find = |id, path: &str, seq| Control::FindDefinition {
        id,
        worktree: root.clone(),
        path: path.into(),
        seq,
        at: 0,
    };
    app.send(0, find(7, "a.fk", 5)).await;
    app.send(0, find(6, "c.md", 0)).await;
    assert_eq!(next(&mut app, definition).await, (6, vec![]));
    let open_file = |path: &str| Control::OpenFile {
        worktree: root.clone(),
        path: path.into(),
        base: DiffBase::Head,
        since_seen: false,
    };
    let file = |m| match m {
        Control::File {
            path,
            content,
            error,
            external,
            ..
        } => Some((path, content, error, external)),
        _ => None,
    };
    app.send(0, open_file(&real)).await;
    let read = (real.clone(), Some("pub out\n".to_owned()), None, true);
    assert_eq!(next(&mut app, file).await, read);
    // Never another file outside it (another session's are its own: `code` unit tests).
    let other = std::fs::canonicalize(repo.root.join("../other.fk")).unwrap();
    let other = other.to_string_lossy().into_owned();
    app.send(0, open_file(&other)).await;
    let refused = Some("not a definition a language server named in this app".to_owned());
    assert_eq!(next(&mut app, file).await, (other, None, refused, true));
    stop(daemon);
}

/// Whether the process `pid` has ended (gone, or a zombie waiting to be reaped).
fn ended(pid: &str) -> bool {
    let ps = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&ps.stdout);
    stat.trim().is_empty() || stat.trim().starts_with('Z')
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_search_cancelled_is_never_answered_and_its_git_is_killed() {
    let repo = Repo::new();
    let root = repo.root.to_string_lossy().into_owned();
    std::fs::write(repo.root.join("b.fk"), "xy\n").unwrap();
    // A git that, asked to search for `slow`, writes its pid and waits; the real one otherwise.
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let (dir, pid_file) = (repo.env.path("slow-git"), repo.env.path("grep.pid"));
    std::fs::create_dir(&dir).unwrap();
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in *\" slow \"*) echo $$ > '{}'; exec sleep 60;; esac\nexec '{}' \"$@\"\n",
        pid_file.display(),
        real.display()
    );
    let git = dir.join("git");
    crate::program::write_program(&git, script);
    let rest = std::env::var_os("PATH").unwrap();
    let dirs = std::iter::once(dir.clone()).chain(std::env::split_paths(&rest));
    let path = std::env::join_paths(dirs).unwrap();
    let mut hive = repo.env.hive();
    hive.env("PATH", path);
    let daemon = repo.env.daemon_with(&mut hive);
    let mut app = repo.env.app().await;
    follow(&mut app, &root).await;
    let find = |id, symbol: &str| Control::FindReferences {
        id,
        worktree: root.clone(),
        path: "c.md".into(),
        seq: 0,
        at: 0,
        symbol: symbol.into(),
    };
    app.send(0, find(3, "slow")).await;
    let read = || std::fs::read_to_string(&pid_file).unwrap_or_default();
    wait_until(|| read().ends_with('\n'));
    let pid = read().trim().to_owned();
    assert!(!ended(&pid));
    app.send(0, Control::CancelQuery { id: 3 }).await;
    wait_until(|| ended(&pid));
    // The next answer is the next query's: the cancelled one never answers.
    app.send(0, find(4, "xy")).await;
    let answered = next(&mut app, |m| match m {
        Control::References { id, files, .. } => Some((id, files.len())),
        _ => None,
    });
    assert_eq!(answered.await, (4, 1));
    stop(daemon);
}

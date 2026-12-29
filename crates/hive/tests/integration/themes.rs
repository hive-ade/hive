//! The themes folder in the service (30.5c): made at start, its themes sent after the settings,
//! read again when a file changes, "New theme…", "Edit theme" and "Open themes folder".

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use hive_protocol::theme::{ResolvedTheme, Shown, ThemeInfo};
use hive_protocol::{Control, Role, Settings};

use crate::common::{Conn, Env};

/// The theme shown in a `theme` message of a named (dark) theme.
fn shown_dark(message: Control) -> ResolvedTheme {
    match message {
        Control::Theme {
            shown: Shown::Dark,
            dark: Some(dark),
            light: None,
        } => *dark,
        other => panic!("expected a dark theme, got {other:?}"),
    }
}

fn listed(message: Control) -> Vec<(String, u32)> {
    let Control::Themes { themes, problems } = message else {
        panic!("expected themes, got {message:?}")
    };
    assert_eq!(problems, Vec::<String>::new());
    let ids = themes
        .into_iter()
        .map(|ThemeInfo { id, problems, .. }| (id, problems));
    ids.collect()
}

fn ids(list: &[(&str, u32)]) -> Vec<(String, u32)> {
    list.iter().map(|(id, n)| (id.to_string(), *n)).collect()
}

/// Saves `settings`; the reply.
async fn save(app: &mut Conn, settings: Settings) -> Control {
    app.send(0, Control::SetSettings { settings }).await;
    app.control().await.1
}

/// The `editor_target` of a theme request, without its `worktree` (always empty).
async fn target(app: &mut Conn, request: Control) -> (String, Option<String>, Option<String>) {
    app.send(0, request).await;
    match app.control().await.1 {
        Control::EditorTarget {
            worktree,
            path,
            reveal: false,
            windows_path,
            error,
        } if worktree.is_empty() => (path, windows_path, error),
        other => panic!("expected editor_target, got {other:?}"),
    }
}

/// Where the app opens `path`, by its real path (a fake `wslpath` on Linux).
fn opened(path: &Path) -> Option<String> {
    let path = path.canonicalize().unwrap();
    #[cfg(target_os = "linux")]
    return Some(format!("W:{}", path.display()));
    #[cfg(target_os = "macos")]
    return Some(path.display().to_string());
}

fn theme(text: &str) -> String {
    text.replace('\'', "\"")
}

#[tokio::test]
async fn the_themes_follow_their_folder_and_the_settings() {
    let env = Env::new();
    let dir = env.path("data/hive/themes");
    std::fs::create_dir_all(&dir).unwrap();
    let dusk = dir.join("dusk.json");
    let write = |file: &Path, text: &str| std::fs::write(file, theme(text)).unwrap();
    write(
        &dusk,
        "{'name': 'Dusk', 'extends': 'one-dark', 'colors': {'accent': '#112233'}}",
    );
    write(&dir.join("broken.json"), "{'name': ");
    let tools = env.path("tools");
    std::fs::create_dir(&tools).unwrap();
    crate::program::write_program(&tools.join("wslpath"), "#!/bin/sh\necho \"W:$2\"\n");
    let mut daemon = env.daemon_with(
        env.hive()
            .env("PATH", format!("{}:/usr/bin:/bin", tools.display())),
    );
    let mut app = env.connect(Role::App).await;
    // After the settings: the list (a broken file listed with its problem, the rest kept),
    // then the theme the settings show.
    let start = [
        ("one-dark", 0),
        ("one-light", 0),
        ("hive-dark", 0),
        ("hive-light", 0),
        ("broken", 1),
        ("dusk", 0),
    ];
    assert_eq!(listed(app.theme_control().await), ids(&start));
    assert_eq!(shown_dark(app.theme_control().await).id, "hive-dark");

    // A theme that is not there is refused, nothing saved; one that is, shown.
    let mut settings = hive::settings::new_install();
    settings.appearance.theme = "dawn".into();
    let refused = Control::SettingsFailed {
        message: "No theme dawn in ~/.hive/themes".into(),
    };
    assert_eq!(save(&mut app, settings.clone()).await, refused);
    settings.appearance.theme = "dusk".into();
    assert!(matches!(
        save(&mut app, settings.clone()).await,
        Control::Settings { .. }
    ));
    let shown = shown_dark(app.theme_control().await);
    assert_eq!((shown.id.as_str(), shown.fallback), ("dusk", false));
    assert_eq!(shown.vars["--accent"], "#112233");

    // A file edited: exactly one `theme`, and the list unchanged (the next `themes` is the
    // answer to `list_themes`, sent once any second burst would have been read too).
    write(
        &dusk,
        "{'name': 'Dusk', 'extends': 'one-dark', 'colors': {'accent': '#445566'}}",
    );
    assert_eq!(
        shown_dark(app.theme_control().await).vars["--accent"],
        "#445566"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    app.send(0, Control::ListThemes).await;
    assert_eq!(listed(app.theme_control().await), ids(&start));

    // The theme in use deleted: the list without it, and its fallback with the problem; the
    // setting is kept, so saving another one is not refused.
    std::fs::remove_file(&dusk).unwrap();
    let start_gone = [
        ("one-dark", 0),
        ("one-light", 0),
        ("hive-dark", 0),
        ("hive-light", 0),
        ("broken", 1),
    ];
    assert_eq!(listed(app.theme_control().await), ids(&start_gone));
    let fallback = shown_dark(app.theme_control().await);
    assert_eq!((fallback.id.as_str(), fallback.fallback), ("dusk", true));
    assert_eq!(
        fallback.problems,
        ["dusk cannot be used: there is no dusk.json in ~/.hive/themes. Showing One Dark."]
    );
    settings.terminal.font_size = Some(14);
    assert!(matches!(
        save(&mut app, settings.clone()).await,
        Control::Settings { .. }
    ));

    // "New theme…": refused over an existing file or with a bad name, nothing written.
    let create = |id: &str, name: &str| Control::CreateTheme {
        id: id.into(),
        name: name.into(),
        extends: "one-light".into(),
    };
    let (path, at, error) = target(&mut app, create("broken", "Mine")).await;
    assert_eq!((path.as_str(), at), ("themes/broken.json", None));
    assert_eq!(error.as_deref(), Some("broken.json already exists"));
    let (_, at, error) = target(&mut app, create("dawn", "")).await;
    assert_eq!(at, None);
    assert!(error.unwrap().starts_with("A theme's name is"));
    let (_, _, error) = target(&mut app, create("Dawn", "Dawn")).await;
    assert!(error.unwrap().starts_with("A theme's id is"));
    assert!(!dir.join("dawn.json").exists());
    // Written: the list with it, then where to open it.
    app.send(0, create("dawn", "Dawn")).await;
    let made = [
        ("one-dark", 0),
        ("one-light", 0),
        ("hive-dark", 0),
        ("hive-light", 0),
        ("broken", 1),
        ("dawn", 0),
    ];
    assert_eq!(listed(app.theme_control().await), ids(&made));
    let file = dir.join("dawn.json");
    let real = |path: &Path| path.canonicalize().unwrap();
    let Control::EditorTarget {
        path, windows_path, ..
    } = app.control().await.1
    else {
        panic!("expected editor_target")
    };
    assert_eq!(path, "themes/dawn.json");
    let written = std::path::PathBuf::from(windows_path.unwrap().trim_start_matches("W:"));
    assert_eq!(real(&written), real(&file));
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // "Edit theme": a user theme's file only.
    let open = |id: &str| Control::OpenTheme { id: id.into() };
    let (path, at, error) = target(&mut app, open("dawn")).await;
    assert_eq!(
        (path.as_str(), at, error),
        ("themes/dawn.json", opened(&file), None)
    );
    let (_, at, error) = target(&mut app, open("one-dark")).await;
    assert_eq!(at, None);
    assert_eq!(
        error.as_deref(),
        Some("one-dark is a built-in theme: make a new theme that extends it")
    );

    // One the system might run instead of opening it is refused, as a worktree's file is.
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o755)).unwrap();
    let (_, at, error) = target(&mut app, open("dawn")).await;
    assert_eq!(at, None);
    let error = error.unwrap();
    assert!(error.starts_with("dawn.json is executable"), "{error}");

    // "Open themes folder", made again when gone.
    std::fs::remove_dir_all(&dir).unwrap();
    let (path, at, error) = target(&mut app, Control::OpenThemesFolder).await;
    assert_eq!((path.as_str(), at, error), ("themes", opened(&dir), None));
    assert!(dir.is_dir());
    // Never a bundle the system would run or install.
    std::fs::remove_dir(&dir).unwrap();
    std::fs::create_dir(env.path("Hive.app")).unwrap();
    std::os::unix::fs::symlink(env.path("Hive.app"), &dir).unwrap();
    let (_, at, error) = target(&mut app, Control::OpenThemesFolder).await;
    assert_eq!(at, None);
    let error = error.unwrap();
    assert!(error.contains("might run or install the folder"), "{error}");

    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn the_themes_folder_is_made_private_at_start() {
    let env = Env::new();
    let mut daemon = env.daemon();
    let app = env.app().await;
    let dir = env.path("data/hive/themes");
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_themes_folder_that_cannot_be_made_or_watched_leaves_the_built_ins() {
    let env = Env::new();
    std::fs::create_dir_all(env.path("data/hive")).unwrap();
    let dir = env.path("data/hive/themes");
    std::os::unix::fs::symlink(env.path("nowhere"), &dir).unwrap();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    let built_ins = [
        ("one-dark", 0),
        ("one-light", 0),
        ("hive-dark", 0),
        ("hive-light", 0),
    ];
    assert_eq!(listed(app.theme_control().await), ids(&built_ins));
    assert_eq!(shown_dark(app.theme_control().await).id, "hive-dark");
    let (path, at, error) = target(&mut app, Control::OpenThemesFolder).await;
    assert_eq!((path.as_str(), at), ("themes", None));
    assert!(error.is_some());
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_remote_service_has_no_themes() {
    let env = Env::new();
    let dir = env.path("data/hive/themes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("dusk.json"), "{}").unwrap();
    let mut hive = env.hive();
    hive.args(["daemon", "--remote"])
        .stdin(std::process::Stdio::null());
    let mut daemon = crate::common::Daemon(hive.spawn().unwrap());
    crate::common::wait_until(|| std::os::unix::net::UnixStream::connect(env.socket()).is_ok());
    let mut app = env.connect(Role::App).await;
    // No `themes` nor `theme` after the settings; the list asked for is the built-ins'.
    app.send(0, Control::ListThemes).await;
    let built_ins = [
        ("one-dark", 0),
        ("one-light", 0),
        ("hive-dark", 0),
        ("hive-light", 0),
    ];
    assert_eq!(listed(app.theme_control().await), ids(&built_ins));
    // Its theme settings are not checked, and no theme follows them.
    let mut settings = hive::settings::new_install();
    settings.appearance.theme = "dawn".into();
    assert!(matches!(
        save(&mut app, settings).await,
        Control::Settings { .. }
    ));
    let remote = Some("Themes are this Mac's: a remote host has none".to_owned());
    let create = Control::CreateTheme {
        id: "dawn".into(),
        name: "Dawn".into(),
        extends: "one-dark".into(),
    };
    for request in [
        create,
        Control::OpenTheme { id: "dusk".into() },
        Control::OpenThemesFolder,
    ] {
        let (_, at, error) = target(&mut app, request).await;
        assert_eq!((at, error), (None, remote.clone()));
    }
    assert!(!dir.join("dawn.json").exists());
    // Nothing came since but the answers: the next theme message is the list asked for.
    app.send(0, Control::ListThemes).await;
    assert_eq!(listed(app.theme_control().await), ids(&built_ins));
    drop(app);
    assert!(daemon.wait_exit().success());
}

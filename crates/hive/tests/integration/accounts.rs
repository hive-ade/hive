//! Claude accounts (12.2): kept in the settings, given to new terminals, their sessions
//! listed together, and made of the Claude config folders spaces had.

use std::path::Path;

use hive_protocol::{Account, AccountDir, ClaudeLogin, Control, Role, Settings};
use serde_json::json;

use crate::agents::{hook, next_usage};
use crate::common::Conn;
use crate::worktree::Repo;

async fn request(conn: &mut Conn, message: Control) -> Control {
    conn.send(0, message).await;
    conn.control().await.1
}

/// Writes a session `id` of `cwd` into the Claude config folder `claude`, and returns its log.
fn session(claude: &Path, cwd: &str, id: &str) -> std::path::PathBuf {
    let folder: String = cwd
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let dir = claude.join("projects").join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join(format!("{id}.jsonl"));
    let usage = json!({"input_tokens": 7, "output_tokens": 2});
    let lines = [
        json!({"type": "user", "cwd": cwd, "message": {"content": id}}),
        json!({"type": "assistant", "message": {"id": "m", "usage": usage}}),
    ];
    std::fs::write(&log, format!("{}\n{}\n", lines[0], lines[1])).unwrap();
    log
}

#[tokio::test]
async fn terminals_get_their_projects_space_account_and_every_accounts_sessions_are_listed() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let work = repo.env.path("home/.claude-work");
    std::fs::create_dir_all(&work).unwrap();
    session(&repo.env.path("home/.claude"), &root, "a");
    let work_log = session(&work, &root, "b");
    let work = work.display().to_string();
    // A second project, for a second space.
    let other = repo.root.with_file_name("other");
    std::fs::create_dir(&other).unwrap();
    repo.git_in(&other, &["init", "-q", "-b", "main"]);
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let added = request(&mut app, Control::AddProject { path: root.clone() }).await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");

    // The default space's account is the default one: no `CLAUDE_CONFIG_DIR`.
    let echo = "echo \"[$CLAUDE_CONFIG_DIR]\"\r";
    app.open_terminal(1, &repo.root).await;
    app.input(1, echo).await;
    app.output_until(1, "[]").await;

    let mut settings = hive::settings::new_install();
    settings.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: work.clone(),
        hive_folder: false,
    });
    let set = Control::SetSettings {
        settings: settings.clone(),
    };
    let saved = Control::Settings {
        settings: settings.clone(),
        problems: Vec::new(),
    };
    assert_eq!(request(&mut app, set).await, saved);
    // A space's account must be one of the accounts (22.5).
    let space = |account: &str| Control::CreateSpace {
        name: "Work".into(),
        env: hive_protocol::SpaceEnv {
            claude_account: Some(account.into()),
            ..Default::default()
        },
    };
    app.send(0, space("/nope")).await;
    let unknown = Control::SpaceFailed {
        message: "No Claude account has the folder /nope".into(),
    };
    assert_eq!(app.any_control().await, (0, unknown));
    // A space with the other account, made current, with the second project.
    app.send(0, space(&work)).await;
    let made = app.any_control().await.1;
    assert!(matches!(made, Control::Spaces { .. }), "{made:?}");
    let add = Control::AddProject {
        path: other.display().to_string(),
    };
    let added = request(&mut app, add).await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");

    // Two terminals at once, each with its project's space's account, whichever space is
    // current; one opened before keeps its own.
    app.open_terminal(2, &other).await;
    app.input(2, echo).await;
    app.output_until(2, &format!("[{work}]")).await;
    app.open_terminal(6, &repo.root).await;
    app.input(6, echo).await;
    app.output_until(6, "[]").await;
    app.input(1, echo).await;
    app.output_until(1, "[]").await;

    // An account a space uses cannot be removed, naming the space.
    let removed = Control::SetSettings {
        settings: hive::settings::new_install(),
    };
    let refused = Control::SettingsFailed {
        message: "Work is the Claude account of the space Work: choose another one for it first"
            .into(),
    };
    assert_eq!(request(&mut app, removed).await, refused);
    let select = Control::SelectSpace {
        id: "default".into(),
    };
    app.send(0, select).await;
    let selected = app.any_control().await.1;
    assert!(matches!(selected, Control::Spaces { .. }), "{selected:?}");

    // A terminal asked for with an account (to log in, or to resume one of its sessions) gets
    // that one, the default account too; a folder no account has is refused.
    let open = |account: Option<&str>| Control::OpenTerminal {
        cwd: root.clone(),
        cols: 80,
        rows: 24,
        account: Some(AccountDir {
            config_dir: account.map(Into::into),
        }),
    };
    // Each opened with its account's name (21.7).
    let named = |worktree: &str, account: &str| Control::TerminalOpened {
        worktree: Some(worktree.into()),
        account: account.into(),
    };
    app.send(3, open(None)).await;
    assert_eq!(app.control().await, (3, named(&root, "Default")));
    app.input(3, echo).await;
    app.output_until(3, "[]").await;
    app.send(5, open(Some(&work))).await;
    assert_eq!(app.control().await, (5, named(&root, "Work")));
    app.send(4, open(Some("/nope"))).await;
    let refused = Control::Error {
        message: "No Claude account has the folder /nope".into(),
    };
    assert_eq!(app.control().await, (4, refused));

    // The sessions of every account, whichever is current, each with its account's folder.
    let Control::Sessions { sessions, .. } = request(&mut app, Control::ListSessions).await else {
        panic!("expected sessions")
    };
    let mut listed: Vec<_> = (sessions.iter())
        .map(|s| (s.id.as_str(), s.config_dir.as_deref()))
        .collect();
    listed.sort_unstable();
    assert_eq!(listed, [("a", None), ("b", Some(work.as_str()))]);
    // Each with the line resuming it from any shell of this system, as its account.
    let mut lines: Vec<_> = (sessions.iter())
        .map(|s| s.resume_command.clone().unwrap())
        .collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            format!("cd '{root}' && CLAUDE_CONFIG_DIR='{work}' claude --resume b"),
            format!("cd '{root}' && claude --resume a"),
        ]
    );

    // An agent's transcript in any account's folder is read, whatever its terminal's account.
    let start = json!({"session_id": "b", "cwd": root, "transcript_path": work_log});
    let seen = hook(&repo, &mut app, "1", "SessionStart", start).await;
    let usage = Control::AgentUsage {
        id: "b".into(),
        context_tokens: 7,
        context_limit: 200_000,
        output_tokens: 2,
        model: None,
        effort: None,
    };
    assert_eq!(next_usage(&mut app, seen).await, usage);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn the_spaces_claude_folders_become_accounts_once() {
    let repo = Repo::new();
    let work = repo.env.path("home/.claude-work").display().to_string();
    let file = repo.env.path("data/hive/spaces.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // And a space's gh config folder (24.13) joins the settings', its account keeping it.
    let gh = repo.env.path("home/.config/gh-work").display().to_string();
    let account = json!({"host": "github.com", "login": "me"});
    let env = json!({"claude_config_dir": work, "git_name": "Me", "gh_config_dir": gh, "gh_account": account});
    let spaces = json!({"current": "default", "spaces": [
        {"id": "default", "name": "Default", "env": {"claude_config_dir": null}},
        {"id": "space-1", "name": "Work", "env": env},
        {"id": "space-2", "name": "Work too", "env": {"claude_config_dir": work}},
    ]});
    std::fs::write(&file, spaces.to_string()).unwrap();
    // Hive ran here (its spaces file is there): no settings file is the defaults (33.20).
    let mut expected = Settings::default();
    expected.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: work.clone(),
        hive_folder: false,
    });
    expected.gh.config_dirs.push(gh.clone());
    // Twice: the second start finds them made already.
    for _ in 0..2 {
        let mut daemon = repo.env.daemon();
        let mut app = repo.env.handshake(Role::App).await;
        let settings = Control::Settings {
            settings: expected.clone(),
            problems: Vec::new(),
        };
        assert_eq!(app.control().await, (0, settings));
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("claude_config_dir"), "{saved}");
        assert!(!saved.contains("gh_config_dir"), "{saved}");
        assert!(saved.contains("\"git_name\": \"Me\""), "{saved}");
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved["spaces"][1]["env"]["gh_account"]["config_dir"], gh);
        // A gh folder a space's account is in cannot be removed, naming the space.
        let mut removed = expected.clone();
        removed.gh.config_dirs.clear();
        let message = format!(
            "The GitHub account of the space Work is in {gh}: choose another one for it first"
        );
        let set = Control::SetSettings { settings: removed };
        assert_eq!(
            request(&mut app, set).await,
            Control::SettingsFailed { message }
        );
        drop(app);
        assert!(daemon.wait_exit().success());
    }
}

#[tokio::test]
async fn the_account_selected_before_spaces_had_one_becomes_every_spaces() {
    let repo = Repo::new();
    let work = repo.env.path("home/.claude-work").display().to_string();
    let spaces_file = repo.env.path("data/hive/spaces.json");
    let settings_file = repo.env.path("data/hive/settings.json");
    for file in [&spaces_file, &settings_file] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    }
    // As 21.10 wrote them: no account in the spaces, the selected one in the settings.
    let spaces = json!({"current": "default", "spaces": [
        {"id": "default", "name": "Default", "env": {"git_name": "Me"}},
        {"id": "space-1", "name": "Work", "env": {}},
    ]});
    std::fs::write(&spaces_file, spaces.to_string()).unwrap();
    let account = json!({"name": "Work", "config_dir": work});
    let settings = json!({"claude": {"accounts": [account], "account": work}});
    std::fs::write(&settings_file, settings.to_string()).unwrap();
    let mut expected = Settings::default();
    expected.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: work.clone(),
        hive_folder: false,
    });
    // Twice: the second start finds it done.
    for _ in 0..2 {
        let mut daemon = repo.env.daemon();
        let mut app = repo.env.handshake(Role::App).await;
        let settings = Control::Settings {
            settings: expected.clone(),
            problems: Vec::new(),
        };
        assert_eq!(app.control().await, (0, settings));
        app.send(0, Control::ListProjects).await;
        let Control::Spaces { spaces, .. } = app.any_control().await.1 else {
            panic!("expected spaces")
        };
        let accounts: Vec<_> = spaces.iter().map(|s| &s.env.claude_account).collect();
        assert_eq!(accounts, [&Some(work.clone()), &Some(work.clone())]);
        assert_eq!(spaces[0].env.git_name.as_deref(), Some("Me"));
        let saved = std::fs::read_to_string(&settings_file).unwrap();
        assert!(!saved.contains("\"account\""), "{saved}");
        drop(app);
        assert!(daemon.wait_exit().success());
    }
}

#[tokio::test]
async fn every_claude_in_a_terminal_gets_the_shared_plugin_which_settings_list_and_open() {
    let env = crate::common::Env::new();
    // A `wslpath`, and a `claude` that prints its arguments (never the real one), of the
    // test's own.
    let tools = env.path("tools");
    let fake = env.path("fake");
    for dir in [&tools, &fake] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let args = "#!/bin/sh\nprintf '<%s>' \"$@\"; echo '<end>'\n";
    for (file, script) in [
        (tools.join("wslpath"), "#!/bin/sh\necho \"W:$2\"\n"),
        (fake.join("claude"), args),
    ] {
        crate::program::write_program(&file, script);
    }
    // First on the service's own `PATH`, which still finds the terminals' shell.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(tools.clone()).chain(std::env::split_paths(&path)));
    let child = env
        .hive()
        .env("PATH", path.unwrap())
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut daemon = crate::common::Daemon(child);
    crate::common::wait_until(|| std::os::unix::net::UnixStream::connect(env.socket()).is_ok());
    let mut app = env.connect(Role::App).await;
    // Made at the service's start, as a plugin.
    let shared = env.path("data/hive/shared");
    let manifest = std::fs::read_to_string(shared.join(".claude-plugin/plugin.json")).unwrap();
    assert!(manifest.contains("\"name\": \"hive-shared\""), "{manifest}");

    // The wrapper of a terminal, with only the fake `claude` to find.
    let settings = env.path("data/hive/hive-hooks.json");
    let wrapper = env.path("data/hive/bin/claude");
    let run = format!(
        "env PATH='{}' '{}' one\r",
        fake.display(),
        wrapper.display()
    );
    app.open_terminal(1, &env.path("home")).await;
    app.input(1, &run).await;
    let with = format!(
        "<--settings><{}><--plugin-dir><{}><one><end>",
        settings.display(),
        shared.display()
    );
    app.output_until(1, &with).await;

    // Listed by the settings, by name.
    std::fs::create_dir_all(shared.join("skills/review")).unwrap();
    std::fs::write(shared.join("skills/review/SKILL.md"), "x").unwrap();
    std::fs::write(shared.join("agents/tester.md"), "x").unwrap();
    std::fs::write(shared.join(".mcp.json"), r#"{"mcpServers": {"db": {}}}"#).unwrap();
    let listed = Control::Shared {
        folder: shared.display().to_string(),
        plugin: "hive-shared".into(),
        skills: vec!["review".into()],
        agents: vec!["tester".into()],
        commands: vec![],
        mcp_servers: vec!["db".into()],
        error: None,
        instructions: vec![],
    };
    assert_eq!(request(&mut app, Control::GetShared).await, listed);

    // Without the folder, the hooks settings only.
    std::fs::remove_dir_all(&shared).unwrap();
    app.input(1, &run).await;
    let without = format!("<--settings><{}><one><end>", settings.display());
    app.output_until(1, &without).await;

    // Opening it makes it again.
    #[cfg(target_os = "linux")]
    let windows_path = format!("W:{}", shared.display());
    #[cfg(target_os = "macos")]
    let windows_path = shared.display().to_string();
    let target = Control::EditorTarget {
        worktree: String::new(),
        path: "shared".into(),
        reveal: false,
        windows_path: Some(windows_path),
        error: None,
    };
    assert_eq!(request(&mut app, Control::OpenShared).await, target);
    assert!(shared.join(".claude-plugin/plugin.json").is_file());
    // One that cannot be made: why.
    std::fs::remove_dir_all(&shared).unwrap();
    std::fs::write(&shared, "").unwrap();
    let Control::EditorTarget {
        windows_path,
        error,
        ..
    } = request(&mut app, Control::OpenShared).await
    else {
        panic!("expected editor_target")
    };
    assert_eq!(windows_path, None);
    assert!(error.is_some());
    drop(app);
    assert!(daemon.wait_exit().success());
}

// Unix: a link at an account's `CLAUDE.md`.
#[cfg(unix)]
#[tokio::test]
async fn every_account_imports_the_users_instructions_and_the_button_adds_them() {
    use hive_protocol::{AccountInstructions, InstructionsState};
    let env = crate::common::Env::new();
    // Before the start: an account with no `CLAUDE.md`, one with its own, one whose
    // `CLAUDE.md` is a link, and one that is `~/.claude` itself.
    let home = env.path("home");
    let names = ["plain", "own", "linked"];
    let [plain, own, linked] = names.map(|name| home.join(format!(".claude-{name}")));
    let global = home.join(".claude");
    for dir in [&plain, &own, &linked, &global] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(own.join("CLAUDE.md"), "# Mine\n").unwrap();
    let target = home.join("target.md");
    std::fs::write(&target, "theirs\n").unwrap();
    std::os::unix::fs::symlink(&target, linked.join("CLAUDE.md")).unwrap();
    let dirs = [&plain, &own, &linked, &global].map(|dir| dir.display().to_string());
    let accounts: Vec<_> = (dirs.iter().zip(["Plain", "Own", "Linked", "Home"]))
        .map(|(dir, name)| json!({"name": name, "config_dir": dir}))
        .collect();
    let settings_file = env.path("data/hive/settings.json");
    std::fs::create_dir_all(settings_file.parent().unwrap()).unwrap();
    let settings = json!({"claude": {"accounts": accounts}});
    std::fs::write(&settings_file, settings.to_string()).unwrap();
    let mut daemon = env.daemon();
    let mut app = env.handshake(Role::App).await;
    let Control::Settings { settings, .. } = app.control().await.1 else {
        panic!("no settings");
    };
    assert_eq!(settings.claude.accounts.len(), 4);
    // Made at the start where there was none, and only there.
    let read = |dir: &Path| std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap();
    assert_eq!(read(&plain), "@~/.claude/CLAUDE.md\n");
    assert_eq!(read(&own), "# Mine\n");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "theirs\n");
    assert!(!global.join("CLAUDE.md").exists());
    let state = |dir: &str, state, error: Option<String>| AccountInstructions {
        config_dir: dir.to_owned(),
        state,
        error,
    };
    let instructions = |answer: Control| match answer {
        Control::Shared {
            instructions,
            error,
            ..
        } => (instructions, error),
        other => panic!("not shared: {other:?}"),
    };
    let (listed, _) = instructions(request(&mut app, Control::GetShared).await);
    assert_eq!(
        listed,
        [
            state(&dirs[0], InstructionsState::Imported, None),
            state(&dirs[1], InstructionsState::Without, None),
            state(&dirs[2], InstructionsState::Link, None),
        ]
    );
    // The button: the line at the top of its own; a link refused, on its row.
    let import = |dir: &str| Control::ImportInstructions {
        config_dir: dir.to_owned(),
    };
    let (listed, error) = instructions(request(&mut app, import(&dirs[1])).await);
    assert_eq!(read(&own), "@~/.claude/CLAUDE.md\n# Mine\n");
    assert_eq!(
        listed[1],
        state(&dirs[1], InstructionsState::Imported, None)
    );
    assert_eq!(error, None);
    let (listed, _) = instructions(request(&mut app, import(&dirs[2])).await);
    let why = format!(
        "{}/CLAUDE.md is a link: add @~/.claude/CLAUDE.md to the file it leads to",
        dirs[2]
    );
    assert_eq!(
        listed[2],
        state(&dirs[2], InstructionsState::Link, Some(why))
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "theirs\n");
    // A folder no account has: refused on that row, the shared folder's error left alone.
    let stranger = home.join(".claude-stranger");
    std::fs::create_dir(&stranger).unwrap();
    let stranger = stranger.display().to_string();
    let (listed, error) = instructions(request(&mut app, import(&stranger)).await);
    let why = format!("No Claude account has the folder {stranger}");
    let refused = state(&stranger, InstructionsState::Unreadable, Some(why));
    assert_eq!(listed.last(), Some(&refused));
    assert_eq!(listed.len(), 4);
    assert_eq!(error, None);
    assert!(!Path::new(&stranger).join("CLAUDE.md").exists());
    // A folder Hive makes gets it too.
    let create = Control::CreateAccount {
        name: "Work".into(),
    };
    request(&mut app, create).await;
    assert_eq!(
        read(&env.path("data/hive/accounts/work")),
        "@~/.claude/CLAUDE.md\n"
    );
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn each_account_says_whether_it_logged_in() {
    let repo = Repo::new();
    let home = repo.env.path("home");
    let work = repo.env.path("home/.claude-work");
    std::fs::create_dir_all(&work).unwrap();
    // The default account's file is beside `~/.claude`, a named account's in its folder.
    std::fs::write(home.join(".claude.json"), r#"{"oauthAccount":{"a":1}}"#).unwrap();
    std::fs::write(work.join(".claude.json"), r#"{"numStartups":1}"#).unwrap();
    let work = work.display().to_string();
    // Only the test's own programs on its `PATH`: no `claude` yet (27.11).
    let tools = repo.env.path("tools");
    std::fs::create_dir_all(&tools).unwrap();
    let mut daemon = repo.env.daemon_on_path(&tools);
    let mut app = repo.env.connect(Role::App).await;
    let mut settings = hive::settings::new_install();
    settings.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: work.clone(),
        hive_folder: false,
    });
    let set = Control::SetSettings {
        settings: settings.clone(),
    };
    assert_eq!(
        request(&mut app, set).await,
        Control::Settings {
            settings,
            problems: Vec::new()
        }
    );
    let login = |config_dir: Option<&str>, name: &str, logged_in| ClaudeLogin {
        config_dir: config_dir.map(String::from),
        name: name.into(),
        logged_in,
    };
    let logins = vec![
        login(None, "Default", true),
        login(Some(&work), "Work", false),
    ];
    let answer = request(&mut app, Control::ListClaudeLogins).await;
    let claude = false;
    assert_eq!(answer, Control::ClaudeLogins { logins, claude });
    // Its `/login` finished: asked again, it is logged in. A `claude` installed meanwhile
    // (an empty file, never run) is found.
    let done = r#"{"numStartups":1,"oauthAccount":{}}"#;
    std::fs::write(Path::new(&work).join(".claude.json"), done).unwrap();
    let claude = tools.join("claude");
    crate::program::write_program(&claude, "");
    let logins = vec![
        login(None, "Default", true),
        login(Some(&work), "Work", true),
    ];
    let answer = request(&mut app, Control::ListClaudeLogins).await;
    let claude = true;
    assert_eq!(answer, Control::ClaudeLogins { logins, claude });
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_session_moves_into_another_accounts_folder() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let work = repo.env.path("home/.claude-work");
    std::fs::create_dir_all(&work).unwrap();
    let log = session(&repo.env.path("home/.claude"), &root, "a");
    let work = work.display().to_string();
    let mut daemon = repo.env.daemon();
    let mut app = repo.env.connect(Role::App).await;
    let added = request(&mut app, Control::AddProject { path: root.clone() }).await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
    let mut settings = hive::settings::new_install();
    settings.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: work.clone(),
        hive_folder: false,
    });
    let set = Control::SetSettings {
        settings: settings.clone(),
    };
    assert_eq!(
        request(&mut app, set).await,
        Control::Settings {
            settings,
            problems: Vec::new()
        }
    );
    let mut ask = async |id: &str, config_dir: Option<&str>| {
        let config_dir = config_dir.map(Into::into);
        let id = id.into();
        app.send(0, Control::MoveSession { id, config_dir }).await;
        loop {
            if let answer @ (Control::SessionMoved { .. } | Control::MoveSessionFailed { .. }) =
                app.control().await.1
            {
                return answer;
            }
        }
    };
    // Only into an account's folder.
    assert_eq!(
        ask("a", Some("/nope")).await,
        Control::MoveSessionFailed {
            id: "a".into(),
            message: "/nope is not a Claude account".into(),
        }
    );
    assert!(log.exists());
    assert_eq!(
        ask("a", Some(&work)).await,
        Control::SessionMoved {
            id: "a".into(),
            config_dir: Some(work.clone()),
        }
    );
    let moved = Path::new(&work)
        .join("projects")
        .join(log.parent().unwrap().file_name().unwrap())
        .join("a.jsonl");
    assert!(moved.exists() && !log.exists());
    let Control::MoveSessionFailed { message, .. } = ask("b", None).await else {
        panic!("expected a refusal")
    };
    assert_eq!(message, "no session b");
    // Listed once, in the account it now lives in.
    app.send(0, Control::ListSessions).await;
    let sessions = loop {
        if let (0, Control::Sessions { sessions, .. }) = app.control().await {
            break sessions;
        }
    };
    let listed: Vec<_> = (sessions.iter())
        .map(|s| (s.id.as_str(), s.config_dir.as_deref()))
        .collect();
    assert_eq!(listed, [("a", Some(work.as_str()))]);
    drop(app);
    assert!(daemon.wait_exit().success());
}

// Unix: the folders' mode.
#[cfg(unix)]
#[tokio::test]
async fn hive_makes_a_new_accounts_private_folder_and_deletes_only_its_own() {
    use std::os::unix::fs::PermissionsExt;
    let env = crate::common::Env::new();
    let mut daemon = env.daemon();
    // Hive's folder, named by `HIVE_HOME`, and its `accounts/` are private from the start.
    let mode = |dir: &Path| std::fs::metadata(dir).unwrap().permissions().mode() & 0o777;
    let accounts = env.path("data/hive/accounts");
    assert_eq!(mode(&env.path("data/hive")), 0o700);
    assert_eq!(mode(&accounts), 0o700);
    let mut app = env.connect(Role::App).await;
    let create = |name: &str| Control::CreateAccount { name: name.into() };
    let Control::Settings { settings, .. } = request(&mut app, create("Work")).await else {
        panic!("not created");
    };
    let work = accounts.join("work");
    let made = Account {
        name: "Work".into(),
        config_dir: work.display().to_string(),
        hive_folder: true,
    };
    assert_eq!(settings.claude.accounts, std::slice::from_ref(&made));
    assert_eq!(mode(&work), 0o700);
    let failed = request(&mut app, create("..")).await;
    let message = "\"..\" cannot name a folder: give the account a letter or a digit".into();
    assert_eq!(failed, Control::SettingsFailed { message });
    // Removed with its folder; a folder Hive did not make is refused.
    let remove = |config_dir: &str, delete_folder| Control::RemoveAccount {
        config_dir: config_dir.into(),
        delete_folder,
    };
    let home = env.path("home").display().to_string();
    let message = format!("Hive did not make {home}: it is never deleted");
    let refused = request(&mut app, remove(&home, true)).await;
    assert_eq!(refused, Control::SettingsFailed { message });
    let Control::Settings { settings, .. } =
        request(&mut app, remove(&made.config_dir, true)).await
    else {
        panic!("not removed");
    };
    assert!(settings.claude.accounts.is_empty());
    assert!(!work.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn typing_goes_on_while_a_large_accounts_folder_is_deleted() {
    let env = crate::common::Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    app.open_terminal(1, &env.path("home")).await;
    app.input(1, "echo ok-(math 1 + 1)\r").await;
    app.output_until(1, "ok-2").await;
    let create = Control::CreateAccount {
        name: "Work".into(),
    };
    let Control::Settings { settings, .. } = request(&mut app, create).await else {
        panic!("not created");
    };
    let work = env.path("data/hive/accounts/work");
    fill(&work, SLOW);
    let remove = Control::RemoveAccount {
        config_dir: settings.claude.accounts[0].config_dir.clone(),
        delete_folder: true,
    };
    app.send(0, remove).await;
    let settings = |message: &Control| matches!(message, Control::Settings { .. });
    let typed = ("echo ok-(math 2 + 2)\r", "ok-4");
    app.typed_before(1, typed, settings).await;
    // The answer still comes, once the folder is gone.
    let (_, answer) = app.control().await;
    let Control::Settings { settings, .. } = answer else {
        panic!("not removed: {answer:?}");
    };
    assert!(settings.claude.accounts.is_empty());
    assert!(!work.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// Folders of 200 sessions that take a while to delete: 30 000 files (about 0.6 s on the Mac
/// host, several seconds on a loaded CI runner).
const SLOW: usize = 150;

/// Folders of 200 sessions still being deleted as a service told to end gets to its wait for
/// them (about 70 ms of it left on the Mac host), yet deleted well within that wait, at most
/// `DELETE_WAIT` (5 s), even on a loaded CI runner: 3 000 files. `SLOW`'s 30 000 took longer
/// than the wait there, so the service ended first, as it should (32.8n2).
const QUICK: usize = 15;

/// Puts `dirs` folders of 200 sessions in the account folder `work`, so deleting it takes a
/// while.
fn fill(work: &Path, dirs: usize) {
    for dir in 0..dirs {
        let dir = work.join(format!("projects/{dir}"));
        std::fs::create_dir_all(&dir).unwrap();
        for file in 0..200 {
            std::fs::write(dir.join(format!("{file}.jsonl")), "").unwrap();
        }
    }
}

/// The names in Hive's accounts folder `accounts`, sorted.
fn names(accounts: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(accounts).unwrap();
    let mut names: Vec<_> = entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Waits until the folder of the account `work`, being removed, is set aside to be deleted.
async fn set_aside(accounts: &Path) {
    for _ in 0..1000 {
        if let [name] = &names(accounts)[..]
            && name.starts_with(".work.deleting-")
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("not set aside: {:?}", names(accounts));
}

/// A new account `Work` with `dirs` folders of sessions ([`fill`]), being removed (its folder set
/// aside, the delete under way); the account's folder.
async fn removing_work(app: &mut Conn, accounts: &Path, dirs: usize) -> String {
    let create = Control::CreateAccount {
        name: "Work".into(),
    };
    let Control::Settings { settings, .. } = request(app, create).await else {
        panic!("not created");
    };
    fill(&accounts.join("work"), dirs);
    let config_dir = settings.claude.accounts[0].config_dir.clone();
    let remove = Control::RemoveAccount {
        config_dir: config_dir.clone(),
        delete_folder: true,
    };
    app.send(0, remove).await;
    set_aside(accounts).await;
    config_dir
}

#[tokio::test]
async fn a_save_still_listing_an_account_whose_folder_is_being_deleted_is_refused() {
    let env = crate::common::Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    let Control::Settings { settings, .. } = request(&mut app, Control::GetSettings).await else {
        panic!("no settings");
    };
    let accounts = env.path("data/hive/accounts");
    let work = removing_work(&mut app, &accounts, SLOW).await;
    // A save made before the removal answered (another app's, or after a `settings` it did not
    // ask for), still listing the account: refused, while its folder is being deleted.
    let mut listing = settings;
    listing.claude.accounts = vec![Account {
        name: "Work".into(),
        config_dir: work.clone(),
        hive_folder: true,
    }];
    let save = Control::SetSettings { settings: listing };
    app.send(0, save).await;
    let (_, refused) = app.control().await;
    let message =
        format!("{work} is being deleted: its account was removed, and it cannot be added again");
    assert_eq!(refused, Control::SettingsFailed { message });
    // The removal's answer, once the folder is gone: removed, and it stays so.
    let (_, answer) = app.control().await;
    let Control::Settings { settings, .. } = answer else {
        panic!("not removed: {answer:?}");
    };
    assert!(settings.claude.accounts.is_empty());
    assert!(names(&accounts).is_empty());
    let Control::Settings { settings, .. } = request(&mut app, Control::GetSettings).await else {
        panic!("no settings");
    };
    assert!(settings.claude.accounts.is_empty());
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn quitting_while_an_accounts_folder_is_deleted_ends_once_it_is_gone() {
    let env = crate::common::Env::new();
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    let accounts = env.path("data/hive/accounts");
    removing_work(&mut app, &accounts, QUICK).await;
    // The owner quits Hive meanwhile: the service waits for the delete before it ends.
    app.send(0, Control::Bye { end: true }).await;
    assert!(daemon.wait_exit().success());
    assert!(names(&accounts).is_empty(), "{:?}", names(&accounts));
    drop(app);
    // A new account of its name is made by the next service.
    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    let create = Control::CreateAccount {
        name: "Work".into(),
    };
    let made = request(&mut app, create).await;
    assert!(matches!(made, Control::Settings { .. }), "{made:?}");
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// A stand-in for every shell the service starts (fish on Linux, `$SHELL` on macOS): it writes
/// its `CLAUDE_CONFIG_DIR`, then whatever is typed into it, to a file of its own in `typed/`, and
/// runs nothing, so the resume line Hive types never runs a `claude` (32.8q). Returns the
/// service, started with it.
fn typing_shell(env: &crate::common::Env) -> crate::common::Daemon {
    let (fake, typed) = (env.path("fake-shell"), env.path("typed"));
    for dir in [&fake, &typed] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let script = format!(
        "#!/bin/sh\nlog='{}'/$$\nprintf '[%s]\\n' \"$CLAUDE_CONFIG_DIR\" > \"$log\"\nexec cat >> \"$log\"\n",
        typed.display()
    );
    let shell = fake.join("fish");
    crate::program::write_program(&shell, script);
    let path = std::env::var_os("PATH").unwrap();
    let dirs = std::iter::once(fake).chain(std::env::split_paths(&path));
    let path = std::env::join_paths(dirs).unwrap();
    env.daemon_with(env.hive().env("PATH", path).env("SHELL", &shell))
}

/// Waits until a shell [`typing_shell`] started got `config_dir` (empty: none) and `line`.
fn typed(env: &crate::common::Env, config_dir: &str, line: &str) {
    let expected = format!("[{config_dir}]\n{line}\n");
    crate::common::wait_until(|| {
        let shells = std::fs::read_dir(env.path("typed")).unwrap();
        (shells.flatten()).any(|f| std::fs::read_to_string(f.path()).unwrap() == expected)
    });
}

/// Resumes session `id` (forked when `fork`, as the `account` asked when given) on `channel`,
/// and returns the answer there.
async fn resume(
    app: &mut Conn,
    channel: u32,
    (id, fork): (&str, bool),
    account: Option<Option<&str>>,
) -> Control {
    let account = account.map(|dir| AccountDir {
        config_dir: dir.map(Into::into),
    });
    let (id, cols, rows) = (id.into(), 80, 24);
    let request = Control::ResumeSession {
        typed: false,
        id,
        fork,
        account,
        cols,
        rows,
    };
    app.send(channel, request).await;
    loop {
        let (at, answer) = app.control().await;
        let answered = matches!(
            answer,
            Control::TerminalOpened { .. } | Control::ResumeSessionFailed { .. }
        );
        if answered && at == channel {
            return answer;
        }
    }
}

/// Settings with the account `Work` (its folder `work`), sessions shared or not, saved; and
/// the space's account made that one.
async fn work_account(app: &mut Conn, work: &str, share_sessions: bool) {
    let mut settings = hive::settings::new_install();
    settings.claude.accounts.push(Account {
        name: "Work".into(),
        config_dir: work.into(),
        hive_folder: false,
    });
    settings.claude.share_sessions = share_sessions;
    let set = Control::SetSettings { settings };
    let saved = request(app, set).await;
    assert!(matches!(saved, Control::Settings { .. }), "{saved:?}");
    let select = Control::UpdateSpace {
        id: "default".into(),
        name: "Default".into(),
        env: hive_protocol::SpaceEnv {
            claude_account: Some(work.into()),
            ..Default::default()
        },
    };
    app.send(0, select).await;
    let selected = app.any_control().await.1;
    assert!(matches!(selected, Control::Spaces { .. }), "{selected:?}");
}

/// 21.10's and D22.5's resume, moved from `src/sessions.test.ts` (32.8q): the service picks the
/// account, moves the log there first, opens the terminal in the session's folder as that
/// account, and types `claude --resume <id>` into it: never a folder name.
#[tokio::test]
async fn a_session_resumes_through_the_service_as_the_account_it_picks() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let home = repo.env.path("home/.claude");
    let work = repo.env.path("home/.claude-work");
    std::fs::create_dir_all(&work).unwrap();
    let log = session(&home, &root, "a");
    let moved = (work.join("projects"))
        .join(log.parent().unwrap().file_name().unwrap())
        .join("a.jsonl");
    // `b`'s newest log is the default account's; the work account has an older one.
    session(&work, &root, "b");
    let b = session(&home, &root, "b");
    let newer = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let file = std::fs::File::options().write(true).open(&b).unwrap();
    file.set_modified(newer).unwrap();
    let work = work.display().to_string();
    // A folder whose name a shell would read as a command (the security review's Medium).
    let odd = repo.root.join("a'; touch pwned; '");
    std::fs::create_dir(&odd).unwrap();
    session(&home, &odd.display().to_string(), "q");
    let mut daemon = typing_shell(&repo.env);
    let mut app = repo.env.connect(Role::App).await;
    let added = request(&mut app, Control::AddProject { path: root.clone() }).await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
    // The space's account is the work one.
    work_account(&mut app, &work, false).await;
    let opened = |account: &str| Control::TerminalOpened {
        worktree: Some(root.clone()),
        account: account.into(),
    };

    // Sessions not shared: as the account it ran as, nothing moved.
    let own = resume(&mut app, 1, ("a", false), None).await;
    assert_eq!(own, opened("Default"));
    typed(&repo.env, "", "claude --resume a");
    assert!(log.exists());
    // In a folder whose name a shell would run: only the command is typed, the terminal opening
    // in it.
    assert_eq!(
        resume(&mut app, 5, ("q", false), None).await,
        opened("Default")
    );
    typed(&repo.env, "", "claude --resume q");
    // Only typed (38.13): the shell gets the line once the user presses Enter.
    let ask = Control::ResumeSession {
        typed: true,
        id: "b".into(),
        fork: true,
        account: None,
        cols: 80,
        rows: 24,
    };
    app.send(9, ask).await;
    app.output_until(9, "claude --resume b --fork-session")
        .await;
    // One line with what the user typed after it: nothing had ended it.
    app.input(9, "x\r").await;
    typed(&repo.env, "", "claude --resume b --fork-sessionx");
    let shells = std::fs::read_dir(repo.env.path("typed")).unwrap();
    let texts = shells.map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap());
    let lines: Vec<String> = texts
        .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
        .filter(|line| line.contains("--resume b"))
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].ends_with("--fork-sessionx"), "{lines:?}");
    // Only a session id is ever typed; and only a session with a log is resumed.
    let refused = |id: &str, message: &str| Control::ResumeSessionFailed {
        id: id.into(),
        message: message.into(),
    };
    let bad = refused("-x", "Cannot resume: not a session id");
    assert_eq!(resume(&mut app, 6, ("-x", false), None).await, bad);
    let missing = "Cannot resume the session: no session nope";
    let unknown = refused("nope", missing);
    assert_eq!(resume(&mut app, 7, ("nope", false), None).await, unknown);
    // Only into an account's folder.
    let no_account = "Cannot resume the session: No Claude account has the folder /nope";
    let asked = resume(&mut app, 8, ("a", false), Some(Some("/nope"))).await;
    assert_eq!(asked, refused("a", no_account));
    assert!(log.exists());
    // A terminal that cannot open (its channel taken) is the resume's refusal.
    let taken = Control::ResumeSessionFailed {
        id: "a".into(),
        message: format!("Cannot open a terminal in {root}: terminal 1 is already open"),
    };
    assert_eq!(resume(&mut app, 1, ("a", false), None).await, taken);
    // Shared: as its project's space's account, its log moved there first.
    work_account(&mut app, &work, true).await;
    let shared = resume(&mut app, 2, ("a", false), None).await;
    assert_eq!(shared, opened("Work"));
    typed(&repo.env, &work, "claude --resume a");
    assert!(moved.exists() && !log.exists());
    // "Continue in" names the account, whatever the setting (the default one too); a fork
    // starts a new session.
    let named = resume(&mut app, 3, ("a", true), Some(None)).await;
    assert_eq!(named, opened("Default"));
    typed(&repo.env, "", "claude --resume a --fork-session");
    assert!(log.exists() && !moved.exists());
    // A refused move opens nothing and says why.
    let refused = Control::ResumeSessionFailed {
        id: "b".into(),
        message: "Cannot move the session: the account already has a log of session b".into(),
    };
    assert_eq!(resume(&mut app, 4, ("b", false), None).await, refused);
    assert!(b.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

/// 26.18's review, moved from `src/sessions.test.ts` (32.8q): a remote app's session goes on as
/// its own account, its log never moved to its space's.
#[tokio::test]
async fn a_remote_apps_session_resumes_as_its_own_account() {
    let repo = Repo::new();
    let root = repo.root.display().to_string();
    let work = repo.env.path("home/.claude-work");
    std::fs::create_dir_all(&work).unwrap();
    let log = session(&repo.env.path("home/.claude"), &root, "a");
    let mut daemon = typing_shell(&repo.env);
    // A remote link's app: it keeps its terminals while it is gone (26.15).
    let mut app = crate::keep::app(&repo.env, Some(60), Some("r")).await;
    let added = request(&mut app, Control::AddProject { path: root.clone() }).await;
    assert!(matches!(added, Control::ProjectAdded { .. }), "{added:?}");
    work_account(&mut app, &work.display().to_string(), true).await;
    let opened = Control::TerminalOpened {
        worktree: Some(root.clone()),
        account: "Default".into(),
    };
    assert_eq!(resume(&mut app, 1, ("a", false), None).await, opened);
    typed(&repo.env, "", "claude --resume a");
    assert!(log.exists());
    app.send(0, Control::Bye { end: true }).await;
    assert!(daemon.wait_exit().success());
}

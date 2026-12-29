use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use hive_protocol::{
    COMPLETION_ITEMS, CodeRange, CodeServerSetting, CompletionItem, HOVER_LIMIT, ProjectSettings,
};

use super::references::{Kind, Located, Location};

use super::*;

mod limited;
mod line;

/// The fake language server (`tests/fixtures/fake_lsp.c`), built once with `cc`.
pub(super) fn fake_server() -> PathBuf {
    static BUILT: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    let (_, path) = BUILT.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fake-lsp");
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fake_lsp.c");
        let cc = std::process::Command::new("cc")
            .arg("-o")
            .arg(&path)
            .arg(source)
            .status();
        assert!(cc.unwrap().success());
        (dir, path)
    });
    path.clone()
}

/// A temporary folder by its real path (macOS's own is behind a link), as Hive names worktrees.
pub(super) fn real_dir() -> tempfile::TempDir {
    let temp = crate::paths::canonical(&std::env::temp_dir()).unwrap();
    tempfile::tempdir_in(temp).unwrap()
}

/// Every message the fake server logged, in order.
pub(super) fn log_lines(log: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Waits (at most 10 s) until `done`.
pub(super) async fn wait_for(mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "never done");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

impl Manager {
    /// The process groups of the servers running.
    pub(crate) fn pids(&self) -> Vec<u32> {
        let state = self.state();
        let running = state.servers.values().filter_map(|s| s.running.as_ref());
        running.map(|running| running.pid).collect()
    }
}

/// A clock the test moves.
#[derive(Clone)]
pub(super) struct FakeClock(Arc<Mutex<Instant>>);

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        *lock(&self.0)
    }
}

impl FakeClock {
    pub(super) fn advance(&self, by: Duration) {
        *lock(&self.0) += by;
    }
}

/// A manager driven in the background, on a fake clock and memory, with the fake server for
/// `*.fk` files (`modes` its arguments) in the allowed project `<dir>/w`.
pub(super) struct Fixture {
    pub(super) dir: tempfile::TempDir,
    pub(super) manager: Manager,
    out: mpsc::UnboundedReceiver<Out>,
    pub(super) clock: FakeClock,
    memory: Arc<AtomicU64>,
    pub(super) settings: Settings,
    driver: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.driver.abort();
        // No fake server outlives its test, whatever a mutant did to stopping it.
        for pid in self.manager.pids() {
            super::server::signal_group(pid, nix::sys::signal::Signal::SIGKILL);
        }
    }
}

fn config() -> Config {
    Config {
        grace: Duration::from_millis(300),
        start_time: Duration::from_secs(10),
        query_time: Duration::from_secs(10),
        tick: Duration::from_millis(10),
        pull_after: Duration::from_millis(20),
        watch_again: Duration::from_millis(50),
        ..Config::default()
    }
}

impl Fixture {
    pub(super) fn new(modes: &[&str]) -> Self {
        Self::with(modes, config())
    }

    fn with(modes: &[&str], config: Config) -> Self {
        let dir = real_dir();
        for worktree in ["w", "v"] {
            std::fs::create_dir(dir.path().join(worktree)).unwrap();
        }
        let mut args: Vec<String> = modes.iter().map(|&m| m.to_owned()).collect();
        args.push(format!("log={}", dir.path().join("log").display()));
        let mut settings = Settings::default();
        settings.code.servers = vec![CodeServerSetting {
            language: "fake".into(),
            files: vec!["*.fk".into()],
            program: fake_server().to_string_lossy().into_owned(),
            args,
            ..Default::default()
        }];
        for worktree in ["w", "v"] {
            let project = ProjectSettings {
                code: Some(true),
                ..Default::default()
            };
            settings
                .projects
                .insert(Self::path_in(&dir, worktree), project);
        }
        let (tx, out) = mpsc::unbounded_channel();
        let clock = FakeClock(Arc::new(Mutex::new(Instant::now())));
        let memory = Arc::new(AtomicU64::new(1 << 20));
        let read = memory.clone();
        let (manager, driver) = Manager::new(
            tx,
            config,
            Box::new(clock.clone()),
            Box::new(move |_| {
                // At this one, reading it takes as long as a test keeps it there (20 s at most).
                for _ in (0..2000).take_while(|_| read.load(Ordering::SeqCst) == u64::MAX) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                read.load(Ordering::SeqCst)
            }),
        );
        let running = manager.clone();
        let driver = tokio::spawn(async move { running.run(driver).await });
        Self {
            dir,
            manager,
            out,
            clock,
            memory,
            settings,
            driver,
        }
    }

    fn path_in(dir: &tempfile::TempDir, worktree: &str) -> String {
        dir.path().join(worktree).to_string_lossy().into_owned()
    }

    pub(super) fn worktree(&self, name: &str) -> String {
        Self::path_in(&self.dir, name)
    }

    pub(super) fn log(&self) -> PathBuf {
        self.dir.path().join("log")
    }

    /// `code_open` of `path` in the worktree `w`, its project `w`.
    pub(super) fn open(&self, path: &str, text: &str) -> Control {
        self.open_in("w", path, Some(text))
    }

    fn open_in(&self, worktree: &str, path: &str, text: Option<&str>) -> Control {
        self.open_as(1, worktree, path, text)
    }

    /// `code_open` of the session `session`, answered.
    fn open_as(&self, session: u64, worktree: &str, path: &str, text: Option<&str>) -> Control {
        let worktree = self.worktree(worktree);
        let text = text.map(str::to_owned);
        let place = (worktree.as_str(), worktree.as_str(), path);
        match self.manager.open(session, place, text, &self.read()) {
            Ok(opening) => self.manager.start(opening, OsString::new()),
            Err(answer) => *answer,
        }
    }

    fn edit(&self, seq: u64, changes: &[(u32, u32, &str)]) -> Result<(), String> {
        let changes: Vec<CodeChange> = (changes.iter())
            .map(|&(from, to, text)| CodeChange {
                from,
                to,
                text: text.to_owned(),
            })
            .collect();
        self.manager
            .edit(1, (&self.worktree("w"), "a.fk"), seq, &changes)
    }

    /// Waits (at most 10 s in all) for the status every app is sent with `state`; its message.
    pub(super) async fn status(&mut self, state: CodeState) -> Option<String> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let next = tokio::time::timeout_at(deadline, self.out.recv()).await;
            let Ok(Some((
                None,
                Control::CodeStatus {
                    state: got,
                    message,
                    path,
                    ..
                },
            ))) = next
            else {
                panic!("no {state:?} status: {next:?}");
            };
            assert_eq!(path, None);
            if got == state {
                return message;
            }
        }
    }

    /// Waits until the server logged `count` messages of `method`; their params.
    pub(super) async fn logged(&self, method: &str, count: usize) -> Vec<Value> {
        let log = self.log();
        let of = |lines: Vec<Value>| -> Vec<Value> {
            (lines.into_iter())
                .filter(|l| l["method"] == method)
                .map(|l| l["params"].clone())
                .collect()
        };
        wait_for(|| of(log_lines(&log)).len() >= count).await;
        of(log_lines(&log))
    }

    /// The user's answer for `language` in the project `project`, kept in the settings.
    fn answer(&mut self, project: &str, language: &str, allowed: bool) {
        let project = self.worktree(project);
        let project = self.settings.projects.entry(project).or_default();
        (project.code_languages).insert(language.into(), allowed.into());
    }

    /// The settings, read now.
    fn read(&self) -> Read {
        self.manager.read(|| self.settings.clone())
    }

    pub(super) fn settings_changed(&self) {
        self.manager.settings_changed(&self.read(), OsString::new());
    }

    /// Waits (at most 10 s) for the next diagnostics sent to a session, passing over the
    /// statuses: the session, the path, the `seq` and the items (30.4b).
    async fn diagnostics(&mut self) -> (u64, String, u64, Vec<hive_protocol::CodeDiagnostic>) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let next = tokio::time::timeout_at(deadline, self.out.recv()).await;
            match next {
                Ok(Some((None, Control::CodeStatus { .. }))) => {}
                Ok(Some((
                    Some(session),
                    Control::CodeDiagnostics {
                        path, seq, items, ..
                    },
                ))) => {
                    return (session, path, seq, items);
                }
                other => panic!("no diagnostics: {other:?}"),
            }
        }
    }

    /// Asserts that no session is sent diagnostics for a while (the statuses passed over).
    async fn no_diagnostics(&mut self) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        while let Ok(next) = self.out.try_recv() {
            assert!(next.0.is_none(), "{next:?}");
        }
    }
}

/// A query's parameters.
fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

fn state_of(status: &Control) -> CodeState {
    match status {
        Control::CodeStatus { state, .. } => *state,
        _ => panic!("{status:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_no_known_language_is_unsupported() {
    let fixture = Fixture::new(&[]);
    let status = fixture.open("README.md", "# hi");
    let worktree = fixture.worktree("w");
    assert_eq!(
        status,
        Control::CodeStatus {
            worktree: worktree.clone(),
            project: worktree,
            path: Some("README.md".into()),
            language: None,
            state: CodeState::Unsupported,
            message: None,
            progress: None,
            help: None,
        }
    );
    assert!(!fixture.log().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_server_starts_for_a_project_not_allowed_or_a_language_off() {
    let mut fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    fixture.settings.projects.get_mut(&w).unwrap().code = None;
    let ask = fixture.open("a.fk", "x");
    let Control::CodeStatus {
        message,
        language,
        path,
        ..
    } = &ask
    else {
        panic!()
    };
    assert_eq!(state_of(&ask), CodeState::Ask);
    assert_eq!(
        message.as_deref(),
        Some("fake's server can run this project's code and any program, as you. Allow it in w?")
    );
    assert_eq!(
        (language.as_deref(), path.as_deref()),
        (Some("fake"), Some("a.fk"))
    );
    fixture.settings.projects.get_mut(&w).unwrap().code = Some(false);
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::NotTrusted);
    fixture.settings.projects.get_mut(&w).unwrap().code = Some(true);
    fixture.settings.code.off = vec!["fake".into()];
    let off = fixture.open("a.fk", "x");
    let Control::CodeStatus { message, .. } = &off else {
        panic!()
    };
    assert_eq!(
        (state_of(&off), message.as_deref()),
        (CodeState::Off, Some("fake: off in Settings"))
    );
    assert_eq!(
        state_of(&fixture.open_in("v", "b.fk", Some(""))),
        CodeState::Off
    );
    // A project the settings do not name was never asked; nor is it while the language is off.
    fixture.settings.projects.clear();
    assert_eq!(
        state_of(&fixture.open_in("v", "b.fk", Some(""))),
        CodeState::Off
    );
    fixture.settings.code.off.clear();
    assert_eq!(
        state_of(&fixture.open_in("v", "b.fk", Some(""))),
        CodeState::Ask
    );
    // "Restart" of a project not allowed starts nothing either, nor do settings that still do
    // not allow it.
    let restarted = fixture
        .manager
        .restart(&fixture.worktree("v"), "fake", OsString::new());
    assert_eq!(restarted.as_ref().map(state_of), Some(CodeState::Ask));
    fixture.settings_changed();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!fixture.log().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_already_there_is_not_started_twice_and_shutdown_ends_the_driver() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let key = (fixture.worktree("w"), "fake".to_owned());
    fixture.manager.ensure(&key, &key.0);
    assert_eq!(fixture.manager.pids().len(), 1);
    // Stopping one that is not there tells nobody anything.
    let missing = (fixture.worktree("v"), "fake".to_owned());
    fixture
        .manager
        .stop(&mut fixture.manager.state(), &missing, Phase::Starting);
    assert!(fixture.out.try_recv().is_err());
    fixture.manager.shutdown().await;
    let driver = std::mem::replace(&mut fixture.driver, tokio::spawn(async {}));
    tokio::time::timeout(Duration::from_secs(10), driver)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fixture.logged("initialize", 1).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_not_found_is_missing() {
    let mut fixture = Fixture::new(&[]);
    fixture.settings.code.servers[0].program = "/no/such/server".into();
    let status = fixture.open("a.fk", "x");
    let Control::CodeStatus { message, .. } = &status else {
        panic!()
    };
    assert_eq!(state_of(&status), CodeState::Missing);
    assert_eq!(
        message.as_deref(),
        Some("No fake server: /no/such/server not found on PATH")
    );
    // The answer says it: every other app with a file of it open had its own.
    assert!(fixture.out.try_recv().is_err());
    // Opened again with another program that is not there: each of them hears it.
    fixture.settings.code.servers[0].program = "/nor/this".into();
    let status = fixture.open_as(2, "w", "a.fk", Some("x"));
    assert_eq!(state_of(&status), CodeState::Missing);
    let told = fixture.status(CodeState::Missing).await;
    let expected = "No fake server: /nor/this not found on PATH";
    assert_eq!(told.as_deref(), Some(expected));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_opened_starts_its_server_which_gets_the_buffer_and_its_edits() {
    let mut fixture = Fixture::new(&[]);
    let status = fixture.open("a.fk", "héllo\nworld");
    assert_eq!(state_of(&status), CodeState::Starting);
    // Edited before the server is up: it gets the edited text.
    assert_eq!(fixture.edit(1, &[(0, 1, "H")]), Ok(()));
    assert_eq!(
        fixture.status(CodeState::Starting).await.as_deref(),
        Some("fake: starting…")
    );
    assert_eq!(fixture.status(CodeState::Ready).await, None);
    let opened = fixture.logged("textDocument/didOpen", 1).await;
    let uri = lsp::uri(&format!("{}/a.fk", fixture.worktree("w")));
    assert_eq!(
        opened[0]["textDocument"],
        json!({"uri": uri, "languageId": "fake", "version": 1, "text": "Héllo\nworld"})
    );
    assert_eq!(fixture.edit(2, &[(6, 11, "there"), (0, 0, "¡")]), Ok(()));
    let changed = fixture.logged("textDocument/didChange", 1).await;
    assert_eq!(
        changed[0],
        json!({
            "textDocument": {"uri": uri, "version": 2},
            "contentChanges": [
                {"range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 5}}, "text": "there"},
                {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "text": "¡"},
            ]
        })
    );
    // Older, too many, too much, of a file not open: refused.
    assert_eq!(fixture.edit(2, &[]), Err("edit 2 came after 2".into()));
    let many = vec![(0, 0, ""); CODE_CHANGES + 1];
    assert_eq!(fixture.edit(3, &many), Err("more than 1000 changes".into()));
    let text = "x".repeat(CODE_EDIT_TEXT + 1);
    assert_eq!(
        fixture.edit(3, &[(0, 0, &text)]),
        Err("more than 1 MiB of text".into())
    );
    let other = fixture
        .manager
        .edit(1, (&fixture.worktree("w"), "b.fk"), 1, &[]);
    assert_eq!(other, Err("b.fk is not open".into()));
    // Opened again (a save): closed, then opened with the new text.
    fixture.open("a.fk", "saved");
    let opened = fixture.logged("textDocument/didOpen", 2).await;
    assert_eq!(opened[1]["textDocument"]["text"], json!("saved"));
    let closed = fixture.logged("textDocument/didClose", 1).await;
    assert_eq!(closed[0], json!({"textDocument": {"uri": uri}}));
    // A change outside the text closes it at the server; later edits are kept to itself.
    assert_eq!(
        fixture.edit(1, &[(9, 9, "x")]),
        Err("a change from 9 to 9 in a text of 5".into())
    );
    fixture.logged("textDocument/didClose", 2).await;
    assert_eq!(fixture.edit(2, &[(0, 0, "x")]), Ok(()));
    // A file with no text to show is never sent.
    fixture.open_in("w", "b.fk", None);
    assert_eq!(
        fixture
            .manager
            .edit(1, (&fixture.worktree("w"), "b.fk"), 1, &[]),
        Ok(())
    );
    fixture.manager.close(1, &fixture.worktree("w"), "b.fk");
    fixture.manager.shutdown().await;
    let opened = fixture.logged("textDocument/didOpen", 2).await;
    assert_eq!(opened.len(), 2);
    assert_eq!(fixture.logged("textDocument/didChange", 1).await.len(), 1);
    fixture.logged("shutdown", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_exactly_the_most_changes_or_text_is_taken() {
    let fixture = Fixture::new(&[]);
    fixture.open_in("w", "a.fk", None);
    let many = vec![(0, 0, ""); CODE_CHANGES];
    assert_eq!(fixture.edit(1, &many), Ok(()));
    let text = "x".repeat(CODE_EDIT_TEXT);
    assert_eq!(fixture.edit(2, &[(0, 0, &text)]), Ok(()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_taking_whole_texts_gets_the_whole_text() {
    let mut fixture = Fixture::new(&["full"]);
    fixture.open("a.fk", "abc");
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.edit(1, &[(1, 2, "XY")]), Ok(()));
    let changed = fixture.logged("textDocument/didChange", 1).await;
    assert_eq!(changed[0]["contentChanges"], json!([{"text": "aXYc"}]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_with_no_file_open_stops_once_idle() {
    let mut fixture = Fixture::new(&["noisy"]);
    fixture.open("a.fk", "x");
    fixture.open("b.fk", "y");
    fixture.status(CodeState::Ready).await;
    let worktree = fixture.worktree("w");
    fixture.manager.close(1, &worktree, "a.fk");
    fixture.clock.advance(Duration::from_secs(3600));
    tokio::time::sleep(Duration::from_millis(100)).await;
    // `b.fk` is still open.
    let Control::CodeLog { text, .. } = fixture.manager.log(&worktree, "fake") else {
        panic!()
    };
    assert!(text.contains("noise 0999"), "{}", text.len());
    fixture.manager.close(1, &worktree, "b.fk");
    fixture.clock.advance(Duration::from_secs(599));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fixture.logged("shutdown", 0).await.is_empty());
    fixture.clock.advance(Duration::from_secs(1));
    fixture.logged("exit", 1).await;
    let log = fixture.manager.log(&worktree, "fake");
    assert_eq!(
        log,
        Control::CodeLog {
            worktree: worktree.clone(),
            language: "fake".into(),
            text: String::new(),
        }
    );
    // Opened again: started again.
    fixture.open("a.fk", "x");
    fixture.logged("initialize", 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_its_language_open_in_another_worktree_keeps_no_server_running() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.open_in("v", "b.fk", Some("y"));
    fixture.status(CodeState::Ready).await;
    fixture.manager.close(1, &fixture.worktree("w"), "a.fk");
    fixture.clock.advance(Duration::from_secs(600));
    fixture.logged("exit", 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    // `v`'s server stays: its file is open.
    assert_eq!(fixture.logged("exit", 1).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn crashes_restart_at_once_then_after_10_and_60_s_then_stay_stopped() {
    let mut fixture = Fixture::new(&["crash"]);
    fixture.open("a.fk", "x");
    // The first crash: started again at once.
    fixture.logged("initialize", 2).await;
    let second = fixture.status(CodeState::Crashed).await.unwrap();
    assert!(
        second.starts_with("fake server crashed (it ended"),
        "{second}"
    );
    assert!(second.ends_with("): starting again in 10 s"), "{second}");
    fixture.clock.advance(Duration::from_secs(9));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fixture.logged("initialize", 2).await.len(), 2);
    fixture.clock.advance(Duration::from_secs(1));
    fixture.logged("initialize", 3).await;
    let third = fixture.status(CodeState::Crashed).await.unwrap();
    assert!(third.ends_with("starting again in 60 s"), "{third}");
    fixture.clock.advance(Duration::from_secs(60));
    fixture.logged("initialize", 4).await;
    let last = fixture.status(CodeState::Crashed).await.unwrap();
    assert!(
        last.starts_with("fake server crashed 4 times in 10 minutes (it ended"),
        "{last}"
    );
    // Opening its file again does not start it.
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Crashed);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fixture.logged("initialize", 4).await.len(), 4);
    // "Restart" does, its crashes forgotten.
    let restarted = fixture
        .manager
        .restart(&fixture.worktree("w"), "fake", OsString::new())
        .unwrap();
    assert_eq!(state_of(&restarted), CodeState::Starting);
    fixture.logged("initialize", 6).await;
    let again = fixture.status(CodeState::Crashed).await.unwrap();
    assert!(again.ends_with("starting again in 10 s"), "{again}");
    assert_eq!(
        fixture
            .manager
            .restart(&fixture.worktree("v"), "fake", OsString::new()),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_ends_before_it_answers_initialize_crashed() {
    let mut fixture = Fixture::new(&["crash-start"]);
    fixture.open("a.fk", "x");
    let message = fixture.status(CodeState::Crashed).await.unwrap();
    assert!(message.starts_with("fake server crashed ("), "{message}");
    assert!(message.ends_with("starting again in 10 s"), "{message}");
}

#[tokio::test(flavor = "multi_thread")]
async fn crashes_long_ago_are_not_counted() {
    let mut fixture = Fixture::new(&["crash"]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Crashed).await;
    fixture.clock.advance(Duration::from_secs(600));
    fixture.logged("initialize", 3).await;
    // The first two were 10 minutes ago: this one restarts at once.
    fixture.logged("initialize", 4).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_over_its_memory_is_stopped_until_restarted() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.memory.store(3 << 30, Ordering::SeqCst);
    fixture.clock.advance(Duration::from_secs(10));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        fixture.logged("shutdown", 0).await.is_empty(),
        "exactly the limit is kept"
    );
    fixture
        .memory
        .store((3 << 30) + (100 << 20), Ordering::SeqCst);
    // Read every 10 s only.
    fixture.clock.advance(Duration::from_secs(9));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fixture.logged("shutdown", 0).await.is_empty());
    fixture.clock.advance(Duration::from_secs(1));
    let message = fixture.status(CodeState::Stopped).await;
    assert_eq!(
        message.as_deref(),
        Some("fake server stopped: used 3.1 GiB")
    );
    fixture.logged("exit", 1).await;
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Stopped);
    // Its file closed, it is still there to start again.
    fixture.manager.close(1, &fixture.worktree("w"), "a.fk");
    let restarted = fixture
        .manager
        .restart(&fixture.worktree("w"), "fake", OsString::new())
        .unwrap();
    assert_eq!(state_of(&restarted), CodeState::Starting);
}

#[tokio::test(flavor = "multi_thread")]
async fn past_the_most_servers_the_least_recently_used_stops_and_starts_again_when_used() {
    let mut fixture = Fixture::new(&[]);
    fixture.settings.code.max_servers = 1;
    fixture.open("a.fk", "x");
    // Alone, it stops nothing, itself least of all.
    let first = fixture.out.recv().await;
    assert!(
        matches!(
            first,
            Some((
                None,
                Control::CodeStatus {
                    state: CodeState::Starting,
                    ..
                }
            ))
        ),
        "{first:?}"
    );
    fixture.status(CodeState::Ready).await;
    fixture.open_in("v", "b.fk", Some("y"));
    let message = fixture.status(CodeState::Stopped).await;
    assert_eq!(
        message.as_deref(),
        Some("fake server stopped: at most 1 servers run at once")
    );
    fixture.status(CodeState::Ready).await;
    fixture.logged("shutdown", 1).await;
    // Used again: started, the other one stopped.
    fixture.clock.advance(Duration::from_secs(1));
    let status = fixture.open("a.fk", "x");
    assert_eq!(state_of(&status), CodeState::Starting);
    fixture.logged("shutdown", 2).await;
    fixture.logged("initialize", 3).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_counts_as_a_use_for_the_least_recently_used() {
    let mut fixture = Fixture::new(&[]);
    fixture.settings.code.max_servers = 2;
    let u = Fixture::path_in(&fixture.dir, "u");
    std::fs::create_dir(&u).unwrap();
    let allowed = ProjectSettings {
        code: Some(true),
        ..Default::default()
    };
    fixture.settings.projects.insert(u.clone(), allowed);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.clock.advance(Duration::from_secs(1));
    fixture.open_in("v", "b.fk", Some("y"));
    fixture.status(CodeState::Ready).await;
    fixture.clock.advance(Duration::from_secs(1));
    assert_eq!(fixture.edit(1, &[(0, 0, "z")]), Ok(()));
    fixture.open_in("u", "c.fk", Some("w"));
    // `v`'s was used last before `w`'s edit.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let next = tokio::time::timeout_at(deadline, fixture.out.recv()).await;
        let Ok(Some((
            None,
            Control::CodeStatus {
                state, worktree, ..
            },
        ))) = next
        else {
            panic!("no stopped status: {next:?}");
        };
        if state == CodeState::Stopped {
            assert_eq!(worktree, fixture.worktree("v"));
            break;
        }
    }
}

/// Hive asks for diagnostics by itself (30.4b), as often as files change: no use of the user's.
#[tokio::test(flavor = "multi_thread")]
async fn what_hive_asks_by_itself_is_no_use_for_the_least_recently_used() {
    let mut fixture = Fixture::new(&["pull=1"]);
    fixture.settings.code.max_servers = 2;
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.clock.advance(Duration::from_secs(1));
    fixture.open_in("v", "b.fk", Some("y"));
    fixture.status(CodeState::Ready).await;
    let asked = "textDocument/diagnostic";
    let before = fixture.logged(asked, 2).await.len();
    fixture.clock.advance(Duration::from_secs(1));
    let key = (fixture.worktree("w"), "fake".to_owned());
    fixture.manager.repull(&mut fixture.manager.state(), &key);
    fixture.logged(asked, before + 1).await;
    let state = fixture.manager.state();
    let used = |worktree: &str| {
        let key = (fixture.worktree(worktree), "fake".to_owned());
        state.servers[&key].last_used
    };
    assert!(used("w") < used("v"));
}

/// A look at the servers' memory and caches may take long: their events are not kept waiting.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_look_at_the_servers_holds_up_nothing() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.memory.store(u64::MAX, Ordering::SeqCst);
    fixture.clock.advance(Duration::from_secs(11));
    // The look began, and is not over.
    tokio::time::sleep(Duration::from_millis(100)).await;
    fixture.open_in("v", "b.fk", Some("y"));
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.memory.load(Ordering::SeqCst), u64::MAX);
    // What it finds counts once it is over.
    fixture.memory.store(4 << 30, Ordering::SeqCst);
    fixture.status(CodeState::Stopped).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_already_stopped_is_not_stopped_again_for_another() {
    let mut fixture = Fixture::new(&[]);
    fixture.settings.code.max_servers = 1;
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.memory.store(4 << 30, Ordering::SeqCst);
    fixture.clock.advance(Duration::from_secs(10));
    fixture.status(CodeState::Stopped).await;
    fixture.open_in("v", "b.fk", Some("y"));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let next = tokio::time::timeout_at(deadline, fixture.out.recv()).await;
        let Ok(Some((None, Control::CodeStatus { state, message, .. }))) = next else {
            panic!("no ready status: {next:?}");
        };
        assert_ne!(state, CodeState::Stopped, "{message:?}");
        if state == CodeState::Ready {
            break;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_no_longer_allowed_stops_its_servers_and_one_allowed_starts_them() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let w = fixture.worktree("w");
    fixture.settings.projects.get_mut(&w).unwrap().code = Some(false);
    fixture.settings_changed();
    // Shown in Settings, not in the editor (38.21d).
    assert_eq!(fixture.status(CodeState::NotTrusted).await, None);
    fixture.logged("exit", 1).await;
    fixture.settings.projects.get_mut(&w).unwrap().code = Some(true);
    fixture.settings_changed();
    fixture.status(CodeState::Ready).await;
    // Opened at it again, once.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fixture.logged("textDocument/didOpen", 2).await.len(), 2);
    // Unchanged settings tell nobody anything.
    fixture.settings_changed();
    fixture.settings.code.off = vec!["fake".into()];
    fixture.settings_changed();
    fixture.status(CodeState::Off).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_no_longer_followed_loses_its_servers_and_files() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture
        .manager
        .retain(&HashSet::from([fixture.worktree("v")]));
    fixture.logged("exit", 1).await;
    let edit = fixture.edit(1, &[]);
    assert_eq!(edit, Err("a.fk is not open".into()));
    fixture.manager.retain(&HashSet::new());
    assert!(fixture.manager.pids().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn queries_are_answered_failed_cancelled_or_given_up() {
    let mut fixture = Fixture::with(
        &[],
        Config {
            query_time: Duration::from_millis(300),
            ..config()
        },
    );
    let w = fixture.worktree("w");
    let asking = fixture.manager.clone();
    let query = |method: &str, id| {
        let manager = asking.clone();
        let (w, method) = (w.clone(), method.to_owned());
        async move {
            let params = params(json!({"position": 1}));
            manager
                .request((1, 0), (&w, "a.fk"), &method, params, id)
                .await
        }
    };
    assert_eq!(
        query("test/echo", None).await,
        Err(QueryError::NoServer(CodeState::Unsupported))
    );
    fixture.open("a.fk", "x");
    assert_eq!(
        query("test/echo", None).await,
        Err(QueryError::NoServer(CodeState::Starting))
    );
    fixture.status(CodeState::Ready).await;
    let caps = fixture.manager.capabilities(&w, "fake");
    assert_eq!(caps, Some(json!({"textDocumentSync": 2})));
    assert_eq!(fixture.manager.capabilities(&w, "rust"), None);
    // Asked about another text than the one there now: refused.
    let stale = fixture
        .manager
        .request((1, 1), (&w, "a.fk"), "test/echo", Map::new(), None);
    assert_eq!(stale.await, Err(QueryError::Outdated));
    let other = fixture
        .manager
        .request((2, 0), (&w, "a.fk"), "test/echo", Map::new(), None);
    assert_eq!(
        other.await,
        Err(QueryError::NoServer(CodeState::Unsupported))
    );
    assert_eq!(
        query("test/echo", Some(1)).await,
        Ok(json!({"method": "test/echo"}))
    );
    let echoed = fixture.logged("test/echo", 1).await;
    let uri = lsp::uri(&format!("{w}/a.fk"));
    assert_eq!(
        echoed[0],
        json!({"position": 1, "textDocument": {"uri": uri}})
    );
    assert_eq!(
        query("test/error", None).await,
        Err(QueryError::Failed("it failed".into()))
    );
    let given_up = query("test/slow", None).await;
    assert_eq!(
        given_up,
        Err(QueryError::Failed("no answer in time".into()))
    );
    fixture.logged("$/cancelRequest", 1).await;
    let slow = tokio::spawn(query("test/slow", Some(2)));
    fixture.logged("test/slow", 2).await;
    fixture.manager.cancel((1, 2));
    assert_eq!(slow.await.unwrap(), Err(QueryError::Cancelled));
    fixture.manager.cancel((1, 2));
    // Not waited for any more: the server is not told again.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fixture.logged("$/cancelRequest", 2).await.len(), 2);
    // Cancelled before it started (the cancel on the frame loop, the query off it): its
    // server never hears of it, and the cancel is used up.
    fixture.manager.cancel((1, 4));
    assert_eq!(
        query("test/echo", Some(4)).await,
        Err(QueryError::Cancelled)
    );
    assert_eq!(fixture.logged("test/echo", 1).await.len(), 1);
    assert!(query("test/echo", Some(4)).await.is_ok());
    // Not a list, or one cut to its most.
    assert_eq!(capped(json!({"a": 1}), 2), (vec![], false));
    assert_eq!(capped(json!([1, 2]), 2), (vec![json!(1), json!(2)], false));
    assert_eq!(
        capped(json!([1, 2, 3]), 2),
        (vec![json!(1), json!(2)], true)
    );
    let slow = tokio::spawn(query("test/slow", Some(3)));
    fixture.logged("test/slow", 3).await;
    fixture.manager.shutdown().await;
    assert_eq!(
        slow.await.unwrap(),
        Err(QueryError::Failed("the server stopped".into()))
    );
    assert!(fixture.manager.state().queries.idle());
}

#[tokio::test(flavor = "multi_thread")]
async fn progress_shows_as_indexing_until_it_ends() {
    let mut fixture = Fixture::new(&["progress"]);
    fixture.open("a.fk", "x");
    let message = fixture.status(CodeState::Indexing).await;
    assert_eq!(message.as_deref(), Some("fake: indexing…"));
    let mut fixture = Fixture::new(&["progress-end"]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Indexing).await;
    fixture.status(CodeState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cannot_be_started_says_why_and_events_of_old_servers_are_ignored() {
    let mut fixture = Fixture::new(&[]);
    let dir = tempfile::tempdir().unwrap();
    // Found, but gone when started.
    let program = dir.path().join("server");
    crate::program::write_program(&program, std::fs::read(fake_server()).unwrap());
    fixture.settings.code.servers[0].program = program.to_string_lossy().into_owned();
    let worktree = fixture.worktree("w");
    fixture.settings_changed();
    {
        let mut state = fixture.manager.state();
        fixture
            .manager
            .take(&mut state, &fixture.read(), OsString::from("/login"));
        assert_eq!(state.path, OsString::from("/login"));
    }
    std::fs::remove_dir(fixture.dir.path().join("w")).unwrap();
    let status = fixture.open("a.fk", "x");
    let Control::CodeStatus { message, .. } = &status else {
        panic!()
    };
    assert_eq!(state_of(&status), CodeState::Stopped);
    assert!(
        message
            .as_deref()
            .unwrap()
            .starts_with("fake server could not start: ")
    );
    let key = (worktree, "fake".to_owned());
    // Generations count from 1: 0 is never one.
    for generation in [0, 99] {
        for event in [
            Event::Up {
                key: key.clone(),
                generation,
                incremental: true,
            },
            Event::Progress {
                key: key.clone(),
                generation,
                text: None,
            },
            Event::Exited {
                key: key.clone(),
                generation,
                why: None,
            },
            // Diagnostics pushed are 30.4b's: nobody is told yet.
            Event::Notified {
                key: key.clone(),
                generation: 1,
                method: "textDocument/publishDiagnostics".into(),
                params: Value::Null,
            },
        ] {
            fixture.manager.handle(event);
        }
    }
    assert_eq!(fixture.status(CodeState::Stopped).await, message.clone());
    assert!(fixture.out.try_recv().is_err());
    // Starting one that is not there starts nothing.
    let missing = (fixture.worktree("v"), "fake".to_owned());
    let now = fixture.clock.now();
    fixture
        .manager
        .spawn(&mut fixture.manager.state(), &missing, now);
    assert!(!fixture.manager.state().servers.contains_key(&missing));
    assert!(fixture.out.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_started_again_leaves_another_worktrees_files_open_at_theirs() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    // Ready is told as `a.fk` is queued for `w`'s server, which logs it in its own time: `v`'s
    // server, a process of its own sharing the log, starts once it is there.
    fixture.logged("textDocument/didOpen", 1).await;
    fixture.open_in("v", "b.fk", Some("y"));
    fixture.status(CodeState::Ready).await;
    fixture.logged("textDocument/didOpen", 2).await;
    fixture
        .manager
        .restart(&fixture.worktree("w"), "fake", OsString::new());
    let v = fixture.worktree("v");
    let change = CodeChange {
        from: 0,
        to: 0,
        text: "z".into(),
    };
    assert_eq!(fixture.manager.edit(1, (&v, "b.fk"), 1, &[change]), Ok(()));
    let changed = fixture.logged("textDocument/didChange", 1).await;
    let uri = lsp::uri(&format!("{v}/b.fk"));
    assert_eq!(changed[0]["textDocument"]["uri"], json!(uri));
    // `w`'s server up again gets its own file, and nothing it has already or may not see.
    fixture.open_in("w", "c.fk", None);
    fixture.status(CodeState::Ready).await;
    fixture.logged("textDocument/didOpen", 3).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let opened = fixture.logged("textDocument/didOpen", 3).await;
    let uris: Vec<&Value> = opened.iter().map(|o| &o["textDocument"]["uri"]).collect();
    let a = json!(lsp::uri(&format!("{}/a.fk", fixture.worktree("w"))));
    assert_eq!(uris, [&a, &json!(uri), &a]);
}

#[tokio::test(flavor = "multi_thread")]
async fn at_most_256_files_are_open_at_once() {
    let fixture = Fixture::new(&[]);
    for n in 0..DOCS {
        fixture.open_in("w", &format!("{n}.md"), Some(""));
        fixture.open_in("w", &format!("{n}.fk"), None);
    }
    let refused = Control::Error {
        message: "Code intelligence follows at most 256 open files".into(),
    };
    assert_eq!(fixture.open_in("w", "more.fk", None), refused);
    // One already open opens again.
    let again = fixture.open_in("w", "0.fk", None);
    assert!(matches!(again, Control::CodeStatus { .. }), "{again:?}");
    fixture.manager.close(1, &fixture.worktree("w"), "1.fk");
    let more = fixture.open_in("w", "more.fk", None);
    assert!(matches!(more, Control::CodeStatus { .. }), "{more:?}");
}

#[test]
fn memory_shows_in_gib_with_one_decimal() {
    assert_eq!(gib(3 << 30), "3.0 GiB");
    assert_eq!(gib((3 << 30) + (100 << 20)), "3.1 GiB");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_system_manager_reads_this_machines_memory() {
    let (tx, _rx) = mpsc::unbounded_channel();
    let (manager, _) = Manager::system(tx);
    assert!(
        (manager.inner.memory)(nix::unistd::getpgrp().as_raw().unsigned_abs()) > 0 || cfg!(windows)
    );
    assert!(manager.inner.clock.now() <= Instant::now());
    assert_eq!(manager.inner.config.grace, Duration::from_secs(2));
    assert_eq!(manager.inner.config.pull_after, Duration::from_millis(300));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_stopped_servers_process_still_says_is_ignored() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let key = (fixture.worktree("w"), "fake".to_owned());
    let generation = fixture.manager.state().servers[&key].generation;
    fixture.memory.store(4 << 30, Ordering::SeqCst);
    fixture.clock.advance(Duration::from_secs(10));
    fixture.status(CodeState::Stopped).await;
    // Its late `initialize` answer and progress, of the generation it ran as.
    let up = Event::Up {
        key: key.clone(),
        generation,
        incremental: true,
    };
    let text = Some("Indexing".to_owned());
    fixture.manager.handle(up);
    fixture.manager.handle(Event::Progress {
        key,
        generation,
        text,
    });
    assert!(fixture.out.try_recv().is_err());
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Stopped);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_whose_file_closed_while_it_was_looked_for_stops_once_idle() {
    let fixture = Fixture::new(&[]);
    let v = fixture.worktree("v");
    fixture.settings_changed();
    fixture.manager.ensure(&(v.clone(), "fake".to_owned()), &v);
    fixture.logged("initialize", 1).await;
    fixture.clock.advance(Duration::from_secs(600));
    fixture.logged("exit", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_no_text_starts_no_server() {
    let fixture = Fixture::new(&[]);
    let status = fixture.open_in("w", "b.fk", None);
    assert_eq!(state_of(&status), CodeState::Unsupported);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fixture.manager.pids().is_empty());
    assert!(!fixture.log().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn apps_on_one_file_share_it_each_with_its_own_edits_until_the_last_closes_it() {
    let mut fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    fixture.open_as(1, "w", "a.fk", Some("ab"));
    fixture.status(CodeState::Ready).await;
    // The other app's open hands its text on.
    fixture.open_as(2, "w", "a.fk", Some("ab"));
    fixture.logged("textDocument/didOpen", 2).await;
    let change = |text: &str| CodeChange {
        from: 0,
        to: 0,
        text: text.into(),
    };
    // Each app counts its own edits.
    assert_eq!(
        fixture.manager.edit(1, (&w, "a.fk"), 5, &[change("x")]),
        Ok(())
    );
    assert_eq!(
        fixture.manager.edit(2, (&w, "a.fk"), 1, &[change("y")]),
        Ok(())
    );
    assert_eq!(
        fixture.manager.edit(2, (&w, "a.fk"), 1, &[]),
        Err("edit 1 came after 1".into())
    );
    let not_open = fixture.manager.edit(3, (&w, "a.fk"), 1, &[]);
    assert_eq!(not_open, Err("a.fk is not open".into()));
    let changed = fixture.logged("textDocument/didChange", 2).await;
    assert_eq!(changed[1]["contentChanges"][0]["text"], json!("y"));
    // Closed by one: still open at the server for the other.
    fixture.manager.close(1, &w, "a.fk");
    fixture.manager.close(3, &w, "a.fk");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fixture.logged("textDocument/didClose", 1).await.len(), 1);
    assert_eq!(
        fixture.manager.edit(1, (&w, "a.fk"), 6, &[]),
        Err("a.fk is not open".into())
    );
    // The other app's session ended: closed.
    fixture.open_as(2, "w", "b.fk", Some(""));
    fixture.open_as(1, "w", "c.fk", Some(""));
    fixture.manager.forget_session(2);
    let closed = fixture.logged("textDocument/didClose", 3).await;
    let uris: Vec<&Value> = closed.iter().map(|c| &c["textDocument"]["uri"]).collect();
    let uri = |path: &str| json!(lsp::uri(&format!("{w}/{path}")));
    assert_eq!(uris, [&uri("a.fk"), &uri("a.fk"), &uri("b.fk")]);
    assert_eq!(fixture.manager.edit(1, (&w, "c.fk"), 1, &[]), Ok(()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_no_server_is_edited_all_the_same() {
    let mut fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    fixture.settings.projects.get_mut(&w).unwrap().code = None;
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Ask);
    assert_eq!(fixture.edit(1, &[(1, 1, "y")]), Ok(()));
    let outside = fixture.edit(2, &[(9, 9, "z")]);
    assert_eq!(outside, Err("a change from 9 to 9 in a text of 2".into()));
    // Allowed now: its text did not fit, so no server starts for it.
    fixture.settings.projects.get_mut(&w).unwrap().code = Some(true);
    fixture.settings_changed();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fixture.manager.pids().is_empty());
    assert!(!fixture.log().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_open_brings_the_login_path_once_known() {
    let fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    let start = |login: &str| {
        let place = (w.as_str(), w.as_str(), "README.md");
        let opening = fixture
            .manager
            .open(1, place, Some(String::new()), &fixture.read());
        // A file of no known language answers at once; the `PATH` comes with a known one's.
        assert!(opening.is_err());
        let place = (w.as_str(), w.as_str(), "a.fk");
        let opening = fixture
            .manager
            .open(1, place, Some(String::new()), &fixture.read());
        fixture
            .manager
            .start(opening.unwrap(), OsString::from(login));
        fixture.manager.state().path.clone()
    };
    assert_eq!(start("/login"), OsString::from("/login"));
    // Not known this time: the last one stays.
    assert_eq!(start(""), OsString::from("/login"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_no_server_may_see_keeps_none_running() {
    let mut fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    // Not allowed yet: allowing it starts nothing for a file with no text.
    fixture.settings.projects.get_mut(&w).unwrap().code = None;
    fixture.open_in("w", "b.fk", None);
    fixture.settings.projects.get_mut(&w).unwrap().code = Some(true);
    fixture.settings_changed();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fixture.manager.pids().is_empty());
    // With one that has text, then that one closed: idle, whatever else is open.
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.manager.close(1, &w, "a.fk");
    fixture.clock.advance(Duration::from_secs(600));
    fixture.logged("exit", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_query_right_after_a_reopen_counts_from_it() {
    let mut fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "y")]), Ok(()));
    // Reloaded from disk: its edits count from 0 again.
    fixture.open("a.fk", "z");
    fixture.logged("textDocument/didOpen", 2).await;
    let asked = fixture
        .manager
        .request((1, 0), (&w, "a.fk"), "test/echo", Map::new(), None);
    assert_eq!(asked.await, Ok(json!({"method": "test/echo"})));
}

/// The fake server's diagnostics (`push=N`, `pull=N`) in `abc\ndef\n`: from line 0 character 1
/// to line 1 character 2, the severity going round.
fn fake_items(count: usize) -> Vec<hive_protocol::CodeDiagnostic> {
    use hive_protocol::CodeSeverity::{Error, Hint, Info, Warning};
    (0..count)
        .map(|i| hive_protocol::CodeDiagnostic {
            from: 1,
            to: 6,
            severity: [Error, Warning, Info, Hint][i % 4],
            message: format!("problem {i}"),
            code: Some(i.to_string()),
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn pushed_diagnostics_reach_each_session_with_the_file_open_at_its_seq() {
    let mut fixture = Fixture::new(&["push=2"]);
    fixture.open("a.fk", "abc\ndef\n");
    // The one for a file never opened (pushed first) is dropped.
    let expected = (1, "a.fk".to_owned(), 0, fake_items(2));
    assert_eq!(fixture.diagnostics().await, expected);
    assert_eq!(fixture.edit(1, &[(8, 8, "x")]), Ok(()));
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 1, fake_items(2))
    );
    // A second app opens it: each hears at its own seq.
    fixture.open_as(2, "w", "a.fk", Some("abc\ndef\n"));
    // (Its server closed it first, and may clear it then: passed over.)
    let mut both = Vec::new();
    while both.len() < 2 {
        let next = fixture.diagnostics().await;
        if !next.3.is_empty() {
            both.push(next);
        }
    }
    both.sort_by_key(|d| d.0);
    let at = |session, seq| (session, "a.fk".to_owned(), seq, fake_items(2));
    assert_eq!(both, [at(1, 1), at(2, 0)]);
    // Closed by both: what the server says of it then (pyright clears it) is nobody's.
    let w = fixture.worktree("w");
    fixture.manager.close(2, &w, "a.fk");
    fixture.manager.close(1, &w, "a.fk");
    fixture.logged("textDocument/didClose", 1).await;
    fixture.no_diagnostics().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn at_most_500_diagnostics_of_a_file_are_sent() {
    let mut fixture = Fixture::new(&["push=600"]);
    fixture.open("a.fk", "abc\ndef\n");
    let (_, _, _, items) = fixture.diagnostics().await;
    assert_eq!(items, fake_items(500));
}

#[tokio::test(flavor = "multi_thread")]
async fn diagnostics_pushed_for_another_version_of_the_text_are_dropped() {
    let mut fixture = Fixture::new(&["stale"]);
    fixture.open("a.fk", "abc\ndef\n");
    fixture.status(CodeState::Ready).await;
    fixture.logged("textDocument/didOpen", 1).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    fixture.logged("textDocument/didChange", 1).await;
    fixture.no_diagnostics().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_server_or_diagnostics_turned_off_take_them_away() {
    let mut fixture = Fixture::new(&["push=1"]);
    fixture.open("a.fk", "abc\ndef\n");
    assert_eq!(fixture.diagnostics().await.3, fake_items(1));
    // Another setting changed: they stay.
    fixture.settings.code.idle_minutes = 20;
    fixture.settings_changed();
    fixture.no_diagnostics().await;
    // The server started again: gone until it says them again.
    fixture
        .manager
        .restart(&fixture.worktree("w"), "fake", OsString::new());
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 0, Vec::new())
    );
    assert_eq!(fixture.diagnostics().await.3, fake_items(1));
    // Turned off for its language: gone, and what it pushes after is dropped.
    fixture.settings.code.diagnostics_off = vec!["fake".into()];
    fixture.settings_changed();
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 0, Vec::new())
    );
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    fixture.logged("textDocument/didChange", 1).await;
    fixture.no_diagnostics().await;
    // Taken away once: a server stopping then has nothing to take.
    fixture
        .manager
        .restart(&fixture.worktree("w"), "fake", OsString::new());
    fixture.no_diagnostics().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_serves_diagnostics_is_asked_once_typing_pauses() {
    let mut fixture = Fixture::new(&["pull=3"]);
    fixture.open("a.fk", "abc\ndef\n");
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 0, fake_items(3))
    );
    let asked = fixture.logged("textDocument/diagnostic", 1).await;
    let uri = lsp::uri(&format!("{}/a.fk", fixture.worktree("w")));
    assert_eq!(asked[0]["textDocument"]["uri"], json!(uri));
    // Two edits in a row: one pull, about the last.
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    assert_eq!(fixture.edit(2, &[(0, 1, "")]), Ok(()));
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 2, fake_items(3))
    );
    fixture.no_diagnostics().await;
    assert_eq!(fixture.logged("textDocument/diagnostic", 2).await.len(), 2);
    // Turned off: never asked.
    fixture.settings.code.diagnostics_off = vec!["fake".into()];
    fixture.settings_changed();
    assert_eq!(fixture.diagnostics().await.3, Vec::new());
    assert_eq!(fixture.edit(3, &[(0, 0, "y")]), Ok(()));
    fixture.logged("textDocument/didChange", 3).await;
    fixture.no_diagnostics().await;
    assert_eq!(fixture.logged("textDocument/diagnostic", 2).await.len(), 2);
    // On again: asked at once, not at the next edit (the text is `yabc\ndef\n` now).
    fixture.settings.code.diagnostics_off.clear();
    fixture.settings_changed();
    let now: Vec<hive_protocol::CodeDiagnostic> = (fake_items(3).into_iter())
        .map(|d| hive_protocol::CodeDiagnostic { to: 7, ..d })
        .collect();
    assert_eq!(fixture.diagnostics().await, (1, "a.fk".into(), 3, now));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_asks_again_for_its_own_worktrees_files_only() {
    let mut fixture = Fixture::new(&["pull=1"]);
    fixture.open("a.fk", "abc\ndef\n");
    assert_eq!(fixture.diagnostics().await.1, "a.fk");
    // The same language open in another worktree, at its own server.
    fixture.open_in("v", "b.fk", Some("abc\ndef\n"));
    assert_eq!(fixture.diagnostics().await.1, "b.fk");
    let key = (fixture.worktree("w"), "fake".to_owned());
    fixture.manager.repull(&mut fixture.manager.state(), &key);
    assert_eq!(fixture.diagnostics().await.1, "a.fk");
    fixture.no_diagnostics().await;
}

/// The fake server's diagnostic `i` from `from` to `to`.
fn fake_at(i: usize, from: u32, to: u32) -> hive_protocol::CodeDiagnostic {
    let item = fake_items(i + 1).swap_remove(i);
    hive_protocol::CodeDiagnostic { from, to, ..item }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_servers_pushed_and_pulled_diagnostics_show_together_at_most_500() {
    // rust-analyzer pulls its own and pushes `cargo check`'s: neither replaces the other.
    let mut fixture = Fixture::new(&["push=400", "pull=400"]);
    fixture.open("a.fk", "abc\ndef\n");
    let mut items = Vec::new();
    while items.len() < 500 {
        items = fixture.diagnostics().await.3;
    }
    let both: Vec<_> = fake_items(400).into_iter().chain(fake_items(100)).collect();
    assert_eq!(items, both);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_sources_diagnostics_move_with_an_edit_until_its_next_come() {
    let mut fixture = Fixture::new(&["push=1", "pull=1"]);
    fixture.open("a.fk", "abc\ndef\n");
    while fixture.diagnostics().await.3.len() < 2 {}
    // Two units typed first: the push for the new text comes at once, the pulled one moved.
    assert_eq!(fixture.edit(1, &[(0, 0, "xx")]), Ok(()));
    let after = fixture.diagnostics().await;
    assert_eq!(after.2, 1);
    assert_eq!(after.3, [fake_at(0, 1, 8), fake_at(0, 3, 8)]);
    // Then the pull's, about the new text too.
    assert_eq!(
        fixture.diagnostics().await.3,
        [fake_at(0, 1, 8), fake_at(0, 1, 8)]
    );
}

#[test]
fn diagnostics_follow_each_change_in_turn() {
    let doc = text::Doc::new("");
    let mut doc = Doc {
        project: String::new(),
        language: String::new(),
        text: Some(doc),
        sessions: BTreeMap::new(),
        version: 0,
        synced: true,
        diagnosed: true,
        pull: 0,
        pushed: vec![fake_at(0, 2, 6), fake_at(0, 10, 10)],
        pulled: vec![fake_at(0, 4, 5), fake_at(0, 0, 1)],
        hidden: None,
        read: false,
        held: false,
    };
    let change = |from, to, text: &str| CodeChange {
        from,
        to,
        text: text.to_owned(),
    };
    // Before them, inside them (taken to the change's start), after them; 😀 is two units.
    diagnostics::follow(&mut doc, &[change(0, 1, "😀😀"), change(4, 6, "")]);
    assert_eq!(doc.pushed, [fake_at(0, 4, 7), fake_at(0, 11, 11)]);
    assert_eq!(doc.pulled, [fake_at(0, 5, 6), fake_at(0, 0, 4)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn turned_on_again_each_worktrees_files_of_that_language_are_sent_anew_once() {
    let mut fixture = Fixture::new(&[]);
    // Another language in `w`, never turned off.
    let mut other = fixture.settings.code.servers[0].clone();
    other.language = "fake2".into();
    other.files = vec!["*.fk2".into()];
    fixture.settings.code.servers.push(other);
    fixture.open_in("w", "a.fk", Some("x"));
    fixture.open_in("v", "b.fk", Some("x"));
    fixture.open_in("w", "c.fk2", Some("x"));
    fixture.logged("textDocument/didOpen", 3).await;
    fixture.settings.code.diagnostics_off = vec!["fake".into()];
    fixture.settings_changed();
    fixture.settings.code.diagnostics_off.clear();
    fixture.settings_changed();
    fixture.logged("textDocument/didOpen", 5).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Each `.fk` file closed and opened once, at its own server; the `.fk2` one left alone.
    let closed = fixture.logged("textDocument/didClose", 2).await;
    let mut uris: Vec<String> = (closed.iter())
        .map(|c| c["textDocument"]["uri"].as_str().unwrap().to_owned())
        .collect();
    uris.sort();
    let file =
        |worktree: &str, path: &str| lsp::uri(&format!("{}/{path}", fixture.worktree(worktree)));
    let mut expected = vec![file("w", "a.fk"), file("v", "b.fk")];
    expected.sort();
    assert_eq!(uris, expected);
    assert_eq!(fixture.logged("textDocument/didOpen", 5).await.len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn turned_on_again_a_push_only_servers_files_are_sent_anew_so_it_pushes() {
    let mut fixture = Fixture::new(&["push=1"]);
    fixture.open("a.fk", "abc\ndef\n");
    assert_eq!(fixture.diagnostics().await.3, fake_items(1));
    fixture.settings.code.diagnostics_off = vec!["fake".into()];
    fixture.settings_changed();
    assert_eq!(fixture.diagnostics().await.3, []);
    // Another setting changed while they are off: nothing is sent anew.
    fixture.settings.code.idle_minutes = 20;
    fixture.settings_changed();
    fixture.no_diagnostics().await;
    assert_eq!(fixture.logged("textDocument/didOpen", 1).await.len(), 1);
    // On again: closed and opened at its server, which pushes them again, no edit needed (an
    // empty push first, for the close, as pyright does).
    fixture.settings.code.diagnostics_off.clear();
    fixture.settings_changed();
    let mut again = fixture.diagnostics().await;
    while again.3.is_empty() {
        again = fixture.diagnostics().await;
    }
    assert_eq!(again, (1, "a.fk".into(), 0, fake_items(1)));
    let closed = fixture.logged("textDocument/didClose", 1).await;
    let opened = fixture.logged("textDocument/didOpen", 2).await;
    assert_eq!(
        closed[0]["textDocument"]["uri"],
        opened[1]["textDocument"]["uri"]
    );
    assert!(
        opened[1]["textDocument"]["version"].as_i64()
            > opened[0]["textDocument"]["version"].as_i64()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_that_does_not_fit_takes_the_files_diagnostics_away() {
    let mut fixture = Fixture::new(&["push=1"]);
    fixture.open("a.fk", "abc\ndef\n");
    assert_eq!(fixture.diagnostics().await.3, fake_items(1));
    assert!(fixture.edit(1, &[(99, 99, "x")]).is_err());
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 1, Vec::new())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_progress_end_with_none_begun_asks_for_nothing_again() {
    let mut fixture = Fixture::new(&["pull=1"]);
    fixture.open("a.fk", "abc\ndef\n");
    assert_eq!(fixture.diagnostics().await.3, fake_items(1));
    let key = (fixture.worktree("w"), "fake".to_owned());
    let generation = fixture.manager.state().servers[&key].generation;
    fixture.manager.handle(Event::Progress {
        key,
        generation,
        text: None,
    });
    fixture.no_diagnostics().await;
    assert_eq!(fixture.logged("textDocument/diagnostic", 1).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_says_it_serves_no_diagnostics_is_never_asked() {
    let mut fixture = Fixture::new(&["pull-false"]);
    fixture.open("a.fk", "abc");
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    fixture.logged("textDocument/didChange", 1).await;
    fixture.no_diagnostics().await;
    let log = log_lines(&fixture.log());
    assert!(log.iter().all(|l| l["method"] != "textDocument/diagnostic"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_pushes_only_for_its_own_worktrees_files_of_its_language() {
    let mut fixture = Fixture::new(&[]);
    // A worktree inside `w` (`.claude/worktrees/x`), allowed, its own server.
    let nested = "w/.claude/worktrees/x";
    std::fs::create_dir_all(fixture.dir.path().join(nested)).unwrap();
    let project = ProjectSettings {
        code: Some(true),
        ..Default::default()
    };
    fixture
        .settings
        .projects
        .insert(fixture.worktree(nested), project);
    // Another language in `w`, at a server of its own.
    let mut other = fixture.settings.code.servers[0].clone();
    other.language = "fake2".into();
    other.files = vec!["*.fk2".into()];
    let file =
        |worktree: &str, path: &str| lsp::uri(&format!("{}/{path}", fixture.worktree(worktree)));
    let targets = [file(nested, "b.fk"), file("w", "c.fk2"), file("w", "d.fk")];
    let args = &mut fixture.settings.code.servers[0].args;
    args.extend(targets.iter().map(|uri| format!("push-uri={uri}")));
    fixture.settings.code.servers.push(other);
    fixture.open_in(nested, "b.fk", Some("abc"));
    fixture.logged("textDocument/didOpen", 1).await;
    fixture.open_in("w", "c.fk2", Some("abc"));
    fixture.logged("textDocument/didOpen", 2).await;
    fixture.open_in("w", "d.fk", Some("abc"));
    fixture.logged("textDocument/didOpen", 3).await;
    // `w`'s server, on `a.fk`, pushes for all three: only its own worktree's and language's
    // file is taken.
    fixture.open_in("w", "a.fk", Some("abc"));
    assert_eq!(fixture.diagnostics().await.1, "d.fk");
    fixture.no_diagnostics().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_failed_while_indexing_is_asked_again_once_it_ends() {
    let mut fixture = Fixture::new(&["pull=2", "indexing"]);
    fixture.open("a.fk", "abc\ndef\n");
    // The first is refused ("still indexing"), then the server ends its progress.
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 0, fake_items(2))
    );
    assert_eq!(fixture.logged("textDocument/diagnostic", 2).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pulled_answer_after_diagnostics_were_turned_off_is_dropped() {
    let mut fixture = Fixture::new(&["pull=1", "pull-wait"]);
    fixture.open("a.fk", "abc\ndef\n");
    fixture.logged("textDocument/diagnostic", 1).await;
    fixture.settings.code.diagnostics_off = vec!["fake".into()];
    fixture.settings_changed();
    tokio::time::sleep(Duration::from_millis(700)).await;
    fixture.no_diagnostics().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_names_its_file_however_the_server_escapes_it() {
    // `(`, `)` and ` ` left unescaped, as rust-analyzer writes some of them.
    let mut fixture = Fixture::new(&["push=1", "raw-uri"]);
    fixture.open("a (old).fk", "abc\ndef\n");
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a (old).fk".into(), 0, fake_items(1))
    );
    assert_eq!(
        super::diagnostics::decoded("a%20%28b%29%zz%4"),
        b"a (b)%zz%4"
    );
    assert_eq!(super::diagnostics::decoded("%C3%A9"), "é".as_bytes());
    // Two hex digits after anything but `%` stay as they are.
    assert_eq!(super::diagnostics::decoded("x41%41"), b"x41A");
    // `+F` is no number of two hex digits.
    assert_eq!(super::diagnostics::decoded("%+41"), b"%+41");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_opened_again_never_repeats_a_version_a_late_push_is_about() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "abc");
    fixture.status(CodeState::Ready).await;
    fixture.logged("textDocument/didOpen", 1).await;
    let id = (fixture.worktree("w"), "a.fk".to_owned());
    let first = fixture.manager.state().docs[&id].version;
    // Opened again (a reload): a version above any the file had.
    fixture.open("a.fk", "xyz");
    fixture.logged("textDocument/didOpen", 2).await;
    let again = fixture.manager.state().docs[&id].version;
    assert!(again > first, "{again} after {first}");
    let key = (fixture.worktree("w"), "fake".to_owned());
    let generation = fixture.manager.state().servers[&key].generation;
    let file = lsp::uri(&format!("{}/a.fk", fixture.worktree("w")));
    let push = |version: i64| Event::Notified {
        key: key.clone(),
        generation,
        method: "textDocument/publishDiagnostics".into(),
        params: json!({
            "uri": file,
            "version": version,
            "diagnostics": [{"range": {"start": {"line": 0, "character": 0},
                                       "end": {"line": 0, "character": 1}}, "message": "m"}],
        }),
    };
    // About the text before: nobody's; about this one: sent.
    fixture.manager.handle(push(first));
    fixture.no_diagnostics().await;
    fixture.manager.handle(push(again));
    assert_eq!(fixture.diagnostics().await.3.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pulled_answer_about_a_text_since_changed_is_dropped() {
    let mut fixture = Fixture::new(&["pull=1", "pull-wait"]);
    fixture.open("a.fk", "abc\ndef\n");
    // Asked about seq 0; changed while the server thinks.
    fixture.logged("textDocument/diagnostic", 1).await;
    assert_eq!(fixture.edit(1, &[(8, 8, "x")]), Ok(()));
    let started = Instant::now();
    assert_eq!(
        fixture.diagnostics().await,
        (1, "a.fk".into(), 1, fake_items(1))
    );
    // The first answer (500 ms in) was dropped: this is the second, and the last.
    assert!(started.elapsed() >= Duration::from_millis(700));
    tokio::time::sleep(Duration::from_millis(500)).await;
    fixture.no_diagnostics().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_diagnostics_to_serve_is_never_asked_for_them() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "abc");
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    fixture.logged("textDocument/didChange", 1).await;
    fixture.no_diagnostics().await;
    let log = log_lines(&fixture.log());
    assert!(log.iter().all(|l| l["method"] != "textDocument/diagnostic"));
    // A pull outlived by its file, or by a later change, asks nothing.
    let id = (fixture.worktree("w"), "a.fk".to_owned());
    fixture.manager.pull(&id, 99).await;
    fixture
        .manager
        .pull(&("w".into(), "gone.fk".into()), 0)
        .await;
    // One its server cannot be asked about (a text it may not see): nothing.
    fixture.open_in("v", "c.fk", None);
    let unseen = (fixture.worktree("v"), "c.fk".to_owned());
    fixture.manager.pull(&unseen, 0).await;
    fixture.no_diagnostics().await;
}

/// The answer to `find_occurrences` `id` of session 1 at `seq`, about the offset `at` of
/// `a.fk` in `w` (30.2b).
async fn occurrences(fixture: &Fixture, seq: u64, at: u32, id: u64) -> Option<Control> {
    let w = fixture.worktree("w");
    fixture
        .manager
        .occurrences((1, seq), (&w, "a.fk"), at, id)
        .await
}

fn text_matches(id: u64) -> Option<Control> {
    Some(Control::Occurrences {
        id,
        ranges: vec![],
        source: hive_protocol::CodeSource::Text,
    })
}

fn ranges_of(answer: Option<Control>) -> Vec<(u32, u32)> {
    match answer {
        Some(Control::Occurrences {
            ranges,
            source: hive_protocol::CodeSource::Server,
            ..
        }) => ranges.iter().map(|r| (r.from, r.to)).collect(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn occurrences_come_from_the_server_as_offsets_of_the_text() {
    let mut fixture = Fixture::new(&["highlight"]);
    // Not open: the editor finds text matches.
    assert_eq!(occurrences(&fixture, 0, 0, 1).await, text_matches(1));
    fixture.open("a.fk", "ab\r\ncdef");
    // Not ready yet.
    assert_eq!(occurrences(&fixture, 0, 0, 2).await, text_matches(2));
    fixture.status(CodeState::Ready).await;
    // Offset 5 is line 1, character 1 (`\r\n` one break); the server's line 99 is no range.
    let answer = occurrences(&fixture, 0, 5, 3).await;
    assert!(matches!(answer, Some(Control::Occurrences { id: 3, .. })));
    assert_eq!(ranges_of(answer), vec![(5, 8), (0, 1)]);
    let asked = fixture.logged("textDocument/documentHighlight", 1).await;
    assert_eq!(asked[0]["position"], json!({"line": 1, "character": 1}));
    assert!(asked[0]["textDocument"]["uri"].is_string());
    // About another text than the one there now: no answer.
    assert_eq!(occurrences(&fixture, 1, 0, 4).await, None);
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    let edited = occurrences(&fixture, 1, 0, 5).await;
    assert_eq!(ranges_of(edited), vec![(0, 3), (0, 1)]);
    // Past the end: at the end (line 1, character 4: its range runs past the line).
    let end = occurrences(&fixture, 1, u32::MAX, 6).await;
    assert_eq!(ranges_of(end), vec![(0, 1)]);
    // Another session's text, or a file no server may see.
    let w = fixture.worktree("w");
    let other = fixture.manager.occurrences((2, 0), (&w, "a.fk"), 0, 7);
    assert_eq!(other.await, text_matches(7));
    fixture.open_in("w", "b.fk", None);
    let binary = fixture.manager.occurrences((1, 0), (&w, "b.fk"), 0, 8);
    assert_eq!(binary.await, text_matches(8));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_highlights_leaves_text_matches() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "ab");
    fixture.status(CodeState::Ready).await;
    assert_eq!(occurrences(&fixture, 0, 0, 1).await, text_matches(1));
    fixture.logged("textDocument/didOpen", 1).await;
    let log = log_lines(&fixture.log());
    assert!(
        !(log.iter()).any(|l| l["method"] == "textDocument/documentHighlight"),
        "never asked"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn occurrences_cancelled_are_not_answered_and_at_most_1000_are_kept() {
    let mut fixture = Fixture::new(&["highlight-slow"]);
    fixture.open("a.fk", "ab");
    fixture.status(CodeState::Ready).await;
    let asking = fixture.manager.clone();
    let w = fixture.worktree("w");
    let slow = tokio::spawn(async move { asking.occurrences((1, 0), (&w, "a.fk"), 0, 9).await });
    fixture.logged("textDocument/documentHighlight", 1).await;
    fixture.manager.cancel((1, 9));
    assert_eq!(slow.await.unwrap(), None);
    let cancelled = fixture.logged("$/cancelRequest", 1).await;
    let asked = (log_lines(&fixture.log()).into_iter())
        .find(|l| l["method"] == "textDocument/documentHighlight")
        .map(|l| l["id"].clone());
    assert_eq!(Some(cancelled[0]["id"].clone()), asked);

    let mut many = Fixture::new(&["highlight-many"]);
    many.open("a.fk", "ab");
    many.status(CodeState::Ready).await;
    let ranges = ranges_of(occurrences(&many, 0, 0, 1).await);
    assert_eq!(ranges.len(), hive_protocol::OCCURRENCES_LIMIT);
    assert!(ranges.iter().all(|&r| r == (0, 1)));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_about_a_text_edited_or_closed_meanwhile_is_dropped() {
    let mut fixture = Fixture::new(&["highlight-late"]);
    fixture.open("a.fk", "ab");
    fixture.status(CodeState::Ready).await;
    let w = fixture.worktree("w");
    let ask = |seq: u64, id: u64| {
        let (asking, w) = (fixture.manager.clone(), w.clone());
        tokio::spawn(async move { asking.occurrences((1, seq), (&w, "a.fk"), 0, id).await })
    };
    let late = ask(0, 1);
    fixture.logged("textDocument/documentHighlight", 1).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    assert_eq!(late.await.unwrap(), None);
    let late = ask(1, 2);
    fixture.logged("textDocument/documentHighlight", 2).await;
    fixture.manager.close(1, &w, "a.fk");
    assert_eq!(late.await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hover_is_the_servers_text_as_markdown_clipped_with_its_range() {
    let mut fixture = Fixture::new(&["hover"]);
    let w = fixture.worktree("w");
    let manager = fixture.manager.clone();
    let hover = |seq, at| manager.hover((1, seq), (&w, "a.fk"), at, 9);
    // No file open: nothing.
    assert_eq!(hover(0, 0).await, (String::new(), None));
    fixture.open("a.fk", "x0\nx1y\nz2\nw3\nv4\n");
    fixture.status(CodeState::Ready).await;
    let none = |markdown: &str| (markdown.to_owned(), None);
    assert_eq!(hover(0, 0).await, none("**x**: number"));
    let asked = fixture.logged("textDocument/hover", 1).await;
    let uri = lsp::uri(&format!("{w}/a.fk"));
    assert_eq!(
        asked[0],
        json!({"position": {"line": 0, "character": 0}, "textDocument": {"uri": uri}})
    );
    let listed = "A *value*\n\n```rust\nlet x: u8\n```".to_owned();
    assert_eq!(
        hover(0, 4).await,
        (listed, Some(CodeRange { from: 4, to: 6 }))
    );
    assert_eq!(hover(0, 7).await, none("a \\< b"));
    let (big, range) = hover(0, 10).await;
    assert_eq!((big.len(), range), (HOVER_LIMIT / 3 * 3, None));
    assert!(big.chars().all(|c| c == '€'));
    // A range past the text is left out; an error (line 5) is nothing.
    assert_eq!(hover(0, 13).await, none("far"));
    assert_eq!(hover(0, 16).await, none(""));
    // Asked about an older text: nothing, and the server is not asked.
    assert_eq!(fixture.edit(1, &[(0, 0, "a")]), Ok(()));
    assert_eq!(hover(0, 1).await, none(""));
    assert_eq!(fixture.logged("textDocument/hover", 6).await.len(), 6);
    // Cancelled before it started (30.2b): nothing, and the server is not asked.
    fixture.manager.cancel((1, 9));
    assert_eq!(hover(1, 1).await, none(""));
    assert_eq!(fixture.logged("textDocument/hover", 6).await.len(), 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn occurrences_a_server_does_not_give_in_time_are_text_matches() {
    let config = Config {
        query_time: Duration::from_millis(300),
        ..config()
    };
    let mut fixture = Fixture::with(&["highlight-slow"], config);
    fixture.open("a.fk", "ab");
    fixture.status(CodeState::Ready).await;
    assert_eq!(occurrences(&fixture, 0, 0, 1).await, text_matches(1));
    fixture.logged("$/cancelRequest", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cannot_hover_is_never_asked() {
    let mut fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let hover = fixture.manager.hover((1, 0), (&w, "a.fk"), 0, 1);
    assert_eq!(hover.await, (String::new(), None));
    let _ = fixture
        .manager
        .request((1, 0), (&w, "a.fk"), "test/echo", Map::new(), None)
        .await;
    let log = log_lines(&fixture.log());
    assert!(log.iter().all(|l| l["method"] != "textDocument/hover"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hovers_range_is_taken_only_inside_the_text_it_was_asked_about() {
    let fixture = Fixture::new(&["hover"]);
    let w = fixture.worktree("w");
    fixture.open("a.fk", "ab\ncd");
    let range = |seq, start: (u32, u32), end: (u32, u32)| {
        let at = |(line, character)| json!({"line": line, "character": character});
        let value = json!({"start": at(start), "end": at(end)});
        fixture.manager.hover_range((1, seq), (&w, "a.fk"), &value)
    };
    let empty = Some(CodeRange { from: 4, to: 4 });
    assert_eq!(range(0, (1, 1), (1, 1)), empty);
    assert_eq!(range(0, (1, 1), (0, 1)), None);
    assert_eq!(range(0, (0, 0), (2, 0)), None);
    assert_eq!(range(1, (0, 0), (0, 1)), None);
    let other = fixture
        .manager
        .hover_range((2, 0), (&w, "a.fk"), &json!({}));
    assert_eq!(other, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_before_a_query_with_no_server_to_ask_ends_it_unanswered() {
    let fixture = Fixture::new(&["highlight", "hover"]);
    let w = fixture.worktree("w");
    // No file open: neither would reach a server, and neither answers.
    fixture.manager.cancel((1, 1));
    assert_eq!(occurrences(&fixture, 0, 0, 1).await, None);
    fixture.manager.cancel((1, 2));
    let hover = fixture.manager.hover((1, 0), (&w, "a.fk"), 0, 2);
    assert_eq!(hover.await, (String::new(), None));
    fixture.manager.cancel((1, 3));
    let refs = fixture
        .manager
        .locate((1, 0), (&w, "a.fk"), (0, 3), Kind::References);
    assert_eq!(refs.await, None);
    fixture.manager.cancel((1, 5));
    let outline = outline::ask(&fixture.manager, (1, 0), (&w, "a.fk"), 5);
    assert_eq!(outline.await, None);
    // Each cancel was used up: the same ids would start.
    for id in [1, 2, 3, 5] {
        let ran = fixture.manager.run_query((1, id), async { id });
        assert_eq!(ran.await, Some(id));
    }
    // Without a cancel, the editor's text matches.
    assert_eq!(occurrences(&fixture, 0, 0, 4).await, text_matches(4));
    assert!(fixture.manager.state().queries.idle());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_query_dropped_while_it_waits_is_forgotten() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let (asking, w) = (fixture.manager.clone(), fixture.worktree("w"));
    let slow = tokio::spawn(async move {
        let asked = asking.request((1, 0), (&w, "a.fk"), "test/slow", Map::new(), Some(5));
        asked.await
    });
    fixture.logged("test/slow", 1).await;
    assert!(!fixture.manager.state().queries.idle());
    slow.abort();
    assert!(slow.await.unwrap_err().is_cancelled());
    assert!(fixture.manager.state().queries.idle());
    // A work of its own (the text search) too: dropped, done or cancelled, before it starts too.
    let (running, manager) = (fixture.manager.clone(), fixture.manager.clone());
    let search = tokio::spawn(async move {
        manager
            .run_query((1, 6), std::future::pending::<()>())
            .await
    });
    wait_for(|| !running.state().queries.idle()).await;
    search.abort();
    assert!(search.await.unwrap_err().is_cancelled());
    assert!(fixture.manager.state().queries.idle());
    let done = fixture.manager.run_query((1, 7), async { 3 });
    assert_eq!(done.await, Some(3));
    assert!(fixture.manager.state().queries.idle());
    let canceller = fixture.manager.clone();
    let cancelled = fixture.manager.run_query((1, 8), async move {
        canceller.cancel((1, 8));
        std::future::pending::<()>().await
    });
    assert_eq!(cancelled.await, None);
    fixture.manager.cancel((1, 9));
    // Cancelled before it starts: no answer, and its cancel is used up.
    assert_eq!(fixture.manager.run_query((1, 9), async {}).await, None);
    assert_eq!(fixture.manager.run_query((1, 9), async {}).await, Some(()));
    assert!(fixture.manager.state().queries.idle());
}

/// `find_references` or `find_definition` `id` of session 1 at `seq`, about the offset `at` of
/// `a.fk` in `w` (30.3).
async fn locate(fixture: &Fixture, seq: u64, at: u32, id: u64, kind: Kind) -> Option<Located> {
    let w = fixture.worktree("w");
    let place = (w.as_str(), "a.fk");
    fixture
        .manager
        .locate((1, seq), place, (at, id), kind)
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn references_and_definitions_come_from_the_server_as_it_said() {
    let mut fixture = Fixture::new(&["references"]);
    let w = PathBuf::from(fixture.worktree("w"));
    assert_eq!(
        locate(&fixture, 0, 0, 1, Kind::References).await,
        Some(Located::NoServer)
    );
    fixture.open("a.fk", "ab\ncdef\nx\n");
    fixture.status(CodeState::Ready).await;
    let place = |path: PathBuf, line, (from, to)| Location {
        path,
        start: text::Position {
            line,
            character: from,
        },
        end: text::Position {
            line,
            character: to,
        },
    };
    let found = locate(&fixture, 0, 4, 2, Kind::References).await;
    let expected = vec![
        place(w.join("a.fk"), 1, (1, 4)),
        place(w.join("b.fk"), 0, (0, 2)),
        place(w.join("../out.fk"), 0, (0, 1)),
        place(w.join("a.fk"), 99, (0, 1)),
    ];
    assert_eq!(found, Some(Located::Server(expected, false)));
    let asked = fixture.logged("textDocument/references", 1).await;
    assert_eq!(asked[0]["position"], json!({"line": 1, "character": 1}));
    assert_eq!(asked[0]["context"], json!({"includeDeclaration": true}));
    let found = locate(&fixture, 0, 0, 3, Kind::Definition).await;
    let one = vec![place(w.join("b.fk"), 1, (4, 5))];
    assert_eq!(found, Some(Located::Server(one, false)));
    let found = locate(&fixture, 0, 3, 4, Kind::Definition).await;
    let two = vec![
        place(w.join("../out.fk"), 0, (3, 4)),
        place(w.join("b.fk"), 0, (0, 1)),
    ];
    assert_eq!(found, Some(Located::Server(two, false)));
    let link = locate(&fixture, 0, 8, 5, Kind::Definition).await;
    let linked = vec![place(w.join("../link.fk"), 0, (0, 1))];
    assert_eq!(link, Some(Located::Server(linked, false)));
    let none = locate(&fixture, 0, 10, 5, Kind::Definition).await;
    assert_eq!(none, Some(Located::Server(vec![], false)));
    // About an older text: said so, and the server is not asked.
    let older = locate(&fixture, 1, 0, 6, Kind::Definition).await;
    assert_eq!(older, Some(Located::Outdated));
    assert_eq!(fixture.logged("textDocument/definition", 4).await.len(), 4);
    // The text the server answered about.
    let buffer = fixture.manager.buffer(&fixture.worktree("w"), "a.fk");
    assert_eq!(buffer.as_deref(), Some("ab\ncdef\nx\n"));
    assert_eq!(fixture.manager.buffer(&fixture.worktree("w"), "b.fk"), None);

    let mut many = Fixture::new(&["references-many"]);
    many.open("a.fk", "ab");
    many.status(CodeState::Ready).await;
    let Some(Located::Server(found, more)) = locate(&many, 0, 0, 1, Kind::References).await else {
        panic!("no references");
    };
    assert_eq!((found.len(), more), (hive_protocol::REFERENCES_LIMIT, true));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_references_is_never_asked_and_one_cancelled_is_not_answered() {
    let mut fixture = Fixture::new(&[]);
    fixture.open("a.fk", "ab");
    fixture.status(CodeState::Ready).await;
    for kind in [Kind::References, Kind::Definition] {
        let found = locate(&fixture, 0, 0, 1, kind).await;
        assert_eq!(found, Some(Located::NoServer), "{kind:?}");
    }
    let log = log_lines(&fixture.log());
    assert!(log.iter().all(|l| l["method"] != "textDocument/references"));

    let mut slow = Fixture::new(&["references-slow"]);
    slow.open("a.fk", "ab");
    slow.status(CodeState::Ready).await;
    let (asking, w) = (slow.manager.clone(), slow.worktree("w"));
    let asked = tokio::spawn(async move {
        let place = (w.as_str(), "a.fk");
        asking.locate((1, 0), place, (0, 9), Kind::References).await
    });
    slow.logged("textDocument/references", 1).await;
    slow.manager.cancel((1, 9));
    assert_eq!(asked.await.unwrap(), None);
    slow.logged("$/cancelRequest", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn references_about_a_text_edited_or_closed_while_the_server_answered_are_outdated() {
    let mut fixture = Fixture::new(&["references-late"]);
    fixture.open("a.fk", "ab");
    fixture.status(CodeState::Ready).await;
    let w = fixture.worktree("w");
    let ask = |seq: u64, id: u64| {
        let (asking, w) = (fixture.manager.clone(), w.clone());
        tokio::spawn(async move {
            let place = (w.as_str(), "a.fk");
            asking
                .locate((1, seq), place, (0, id), Kind::References)
                .await
        })
    };
    let late = ask(0, 1);
    fixture.logged("textDocument/references", 1).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "x")]), Ok(()));
    assert_eq!(late.await.unwrap(), Some(Located::Outdated));
    let late = ask(1, 2);
    fixture.logged("textDocument/references", 2).await;
    fixture.manager.close(1, &w, "a.fk");
    assert_eq!(late.await.unwrap(), Some(Located::Outdated));
}

#[tokio::test(flavor = "multi_thread")]
async fn references_a_server_fails_or_gives_too_late_are_text_matches() {
    let config = Config {
        query_time: Duration::from_millis(300),
        ..config()
    };
    let mut fixture = Fixture::with(&["references-slow"], config);
    fixture.open("a.fk", "ab");
    fixture.status(CodeState::Ready).await;
    let found = locate(&fixture, 0, 0, 1, Kind::References).await;
    assert_eq!(found, Some(Located::NoServer));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_paths_a_definition_named_are_the_sessions_own_up_to_their_most() {
    let fixture = Fixture::new(&[]);
    let path = |i: usize| PathBuf::from(format!("/lib/{i}.rs"));
    fixture.manager.name(1, vec![path(0), path(1)]);
    assert!(fixture.manager.named(1, &path(0)));
    assert!(!fixture.manager.named(2, &path(0)));
    assert!(!fixture.manager.named(1, &path(2)));
    // Named again, it is the latest: the oldest others go first.
    fixture.manager.name(1, vec![path(0)]);
    fixture
        .manager
        .name(1, (2..=references::NAMED).map(path).collect());
    assert!(!fixture.manager.named(1, &path(1)));
    assert!(fixture.manager.named(1, &path(0)));
    assert!(fixture.manager.named(1, &path(references::NAMED)));
    fixture.manager.forget_session(1);
    assert!(!fixture.manager.named(1, &path(0)));
}

/// The outline (30.4c) of `a.fk`, asked of a server started with `modes`.
async fn outline_of(modes: &[&str]) -> Control {
    let mut fixture = Fixture::new(modes);
    let w = fixture.worktree("w");
    // Lines of 10 characters: `line`:`character` is at `line * 11 + character`.
    fixture.open("a.fk", &"0123456789\n".repeat(5002));
    fixture.status(CodeState::Ready).await;
    outline::ask(&fixture.manager, (1, 0), (&w, "a.fk"), 4)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_servers_outline_is_its_tree_or_list_flattened_and_capped() {
    use hive_protocol::{CODE_SYMBOLS, CodeSymbol, SymbolKind};
    let at = |name: &str, kind, line: u32, character: u32, depth| CodeSymbol {
        name: name.into(),
        kind,
        at: line * 11 + character,
        depth,
    };
    let Control::Symbols { id, items, .. } = outline_of(&["symbols"]).await else {
        panic!("no symbols");
    };
    assert_eq!(id, 4);
    assert_eq!(
        items,
        [
            at("Outer", SymbolKind::Class, 0, 6, 0),
            at("inner", SymbolKind::Method, 1, 4, 1),
            at("free", SymbolKind::Function, 3, 9, 0),
        ]
    );
    let Control::Symbols { items, .. } = outline_of(&["symbols", "symbols-flat"]).await else {
        panic!("no symbols");
    };
    assert_eq!(
        items,
        [
            at("Outer", SymbolKind::Class, 0, 2, 0),
            at("inner", SymbolKind::Method, 1, 2, 0),
            at("free", SymbolKind::Function, 3, 2, 0),
        ]
    );
    let Control::Symbols {
        items, truncated, ..
    } = outline_of(&["symbols", "symbols-many"]).await
    else {
        panic!("no symbols");
    };
    assert!(truncated);
    assert_eq!(items.len(), CODE_SYMBOLS);
    let last = at("v4998", SymbolKind::Variable, 4999, 4, 1);
    assert_eq!(items[CODE_SYMBOLS - 1], last);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outline_asked_about_an_older_text_says_so() {
    let mut fixture = Fixture::new(&["symbols"]);
    let w = fixture.worktree("w");
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    // A file no server may see, or another session's: no server for it.
    fixture.open_in("w", "b.fk", None);
    for (session, path) in [(1, "b.fk"), (2, "a.fk")] {
        let asked = outline::ask(&fixture.manager, (session, 0), (&w, path), 4).await;
        let Some(Control::Symbols { error, .. }) = asked else {
            panic!("no symbols");
        };
        assert_eq!(error.as_deref(), Some("No language server for this file"));
    }
    assert_eq!(fixture.edit(1, &[(0, 0, "y")]), Ok(()));
    let asked = outline::ask(&fixture.manager, (1, 0), (&w, "a.fk"), 5)
        .await
        .unwrap();
    let Control::Symbols { items, error, .. } = asked else {
        panic!("no symbols");
    };
    assert!(items.is_empty());
    let changed = "The file changed while its outline was asked for";
    assert_eq!(error.as_deref(), Some(changed));
    // The server was never asked.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let asked = log_lines(&fixture.log());
    assert!(!asked.iter().any(|l| l["method"] == outline::METHOD));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outline_whose_text_moved_on_before_the_answer_says_so() {
    let mut fixture = Fixture::new(&["symbols", "symbols-slow"]);
    let w = fixture.worktree("w");
    fixture.open("a.fk", &"0123456789\n".repeat(5));
    fixture.status(CodeState::Ready).await;
    let manager = fixture.manager.clone();
    let place = w.clone();
    let asked =
        tokio::spawn(async move { outline::ask(&manager, (1, 0), (&place, "a.fk"), 6).await });
    // Asked at 0; an edit lands while the server takes 500 ms to answer.
    fixture.logged(outline::METHOD, 1).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "y")]), Ok(()));
    let Some(Control::Symbols { items, error, .. }) = asked.await.unwrap() else {
        panic!("no symbols");
    };
    assert!(items.is_empty());
    let changed = "The file changed while its outline was asked for";
    assert_eq!(error.as_deref(), Some(changed));
    // `cancel_query` while the server takes its time: no answer at all.
    let manager = fixture.manager.clone();
    let place = w.clone();
    let asked =
        tokio::spawn(async move { outline::ask(&manager, (1, 1), (&place, "a.fk"), 9).await });
    fixture.logged(outline::METHOD, 2).await;
    fixture.manager.cancel((1, 9));
    assert_eq!(asked.await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_lists_no_symbols_is_not_asked_for_them() {
    let mut fixture = Fixture::new(&[]);
    let w = fixture.worktree("w");
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let asked = outline::ask(&fixture.manager, (1, 0), (&w, "a.fk"), 7)
        .await
        .unwrap();
    let Control::Symbols { items, error, .. } = asked else {
        panic!("no symbols");
    };
    assert!(items.is_empty());
    assert_eq!(error.as_deref(), Some("No language server for this file"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let asked = log_lines(&fixture.log());
    assert!(!asked.iter().any(|l| l["method"] == outline::METHOD));
    // Not open: the request says why, as before.
    let other = outline::ask(&fixture.manager, (1, 0), (&w, "b.fk"), 8)
        .await
        .unwrap();
    let Control::Symbols { error, .. } = other else {
        panic!("no symbols");
    };
    assert_eq!(error.as_deref(), Some("No language server for this file"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outline_asked_before_its_server_is_up_says_it_is_not_ready() {
    let fixture = Fixture::new(&["symbols", "slow-init"]);
    let w = fixture.worktree("w");
    fixture.open("a.fk", "x");
    let asked = outline::ask(&fixture.manager, (1, 0), (&w, "a.fk"), 10)
        .await
        .unwrap();
    let Control::Symbols { error, .. } = asked else {
        panic!("no symbols");
    };
    assert_eq!(
        error.as_deref(),
        Some("The language server is not ready yet")
    );
}

/// The text completions are asked about (31.5): the fake server answers by line.
const TYPED: &str = "x cons\nab.\nc\nq\nr\n";

/// `complete` `id` of session 1 at `seq`, at the offset `at` of `a.fk`.
async fn complete(
    fixture: &Fixture,
    seq: u64,
    at: u32,
    id: u64,
    explicit: bool,
) -> Option<Control> {
    let w = fixture.worktree("w");
    let place = (w.as_str(), "a.fk");
    fixture
        .manager
        .complete((1, seq), place, (at, id), explicit)
        .await
}

/// `resolve_completion` `id` of session 1 at `seq`: item `index` of the completion `of`.
async fn resolve(fixture: &Fixture, seq: u64, (of, index): (u64, u32), id: u64) -> Option<Control> {
    let w = fixture.worktree("w");
    let place = (w.as_str(), "a.fk");
    let asked = fixture
        .manager
        .resolve_completion((1, seq), place, (of, index), id);
    asked.await
}

fn change(from: u32, to: u32, text: &str) -> CodeChange {
    let text = text.to_owned();
    CodeChange { from, to, text }
}

fn item(label: &str, detail: Option<&str>, edit: CodeChange) -> CompletionItem {
    CompletionItem {
        label: label.to_owned(),
        detail: detail.map(str::to_owned),
        edit,
        edits: Vec::new(),
    }
}

fn completions(
    id: u64,
    from: u32,
    items: Vec<CompletionItem>,
    incomplete: bool,
) -> Option<Control> {
    Some(Control::Completions {
        id,
        from,
        items,
        incomplete,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn completions_are_the_servers_items_the_word_matches_in_its_order_as_offsets() {
    let mut fixture = Fixture::new(&["complete"]);
    fixture.open("a.fk", TYPED);
    fixture.status(CodeState::Ready).await;
    let typed = change(2, 6, "const");
    let mut import = item("consImport", None, change(2, 6, "consImport"));
    import.edits = vec![change(0, 0, "import x;\n")];
    let expected = vec![
        item("const", None, typed),
        item(
            "console",
            Some("var console: Console"),
            change(2, 6, "console"),
        ),
        item(
            "ConstantSourceNode",
            Some("interface ConstantSourceNode"),
            change(2, 6, "ConstantSourceNode"),
        ),
        item("consLog", None, change(2, 6, "console.log(msg)")),
        item("consEdit", None, change(2, 6, "constEdited")),
        import,
    ];
    assert_eq!(
        complete(&fixture, 0, 6, 1, false).await,
        completions(1, 2, expected, false)
    );
    let asked = fixture.logged("textDocument/completion", 1).await;
    let uri = lsp::uri(&format!("{}/a.fk", fixture.worktree("w")));
    let params = json!({"position": {"line": 0, "character": 6}, "context": {"triggerKind": 1},
        "textDocument": {"uri": uri}});
    assert_eq!(asked[0], params);
    // The items' raw values are kept for their docs, in the answer's order.
    {
        let state = fixture.manager.state();
        let kept = &state.completions[&1];
        let labels: Vec<&Value> = kept.items.iter().map(|item| &item["label"]).collect();
        let order = [
            "const",
            "console",
            "ConstantSourceNode",
            "consLog",
            "consEdit",
            "consImport",
        ];
        assert_eq!(labels, order.map(Value::from).iter().collect::<Vec<_>>());
        assert_eq!((kept.id, kept.path.as_str()), (1, "a.fk"));
    }
    // After a trigger character, the bare list's item at the cursor.
    let len = vec![item("len", Some("usize"), change(10, 10, "len"))];
    assert_eq!(
        complete(&fixture, 0, 10, 2, false).await,
        completions(2, 10, len, false)
    );
    let asked = fixture.logged("textDocument/completion", 2).await;
    let dot = json!({"triggerKind": 2, "triggerCharacter": "."});
    assert_eq!(asked[1]["context"], dot);
    // Nothing typed there: no question, unless the keymap asked.
    assert_eq!(
        complete(&fixture, 0, 7, 3, false).await,
        completions(3, 7, vec![], false)
    );
    let len = vec![item("len", Some("usize"), change(7, 7, "len"))];
    assert_eq!(
        complete(&fixture, 0, 7, 4, true).await,
        completions(4, 7, len, false)
    );
    assert_eq!(fixture.logged("textDocument/completion", 3).await.len(), 3);
    // 250 items: the first 200, and typing more asks again.
    let Some(Control::Completions {
        items, incomplete, ..
    }) = complete(&fixture, 0, 12, 5, false).await
    else {
        panic!("no completions");
    };
    assert_eq!((items.len(), incomplete), (COMPLETION_ITEMS, true));
    assert_eq!(
        (items[0].label.as_str(), items[199].label.as_str()),
        ("c000", "c199")
    );
    // An error, or `null`: nothing.
    assert_eq!(
        complete(&fixture, 0, 14, 6, false).await,
        completions(6, 13, vec![], false)
    );
    assert_eq!(
        complete(&fixture, 0, 16, 7, false).await,
        completions(7, 15, vec![], false)
    );
    // A cursor past the text is at its end.
    assert_eq!(
        complete(&fixture, 0, 999, 8, false).await,
        completions(8, 17, vec![], false)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_items_docs_and_import_come_from_resolving_it_or_from_the_list() {
    let mut fixture = Fixture::new(&["complete"]);
    fixture.open("a.fk", TYPED);
    fixture.status(CodeState::Ready).await;
    complete(&fixture, 0, 6, 1, false).await.unwrap();
    let doc = |markdown: &str, edits| {
        Some(Control::CompletionDoc {
            id: 2,
            markdown: markdown.to_owned(),
            edits,
        })
    };
    let resolved = "```fake\nresolved console\n```\n\nDocs of *console*";
    let import = vec![change(0, 0, "import console;\n")];
    assert_eq!(resolve(&fixture, 0, (1, 1), 2).await, doc(resolved, import));
    // Asked with the item alone, as the server gave it.
    let asked = fixture.logged("completionItem/resolve", 1).await;
    assert_eq!(asked[0]["label"], "console");
    assert_eq!(asked[0]["documentation"], "The console.");
    assert!(asked[0].get("textDocument").is_none());
    // A resolve the server fails: the list's own item (its import).
    let own = vec![change(0, 0, "import x;\n")];
    assert_eq!(resolve(&fixture, 0, (1, 5), 2).await, doc("", own));
    // Another completion's item, or one past its items: nothing.
    assert_eq!(resolve(&fixture, 0, (9, 1), 2).await, doc("", vec![]));
    assert_eq!(resolve(&fixture, 0, (1, 6), 2).await, doc("", vec![]));
    // Another session's completions are not this one's.
    let w = fixture.worktree("w");
    let other = fixture
        .manager
        .resolve_completion((2, 0), (&w, "a.fk"), (1, 1), 2);
    assert_eq!(other.await, doc("", vec![]));
    // Asked about an older text (the code review): its docs all the same, asked of the server
    // about the text as it is, without imports (places of a text gone).
    assert_eq!(fixture.edit(1, &[(17, 17, "z")]), Ok(()));
    let docs_only = Some(Control::CompletionDoc {
        id: 3,
        markdown: resolved.to_owned(),
        edits: Vec::new(),
    });
    assert_eq!(resolve(&fixture, 0, (1, 1), 3).await, docs_only);
    assert_eq!(fixture.logged("completionItem/resolve", 3).await.len(), 3);
    // The file closed: no docs, the server not asked; a session gone forgets its completion.
    fixture.manager.close(1, &w, "a.fk");
    let empty = Some(Control::CompletionDoc {
        id: 4,
        markdown: String::new(),
        edits: Vec::new(),
    });
    assert_eq!(resolve(&fixture, 1, (1, 1), 4).await, empty);
    fixture.manager.forget_session(1);
    assert!(fixture.manager.state().completions.is_empty());
    assert_eq!(
        log_lines(&fixture.log())
            .iter()
            .filter(|l| l["method"] == "completionItem/resolve")
            .count(),
        3
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_resolves_no_items_gives_the_lists_own_docs() {
    let mut fixture = Fixture::new(&["complete-noresolve"]);
    fixture.open("a.fk", TYPED);
    fixture.status(CodeState::Ready).await;
    complete(&fixture, 0, 6, 1, false).await.unwrap();
    let doc = Some(Control::CompletionDoc {
        id: 2,
        markdown: "```fake\nvar console: Console\n```\n\nThe console\\.".to_owned(),
        edits: Vec::new(),
    });
    assert_eq!(resolve(&fixture, 0, (1, 1), 2).await, doc);
    // No trigger characters: a `.` asks nothing.
    assert_eq!(
        complete(&fixture, 0, 10, 3, false).await,
        completions(3, 10, vec![], false)
    );
    let import = Some(Control::CompletionDoc {
        id: 4,
        markdown: String::new(),
        edits: vec![change(0, 0, "import x;\n")],
    });
    assert_eq!(resolve(&fixture, 0, (1, 5), 4).await, import);
    let log = log_lines(&fixture.log());
    assert!(log.iter().all(|l| l["method"] != "completionItem/resolve"));
    assert_eq!(fixture.logged("textDocument/completion", 1).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn more_matches_than_the_most_ask_again_even_when_some_were_left_out() {
    let mut fixture = Fixture::new(&["complete"]);
    fixture.open("a.fk", "\n\n\n\n\nd\ne\ng\n");
    fixture.status(CodeState::Ready).await;
    // 201 match, the first out of the text: 200 answered, and typing on asks again.
    let Some(Control::Completions {
        items, incomplete, ..
    }) = complete(&fixture, 0, 6, 1, false).await
    else {
        panic!("no completions");
    };
    assert_eq!((items.len(), incomplete), (COMPLETION_ITEMS, true));
    assert_eq!(items[0].label, "d001");
    // Exactly the most: whole.
    let Some(Control::Completions {
        items, incomplete, ..
    }) = complete(&fixture, 0, 8, 2, false).await
    else {
        panic!("no completions");
    };
    assert_eq!((items.len(), incomplete), (COMPLETION_ITEMS, false));
    // A few, but the server says its list is incomplete: asked again too.
    let one = vec![item("g", None, change(9, 10, "g"))];
    assert_eq!(
        complete(&fixture, 0, 10, 3, false).await,
        completions(3, 9, one, true)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cannot_complete_or_no_file_open_offers_nothing() {
    let mut fixture = Fixture::new(&[]);
    // No file open: nothing, at the cursor.
    assert_eq!(
        complete(&fixture, 0, 3, 1, true).await,
        completions(1, 3, vec![], false)
    );
    let empty = Some(Control::CompletionDoc {
        id: 2,
        markdown: String::new(),
        edits: Vec::new(),
    });
    assert_eq!(resolve(&fixture, 0, (1, 0), 2).await, empty);
    fixture.open("a.fk", TYPED);
    fixture.status(CodeState::Ready).await;
    assert_eq!(
        complete(&fixture, 0, 6, 3, true).await,
        completions(3, 2, vec![], false)
    );
    let log = log_lines(&fixture.log());
    assert!(log.iter().all(|l| l["method"] != "textDocument/completion"));
    assert!(fixture.manager.state().completions.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_completion_about_an_older_text_or_cancelled_is_not_answered() {
    let mut fixture = Fixture::new(&["complete-late"]);
    fixture.open("a.fk", TYPED);
    fixture.status(CodeState::Ready).await;
    let ask = |seq: u64, id: u64| {
        let (asking, w) = (fixture.manager.clone(), fixture.worktree("w"));
        tokio::spawn(async move {
            asking
                .complete((1, seq), (&w, "a.fk"), (6, id), false)
                .await
        })
    };
    // The text moved on while the server answered: dropped.
    let late = ask(0, 1);
    fixture.logged("textDocument/completion", 1).await;
    assert_eq!(fixture.edit(1, &[(17, 17, "z")]), Ok(()));
    assert_eq!(late.await.unwrap(), None);
    // Asked about an older text: not asked of the server.
    assert_eq!(complete(&fixture, 0, 6, 2, false).await, None);
    // Cancelled while it waits: its server told.
    let waiting = ask(1, 3);
    fixture.logged("textDocument/completion", 2).await;
    fixture.manager.cancel((1, 3));
    assert_eq!(waiting.await.unwrap(), None);
    fixture.logged("$/cancelRequest", 1).await;
    // Cancelled before it started: neither asked nor answered, and so its docs.
    fixture.manager.cancel((1, 4));
    assert_eq!(complete(&fixture, 1, 6, 4, false).await, None);
    fixture.manager.cancel((1, 5));
    assert_eq!(resolve(&fixture, 1, (3, 0), 5).await, None);
    assert_eq!(fixture.logged("textDocument/completion", 2).await.len(), 2);
    assert!(fixture.manager.state().queries.idle());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resolve_cancelled_while_it_waits_is_not_answered() {
    let mut fixture = Fixture::new(&["complete-late"]);
    fixture.open("a.fk", "x cons");
    fixture.status(CodeState::Ready).await;
    complete(&fixture, 0, 6, 1, false).await.unwrap();
    let (asking, w) = (fixture.manager.clone(), fixture.worktree("w"));
    let resolving = tokio::spawn(async move {
        asking
            .resolve_completion((1, 0), (&w, "a.fk"), (1, 0), 2)
            .await
    });
    fixture.logged("completionItem/resolve", 1).await;
    fixture.manager.cancel((1, 2));
    assert_eq!(resolving.await.unwrap(), None);
    // Its text moved on while it was asked: its docs all the same, without imports.
    let (asking, w) = (fixture.manager.clone(), fixture.worktree("w"));
    let resolving = tokio::spawn(async move {
        asking
            .resolve_completion((1, 0), (&w, "a.fk"), (1, 0), 3)
            .await
    });
    fixture.logged("completionItem/resolve", 2).await;
    assert_eq!(fixture.edit(1, &[(0, 0, "y")]), Ok(()));
    let docs = Control::CompletionDoc {
        id: 3,
        markdown: "```fake\nresolved const\n```\n\nDocs of *const*".to_owned(),
        edits: Vec::new(),
    };
    assert_eq!(resolving.await.unwrap(), Some(docs));
    assert!(fixture.manager.state().queries.idle());
}

/// The fixture's server's entry gone from the settings (a plugin turned off or its program
/// no longer granted, 31.2c), told to the manager.
fn revoke(fixture: &mut Fixture) {
    fixture.settings.code.servers.clear();
    fixture.settings_changed();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_whose_entry_is_gone_stops_and_a_file_opened_or_restart_never_starts_it() {
    let mut fixture = Fixture::new(&[]);
    fixture.settings.code.max_servers = 1;
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    // `w`'s stops for `v`'s, to start again once used.
    fixture.open_in("v", "b.fk", Some("y"));
    fixture.status(CodeState::Stopped).await;
    fixture.status(CodeState::Ready).await;
    revoke(&mut fixture);
    // Its open file is of no language now, as it answers when opened again.
    assert_eq!(fixture.status(CodeState::Unsupported).await, None);
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
    assert!(fixture.manager.state().servers.is_empty());
    // Neither the evicted one used again (its files are of no language now) nor "Restart"
    // starts it.
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Unsupported);
    let restarted = fixture
        .manager
        .restart(&fixture.worktree("v"), "fake", OsString::new());
    assert_eq!(
        restarted.as_ref().map(state_of),
        Some(CodeState::Unsupported)
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fixture.logged("initialize", 2).await.len(), 2);
    assert!(fixture.manager.state().servers.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crashed_server_whose_entry_is_gone_is_not_started_again_when_its_wait_ends() {
    let mut fixture = Fixture::new(&["crash"]);
    fixture.open("a.fk", "x");
    fixture.logged("initialize", 2).await;
    fixture.status(CodeState::Crashed).await;
    revoke(&mut fixture);
    fixture.status(CodeState::Unsupported).await;
    fixture.clock.advance(Duration::from_secs(60));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fixture.logged("initialize", 2).await.len(), 2);
    assert!(fixture.manager.state().servers.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_that_change_no_status_send_none() {
    let mut fixture = Fixture::new(&[]);
    // Not asked yet: the file's answer says so, and the same settings again say nothing (a
    // status sent then would come before another file's own answer).
    let w = fixture.worktree("w");
    fixture.settings.projects.remove(&w);
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Ask);
    fixture.settings_changed();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fixture.out.try_recv().is_err());
    // Allowed: what changed is told.
    let allowed = ProjectSettings {
        code: Some(true),
        ..Default::default()
    };
    fixture.settings.projects.insert(w, allowed);
    fixture.settings_changed();
    fixture.status(CodeState::Ready).await;
}

/// The language `plug` of the plugin `p` (38.21b), for `*.plug` files in folders with a
/// `plug.json`, served by the fake server as `plug-ls` of `<dir>/bin`, told `init` (which only
/// a manifest of Hive's may say).
fn plug(fixture: &Fixture) -> Languages {
    let bin = fixture.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    if !bin.join("plug-ls").exists() {
        std::os::unix::fs::symlink(fake_server(), bin.join("plug-ls")).unwrap();
    }
    let log = format!("log={}", fixture.log().display());
    let manifest = json!({
        "schema": 1, "api": "1.1", "id": "p", "name": "P", "version": "1.0.0",
        "permissions": {"process": ["plug-ls"]},
        "languages": [{
            "id": "plug", "name": "Plug", "files": ["*.plug", "*.fk"], "markers": ["plug.json"],
            "server": {"name": "plug-ls", "access": "project", "existing": ["plug-ls"],
                       "args": [log], "init": {"lint": true}},
        }],
    });
    let origin = crate::plugins::manifest::Origin::Shipped;
    let bytes = manifest.to_string();
    let (manifest, problems) = crate::plugins::manifest::parse_from(bytes.as_bytes(), origin);
    assert_eq!(problems, Vec::<String>::new());
    let plugged = languages::Plugged {
        plugin: "p".into(),
        plugin_name: "P".into(),
        shipped: false,
        language: manifest.unwrap().languages.remove(0),
    };
    let (languages, refused) = Languages::new(vec![plugged]);
    assert_eq!(refused, []);
    fixture.manager.set_languages(languages.clone());
    let path = bin.into_os_string();
    fixture.manager.settings_changed(&fixture.read(), path);
    languages
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugins_language_serves_the_files_of_its_folders_in_an_allowed_project() {
    let mut fixture = Fixture::new(&[]);
    // Not told yet: a file of no language, marked or not.
    std::fs::write(fixture.dir.path().join("w/plug.json"), "{}").unwrap();
    assert_eq!(
        state_of(&fixture.open("a.plug", "x")),
        CodeState::Unsupported
    );
    let told = plug(&fixture);
    assert_eq!(fixture.manager.languages(), told);
    // `v` has no marker.
    let unmarked = fixture.open_in("v", "a.plug", Some("x"));
    assert_eq!(state_of(&unmarked), CodeState::Unsupported);
    // Never before the project is allowed.
    let w = fixture.worktree("w");
    let project = fixture.settings.projects.remove(&w).unwrap();
    assert_eq!(state_of(&fixture.open("a.plug", "x")), CodeState::Ask);
    // The one answer from before there were languages of plugins does not cover it (38.21d).
    assert_eq!(project.code, Some(true));
    fixture.settings.projects.insert(w, project);
    assert_eq!(state_of(&fixture.open("a.plug", "x")), CodeState::Ask);
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
    fixture.answer("w", "plug", true);
    let opened = fixture.open("a.plug", "x");
    let Control::CodeStatus {
        language, message, ..
    } = opened
    else {
        panic!("{opened:?}");
    };
    assert_eq!(language.as_deref(), Some("plug"));
    assert_eq!(message.as_deref(), Some("Plug: starting…"));
    fixture.status(CodeState::Ready).await;
    // Told what its manifest says at its start.
    let started = fixture.logged("initialize", 1).await;
    assert_eq!(started[0]["initializationOptions"], json!({"lint": true}));
    // The user's own server keeps its files, whatever the marker.
    let mine = fixture.open("a.fk", "x");
    assert!(matches!(mine, Control::CodeStatus { language: Some(l), .. } if l == "fake"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugins_server_stops_once_its_language_is_gone_and_stays_when_nothing_changed() {
    let mut fixture = Fixture::new(&[]);
    std::fs::write(fixture.dir.path().join("w/plug.json"), "{}").unwrap();
    fixture.answer("w", "plug", true);
    plug(&fixture);
    fixture.open("a.plug", "x");
    fixture.status(CodeState::Ready).await;
    let running = fixture.manager.pids();
    assert_eq!(running.len(), 1);
    // The plugins read again, the same: the same server.
    plug(&fixture);
    assert_eq!(fixture.manager.pids(), running);
    // Told, they are in use with the next change of the settings or file opened.
    fixture.manager.set_languages(Languages::default());
    assert_eq!(fixture.manager.languages(), Languages::default());
    fixture.settings_changed();
    assert_eq!(fixture.status(CodeState::Unsupported).await, None);
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
    let w = fixture.worktree("w");
    let restarted = fixture.manager.restart(&w, "plug", OsString::new());
    let restarted = restarted.as_ref().map(state_of);
    assert_eq!(restarted, Some(CodeState::Unsupported));
    assert_eq!(fixture.logged("initialize", 1).await.len(), 1);
}

impl Fixture {
    /// TypeScript served by the fake server with `modes`: as Hive's own `copy`, or as a program the
    /// settings name.
    fn typescript(modes: &[&str], copy: bool) -> Self {
        let mut fixture = Self::new(modes);
        let mut own = fixture.settings.code.servers.remove(0);
        if !copy {
            own.language = "typescript".into();
            own.files = vec!["*.ts".into()];
            fixture.settings.code.servers.push(own);
            return fixture;
        }
        fixture.answer("w", "typescript", true);
        let folder = fixture.dir.path().join("srv");
        std::fs::create_dir(&folder).unwrap();
        let program = folder.join("tsc");
        // Its own arguments are the manifest's.
        let run = format!("exec '{}' '{}'", own.program, own.args.join("' '"));
        crate::program::write_program(&program, format!("#!/bin/sh\n{run}\n"));
        fixture.manager.set_host(Host {
            stored: Box::new(move |plugin| {
                assert_eq!(plugin, "typescript");
                Ok(Stored {
                    name: "TypeScript".into(),
                    program: program.clone(),
                    folder: folder.clone(),
                    held: Box::new(()),
                })
            }),
            ..Host::default()
        });
        fixture
    }
}

impl Fixture {
    /// Asserts that for a while no diagnostics are said to be hidden.
    async fn no_diagnostics_hidden(&mut self) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let said: Vec<Out> = std::iter::from_fn(|| self.out.try_recv().ok()).collect();
        let hides = |(_, said): &Out| {
            matches!(
                said,
                Control::CodeDiagnostics {
                    hidden: Some(_),
                    ..
                }
            )
        };
        assert!(!said.iter().any(hides), "{said:?}");
    }
}

/// The next diagnostics sent, with why they are hidden.
async fn hidden(fixture: &mut Fixture) -> (usize, Option<String>) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let next = tokio::time::timeout_at(deadline, fixture.out.recv()).await;
        if let (_, Control::CodeDiagnostics { items, hidden, .. }) = next.unwrap().unwrap() {
            return (items.len(), hidden);
        }
    }
}

/// 38.21c: a project's TypeScript below 7 hides what Hive's own copy reports of its files, pushed
/// or pulled, and says why; another server's is shown.
#[tokio::test(flavor = "multi_thread")]
async fn hives_own_copy_hides_the_errors_of_a_project_on_an_older_typescript() {
    let why = "Read with TypeScript 7; this project uses 5.9, so its errors are hidden.";
    for (mode, version, copy, expected) in [
        ("push=2", "5.9.3", true, (0, Some(why.to_owned()))),
        ("pull=2", "5.9.3", true, (0, Some(why.to_owned()))),
        ("pull=2", "7.1.2", true, (2, None)),
        ("pull=2", "5.9.3", false, (2, None)),
    ] {
        let mut fixture = Fixture::typescript(&[mode], copy);
        let package = fixture.dir.path().join("w/node_modules/typescript");
        std::fs::create_dir_all(&package).unwrap();
        let json = json!({ "version": version }).to_string();
        std::fs::write(package.join("package.json"), json).unwrap();
        fixture.open("a.ts", "abc\ndef\n");
        assert_eq!(hidden(&mut fixture).await, expected, "{mode} {version}");
        // Its server gone, so is the sentence.
        fixture.settings.code.diagnostics_off = vec!["typescript".into()];
        fixture.settings_changed();
        assert_eq!(hidden(&mut fixture).await, (0, None));
    }
}

/// "Show errors": they come for every open file of the worktree's TypeScript, also one opened or
/// read again later, never for another language's or worktree's, nor once they are turned off.
#[tokio::test(flavor = "multi_thread")]
async fn hidden_errors_are_shown_when_the_user_asks() {
    let why = "Read with TypeScript 7; this project uses 5.9, so its errors are hidden.";
    let mut fixture = Fixture::typescript(&["pull=2"], true);
    let w = fixture.worktree("w");
    let package = fixture.dir.path().join("w/node_modules/typescript");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"version":"5.9.3"}"#).unwrap();
    // No file of it is open: nothing is kept.
    fixture.manager.show_errors(&w, "typescript");
    assert!(fixture.manager.state().shown.is_empty());
    for file in ["a.ts", "b.ts"] {
        fixture.open(file, "abc\ndef\n");
        assert_eq!(hidden(&mut fixture).await, (0, Some(why.into())));
    }
    fixture.manager.show_errors(&w, "rust");
    fixture
        .manager
        .show_errors(&fixture.worktree("v"), "typescript");
    fixture.no_diagnostics().await;
    fixture.manager.show_errors(&w, "typescript");
    for _ in 0..2 {
        assert_eq!(hidden(&mut fixture).await, (2, None));
    }
    fixture.open("c.ts", "abc\ndef\n");
    assert_eq!(hidden(&mut fixture).await, (2, None));
    // Turned off, asking brings none back.
    fixture.settings.code.diagnostics_off = vec!["typescript".into()];
    fixture.settings_changed();
    for _ in 0..3 {
        assert_eq!(hidden(&mut fixture).await, (0, None));
    }
    let id = (w.clone(), "a.ts".to_owned());
    {
        let mut state = fixture.manager.state();
        state.docs.get_mut(&id).unwrap().hidden = Some(why.into());
    }
    fixture.manager.show_errors(&w, "typescript");
    fixture.no_diagnostics().await;
    // No longer followed: forgotten.
    fixture.manager.retain(&HashSet::new());
    assert!(fixture.manager.state().shown.is_empty());
}

/// "Show errors" is of the worktree's language: both apps with the file get its errors, whichever
/// asked, and "Restart" hides them no more.
#[tokio::test(flavor = "multi_thread")]
async fn errors_asked_for_are_shown_in_every_app_and_after_a_restart() {
    let mut fixture = Fixture::typescript(&["push=2"], true);
    let w = fixture.worktree("w");
    let package = fixture.dir.path().join("w/node_modules/typescript");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"version":"5.9.3"}"#).unwrap();
    for session in [1, 2] {
        fixture.open_as(session, "w", "a.ts", Some("abc\ndef\n"));
    }
    // What each app was told last, once `done`: how many errors, and whether they are hidden.
    let mut last = BTreeMap::new();
    let mut settle = async |fixture: &mut Fixture, done: (usize, bool)| {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while last.len() < 2 || last.values().any(|told| *told != done) {
            let next = tokio::time::timeout_at(deadline, fixture.out.recv()).await;
            let (to, said) = next.unwrap_or_else(|_| panic!("{last:?}")).unwrap();
            if let Control::CodeDiagnostics { items, hidden, .. } = said {
                last.insert(to.unwrap(), (items.len(), hidden.is_some()));
            }
        }
        last.clear();
    };
    settle(&mut fixture, (0, true)).await;
    fixture.manager.show_errors(&w, "typescript");
    settle(&mut fixture, (2, false)).await;
    fixture.manager.restart(&w, "typescript", OsString::new());
    settle(&mut fixture, (2, false)).await;
    fixture.no_diagnostics_hidden().await;
}

/// The project's TypeScript is read off the frame loop, after the file is opened: until then what
/// Hive's copy says of it waits. "Restart" reads it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_projects_typescript_is_read_after_the_file_is_opened_and_at_a_restart() {
    let why = "Read with TypeScript 7; this project uses 5.9, so its errors are hidden.";
    let mut fixture = Fixture::typescript(&["push=2"], true);
    let w = fixture.worktree("w");
    let package = fixture.dir.path().join("w/node_modules/typescript");
    std::fs::create_dir_all(&package).unwrap();
    let install = |version: &str| {
        let json = json!({ "version": version }).to_string();
        std::fs::write(package.join("package.json"), json).unwrap();
    };
    install("5.9.3");
    fixture.open("a.ts", "abc\ndef\n");
    assert_eq!(hidden(&mut fixture).await, (0, Some(why.into())));
    // Another file, opened and not read yet.
    let place = (w.as_str(), w.as_str(), "b.ts");
    let text = Some("abc\ndef\n".to_owned());
    let opening = fixture.manager.open(1, place, text, &fixture.read());
    let waits = async |manager: &Manager| {
        for _ in 0..1000 {
            let id = (w.clone(), "b.ts".to_owned());
            if manager.state().docs[&id].held {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    };
    assert!(waits(&fixture.manager).await);
    while let Ok((_, said)) = fixture.out.try_recv() {
        let of_b = matches!(&said, Control::CodeDiagnostics { path, .. } if path == "b.ts");
        assert!(!of_b, "{said:?}");
    }
    // Opening a third waits for the second's no more than for any other's.
    fixture.open("c.ts", "abc\ndef\n");
    assert_eq!(hidden(&mut fixture).await, (0, Some(why.into())));
    assert!(waits(&fixture.manager).await);
    fixture.manager.close(1, &w, "c.ts");
    fixture.manager.start(opening.unwrap(), OsString::new());
    assert_eq!(hidden(&mut fixture).await, (0, Some(why.into())));

    install("7.1.2");
    fixture.manager.restart(&w, "typescript", OsString::new());
    // The sentence goes with the server, then each file's errors come.
    let mut shown = Vec::new();
    while shown.len() < 2 {
        let next = hidden(&mut fixture).await;
        if next != (0, None) && next != (0, Some(why.into())) {
            shown.push(next);
        }
    }
    assert_eq!(shown, [(2, None), (2, None)]);

    // One closed while it was read is told nothing.
    let key = (w.clone(), "typescript".to_owned());
    fixture.manager.close(1, &w, "b.ts");
    while fixture.out.try_recv().is_ok() {}
    let closed = (w.clone(), "b.ts".to_owned());
    fixture.manager.older_read(&key, &closed, Some(why.into()));
    assert!(!fixture.manager.state().docs.contains_key(&closed));
    let told = std::iter::from_fn(|| fixture.out.try_recv().ok());
    let of_b =
        |(_, said): &Out| matches!(said, Control::CodeDiagnostics { path, .. } if path == "b.ts");
    assert_eq!(told.filter(of_b).count(), 0);
}

/// The files' TypeScript is read in one pass at a time for a server, however often it restarts.
#[tokio::test(flavor = "multi_thread")]
async fn a_pass_over_the_files_asked_during_one_follows_it() {
    let fixture = Fixture::typescript(&[], true);
    let w = fixture.worktree("w");
    let key = (w.clone(), "typescript".to_owned());
    let place = (w.as_str(), w.as_str(), "a.ts");
    let opened = fixture
        .manager
        .open(1, place, Some("x".into()), &fixture.read());
    assert!(opened.is_ok());
    let read = || fixture.manager.state().docs[&(w.clone(), "a.ts".to_owned())].read;
    // One is on its way: it is only told.
    (fixture.manager.state().reading).insert(key.clone(), false);
    fixture.manager.read_all_older(&key);
    assert!(!read());
    assert!(fixture.manager.next_pass(&key));
    assert!(!fixture.manager.next_pass(&key));
    assert!(fixture.manager.state().reading.is_empty());
    fixture.manager.read_all_older(&key);
    assert!(read());
    assert!(fixture.manager.state().reading.is_empty());
}

/// Errors held until the project's TypeScript is known go as those shown do.
#[tokio::test(flavor = "multi_thread")]
async fn held_errors_never_show_once_diagnostics_are_off() {
    let mut fixture = Fixture::typescript(&["push=2"], true);
    let w = fixture.worktree("w");
    let key = (w.clone(), "typescript".to_owned());
    fixture.open("a.ts", "abc\ndef\n");
    assert_eq!(hidden(&mut fixture).await, (2, None));
    let id = (w.clone(), "b.ts".to_owned());
    let place = (w.as_str(), w.as_str(), "b.ts");
    let text = Some("abc\ndef\n".to_owned());
    let opened = fixture.manager.open(1, place, text, &fixture.read());
    assert!(opened.is_ok());
    let held = || fixture.manager.state().docs[&id].held;
    for _ in 0..1000 {
        if held() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(held());
    fixture.settings.code.diagnostics_off = vec!["typescript".into()];
    fixture.settings_changed();
    {
        let mut state = fixture.manager.state();
        let doc = state.docs.get_mut(&id).unwrap();
        assert!(!doc.held && doc.pushed.is_empty());
        // Nor what came just before the switch.
        doc.held = true;
        doc.pushed = fake_items(2);
    }
    while fixture.out.try_recv().is_ok() {}
    fixture.manager.older_read(&key, &id, None);
    while let Ok((_, said)) = fixture.out.try_recv() {
        assert!(!matches!(said, Control::CodeDiagnostics { .. }), "{said:?}");
    }
}

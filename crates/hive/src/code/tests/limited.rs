//! When a server may start (38.21b2, `docs/spike/plugins-languages.md` §6.4), a test for each
//! cell of its table, and what the sandbox needs of the manager.

use std::sync::atomic::AtomicBool;

use hive_protocol::CodeHelp;
use hive_protocol::servers::{ServerDownload, ServerVersion, StoredServer};

use super::*;
use crate::code::sandbox::tests::fake_exec;
use crate::plugins::manifest::language::{Access, Existing, Need};
use crate::program::write_program;
use crate::servers::fetch::Changed;

/// A language "Fake" of Hive's own plugin `fake-plugin` for `*.fk`, whose server is `access`.
fn plugged(access: Access, args: Vec<String>) -> Plugged {
    let mut plugged = Plugged::clone(Languages::default().iter().next().unwrap());
    plugged.plugin = "fake-plugin".into();
    let language = &mut plugged.language;
    language.id = "fake".into();
    language.name = "Fake".into();
    language.files = vec!["*.fk".into()];
    language.markers.clear();
    let server = &mut language.server;
    server.name = "fake-ls".into();
    server.access = access;
    server.args = args;
    server.existing.clear();
    server.project = None;
    server.init = None;
    server.told = false;
    server.get.clear();
    plugged
}

/// Hive's own copy of the fake server, in `<dir>/srv`.
fn copy(dir: &Path) -> impl Fn(&str) -> Result<Stored, NoCopy> + Send + Sync + use<> {
    let folder = dir.join("srv");
    std::fs::create_dir(&folder).unwrap();
    write_program(
        &folder.join("fake-ls"),
        std::fs::read(fake_server()).unwrap(),
    );
    move |plugin| {
        assert_eq!(plugin, "fake-plugin");
        Ok(Stored {
            name: "fake-ls".into(),
            program: folder.join("fake-ls"),
            folder: folder.clone(),
            held: Box::new(()),
        })
    }
}

impl Fixture {
    /// No project asked about, and "Fake" the plugin's language, whose server is `access` and is
    /// started with `modes`; Hive has a copy of it and a sandbox whose program is
    /// `<dir>/sandbox-exec`, which limits nothing.
    pub(in crate::code) fn plugged(access: Access, modes: &[&str]) -> Self {
        let mut fixture = Self::new(&[]);
        fixture.settings.code.servers.clear();
        fixture.settings.projects.clear();
        fixture.language(access, modes);
        fake_exec(&fixture.exec());
        fixture.host(|_| {});
        fixture
    }

    pub(in crate::code) fn language(&self, access: Access, modes: &[&str]) {
        self.told(plugged(access, self.args(modes)));
    }

    /// "Fake", of Hive's own plugin.
    fn shipped(&self) {
        let mut hives = plugged(Access::Read, self.args(&[]));
        hives.shipped = true;
        self.told(hives);
    }

    fn args(&self, modes: &[&str]) -> Vec<String> {
        let log = format!("log={}", self.log().display());
        modes.iter().map(|&m| m.to_owned()).chain([log]).collect()
    }

    fn told(&self, plugged: Plugged) {
        let (languages, refused) = Languages::new(vec![plugged]);
        assert_eq!(refused, []);
        self.manager.set_languages(languages);
    }

    fn exec(&self) -> PathBuf {
        self.dir.path().join("sandbox-exec")
    }

    /// [`Fixture::plugged`]'s host, changed by `change`.
    pub(in crate::code) fn host(&self, change: impl FnOnce(&mut Host)) {
        let dir = self.dir.path();
        let _ = std::fs::create_dir(dir.join("home"));
        let _ = std::fs::remove_dir_all(dir.join("srv"));
        let mut host = Host {
            stored: Box::new(copy(dir)),
            sandbox: Some(self.sandbox(self.exec())),
            // Only a Mac has one.
            os: "macos",
            ..Host::default()
        };
        change(&mut host);
        self.manager.set_host(host);
    }

    fn sandbox(&self, exec: PathBuf) -> Sandbox {
        let dir = self.dir.path();
        Sandbox::new(exec, dir.join("hive/cache"), Some(dir.join("home")))
    }

    /// The user's answer for "Fake" in `w`; `None`: never asked.
    fn allow(&mut self, answer: Option<bool>) {
        let kept = answer.map(|answer| ("fake".to_owned(), answer.into()));
        self.kept(ProjectSettings {
            code_languages: kept.into_iter().collect(),
            ..Default::default()
        });
    }

    fn kept(&mut self, project: ProjectSettings) {
        let w = self.worktree("w");
        self.settings.projects.insert(w, project);
    }

    fn restart(&self) -> Control {
        let w = self.worktree("w");
        (self.manager.restart(&w, "fake", OsString::new())).unwrap()
    }

    /// The store tells that "Fake"'s server is installed.
    fn installed(&self) {
        self.store(|_| {});
    }

    /// The store tells of "Fake"'s server, `change`d from an installed one: what was looked for
    /// then is found once this returns.
    fn store(&self, change: impl FnOnce(&mut StoredServer)) {
        let mut server = installed();
        change(&mut server);
        let removed = server.installed.is_none() && server.download.is_none();
        let _ = (self.manager.store_changed(Changed { server, removed })).recv();
    }

    /// How many servers were started through the sandbox's program.
    fn limited(&self) -> usize {
        let log = std::fs::read_to_string(self.dir.path().join("sandbox-exec.log"));
        log.unwrap_or_default().lines().count()
    }

    /// Asserts that no server was started, in the sandbox or out of it.
    async fn nothing_started(&self) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!((self.manager.pids(), self.limited()), (Vec::new(), 0));
        assert!(!self.log().exists());
    }

    /// The caches' folder of this project's "Fake".
    fn cache(&self) -> PathBuf {
        let host = self.manager.host();
        let caches = host.sandbox.as_ref().unwrap().caches();
        let w = self.worktree("w");
        caches.open(&w, "fake-plugin", "fake").unwrap()
    }
}

/// "Fake"'s server, installed, as the store tells it.
fn installed() -> StoredServer {
    let version = ServerVersion {
        version: "1".into(),
        bytes: 1,
    };
    StoredServer {
        plugin: "fake-plugin".into(),
        name: "fake-ls".into(),
        offered: Some(version.clone()),
        installed: Some(version),
        update: false,
        download: None,
        failed: None,
        left: 0,
        withdrawn: None,
    }
}

fn message(status: &Control) -> &str {
    match status {
        Control::CodeStatus { message, .. } => message.as_deref().unwrap_or_default(),
        _ => panic!("{status:?}"),
    }
}

/// `get_code_log`'s answer for "Fake" in `w`.
fn log_of(fixture: &Fixture) -> String {
    match fixture.manager.log(&fixture.worktree("w"), "fake") {
        Control::CodeLog { text, .. } => text,
        other => panic!("{other:?}"),
    }
}

/// Asserts the question about a server that did not start limited: Hive's words alone,
/// with the sandbox to try again.
fn assert_unlimited(status: &Control) {
    assert_eq!(message(status), UNLIMITED);
    let Control::CodeStatus { state, help, .. } = status else {
        panic!("{status:?}");
    };
    assert_eq!(
        (*state, help),
        (CodeState::Ask, &Some(CodeHelp::Unconfined))
    );
}

/// The log of a server that did not start limited, for `why`.
fn unlimited(why: &str) -> String {
    format!("\nhive: not limited to this project: {why}\n")
}

/// The one answer for every language from before 38.21d, or what is kept of it for "Fake".
fn old(code: Option<bool>) -> ProjectSettings {
    let kept = ("fake".to_owned(), ProjectSettings::BEFORE.into());
    ProjectSettings {
        code,
        code_languages: code.is_none().then_some(kept).into_iter().collect(),
        ..Default::default()
    }
}

/// The whole table (38.21b2 with 38.21d): each answer, with Hive's own copy, a server on the
/// `PATH`, and both, for a server that only reads and one that runs programs.
#[tokio::test(flavor = "multi_thread")]
async fn whether_and_how_a_server_starts_is_of_the_answer_and_of_what_is_there() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Does {
        /// Hive's copy, in the sandbox.
        Limited,
        /// Without: Hive's copy, or the user's own.
        Hives,
        Own,
        Asks,
        Refused,
        /// None was found.
        Nothing,
    }
    use Does::{Asks, Hives, Limited, Nothing, Own, Refused};
    let answered = |answer: bool| ProjectSettings {
        code_languages: [("fake".to_owned(), answer.into())].into(),
        ..Default::default()
    };
    let refused = ProjectSettings {
        code: Some(false),
        ..Default::default()
    };
    // For each: a copy alone, the user's own alone, both.
    let table = [
        (
            true,
            ProjectSettings::default(),
            [Limited, Asks, Limited],
            [Asks; 3],
        ),
        (true, old(Some(true)), [Limited, Own, Own], [Asks, Own, Own]),
        (true, old(None), [Limited, Own, Own], [Asks, Own, Own]),
        (true, answered(true), [Hives, Own, Own], [Hives, Own, Own]),
        (true, answered(false), [Refused; 3], [Refused; 3]),
        (true, refused, [Refused; 3], [Refused; 3]),
        // Another's plugin: the old answer was never about it, and no copy of Hive's is its.
        (
            false,
            ProjectSettings::default(),
            [Nothing, Asks, Asks],
            [Nothing, Asks, Asks],
        ),
        (
            false,
            old(Some(true)),
            [Nothing, Asks, Asks],
            [Nothing, Asks, Asks],
        ),
        (
            false,
            answered(true),
            [Nothing, Own, Own],
            [Nothing, Own, Own],
        ),
    ];
    let bin = fake_server().parent().unwrap().as_os_str().to_owned();
    for (shipped, project, reads, runs) in table {
        for (access, row) in [(Access::Read, reads), (Access::Project, runs)] {
            for ((copied, own), expected) in [(true, false), (false, true), (true, true)]
                .into_iter()
                .zip(row)
            {
                let case = format!("{shipped} {project:?} {access:?} {copied} {own}");
                let mut fixture = Fixture::plugged(access, &[]);
                let mut language = plugged(access, fixture.args(&[]));
                language.shipped = shipped;
                language.language.server.existing = vec![Existing {
                    program: "fake-lsp".into(),
                    project: None,
                    folder: None,
                    args: fixture.args(&[]),
                    check: false,
                }];
                fixture.told(language);
                if !copied {
                    fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
                }
                fixture.kept(project.clone());
                if own {
                    (fixture.manager).settings_changed(&fixture.read(), bin.clone());
                }
                let opened = state_of(&fixture.open("a.fk", "x"));
                match opened {
                    CodeState::Ask => assert_eq!(expected, Asks, "{case}"),
                    CodeState::NotTrusted => assert_eq!(expected, Refused, "{case}"),
                    CodeState::Missing => assert_eq!(expected, Nothing, "{case}"),
                    _ => {
                        fixture.status(CodeState::Ready).await;
                        let state = fixture.manager.state();
                        let server = state.servers.values().next().unwrap();
                        let does = match (&server.confined, &server.stored) {
                            (Some(_), _) => Limited,
                            (None, Some(_)) => Hives,
                            (None, None) => Own,
                        };
                        assert_eq!(does, expected, "{case}");
                    }
                }
                let limited = usize::from(expected == Limited);
                let started = usize::from(!matches!(expected, Asks | Refused | Nothing));
                assert_eq!(fixture.limited(), limited, "{case}");
                assert_eq!(fixture.manager.pids().len(), started, "{case}");
            }
        }
    }
}

const RUNS: &str =
    "Fake's server can run this project's code and any program, as you. Allow it in w?";
const READS: &str = "Nothing limits Fake's server on this Mac: it can read your files and run programs there, as you. Allow it in w?";

/// The same, after one that did not start limited.
const UNLIMITED: &str = "macOS could not limit Fake's server. Nothing limits Fake's server on this Mac: it can read your files and run programs there, as you. Allow it in w?";

/// Never asked, `access: "read"`, on macOS: in the sandbox.
#[tokio::test(flavor = "multi_thread")]
async fn never_asked_a_server_that_reads_starts_in_the_sandbox() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Starting);
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.limited(), 1);
    // It is told it may not look for its client's process.
    let asked = fixture.logged("initialize", 1).await;
    assert_eq!(asked[0]["processId"], Value::Null);
    assert_eq!(fixture.logged("textDocument/didOpen", 1).await.len(), 1);
    let log = std::fs::read_to_string(fixture.dir.path().join("sandbox-exec.log")).unwrap();
    assert!(log.starts_with("-f "), "{log}");
    assert!(log.contains(&format!("-D WORKTREE={} ", fixture.worktree("w"))));
}

/// Never asked, `access: "project"`: asks.
#[tokio::test(flavor = "multi_thread")]
async fn never_asked_a_server_that_runs_programs_waits_for_the_answer() {
    let fixture = Fixture::plugged(Access::Project, &[]);
    let status = fixture.open("a.fk", "x");
    assert_eq!(
        (state_of(&status), message(&status)),
        (CodeState::Ask, RUNS)
    );
    fixture.nothing_started().await;
}

/// Never asked, where nothing limits it (Linux, a remote host): asks.
#[tokio::test(flavor = "multi_thread")]
async fn never_asked_where_nothing_limits_a_server_it_waits_for_the_answer() {
    let fixture = Fixture::plugged(Access::Read, &[]);
    for sandbox in [
        Sandbox::on("linux", fixture.dir.path().into(), false),
        Sandbox::on("macos", fixture.dir.path().into(), true),
    ] {
        fixture.host(|host| host.sandbox = sandbox);
        let status = fixture.open("a.fk", "x");
        assert_eq!(
            (state_of(&status), message(&status)),
            (CodeState::Ask, READS)
        );
    }
    fixture.nothing_started().await;
}

/// What Settings says of a language nobody answered for: limited where Hive's own copy would start
/// so, installed or carried by the app.
#[tokio::test(flavor = "multi_thread")]
async fn a_language_is_limited_when_hives_copy_of_a_server_that_reads_is_there() {
    let limited = |fixture: &Fixture| {
        let askable = fixture.manager.askable(&fixture.settings).into_iter();
        askable.filter(|l| l.id == "fake" && l.limited).count() == 1
    };
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    assert!(!limited(&fixture));
    fixture.host(|host| host.carried = Box::new(|plugin| plugin == "fake-plugin"));
    assert!(limited(&fixture));
    fixture.host(|_| {});
    fixture.installed();
    assert!(limited(&fixture));
    // Off, it does not run.
    fixture.settings.code.off = vec!["fake".into()];
    assert!(!limited(&fixture));
    fixture.settings.code.off.clear();
    // Not with nothing to limit it, nor a server that runs the project, another author's or one
    // the settings name.
    fixture.host(|host| host.sandbox = None);
    assert!(!limited(&fixture));
    fixture.host(|_| {});
    fixture.language(Access::Project, &[]);
    assert!(!limited(&fixture));
    let mut theirs = plugged(Access::Read, Vec::new());
    theirs.shipped = false;
    fixture.told(theirs);
    assert!(!limited(&fixture));
    fixture.language(Access::Read, &[]);
    assert!(limited(&fixture));
    fixture.settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: "fake-ls".into(),
        args: Vec::new(),
        plugin: false,
    }];
    assert!(!limited(&fixture));
}

/// Until the service says what it has, there is no copy to start.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_host_there_is_no_copy() {
    let mut fixture = Fixture::new(&[]);
    fixture.settings.code.servers.clear();
    fixture.allow(Some(true));
    fixture.language(Access::Read, &[]);
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Missing);
    fixture.nothing_started().await;
}

/// Never asked, and only the user's own program or the project's: asks, for neither is Hive's.
#[tokio::test(flavor = "multi_thread")]
async fn never_asked_only_hives_own_copy_starts() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    let own = fixture.dir.path().join("w/own-ls");
    write_program(&own, "#!/bin/sh\ntouch \"$0.ran\"\n");
    let mut theirs = plugged(Access::Read, fixture.args(&[]));
    theirs.language.server.project = Some("own-ls".into());
    theirs.language.server.existing = vec![Existing {
        program: own.to_string_lossy().into_owned(),
        project: Some("own-ls".into()),
        folder: None,
        args: Vec::new(),
        check: false,
    }];
    fixture.told(theirs);
    // Why Hive's own cannot be used is in the log.
    fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
    fixture.open("a.fk", "x");
    for (why, log) in [
        (NoCopy::NotInstalled, ""),
        (NoCopy::Damaged, ""),
        (
            NoCopy::Refused("srv is a link".into()),
            "\nhive: srv is a link\n",
        ),
    ] {
        fixture.host(|host| host.stored = Box::new(move |_| Err(why.clone())));
        let status = fixture.restart();
        assert_eq!(
            (state_of(&status), message(&status)),
            (CodeState::Ask, RUNS)
        );
        assert_eq!(log_of(&fixture), log);
    }
    fixture.nothing_started().await;
    // With a copy, it is the copy that starts, as soon as it is installed.
    fixture.host(|_| {});
    fixture.installed();
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.limited(), 1);
    // One named in the settings is the user's own program.
    let named = Fixture::plugged(Access::Read, &[]);
    let mut settings = named.settings.clone();
    settings.code.servers = vec![CodeServerSetting {
        language: "fake".into(),
        files: vec!["*.fk".into()],
        program: fake_server().to_string_lossy().into_owned(),
        args: named.args(&[]),
        plugin: false,
    }];
    let w = named.worktree("w");
    let opened = named.manager.open(
        1,
        (&w, &w, "a.fk"),
        Some("x".into()),
        &fixture.manager.read(|| settings.clone()),
    );
    let status = named.manager.start(opened.ok().unwrap(), OsString::new());
    assert_eq!(
        (state_of(&status), message(&status)),
        (CodeState::Ask, RUNS)
    );
    named.nothing_started().await;
    assert!(
        !own.with_extension("ran").exists() && !fixture.dir.path().join("w/own-ls.ran").exists()
    );
}

/// Never asked, and turned off: off, not asked about.
#[tokio::test(flavor = "multi_thread")]
async fn never_asked_a_language_turned_off_stays_off() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.settings.code.off = vec!["fake".into()];
    let status = fixture.open("a.fk", "x");
    assert_eq!(
        (state_of(&status), message(&status)),
        (CodeState::Off, "Fake: off in Settings")
    );
    fixture.nothing_started().await;
}

/// Never asked, `sandbox-exec` missing: asks, says why in the log, and never starts it without.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_sandbox_asks() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    std::fs::remove_file(fixture.exec()).unwrap();
    assert_unlimited(&fixture.open("a.fk", "x"));
    assert_eq!(
        fixture.status(CodeState::Ask).await.as_deref(),
        Some(UNLIMITED)
    );
    // Nor when the settings change or the file is opened again.
    fixture.settings.code.idle_minutes += 1;
    fixture.settings_changed();
    assert_unlimited(&fixture.open("a.fk", "x"));
    let why = format!(
        "macOS's sandbox could not be set up for it: {} is not there",
        fixture.exec().display()
    );
    assert_eq!(log_of(&fixture), unlimited(&why));
    fixture.nothing_started().await;
    // "Restart" tries the sandbox again.
    fake_exec(&fixture.exec());
    fixture.restart();
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.limited(), 1);
}

/// Not limited, a new copy is tried in the sandbox; allowed, it starts without.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_not_limited_waits_for_a_new_copy_or_an_answer() {
    for allowed in [false, true] {
        let mut fixture = Fixture::plugged(Access::Read, &[]);
        std::fs::remove_file(fixture.exec()).unwrap();
        assert_unlimited(&fixture.open("a.fk", "x"));
        fixture.nothing_started().await;
        if allowed {
            fixture.allow(Some(true));
            fixture.settings_changed();
        } else {
            fake_exec(&fixture.exec());
            fixture.installed();
        }
        fixture.status(CodeState::Ready).await;
        assert_eq!(fixture.limited(), usize::from(!allowed));
    }
}

/// Never asked, `sandbox-exec` failing: the same; and so for a server that cannot start in it, or
/// refuses to: what it said is no part of the question, which only Hive words.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_sandbox_asks() {
    for (script, modes, why) in [
        (
            "#!/bin/sh\nexit 65\n",
            &[][..],
            "it ended (exit status: 65)",
        ),
        ("", &["crash-start"], "it ended (exit status: 3)"),
        ("", &["no-init"], "it did not start: Safe. Allow it"),
    ] {
        let mut fixture = Fixture::plugged(Access::Read, modes);
        if !script.is_empty() {
            write_program(&fixture.exec(), script);
        }
        fixture.open("a.fk", "x");
        assert_eq!(
            fixture.status(CodeState::Ask).await.as_deref(),
            Some(UNLIMITED)
        );
        let why = format!("it ended before it was ready: {why}");
        assert_eq!(log_of(&fixture), unlimited(&why));
        // Never again by itself, limited or not.
        let tries = fixture.limited();
        fixture.clock.advance(Duration::from_secs(120));
        assert_unlimited(&fixture.open("a.fk", "x"));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(
            (fixture.manager.pids(), fixture.limited()),
            (Vec::new(), tries)
        );
        assert_eq!(fixture.log().exists(), modes == ["no-init"]);
        // A worktree no longer followed is forgotten with why.
        fixture.manager.retain(&HashSet::new());
        assert!(fixture.manager.state().looked.is_empty());
    }
}

/// Never asked, and its program cannot be run at all: asks too.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cannot_be_spawned_in_the_sandbox_asks() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    // Its folder is gone once it was limited: no process has it to start in.
    let w = fixture.worktree("w");
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    std::fs::remove_dir_all(&w).unwrap();
    let key = (w, "fake".to_owned());
    let now = fixture.manager.now();
    let manager = fixture.manager.clone();
    manager.stop(&mut manager.state(), &key, Phase::Starting);
    manager.spawn(&mut manager.state(), &key, now);
    assert_eq!(
        fixture.status(CodeState::Ask).await.as_deref(),
        Some(UNLIMITED)
    );
    let log = log_of(&fixture);
    let why = unlimited("macOS's sandbox could not be started: No such file");
    assert!(log.starts_with(why.trim_end()), "{log}");
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
}

/// Allowed: without the sandbox, whatever its access; the user's own program first, else Hive's
/// copy.
#[tokio::test(flavor = "multi_thread")]
async fn allowed_a_server_starts_without_the_sandbox() {
    for access in [Access::Read, Access::Project] {
        let mut fixture = Fixture::plugged(access, &[]);
        fixture.allow(Some(true));
        fixture.open("a.fk", "x");
        fixture.status(CodeState::Ready).await;
        assert_eq!((fixture.limited(), fixture.manager.pids().len()), (0, 1));
        let asked = fixture.logged("initialize", 1).await;
        assert_eq!(asked[0]["processId"], json!(std::process::id()));
    }
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
    fixture.allow(Some(true));
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Missing);
    // A copy that is there but cannot start says so, not that no program was found.
    fixture.installed();
    for (why, state, text, log) in [
        (
            NoCopy::Damaged,
            CodeState::Damaged,
            "Fake's files are damaged",
            "",
        ),
        (
            NoCopy::Refused("srv is a link".into()),
            CodeState::Failed,
            "Hive cannot use its copy of Fake's server: srv is a link",
            "\nhive: srv is a link\n",
        ),
    ] {
        fixture.host(|host| host.stored = Box::new(move |_| Err(why.clone())));
        let status = fixture.open("a.fk", "x");
        assert_eq!((state_of(&status), message(&status)), (state, text));
        assert_eq!(log_of(&fixture), log);
    }
    let mut theirs = plugged(Access::Read, fixture.args(&[]));
    theirs.language.server.existing = vec![Existing {
        program: "fake-lsp".into(),
        project: None,
        folder: None,
        args: fixture.args(&["full"]),
        check: false,
    }];
    fixture.told(theirs);
    fixture.host(|_| {});
    // On the login `PATH`.
    let bin = fake_server().parent().unwrap().as_os_str().to_owned();
    (fixture.manager).settings_changed(&fixture.read(), bin);
    fixture.status(CodeState::Ready).await;
    let state = fixture.manager.state();
    let server = state.servers.values().next().unwrap();
    assert_eq!(server.found.program, fake_server());
    assert!(server.stored.is_none());
}

/// Refused: nothing, in the sandbox either.
#[tokio::test(flavor = "multi_thread")]
async fn refused_nothing_starts() {
    for access in [Access::Read, Access::Project] {
        let mut fixture = Fixture::plugged(access, &[]);
        fixture.allow(Some(false));
        let status = fixture.open("a.fk", "x");
        assert_eq!(state_of(&status), CodeState::NotTrusted);
        fixture.settings_changed();
        assert_eq!(state_of(&fixture.restart()), CodeState::NotTrusted);
        fixture.nothing_started().await;
    }
}

/// The user's answer may come while the copy is looked for.
#[tokio::test(flavor = "multi_thread")]
async fn refused_while_it_was_looked_for_nothing_starts() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.allow(Some(false));
    let refused = (fixture.settings.clone(), fixture.manager.clone());
    fixture.allow(None);
    let find = copy_of(&fixture);
    fixture.host(|host| {
        host.stored = Box::new(move |plugin| {
            refused
                .1
                .settings_changed(&refused.1.read(|| refused.0.clone()), OsString::new());
            find(plugin)
        });
    });
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::NotTrusted);
    fixture.nothing_started().await;
}

/// Allowed meanwhile, what was found for a project never asked never starts: it is looked for
/// again, as the answer has it.
#[tokio::test(flavor = "multi_thread")]
async fn allowed_while_it_was_looked_for_the_users_own_program_starts() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    let mut theirs = plugged(Access::Read, fixture.args(&[]));
    theirs.language.server.existing = vec![Existing {
        program: "fake-lsp".into(),
        project: None,
        folder: None,
        args: fixture.args(&[]),
        check: false,
    }];
    fixture.told(theirs);
    fixture.allow(Some(true));
    let bin = fake_server().parent().unwrap().as_os_str().to_owned();
    let allowed = (fixture.settings.clone(), fixture.manager.clone());
    fixture.allow(None);
    let find = copy_of(&fixture);
    fixture.host(|host| {
        host.stored = Box::new(move |plugin| {
            allowed
                .1
                .settings_changed(&allowed.1.read(|| allowed.0.clone()), bin.clone());
            find(plugin)
        });
    });
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    assert_eq!((fixture.limited(), fixture.manager.pids().len()), (0, 1));
    let state = fixture.manager.state();
    let server = state.servers.values().next().unwrap();
    assert_eq!(server.found.program, fake_server());
}

/// A plugin changed meanwhile: what was found of the one before never starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_language_changed_while_it_was_looked_for_starts_as_it_is_now() {
    for revoked in [false, true] {
        let mut fixture = Fixture::plugged(Access::Read, &["old"]);
        fixture.allow(Some(true));
        let now = match revoked {
            true => Languages::default(),
            false => Languages::new(vec![plugged(Access::Read, fixture.args(&["new"]))]).0,
        };
        let changed = (fixture.settings.clone(), fixture.manager.clone(), now);
        let find = copy_of(&fixture);
        let first = AtomicBool::new(true);
        fixture.host(|host| {
            host.stored = Box::new(move |plugin| {
                if first.swap(false, Ordering::SeqCst) {
                    changed.1.set_languages(changed.2.clone());
                    (changed.1)
                        .settings_changed(&changed.1.read(|| changed.0.clone()), OsString::new());
                }
                find(plugin)
            });
        });
        let opened = fixture.open("a.fk", "x");
        if revoked {
            assert_eq!(state_of(&opened), CodeState::Unsupported);
            fixture.nothing_started().await;
            continue;
        }
        fixture.status(CodeState::Ready).await;
        let state = fixture.manager.state();
        let server = state.servers.values().next().unwrap();
        assert_eq!(server.found.args[0], "new");
    }
}

/// Or between the file opened and its server looked for.
#[tokio::test(flavor = "multi_thread")]
async fn refused_before_it_was_looked_for_nothing_starts() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    let w = fixture.worktree("w");
    let place = (&*w, &*w, "a.fk");
    let opening = fixture
        .manager
        .open(1, place, Some("x".into()), &fixture.read());
    fixture.allow(Some(false));
    fixture.settings_changed();
    let status = fixture
        .manager
        .start(opening.ok().unwrap(), OsString::new());
    assert_eq!(state_of(&status), CodeState::NotTrusted);
    fixture.nothing_started().await;
}

/// [`copy`] of the folder [`Fixture::host`] makes.
fn copy_of(fixture: &Fixture) -> impl Fn(&str) -> Result<Stored, NoCopy> + Send + Sync + use<> {
    let folder = fixture.dir.path().join("srv");
    move |_| {
        Ok(Stored {
            name: "fake-ls".into(),
            program: folder.join("fake-ls"),
            folder: folder.clone(),
            held: Box::new(()),
        })
    }
}

/// Allowed later, it leaves the sandbox; the answer withdrawn, it is back in it; refused, it ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_answer_moves_the_server_out_of_the_sandbox_and_back() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let first = fixture.manager.pids();
    // Settings that change nothing of it leave it running.
    fixture.settings_changed();
    assert_eq!(fixture.manager.pids(), first);
    fixture.allow(Some(true));
    fixture.settings_changed();
    fixture.status(CodeState::Ready).await;
    assert_ne!(fixture.manager.pids(), first);
    assert_eq!(fixture.limited(), 1);
    fixture.allow(None);
    fixture.settings_changed();
    fixture.status(CodeState::Ready).await;
    assert_eq!((fixture.limited(), fixture.manager.pids().len()), (2, 1));
    fixture.allow(Some(false));
    fixture.settings_changed();
    fixture.status(CodeState::NotTrusted).await;
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
}

/// The whole project refused, a server in its limits stops too; the one answer from before
/// 38.21d, or what is kept of it, does not take it out of them.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_answer_leaves_a_copy_in_its_limits_and_a_refusal_stops_it() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.shipped();
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let pids = fixture.manager.pids();
    for old in [old(Some(true)), old(None)] {
        fixture.kept(old);
        fixture.settings_changed();
        assert_eq!(
            (fixture.manager.pids(), fixture.limited()),
            (pids.clone(), 1)
        );
    }
    fixture.kept(ProjectSettings {
        code: Some(false),
        ..Default::default()
    });
    fixture.settings_changed();
    fixture.status(CodeState::NotTrusted).await;
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
}

/// A copy that lacks a program it needs waits for it, limited or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_lacks_a_program_does_not_start_in_the_sandbox() {
    let fixture = Fixture::plugged(Access::Read, &[]);
    let mut lacking = plugged(Access::Read, fixture.args(&[]));
    lacking.language.server.needs = vec![Need {
        program: "no-such-node".into(),
        name: "Node.js".into(),
        url: "https://nodejs.org".into(),
    }];
    fixture.told(lacking);
    let status = fixture.open("a.fk", "x");
    assert_eq!(state_of(&status), CodeState::NeedsTool);
    fixture.nothing_started().await;
}

/// Up once, a server that ends is started again as any other, in the sandbox still.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_restarts_it_in_the_sandbox() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let pid = fixture.manager.pids()[0];
    crate::code::server::signal_group(pid, nix::sys::signal::Signal::SIGKILL);
    fixture.status(CodeState::Starting).await;
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.limited(), 2);
}

/// Hive's copy is held until the server's process ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_in_use_is_held_until_its_process_ended() {
    struct Held(Arc<AtomicBool>);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    for answer in [None, Some(true)] {
        let mut fixture = Fixture::plugged(Access::Read, &["hang"]);
        fixture.allow(answer);
        let freed = Arc::new(AtomicBool::new(false));
        let (find, flag) = (copy_of(&fixture), freed.clone());
        fixture.host(|host| {
            host.stored = Box::new(move |plugin| {
                let held = Box::new(Held(flag.clone()));
                find(plugin).map(|stored| Stored { held, ..stored })
            });
        });
        fixture.open("a.fk", "x");
        fixture.status(CodeState::Ready).await;
        // Forgotten at once, but its process ends only when it is killed, after the grace.
        fixture.manager.retain(&HashSet::new());
        assert!(fixture.manager.state().servers.is_empty());
        assert!(!freed.load(Ordering::SeqCst));
        wait_for(|| freed.load(Ordering::SeqCst)).await;
    }
}

/// A cache past 256 MiB is deleted and its server stopped, until "Restart" or the next file.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_whose_cache_is_too_large_is_stopped() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let cache = fixture.cache();
    let kept = std::fs::File::create(cache.join("kept")).unwrap();
    // Its length alone: nothing is written to this disk.
    kept.set_len(crate::code::sandbox::caches::LIMIT - 4096)
        .unwrap();
    fixture.clock.advance(Duration::from_secs(11));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(cache.join("kept").exists());
    assert_eq!(fixture.manager.pids().len(), 1);
    kept.set_len(crate::code::sandbox::caches::LIMIT + 1)
        .unwrap();
    fixture.clock.advance(Duration::from_secs(11));
    let told = fixture.status(CodeState::Stopped).await;
    assert_eq!(
        told.as_deref(),
        Some("Fake server stopped: its cache passed 256 MiB")
    );
    assert!(!cache.exists());
    fixture.restart();
    fixture.status(CodeState::Ready).await;
    assert!(cache.is_dir() && !cache.join("kept").exists());
}

/// The caches of a project no longer followed, and of a plugin no longer in use, go.
#[tokio::test(flavor = "multi_thread")]
async fn caches_stay_only_with_their_project_and_plugin() {
    let fixture = Fixture::plugged(Access::Read, &[]);
    let w = fixture.worktree("w");
    let cache = fixture.cache();
    let followed = &BTreeSet::from([w.clone()]);
    fixture.manager.keep_caches(followed);
    assert!(cache.is_dir());
    fixture.manager.set_languages(Languages::default());
    fixture.manager.keep_caches(followed);
    assert!(!cache.exists());
    fixture.language(Access::Read, &[]);
    let cache = fixture.cache();
    fixture.manager.keep_caches(&BTreeSet::new());
    assert!(!cache.exists());
    // Where nothing is limited there are none to look at.
    let cache = fixture.cache();
    fixture.host(|host| host.sandbox = None);
    fixture.manager.keep_caches(&BTreeSet::new());
    assert!(cache.is_dir());
}

/// From the manager to a real `sandbox-exec`: the server starts, reads the project's files (the
/// message it sends), is told of a change on disk, and may neither read a file outside the project
/// nor write in it.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn on_a_mac_the_whole_way_works_in_the_real_sandbox() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.host(|host| host.sandbox = Some(fixture.sandbox("/usr/bin/sandbox-exec".into())));
    let w = PathBuf::from(fixture.worktree("w"));
    crate::code::watched::disk::tests::repo(&w);
    std::fs::write(
        w.join("register.json"),
        crate::code::watched::tests::REGISTER,
    )
    .unwrap();
    let secret = fixture.dir.path().join("home/key");
    std::fs::write(&secret, "secret").unwrap();
    std::fs::write(w.join("mine.txt"), "x").unwrap();
    // It may write its log only in its cache.
    let log = fixture.cache().join("log");
    let args = vec![
        format!("send={}", w.join("register.json").display()),
        format!("tries={}", secret.display()),
        format!("tries={}", w.join("mine.txt").display()),
        format!("log={}", log.display()),
    ];
    fixture.told(plugged(Access::Read, args));
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let told = |method: &str| -> Vec<Value> {
        let lines = log_lines(&log).into_iter();
        lines.filter(|l| l["method"] == method).collect()
    };
    wait_for(|| fixture.manager.state().watching.len() == 1).await;
    std::fs::write(w.join("b.fk"), "x").unwrap();
    wait_for(|| !told("workspace/didChangeWatchedFiles").is_empty()).await;
    assert_eq!(told("textDocument/didOpen").len(), 1);
    let done = |method: &str| -> Vec<bool> {
        let tried = told(method).into_iter();
        tried.map(|l| l["done"].as_bool().unwrap()).collect()
    };
    assert_eq!(done("tried/read"), [false, true]);
    assert_eq!(done("tried/write"), [false, false]);
    assert_eq!(std::fs::read(&secret).unwrap(), b"secret");
    // Outside its cache it could not write: the file its log would be otherwise.
    assert!(!fixture.log().exists());
}

/// A server whose manifest says it never looks for what changes on disk (ty, Deno) is told of it
/// outside the sandbox too (38.21e): Hive's own copy, and the user's own of the same one, not
/// another program started with other arguments (a pyright, which looks for itself).
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_never_looks_at_the_disk_is_told_outside_the_sandbox() {
    for (told, own, expected) in [
        (true, None, true),
        (true, Some(vec![]), true),
        (true, Some(vec!["other"]), false),
        (false, None, false),
    ] {
        let mut fixture = Fixture::plugged(Access::Project, &[]);
        let mut language = plugged(Access::Project, fixture.args(&[]));
        let server = &mut language.language.server;
        server.told = told;
        if let Some(modes) = &own {
            fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
            server.existing = vec![Existing {
                program: "fake-lsp".into(),
                project: None,
                folder: None,
                args: fixture.args(modes),
                check: false,
            }];
        }
        fixture.told(language);
        fixture.allow(Some(true));
        let bin = fake_server().parent().unwrap().as_os_str().to_owned();
        (fixture.manager).settings_changed(&fixture.read(), bin);
        fixture.open("a.fk", "x");
        fixture.status(CodeState::Ready).await;
        let asked = fixture.logged("initialize", 1).await;
        let offered = asked[0]["capabilities"]["workspace"].get("didChangeWatchedFiles");
        assert_eq!(offered.is_some(), expected, "{told} {own:?}");
    }
}

/// What the test above is refused is refused by the sandbox: allowed, the same server does it.
#[tokio::test(flavor = "multi_thread")]
async fn outside_the_sandbox_the_same_server_does_what_it_is_refused_in_it() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.allow(Some(true));
    let file = fixture.dir.path().join("home/key");
    std::fs::write(&file, "secret").unwrap();
    fixture.language(Access::Read, &[&format!("tries={}", file.display())]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.logged("tried/write", 1).await;
    let lines = log_lines(&fixture.log()).into_iter();
    let done: Vec<Value> = lines
        .map(|l| l["done"].clone())
        .filter(|d| !d.is_null())
        .collect();
    assert_eq!(done, [true, true]);
}

/// Another author's plugin never runs a server of Hive's store with arguments of its own, though
/// its id were one of Hive's (its manifest is refused one too).
#[tokio::test(flavor = "multi_thread")]
async fn another_authors_plugin_never_reaches_hives_copies() {
    let mut fixture = Fixture::plugged(Access::Project, &[]);
    let mut theirs = plugged(Access::Project, vec!["--theirs".into()]);
    theirs.plugin = "typescript".into();
    theirs.shipped = false;
    fixture.told(theirs);
    let asked = Arc::new(AtomicBool::new(false));
    let told = asked.clone();
    fixture.host(|host| {
        host.stored = Box::new(move |_| {
            told.store(true, Ordering::Relaxed);
            Err(NoCopy::Damaged)
        });
    });
    fixture.allow(Some(true));
    let status = fixture.open("a.fk", "x");
    assert_eq!(state_of(&status), CodeState::Missing);
    assert!(!asked.load(Ordering::Relaxed));
    fixture.nothing_started().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_servers_of_a_removed_copy_stop_and_are_not_started_again() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    fixture.installed();
    // Another plugin's: this one stays. So does it when what the store tells late is how it was
    // while the first one was on its way.
    fixture.store(|server| server.plugin = "other".into());
    fixture.store(|server| {
        server.plugin = "other".into();
        server.installed = None;
    });
    let first = Fixture::plugged(Access::Read, &[]);
    first.open("a.fk", "x");
    first.store(|server| {
        server.installed = None;
        let (received, size) = (0, 1);
        server.download = Some(ServerDownload { received, size });
    });
    for fixture in [&fixture, &first] {
        assert_eq!(fixture.manager.pids().len(), 1);
        assert_eq!(fixture.manager.state().looked.len(), 1);
    }
    assert_eq!(first.manager.state().removals, 0);
    let gone = Arc::new(AtomicBool::new(true));
    fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
    fixture.store(|server| server.installed = None);
    fixture.logged("exit", 1).await;
    fixture.status(CodeState::Offer).await;
    assert!(fixture.manager.pids().is_empty());

    // Removed while a file was being opened with it: looked for again, not started.
    let fixture = Fixture::plugged(Access::Read, &[]);
    fixture.installed();
    let manager = fixture.manager.clone();
    let there = gone.clone();
    fixture.host(|host| {
        let copy = std::mem::replace(&mut host.stored, Box::new(|_| Err(NoCopy::NotInstalled)));
        host.stored = Box::new(move |plugin| {
            if !there.swap(false, Ordering::Relaxed) {
                return Err(NoCopy::NotInstalled);
            }
            let found = copy(plugin);
            // Whatever was told before: the end of its install is told as late as its removal.
            let mut server = installed();
            server.installed = None;
            let removed = false;
            let end = Changed { server, removed };
            let _ = manager.store_changed(end.clone());
            let removed = true;
            let _ = manager.store_changed(Changed { removed, ..end });
            found
        });
    });
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Offer);
    fixture.nothing_started().await;
}

/// In a project that had the answer from before, the user's own server runs as it did. Once it is
/// gone, Hive's copy does not take that answer: it starts in its limits, or asks where it has none.
#[tokio::test(flavor = "multi_thread")]
async fn hives_copy_stays_in_its_limits_once_the_users_own_server_is_gone() {
    for sandbox in [true, false] {
        let mut fixture = Fixture::plugged(Access::Read, &[]);
        if !sandbox {
            fixture.host(|host| host.sandbox = None);
        }
        let mut language = plugged(Access::Read, fixture.args(&[]));
        language.language.server.existing = vec![Existing {
            program: "fake-lsp".into(),
            project: None,
            folder: None,
            args: fixture.args(&[]),
            check: false,
        }];
        fixture.told(language);
        let before = ("fake".to_owned(), ProjectSettings::BEFORE.into());
        fixture.kept(ProjectSettings {
            code_languages: [before].into(),
            ..Default::default()
        });
        let bin = fake_server().parent().unwrap().as_os_str().to_owned();
        (fixture.manager).settings_changed(&fixture.read(), bin);
        assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Starting);
        fixture.status(CodeState::Ready).await;
        assert_eq!(fixture.limited(), 0);
        let w = fixture.worktree("w");
        let after = fixture.manager.restart(&w, "fake", "/none".into()).unwrap();
        if sandbox {
            assert_eq!(state_of(&after), CodeState::Starting);
            fixture.status(CodeState::Ready).await;
            assert_eq!(fixture.limited(), 1);
        } else {
            assert_eq!((state_of(&after), message(&after)), (CodeState::Ask, READS));
            assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
        }
    }
}

/// Settings hears where a server could not be limited: the user is asked there.
#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_where_a_server_could_not_be_limited_is_named() {
    let fixture = Fixture::plugged(Access::Read, &[]);
    fixture.installed();
    let unlimited = || {
        let mut askable = fixture.manager.askable(&fixture.settings).into_iter();
        let fake = askable.find(|l| l.id == "fake").unwrap();
        (fake.limited, fake.unlimited)
    };
    fixture.open("a.fk", "x");
    assert_eq!(unlimited(), (true, BTreeSet::new()));
    let w = fixture.worktree("w");
    let key = (w.clone(), "fake".to_owned());
    let failed = |failed| {
        let mut state = fixture.manager.state();
        state.looked.get_mut(&key).unwrap().unconfined = failed;
    };
    failed(true);
    assert_eq!(unlimited(), (true, BTreeSet::from([w.into()])));
    failed(false);
    assert_eq!(unlimited(), (true, BTreeSet::new()));
}

/// A copy of another server than the manifest names (what another version of Hive installed for
/// the plugin) is never started, with arguments that are not its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_of_another_server_of_the_plugin_is_not_used() {
    for answer in [None, Some(true)] {
        let mut fixture = Fixture::plugged(Access::Read, &[]);
        let find = copy_of(&fixture);
        fixture.host(|host| {
            host.stored = Box::new(move |plugin| {
                let name = "basedpyright".to_owned();
                find(plugin).map(|stored| Stored { name, ..stored })
            });
        });
        fixture.allow(answer);
        assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Missing);
        fixture.nothing_started().await;
    }
}

/// The store tells of the very install that a server waits for: nobody who hears of it waits, nor
/// looks for the server again while it is on its way.
#[tokio::test(flavor = "multi_thread")]
async fn who_hears_of_an_install_never_waits_for_the_look_that_waits_for_it() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    let find = copy_of(&fixture);
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let (looks, wait) = (Arc::new(AtomicU64::default()), Mutex::new(wait));
    let looked = looks.clone();
    fixture.host(|host| {
        host.stored = Box::new(move |plugin| {
            looked.fetch_add(1, Ordering::Relaxed);
            // Until it is installed.
            let _ = lock(&wait).recv();
            find(plugin)
        });
    });
    let opening = {
        let w = fixture.worktree("w");
        let place = (&*w, &*w, "a.fk");
        let manager = &fixture.manager;
        manager.open(1, place, Some("x".into()), &fixture.read())
    };
    let manager = fixture.manager.clone();
    let opened = tokio::task::spawn_blocking(move || {
        manager.start(opening.ok().unwrap(), OsString::new());
    });
    wait_for(|| looks.load(Ordering::Relaxed) == 1).await;
    let mut server = installed();
    server.installed = None;
    for received in 0..3 {
        server.download = Some(ServerDownload { received, size: 3 });
        let (server, removed) = (server.clone(), false);
        let looking = (fixture.manager).store_changed(Changed { server, removed });
        assert_eq!(looking.recv(), Err(std::sync::mpsc::RecvError));
    }
    assert_eq!(looks.load(Ordering::Relaxed), 1);
    // Its end is told while it is still waited for.
    let (server, removed) = (installed(), false);
    let looking = (fixture.manager).store_changed(Changed { server, removed });
    wait_for(|| looks.load(Ordering::Relaxed) == 1 || !opened.is_finished()).await;
    assert_eq!(
        looking.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    );
    drop(done);
    opened.await.unwrap();
    let _ = looking.recv();
    fixture.status(CodeState::Ready).await;
    assert_eq!((fixture.limited(), fixture.manager.pids().len()), (1, 1));
}

/// Two answers in a row end on the last, whichever is handed on first: "Allow", then "Don't
/// allow", and a file opened meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn settings_read_before_those_in_use_change_nothing() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.allow(Some(true));
    let (first, second) = (fixture.read(), fixture.read());
    fixture.allow(Some(false));
    let last = fixture.read();
    fixture.manager.settings_changed(&last, OsString::new());
    fixture.manager.settings_changed(&first, OsString::new());
    let w = fixture.worktree("w");
    let opened = fixture
        .manager
        .open(1, (&w, &w, "a.fk"), Some("x".into()), &second);
    let status = fixture.manager.start(opened.ok().unwrap(), OsString::new());
    assert_eq!(state_of(&status), CodeState::NotTrusted);
    fixture.nothing_started().await;
}

/// A server starts again only as the answer there is now has it, whoever starts it: after a
/// crash, or for a file opened once another took its place.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_no_longer_allowed_is_never_started_again() {
    for phase in [
        Phase::Waiting(Instant::now(), String::new()),
        Phase::Stopped {
            message: String::new(),
            restart: true,
        },
    ] {
        let mut fixture = Fixture::plugged(Access::Read, &[]);
        fixture.open("a.fk", "x");
        fixture.status(CodeState::Ready).await;
        let key = (fixture.worktree("w"), "fake".to_owned());
        {
            let manager = &fixture.manager;
            let mut state = manager.state();
            manager.stop(&mut state, &key, phase);
            // Since it was found, it could not be limited.
            state.looked.get_mut(&key).unwrap().unconfined = true;
            manager.spawn(&mut state, &key, manager.now());
            assert!(state.servers.is_empty());
        }
        assert_unlimited(&fixture.open("a.fk", "x"));
        assert_eq!((fixture.limited(), fixture.manager.pids().len()), (1, 0));
    }
}

/// Each may wait for its copy to be installed: none waits for another.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_the_settings_looks_for_every_server_at_once() {
    let mut fixture = Fixture::plugged(Access::Project, &[]);
    fixture.open("a.fk", "x");
    fixture.open_in("v", "a.fk", Some("x"));
    let (arrive, arrived) = std::sync::mpsc::channel();
    let looking = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (at_once, arrived) = (looking.clone(), Mutex::new(arrived));
    fixture.host(|host| {
        host.stored = Box::new(move |_| {
            // The second to come lets the first go.
            if at_once.fetch_add(1, Ordering::Relaxed) == 0 {
                let second = lock(&arrived).recv_timeout(Duration::from_secs(10));
                return Err(second.map_or(NoCopy::Damaged, |()| NoCopy::NotInstalled));
            }
            let _ = arrive.send(());
            Err(NoCopy::NotInstalled)
        });
    });
    for worktree in ["w", "v"] {
        let project = ProjectSettings {
            code: Some(true),
            ..Default::default()
        };
        let worktree = fixture.worktree(worktree);
        fixture.settings.projects.insert(worktree, project);
    }
    fixture.settings_changed();
    assert_eq!(looking.load(Ordering::Relaxed), 2);
    let state = fixture.manager.state();
    assert!(state.looked.values().all(|looked| looked.refused.is_none()));
    assert_eq!(state.looked.len(), 2);
}

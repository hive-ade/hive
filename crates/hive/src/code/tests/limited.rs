//! When a server may start (38.21b2, `docs/spike/plugins-languages.md` §6.4), a test for each
//! cell of its table, and what the sandbox needs of the manager.

use std::sync::atomic::AtomicBool;

use super::*;
use crate::code::sandbox::tests::fake_exec;
use crate::plugins::manifest::language::Existing;
use crate::program::write_program;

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
    server.access = access;
    server.args = args;
    server.existing.clear();
    server.project = None;
    server.init = None;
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
            ..Host::default()
        };
        change(&mut host);
        self.manager.set_host(host);
    }

    fn sandbox(&self, exec: PathBuf) -> Sandbox {
        let dir = self.dir.path();
        Sandbox::new(exec, dir.join("hive/cache"), Some(dir.join("home")))
    }

    fn answer(&mut self, answer: Option<bool>) {
        let project = ProjectSettings {
            code: answer,
            ..Default::default()
        };
        let w = self.worktree("w");
        self.settings.projects.insert(w, project);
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

/// The question about a server that did not start limited, for `why`.
fn unlimited(why: &str) -> String {
    format!(
        "Fake's server did not start limited to this project: {why}. \
         Allowed, it runs without limits, as you"
    )
}

const QUESTION: &str = "Code intelligence runs this project's build tools";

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
        (CodeState::Ask, QUESTION)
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
            (CodeState::Ask, QUESTION)
        );
    }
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
        args: Vec::new(),
        check: false,
    }];
    fixture.told(theirs);
    // Why there is none is asked about, in Hive's own words: what else is known is in the log.
    for (why, question, log) in [
        (NoCopy::NotInstalled, "Fake's server is not installed", ""),
        (NoCopy::Damaged, "Fake's server is damaged", ""),
        (
            NoCopy::Refused("srv is a link".into()),
            "Hive's Fake server cannot be used",
            "\nhive: srv is a link\n",
        ),
    ] {
        fixture.host(|host| host.stored = Box::new(move |_| Err(why.clone())));
        let status = fixture.open("a.fk", "x");
        let question = format!(
            "{question}. Allowed, one of yours or the project's runs without limits, as you"
        );
        assert_eq!(
            (state_of(&status), message(&status)),
            (CodeState::Ask, &*question)
        );
        assert_eq!(log_of(&fixture), log);
    }
    fixture.nothing_started().await;
    // With a copy, it is the copy that starts.
    fixture.host(|_| {});
    fixture.open("a.fk", "x");
    assert!(fixture.manager.state().uncopied.is_empty());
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
    }];
    let w = named.worktree("w");
    let opened = named
        .manager
        .open(1, (&w, &w, "a.fk"), Some("x".into()), &settings);
    let status = named.manager.start(opened.ok().unwrap(), OsString::new());
    assert_eq!(
        (state_of(&status), message(&status)),
        (CodeState::Ask, QUESTION)
    );
    named.nothing_started().await;
    assert!(
        !own.with_extension("ran").exists() && !fixture.dir.path().join("w/own-ls.ran").exists()
    );
}

/// Why a copy was missing is forgotten with its worktree.
#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_no_longer_followed_is_asked_nothing() {
    let fixture = Fixture::plugged(Access::Read, &[]);
    fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Ask);
    assert_eq!(fixture.manager.state().uncopied.len(), 1);
    fixture.manager.retain(&HashSet::new());
    assert!(fixture.manager.state().uncopied.is_empty());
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

/// Never asked, `sandbox-exec` missing: asks, says why, and never starts it without.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_sandbox_asks() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    std::fs::remove_file(fixture.exec()).unwrap();
    let why = unlimited("macOS's sandbox could not be set up for it");
    let status = fixture.open("a.fk", "x");
    assert_eq!(
        (state_of(&status), message(&status)),
        (CodeState::Ask, &*why)
    );
    assert_eq!(fixture.status(CodeState::Ask).await, Some(why.clone()));
    // Nor when the settings change or the file is opened again.
    fixture.settings_changed();
    assert_eq!(message(&fixture.open("a.fk", "x")), why);
    let said = format!("\nhive: {} is not there\n", fixture.exec().display());
    assert_eq!(log_of(&fixture), said);
    fixture.nothing_started().await;
    // "Restart" tries the sandbox again.
    fake_exec(&fixture.exec());
    fixture.manager.restart(&fixture.worktree("w"), "fake");
    fixture.status(CodeState::Ready).await;
    assert_eq!(fixture.limited(), 1);
}

/// Never asked, `sandbox-exec` failing: the same; and so for a server that cannot start in it, or
/// refuses to: what it said is no part of the question, which only Hive words.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_sandbox_asks() {
    for (script, modes, why) in [
        (
            "#!/bin/sh\nexit 65\n",
            &[][..],
            "\nhive: it ended (exit status: 65)\n",
        ),
        ("", &["crash-start"], "\nhive: it ended (exit status: 3)\n"),
        (
            "",
            &["no-init"],
            "\nhive: it did not start: Safe. Allow it\n",
        ),
    ] {
        let mut fixture = Fixture::plugged(Access::Read, modes);
        if !script.is_empty() {
            write_program(&fixture.exec(), script);
        }
        fixture.open("a.fk", "x");
        let told = fixture.status(CodeState::Ask).await.unwrap();
        assert_eq!(told, unlimited("it ended before it was ready"));
        assert_eq!(log_of(&fixture), why);
        // Never again by itself, limited or not.
        let tries = fixture.limited();
        fixture.clock.advance(Duration::from_secs(120));
        assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Ask);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(
            (fixture.manager.pids(), fixture.limited()),
            (Vec::new(), tries)
        );
        assert_eq!(fixture.log().exists(), modes == ["no-init"]);
        // A worktree no longer followed is forgotten with why.
        fixture.manager.retain(&HashSet::new());
        assert!(fixture.manager.state().unconfined.is_empty());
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
    let told = fixture.status(CodeState::Ask).await.unwrap();
    assert_eq!(told, unlimited("macOS's sandbox could not be started"));
    assert!(log_of(&fixture).contains("No such file"), "{told}");
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
}

/// Allowed: without the sandbox, whatever its access; the user's own program first, else Hive's
/// copy.
#[tokio::test(flavor = "multi_thread")]
async fn allowed_a_server_starts_without_the_sandbox() {
    for access in [Access::Read, Access::Project] {
        let mut fixture = Fixture::plugged(access, &[]);
        fixture.answer(Some(true));
        fixture.open("a.fk", "x");
        fixture.status(CodeState::Ready).await;
        assert_eq!((fixture.limited(), fixture.manager.pids().len()), (0, 1));
        let asked = fixture.logged("initialize", 1).await;
        assert_eq!(asked[0]["processId"], json!(std::process::id()));
    }
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
    fixture.answer(Some(true));
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Missing);
    // A copy that is there but cannot start says so, not that no program was found.
    for (why, text, log) in [
        (NoCopy::Damaged, "Fake's server is damaged", ""),
        (
            NoCopy::Refused("srv is a link".into()),
            "Hive's Fake server cannot be used",
            "\nhive: srv is a link\n",
        ),
    ] {
        fixture.host(|host| host.stored = Box::new(move |_| Err(why.clone())));
        let status = fixture.open("a.fk", "x");
        assert_eq!(
            (state_of(&status), message(&status)),
            (CodeState::Missing, text)
        );
        assert_eq!(log_of(&fixture), log);
    }
    let mut theirs = plugged(Access::Read, fixture.args(&[]));
    theirs.language.server.existing = vec![Existing {
        program: "fake-lsp".into(),
        project: None,
        args: fixture.args(&["full"]),
        check: false,
    }];
    fixture.told(theirs);
    fixture.host(|_| {});
    // On the login `PATH`.
    let bin = fake_server().parent().unwrap().as_os_str().to_owned();
    (fixture.manager).settings_changed(&fixture.settings, bin);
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
        fixture.answer(Some(false));
        let status = fixture.open("a.fk", "x");
        assert_eq!(state_of(&status), CodeState::NotTrusted);
        fixture.settings_changed();
        let again = fixture.manager.restart(&fixture.worktree("w"), "fake");
        assert_eq!(again.as_ref().map(state_of), Some(CodeState::NotTrusted));
        fixture.nothing_started().await;
    }
}

/// The user's answer may come while the copy is looked for.
#[tokio::test(flavor = "multi_thread")]
async fn refused_while_it_was_looked_for_nothing_starts() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.answer(Some(false));
    let refused = (fixture.settings.clone(), fixture.manager.clone());
    fixture.answer(None);
    let find = copy_of(&fixture);
    fixture.host(|host| {
        host.stored = Box::new(move |plugin| {
            refused.1.settings_changed(&refused.0, OsString::new());
            find(plugin)
        });
    });
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::NotTrusted);
    fixture.nothing_started().await;
}

/// Or between the file opened and its server looked for.
#[tokio::test(flavor = "multi_thread")]
async fn refused_before_it_was_looked_for_nothing_starts() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    let w = fixture.worktree("w");
    let place = (&*w, &*w, "a.fk");
    let opening = fixture
        .manager
        .open(1, place, Some("x".into()), &fixture.settings);
    fixture.answer(Some(false));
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
    fixture.answer(Some(true));
    fixture.settings_changed();
    fixture.status(CodeState::Ready).await;
    assert_ne!(fixture.manager.pids(), first);
    assert_eq!(fixture.limited(), 1);
    fixture.answer(None);
    fixture.settings_changed();
    fixture.status(CodeState::Ready).await;
    assert_eq!((fixture.limited(), fixture.manager.pids().len()), (2, 1));
    fixture.answer(Some(false));
    fixture.settings_changed();
    fixture.status(CodeState::NotTrusted).await;
    assert_eq!(fixture.manager.pids(), Vec::<u32>::new());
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
        fixture.answer(answer);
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
    fixture.manager.restart(&fixture.worktree("w"), "fake");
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

/// What the test above is refused is refused by the sandbox: allowed, the same server does it.
#[tokio::test(flavor = "multi_thread")]
async fn outside_the_sandbox_the_same_server_does_what_it_is_refused_in_it() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.answer(Some(true));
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
    fixture.answer(Some(true));
    let status = fixture.open("a.fk", "x");
    assert_ne!(message(&status), "Fake's server is damaged");
    assert!(!asked.load(Ordering::Relaxed));
    fixture.nothing_started().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_servers_of_a_removed_copy_stop_and_are_not_started_again() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    // Another plugin's: this one stays.
    fixture.manager.copy_removed("other");
    assert_eq!(fixture.manager.pids().len(), 1);
    let gone = Arc::new(AtomicBool::new(true));
    fixture.host(|host| host.stored = Box::new(|_| Err(NoCopy::NotInstalled)));
    fixture.manager.copy_removed("fake-plugin");
    fixture.logged("exit", 1).await;
    let text = fixture.status(CodeState::Ask).await.unwrap();
    assert!(text.starts_with("Fake's server is not installed"), "{text}");
    assert!(fixture.manager.pids().is_empty());

    // Removed while a file was being opened with it: looked for again, not started.
    let fixture = Fixture::plugged(Access::Read, &[]);
    let manager = fixture.manager.clone();
    let there = gone.clone();
    fixture.host(|host| {
        let copy = std::mem::replace(&mut host.stored, Box::new(|_| Err(NoCopy::NotInstalled)));
        host.stored = Box::new(move |plugin| {
            if !there.swap(false, Ordering::Relaxed) {
                return Err(NoCopy::NotInstalled);
            }
            let found = copy(plugin);
            manager.copy_removed(plugin);
            found
        });
    });
    assert_eq!(state_of(&fixture.open("a.fk", "x")), CodeState::Ask);
    fixture.nothing_started().await;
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
    assert!(fixture.manager.state().uncopied.is_empty());
}

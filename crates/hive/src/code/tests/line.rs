//! The editor's line (38.21d): §7's table of `docs/spike/plugins-languages.md`, on a language of
//! Hive's served by the fake server.

use std::collections::BTreeSet;

use hive_protocol::CodeHelp;
use hive_protocol::servers::{
    ServerDownload, ServerFailure, ServerFailureKind, ServerVersion, StoredServer,
};

use super::*;
use crate::servers::fetch::Changed;

const OFFER: &str = "Plug can show definitions, references and errors here.";
const SIZE: u64 = 14_628_291;

/// A [`Fixture`] whose manager knows `plug` of Hive's own plugin `p`, for `*.plug` files, and
/// `p`'s server in the store.
struct Line {
    fixture: Fixture,
    /// The program of Hive's own copy, when it has one.
    copy: Arc<Mutex<Option<PathBuf>>>,
    /// Why that copy is not to be used, when it is not.
    refused: Arc<Mutex<Option<String>>>,
    /// The followed projects' folders and their worktrees'.
    folders: Arc<Mutex<Vec<PathBuf>>>,
    store: StoredServer,
}

impl Line {
    /// No project asked, `more` the rest of the server's manifest, nothing on the `PATH`.
    fn new(more: Value) -> Self {
        Self::on(more, None)
    }

    /// As [`Line::new`], the service `remote`'s.
    fn on(more: Value, remote: Option<&str>) -> Self {
        Self::of(more, remote, "macos")
    }

    /// As [`Line::on`], on the system `os`.
    fn of(more: Value, remote: Option<&str>, os: &'static str) -> Self {
        let mut fixture = Fixture::new(&[]);
        fixture.settings.projects.clear();
        let mut server = json!({
            "name": "plug-ls", "access": "project", "existing": ["plug-ls"],
            "args": [format!("log={}", fixture.log().display())],
        });
        let more = more.as_object().unwrap().clone();
        server.as_object_mut().unwrap().extend(more);
        let manifest = json!({
            "schema": 1, "api": "1.1", "id": "p", "name": "P", "version": "1.0.0",
            "languages": [{"id": "plug", "name": "Plug", "files": ["*.plug"], "server": server}],
        });
        let origin = crate::plugins::manifest::Origin::Shipped;
        let bytes = manifest.to_string();
        let (manifest, problems) = crate::plugins::manifest::parse_from(bytes.as_bytes(), origin);
        assert_eq!(problems, Vec::<String>::new());
        let plugged = languages::Plugged {
            plugin: "p".into(),
            plugin_name: "P".into(),
            shipped: true,
            listed: false,
            language: manifest.unwrap().languages.remove(0),
        };
        fixture
            .manager
            .set_languages(Languages::new(vec![plugged]).0);
        let copy: Arc<Mutex<Option<PathBuf>>> = Arc::default();
        let kept = copy.clone();
        let refused: Arc<Mutex<Option<String>>> = Arc::default();
        let why = refused.clone();
        let folders: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let followed = folders.clone();
        fixture.manager.set_host(Host {
            stored: Box::new(move |plugin| {
                if let Some(why) = lock(&why).clone() {
                    return Err(NoCopy::Refused(why));
                }
                let program = lock(&kept).clone().filter(|_| plugin == "p");
                let program = program.ok_or(NoCopy::NotInstalled)?;
                let folder = program.parent().unwrap().to_owned();
                let held = Box::new(());
                Ok(Stored {
                    name: "plug-ls".into(),
                    program,
                    folder,
                    held,
                })
            }),
            remote: remote.map(str::to_owned),
            os,
            folders: Box::new(move || lock(&followed).clone()),
            ..Host::default()
        });
        std::fs::create_dir(fixture.dir.path().join("bin")).unwrap();
        let store = StoredServer {
            plugin: "p".into(),
            name: "plug-ls".into(),
            offered: Some(ServerVersion {
                version: "2".into(),
                bytes: SIZE,
            }),
            installed: None,
            update: false,
            download: None,
            failed: None,
            left: 0,
            withdrawn: None,
        };
        let line = Self {
            fixture,
            copy,
            refused,
            folders,
            store,
        };
        line.changed();
        line
    }

    /// [`Line::new`], its server one Hive can install.
    fn offered(more: Value) -> Self {
        let line = Self::new(more);
        let made = BTreeSet::new();
        line.manager().set_offers(vec![line.store.clone()], made);
        line
    }

    fn manager(&self) -> &Manager {
        &self.fixture.manager
    }

    fn bin(&self) -> OsString {
        self.fixture.dir.path().join("bin").into_os_string()
    }

    /// Puts the fake server on the `PATH` as `name`.
    fn on_path(&self, name: &str) {
        let program = Path::new(&self.bin()).join(name);
        std::os::unix::fs::symlink(fake_server(), program).unwrap();
    }

    /// Tells the manager the settings and the `PATH`.
    fn changed(&self) {
        (self.manager()).settings_changed(&self.fixture.read(), self.bin());
    }

    /// The answer for `plug` in `w`.
    fn answer(&mut self, allowed: bool) {
        self.fixture.answer("w", "plug", allowed);
    }

    /// `w`'s one answer for every language, from before 38.21d.
    fn before(&mut self, code: Option<bool>) {
        let w = self.fixture.worktree("w");
        self.fixture.settings.projects.entry(w).or_default().code = code;
    }

    fn open(&self) -> Status {
        status(self.fixture.open("a.plug", "x"))
    }

    /// The store tells of `change`d `p`.
    fn stored(&mut self, change: impl FnOnce(&mut StoredServer)) {
        let was = self.store.installed.is_some();
        change(&mut self.store);
        let removed = was && self.store.installed.is_none();
        let server = self.store.clone();
        let _ = (self.manager().store_changed(Changed { server, removed })).recv();
    }

    /// `p`'s server is installed: its download done, its files there.
    fn install(&mut self) {
        *lock(&self.copy) = Some(fake_server());
        self.stored(|s| {
            s.download = None;
            s.failed = None;
            s.installed = s.offered.clone();
        });
    }

    /// What every app was told, in order, since the last time.
    fn told(&mut self) -> Vec<Status> {
        let mut told = Vec::new();
        while let Ok((to, message)) = self.fixture.out.try_recv() {
            assert_eq!(to, None);
            told.push(status(message));
        }
        told
    }

    /// Waits for the next status `state`.
    async fn wait(&mut self, state: CodeState) {
        self.fixture.status(state).await;
    }

    /// How often the fake server was started.
    async fn started(&self) -> usize {
        self.fixture.logged("initialize", 0).await.len()
    }
}

fn status(message: Control) -> Status {
    match message {
        Control::CodeStatus {
            state,
            message,
            progress,
            help,
            ..
        } => Status {
            state,
            message,
            progress,
            help,
        },
        other => panic!("{other:?}"),
    }
}

/// `state` with `message`, and `p`'s server to act on.
fn of_store(state: CodeState, message: Option<&str>, report: bool) -> Status {
    Status {
        help: Some(CodeHelp::Server {
            plugin: "p".into(),
            size: SIZE,
            report,
        }),
        ..Status::new(state, message.map(str::to_owned))
    }
}

fn offer() -> Status {
    of_store(CodeState::Offer, Some(OFFER), false)
}

/// Nothing to say, though the server can be installed.
fn quiet() -> Status {
    of_store(CodeState::Missing, None, false)
}

fn ask(sentence: &str) -> Status {
    Status::new(CodeState::Ask, sentence.to_owned())
}

const QUESTION: &str =
    "Plug's server can run this project's code and any program, as you. Allow it in w?";

#[tokio::test(flavor = "multi_thread")]
async fn a_server_hive_can_install_is_offered_until_not_now_once_for_the_language() {
    let mut line = Line::offered(json!({}));
    assert_eq!(line.open(), offer());
    // The answer alone says it: nothing is sent before it.
    assert_eq!(line.told(), []);
    // It stands for another file, in another project too, and through other settings.
    let other = line.fixture.open_in("v", "b.plug", Some("y"));
    assert_eq!(status(other), offer());
    line.fixture.settings.code.idle_minutes += 1;
    line.changed();
    assert_eq!(line.told(), []);
    // "Not now": gone everywhere, for good.
    line.manager().dismiss_offer("other");
    assert_eq!(line.told(), []);
    line.manager().dismiss_offer("plug");
    assert_eq!(line.told(), [quiet(), quiet()]);
    assert_eq!(line.open(), quiet());
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offer_ends_a_minute_after_its_last_file_and_one_made_before_is_not_made_again() {
    let line = Line::offered(json!({}));
    assert_eq!(line.open(), offer());
    line.fixture.open("b.plug", "y");
    let w = line.fixture.worktree("w");
    line.manager().close(1, &w, "a.plug");
    assert_eq!(line.open(), offer());
    line.manager().close(1, &w, "a.plug");
    line.manager().close(1, &w, "b.plug");
    // The editor closes one file to show another.
    let pass = |seconds| line.fixture.clock.advance(Duration::from_secs(seconds));
    pass(59);
    assert_eq!(line.open(), offer());
    // Open, it stands however long; counted anew from each close.
    pass(600);
    assert_eq!(line.open(), offer());
    line.manager().close(1, &w, "a.plug");
    pass(59);
    // A file of another language neither ends it nor keeps it.
    line.fixture.open("a.fk", "x");
    line.manager().close(1, &w, "a.fk");
    pass(1);
    assert_eq!(line.open(), quiet());

    // Its worktree gone, as closed.
    let line = Line::offered(json!({}));
    assert_eq!(line.open(), offer());
    line.manager().retain(&HashSet::new());
    line.fixture.clock.advance(Duration::from_secs(60));
    assert_eq!(line.open(), quiet());

    // Recorded in an earlier run.
    let line = Line::new(json!({}));
    let made = BTreeSet::from(["plug".to_owned()]);
    line.manager().set_offers(vec![line.store.clone()], made);
    assert_eq!(line.open(), quiet());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_offered_that_hive_cannot_install() {
    let missing = || {
        let message = "No Plug server: plug-ls not found on PATH".to_owned();
        Status::new(CodeState::Missing, message)
    };
    // Not in the store, no build for this computer, another server than the manifest's.
    let line = Line::new(json!({}));
    assert_eq!(line.open(), missing());
    let mut line = Line::new(json!({}));
    line.stored(|s| s.offered = None);
    assert_eq!(line.open(), missing());
    let mut line = Line::new(json!({}));
    line.stored(|s| s.name = "other-ls".into());
    assert_eq!(line.open(), missing());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_shows_its_download_then_asks_and_the_answer_starts_the_copy() {
    let mut line = Line::offered(json!({}));
    assert_eq!(line.open(), offer());
    let download = |received| ServerDownload {
        received,
        size: SIZE,
    };
    line.stored(|s| s.download = Some(download(0)));
    line.stored(|s| s.download = Some(download(6_100_000)));
    let installing = |progress: &str| Status {
        progress: Some(progress.to_owned()),
        ..of_store(CodeState::Installing, Some("Installing Plug"), false)
    };
    assert_eq!(
        line.told(),
        [installing("0.0 of 14.6 MB"), installing("6.1 of 14.6 MB")]
    );
    // A file opened meanwhile says the same.
    assert_eq!(line.open(), installing("6.1 of 14.6 MB"));
    // Installing allows nothing.
    line.install();
    assert_eq!(line.told(), [ask(QUESTION)]);
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
    line.answer(true);
    line.changed();
    line.wait(CodeState::Ready).await;
    assert_eq!(line.started().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_installed_server_starts_where_it_is_allowed_already_and_stops_when_removed() {
    let mut line = Line::offered(json!({}));
    line.answer(true);
    line.changed();
    assert_eq!(line.open(), offer());
    line.install();
    line.wait(CodeState::Ready).await;
    line.told();
    let running = line.manager().pids();
    assert_eq!(running.len(), 1);
    // An update on its way, and one that failed or ended, leave it running.
    let download = ServerDownload {
        received: 1,
        size: SIZE,
    };
    line.stored(|s| s.download = Some(download));
    line.stored(|s| s.download = None);
    line.stored(|s| {
        s.installed = Some(ServerVersion {
            version: "3".into(),
            bytes: 9,
        });
    });
    assert_eq!(line.told(), []);
    assert_eq!(line.manager().pids(), running);
    // Removed: its files are no longer a server's, and it is not offered again.
    *lock(&line.copy) = None;
    line.stored(|s| s.installed = None);
    assert_eq!(line.told(), [quiet()]);
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_not_from_the_store_is_not_touched_by_it() {
    let mut line = Line::offered(json!({}));
    line.on_path("plug-ls");
    line.answer(true);
    line.changed();
    assert_eq!(line.open().state, CodeState::Starting);
    line.wait(CodeState::Ready).await;
    let running = line.manager().pids();
    line.install();
    *lock(&line.copy) = None;
    line.stored(|s| s.installed = None);
    assert_eq!(line.told(), []);
    assert_eq!(line.manager().pids(), running);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_install_says_why_until_another_and_a_cancelled_one_is_offered_still() {
    let mut line = Line::offered(json!({}));
    assert_eq!(line.open(), offer());
    let start = |s: &mut StoredServer| {
        s.failed = None;
        s.download = Some(ServerDownload {
            received: 0,
            size: SIZE,
        });
    };
    line.stored(start);
    line.stored(|s| s.download = None);
    assert_eq!(line.told()[1..], [offer()]);
    use ServerFailureKind::*;
    for (kind, report) in [
        (Network, false),
        (Mismatch, true),
        (Archive, true),
        (Publisher, true),
        (Disk, false),
        (Other, false),
    ] {
        line.stored(start);
        line.stored(|s| {
            s.download = None;
            s.failed = Some(ServerFailure {
                kind,
                message: "It broke.".into(),
            });
        });
        let failed = of_store(CodeState::Failed, Some("It broke."), report);
        assert_eq!(line.told()[1..], [failed], "{kind:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_whose_program_is_gone_is_damaged() {
    let mut line = Line::new(json!({}));
    line.stored(|s| s.installed = s.offered.clone());
    let damaged = of_store(CodeState::Damaged, Some("Plug's files are damaged"), false);
    assert_eq!(line.open(), damaged);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_withdrawn_says_why_and_is_used_again_once_it_is_not() {
    for more in [json!({}), json!({"setup": "get plug-ls"})] {
        let mut line = Line::offered(more);
        line.install();
        line.answer(true);
        line.changed();
        assert_eq!(line.open().state, CodeState::Starting);
        line.wait(CodeState::Ready).await;
        line.told();
        // Taken back, and Hive has no other: its server stops, as for a removal.
        let offered = line.store.offered.take();
        line.store.withdrawn = Some("Taken back.".into());
        *lock(&line.refused) = line.store.withdrawn.clone();
        let tell = |line: &Line, removed: bool| {
            let server = line.store.clone();
            let _ = (line.manager().store_changed(Changed { server, removed })).recv();
        };
        tell(&line, true);
        let why = "Hive cannot use its copy of Plug's server: Taken back.";
        let gone = Status::new(CodeState::Failed, why.to_owned());
        assert_eq!(line.told().last(), Some(&gone));
        assert_eq!(line.manager().pids(), Vec::<u32>::new());
        // Told again with nothing new, nothing is looked for.
        tell(&line, false);
        assert_eq!(line.told(), []);
        // A mistake, put right.
        line.store.offered = offered;
        line.store.withdrawn = None;
        *lock(&line.refused) = None;
        tell(&line, false);
        assert_eq!(
            line.told().last().map(|s| s.state),
            Some(CodeState::Starting)
        );
        line.wait(CodeState::Ready).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_waits_for_the_program_it_needs_until_checked_again() {
    let needs =
        json!([{"program": "plug-tool", "name": "Plug Tools", "url": "https://plug.example/get"}]);
    let mut line = Line::offered(json!({"needs": needs}));
    line.install();
    // The question comes first: nothing else matters to a project not allowed.
    assert_eq!(line.open(), ask(QUESTION));
    line.answer(true);
    line.changed();
    let lacking = Status {
        help: Some(CodeHelp::Tool {
            name: "Plug Tools".into(),
            url: "https://plug.example/get".into(),
        }),
        ..Status::new(
            CodeState::NeedsTool,
            "Plug needs plug-tool, which is not on your PATH.".to_owned(),
        )
    };
    assert_eq!(line.told(), std::slice::from_ref(&lacking));
    let w = line.fixture.worktree("w");
    let again = |line: &Line| line.manager().restart(&w, "plug", line.bin());
    assert_eq!(again(&line).map(status), Some(lacking));
    assert!(line.manager().absent(&w, "plug"));
    line.on_path("plug-tool");
    assert_eq!(
        again(&line).map(|s| status(s).state),
        Some(CodeState::Starting)
    );
    assert!(!line.manager().absent(&w, "plug"));
    line.wait(CodeState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_was_there_before_needs_no_more_than_it_did() {
    let needs =
        json!([{"program": "plug-tool", "name": "Plug Tools", "url": "https://plug.example/get"}]);
    let mut line = Line::new(json!({"needs": needs}));
    line.on_path("plug-ls");
    line.before(Some(true));
    line.changed();
    assert_eq!(line.open().state, CodeState::Starting);
    line.wait(CodeState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_only_a_command_installs_shows_it() {
    let line = Line::new(json!({"setup": "plug install plug-ls"}));
    let command = Status {
        help: Some(CodeHelp::Command {
            command: "plug install plug-ls".into(),
        }),
        ..Status::new(
            CodeState::Command,
            "No Plug server: plug-ls not found on PATH".to_owned(),
        )
    };
    assert_eq!(line.open(), command);
    // Run by the user, then "Check again": asked about, and nothing starts.
    line.on_path("plug-ls");
    let w = line.fixture.worktree("w");
    let again = line.manager().restart(&w, "plug", line.bin());
    assert_eq!(again.map(status), Some(ask(QUESTION)));
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn hives_copy_that_only_reads_is_asked_about_as_nothing_limits_it() {
    // Linux, WSL and Windows are no Mac.
    for (remote, os, place) in [
        (None, "macos", "this Mac"),
        (None, "linux", "this computer"),
        (None, "windows", "this computer"),
        (Some("devbox"), "linux", "devbox"),
    ] {
        let mut line = Line::of(json!({"access": "read"}), remote, os);
        *lock(&line.copy) = Some(fake_server());
        let question = format!(
            "Nothing limits Plug's server on {place}: it can read your files and run programs there, as you. Allow it in w?"
        );
        assert_eq!(line.open(), ask(&question));
        // Refused: a host's answer is shown nowhere but here.
        line.answer(false);
        line.changed();
        let why = remote.map(|_| "Not allowed for this project".to_owned());
        assert_eq!(line.told(), [Status::new(CodeState::NotTrusted, why)]);
    }
}

/// The user's own server, or the project's, is no copy of Hive's: what it does is not known, whatever
/// Hive's would do.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_of_the_users_own_is_asked_about_as_one_that_runs_the_projects_code() {
    let line = Line::new(json!({"access": "read"}));
    line.on_path("plug-ls");
    assert_eq!(line.open(), ask(QUESTION));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_allowed_before_asks_nothing_for_a_server_there_and_asks_for_a_copy() {
    // Its server was there: it runs as before.
    let mut line = Line::offered(json!({}));
    line.on_path("plug-ls");
    line.before(Some(true));
    line.changed();
    assert_eq!(line.open().state, CodeState::Starting);
    line.wait(CodeState::Ready).await;
    // One installed since asks.
    let mut line = Line::offered(json!({}));
    line.before(Some(true));
    line.changed();
    assert_eq!(line.open(), offer());
    assert_eq!(line.told(), []);
    line.install();
    assert_eq!(line.told(), [ask(QUESTION)]);
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
    // An answer for the language wins over it.
    let mut line = Line::new(json!({}));
    line.on_path("plug-ls");
    line.before(Some(true));
    line.answer(false);
    line.changed();
    assert_eq!(line.open().state, CodeState::NotTrusted);
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_refused_as_a_whole_is_offered_and_starts_nothing_whatever_else_it_says() {
    let mut line = Line::offered(json!({}));
    line.before(Some(false));
    line.answer(true);
    line.changed();
    let refused = Status::new(CodeState::NotTrusted, None);
    assert_eq!(line.open(), refused);
    line.install();
    assert_eq!(line.open(), refused);
    assert_eq!(line.told(), []);
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
    // The offer was not used up by it: made once it is allowed and was looked for.
    *lock(&line.copy) = None;
    line.stored(|s| s.installed = None);
    line.before(None);
    line.changed();
    let starting = Status::new(CodeState::Starting, "Plug: starting…".to_owned());
    assert_eq!(line.told(), [starting, offer()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_language_off_is_not_offered() {
    let mut line = Line::offered(json!({}));
    line.fixture.settings.code.off = vec!["plug".into()];
    line.answer(true);
    line.changed();
    let off = Status::new(CodeState::Off, "Plug: off in Settings".to_owned());
    assert_eq!(line.open(), off);
    line.install();
    assert_eq!(line.open(), off);
    assert_eq!(line.manager().pids(), Vec::<u32>::new());
    // Nor asked about, in a project never asked: also once it was offered, or found.
    let turned_off = |line: &mut Line| {
        line.fixture.settings.code.off = vec!["plug".into()];
        line.changed();
        assert_eq!(line.told(), std::slice::from_ref(&off));
        assert_eq!(line.open(), off);
    };
    let mut line = Line::offered(json!({}));
    assert_eq!(line.open(), offer());
    turned_off(&mut line);
    let mut line = Line::offered(json!({}));
    line.on_path("plug-ls");
    assert_eq!(line.open(), ask(QUESTION));
    turned_off(&mut line);
    // Turned on again, it is asked about as before.
    line.fixture.settings.code.off.clear();
    line.changed();
    assert_eq!(line.told(), [ask(QUESTION)]);
    // None was found in a project allowed before 38.21d.
    let mut line = Line::new(json!({}));
    line.before(Some(true));
    line.changed();
    assert_eq!(line.open().state, CodeState::Missing);
    turned_off(&mut line);
}

#[tokio::test(flavor = "multi_thread")]
async fn whether_a_server_runs_is_of_the_answers_and_of_what_was_found() {
    use CodeState::{Ask, NotTrusted, Starting};
    for access in ["project", "read"] {
        // The project's old answer for all, the language's own: with Hive's copy, with a server
        // of the user's on the `PATH`.
        for (code, plug, copy, path) in [
            (None, None, Ask, Ask),
            (Some(true), None, Ask, Starting),
            (None, Some(true), Starting, Starting),
            (Some(true), Some(true), Starting, Starting),
            (None, Some(false), NotTrusted, NotTrusted),
            (Some(true), Some(false), NotTrusted, NotTrusted),
            (Some(false), Some(true), NotTrusted, NotTrusted),
        ] {
            for (copied, expected) in [(true, copy), (false, path)] {
                let mut line = Line::offered(json!({"access": access}));
                match copied {
                    true => line.install(),
                    false => line.on_path("plug-ls"),
                }
                line.before(code);
                if let Some(plug) = plug {
                    line.answer(plug);
                }
                line.changed();
                let case = format!("{access} {code:?} {plug:?} copy: {copied}");
                assert_eq!(line.open().state, expected, "{case}");
                let running = usize::from(expected == Starting);
                assert_eq!(line.manager().pids().len(), running, "{case}");
                // The settings told again decide the same.
                line.changed();
                assert_eq!(line.manager().pids().len(), running, "{case}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_answer_stands_for_the_users_own_entry_and_not_for_a_plugins() {
    for (plugin, expected) in [(false, CodeState::Starting), (true, CodeState::Ask)] {
        let mut line = Line::new(json!({}));
        let mut entry = line.fixture.settings.code.servers[0].clone();
        entry.language = "mine".into();
        entry.files = vec!["*.mine".into()];
        entry.plugin = plugin;
        line.fixture.settings.code.servers.push(entry);
        line.before(Some(true));
        line.changed();
        let opened = status(line.fixture.open("a.mine", "x"));
        assert_eq!(opened.state, expected);
        let askable = line.manager().askable(&line.fixture.settings);
        let mine = askable.iter().find(|l| l.id == "mine").unwrap();
        assert_eq!(mine.before, !plugin);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_answer_kept_by_name_stands_for_the_users_server_and_never_for_a_copy() {
    for (copied, expected) in [(false, CodeState::Starting), (true, CodeState::Ask)] {
        let mut line = Line::offered(json!({}));
        let w = line.fixture.worktree("w");
        let project = line.fixture.settings.projects.entry(w).or_default();
        let before = ProjectSettings::BEFORE;
        (project.code_languages).insert("plug".into(), before.into());
        line.changed();
        match copied {
            true => line.install(),
            false => line.on_path("plug-ls"),
        }
        assert_eq!(line.open().state, expected);
        assert_eq!(line.manager().pids().len(), usize::from(!copied));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_app_hears_what_checking_again_or_opening_a_file_found() {
    let mut line = Line::offered(json!({}));
    let open_as =
        |line: &Line, session, path| status(line.fixture.open_as(session, "w", path, Some("x")));
    assert_eq!(open_as(&line, 1, "a.plug"), offer());
    assert_eq!(open_as(&line, 2, "a.plug"), offer());
    assert_eq!(line.told(), []);
    // "Check again" in one: the other hears it too, once.
    line.on_path("plug-ls");
    let w = line.fixture.worktree("w");
    let again = line.manager().restart(&w, "plug", line.bin());
    assert_eq!(again.map(status), Some(ask(QUESTION)));
    assert_eq!(line.told(), [ask(QUESTION)]);
    // As when one opens another file.
    let mut line = Line::offered(json!({}));
    assert_eq!(open_as(&line, 1, "a.plug"), offer());
    line.on_path("plug-ls");
    assert_eq!(open_as(&line, 2, "b.plug"), ask(QUESTION));
    assert_eq!(line.told(), [ask(QUESTION)]);
    assert_eq!(open_as(&line, 2, "a.plug"), ask(QUESTION));
    assert_eq!(line.told(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_removed_while_its_files_were_closed_is_not_asked_about() {
    let mut line = Line::offered(json!({}));
    line.install();
    assert_eq!(line.open(), ask(QUESTION));
    let w = line.fixture.worktree("w");
    line.manager().close(1, &w, "a.plug");
    *lock(&line.copy) = None;
    line.stored(|s| s.installed = None);
    assert_eq!(line.open(), offer());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_of_a_project_never_asked_about_runs_even_to_be_checked() {
    let existing = json!([{"program": "plug-ls", "project": "tools/plug-ls", "check": true}]);
    let on_path = json!([{"program": "plug-ls", "check": true}]);
    // In the project; there, but found on the `PATH`; a link on the `PATH` that leads there.
    for (existing, on_path, linked) in [
        (existing, false, false),
        (on_path.clone(), true, false),
        (on_path, false, true),
    ] {
        let mut line = Line::new(json!({"existing": existing}));
        let w = PathBuf::from(line.fixture.worktree("w"));
        let ran = line.fixture.dir.path().join("ran");
        let script = format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", ran.display());
        std::fs::create_dir(w.join("tools")).unwrap();
        let program = w.join("tools/plug-ls");
        crate::program::write_program(&program, script);
        if linked {
            std::os::unix::fs::symlink(&program, Path::new(&line.bin()).join("plug-ls")).unwrap();
        }
        let path = match on_path {
            true => w.join("tools").into_os_string(),
            false => line.bin(),
        };
        let changed = |line: &Line| {
            (line.manager()).settings_changed(&line.fixture.read(), path.clone());
        };
        changed(&line);
        assert_eq!(line.open(), ask(QUESTION));
        let w = line.fixture.worktree("w");
        let restarted = line.manager().restart(&w, "plug", OsString::new());
        assert_eq!(restarted.map(status), Some(ask(QUESTION)));
        assert!(!ran.exists());
        // Allowed, it is checked, and does not pass.
        line.answer(true);
        changed(&line);
        assert_eq!(
            line.told().last().map(|s| s.state),
            Some(CodeState::Missing)
        );
        assert!(ran.exists());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_of_another_worktree_or_project_never_runs_unasked_nor_for_the_palette() {
    let existing = json!([{"program": "plug-ls", "check": true}]);
    let line = Line::offered(json!({"existing": existing}));
    let ran = line.fixture.dir.path().join("ran");
    let script = format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", ran.display());
    crate::program::write_program(&Path::new(&line.bin()).join("plug-ls"), script);
    let available = |line: &Line| {
        let found = (line.manager()).available(&line.fixture.settings, &line.bin());
        found.len()
    };
    let (w, v) = (line.fixture.worktree("w"), line.fixture.worktree("v"));
    // `bin` is the main checkout of the worktree opened; then another followed project.
    let bin = line.bin().into_string().unwrap();
    let open = |project: &str| {
        let place = (w.as_str(), project, "a.plug");
        let opening = (line.manager()).open(1, place, Some("x".into()), &line.fixture.read());
        status(line.manager().start(opening.ok().unwrap(), OsString::new()))
    };
    assert_eq!(open(&bin).state, CodeState::Ask);
    line.manager().close(1, &w, "a.plug");
    *lock(&line.folders) = vec![v.into(), bin.into()];
    assert_eq!(status(line.fixture.open_in("v", "a.plug", Some("x"))), {
        ask("Plug's server can run this project's code and any program, as you. Allow it in v?")
    });
    assert_eq!(available(&line), 0);
    assert!(!ran.exists());
    // In no project's folder, it is the user's: checked, and it does not pass.
    lock(&line.folders).clear();
    assert_eq!(available(&line), 1);
    assert!(ran.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_projects_name_is_shown_clean_and_short() {
    let line = Line::new(json!({}));
    line.on_path("plug-ls");
    let name = format!("a\u{202e}b\n{}", "x".repeat(200));
    std::fs::create_dir(line.fixture.dir.path().join(&name)).unwrap();
    let asked = status(line.fixture.open_in(&name, "a.plug", Some("x")));
    let message = asked.message.unwrap();
    let shown = message.split("Allow it in ").nth(1).unwrap();
    assert!(shown.chars().count() <= 66, "{shown}");
    assert!(shown.starts_with('a') && shown.ends_with('?'), "{shown}");
    assert!(
        !message.contains(|c: char| c.is_control() || c == '\u{202e}'),
        "{message:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_languages_to_install_are_those_with_no_server_here() {
    let mut line = Line::offered(json!({}));
    let available = |line: &Line| {
        let found = (line.manager()).available(&line.fixture.settings, &line.bin());
        let found: Vec<_> = (found.into_iter())
            .map(|l| (l.plugin, l.name, l.size))
            .collect();
        found
    };
    let plug = vec![("p".to_owned(), "Plug".to_owned(), SIZE)];
    assert_eq!(available(&line), plug);
    // Whatever was answered to the offer.
    line.open();
    line.manager().dismiss_offer("plug");
    assert_eq!(available(&line), plug);
    line.fixture.settings.code.off = vec!["plug".into()];
    assert_eq!(available(&line), []);
    line.fixture.settings.code.off.clear();
    line.stored(|s| {
        s.download = Some(ServerDownload {
            received: 0,
            size: SIZE,
        });
    });
    assert_eq!(available(&line), []);
    line.install();
    assert_eq!(available(&line), []);
    line.stored(|s| s.installed = None);
    assert_eq!(available(&line), plug);
    // One the app installs by itself is not downloaded.
    line.manager().set_host(Host {
        carried: Box::new(|plugin| plugin == "p"),
        ..Host::default()
    });
    assert_eq!(available(&line), []);
    line.manager().set_host(Host::default());
    // The user's own server, by an entry of the settings or on the `PATH`.
    let mut mine = line.fixture.settings.code.servers[0].clone();
    mine.language = "plug".into();
    line.fixture.settings.code.servers.push(mine);
    assert_eq!(available(&line), []);
    line.fixture.settings.code.servers.pop();
    line.on_path("plug-ls");
    assert_eq!(available(&line), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_can_be_asked_about_the_settings_own_languages_and_every_plugins() {
    let line = Line::new(json!({}));
    let own = |id: &str, name: &str, before| Askable {
        id: id.to_owned(),
        name: name.to_owned(),
        before,
        limited: false,
        unlimited: BTreeSet::new(),
    };
    let askable = line.manager().askable(&line.fixture.settings);
    assert_eq!(
        askable[..2],
        [own("fake", "fake", true), own("plug", "Plug", true)]
    );
    assert!(askable.contains(&own("rust", "Rust", true)));
    // One of the settings and of a plugin is one language; a plugin's own is one the answer
    // from before does not cover.
    let mut settings = line.fixture.settings.clone();
    settings.code.servers[0].language = "rust".into();
    let askable = line.manager().askable(&settings);
    assert_eq!(askable.iter().filter(|l| l.id == "rust").count(), 1);
    let languages = plug(&line.fixture);
    line.manager().set_languages(languages);
    let askable = line.manager().askable(&line.fixture.settings);
    assert!(askable.contains(&own("plug", "Plug", false)));
}

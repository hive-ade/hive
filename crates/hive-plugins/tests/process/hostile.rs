//! Hostile plugins (31.2m, `docs/spike/plugins.md` §4.6, §5.4, §6): components written in WAT
//! that flood, hang, grow, render too much, reach for hosts, programs and paths they were not
//! granted, and send links that are not `https`, run by the real `hive-plugins` under the
//! service's side (`hive::plugins::host`) at the spike's limits, its memory looked at every
//! 20 ms. Each attack ends as the spike promises (refused with its error, the call stopped, the
//! process ended, the plugin turned off after 3 crashes), and through each a calm plugin beside
//! it still answers within a render's deadline ([`Lab::unharmed`]).
//!
//! Attacks covered elsewhere: a plugin that hangs a render, traps, grows its memory past
//! 128 MiB (each memory, and all of them together), grows the process past its memory, floods
//! `log`, sleeps in WASI, or does not fit the world (`binary.rs`); frames that are not the
//! protocol's, error output past the rate, a host call with no call running, a process that
//! does not answer, the ninth process, the sixteen calls waiting, a process's first second
//! (`hive::plugins::host`'s tests); every check of a host call (`hive::plugins::calls`' and
//! this crate's `net` tests), among them `list-agents` without the `agents` grant and
//! `get-setting` of a setting or a secret another plugin declares too; a call's worktree or
//! `run`'s `cwd` that is a crafted path: only one `Projects::tree` (`projects.tree`) finds is
//! followed (`hive::projects`' tests; `plugin_place` refuses a command, view or action made
//! anywhere else, `hive::daemon::plugins`' tests); every cap of a view and a status item
//! (`hive::plugins::view`'s tests); renders and their rate per view in the service
//! (`hive::daemon::plugins::views`' tests).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hive::plugins::calls::{Pending, Service};
use hive::plugins::host::{Code, Config, Failure, Hosts};
use hive::plugins::secrets::Secrets;
use hive_protocol::plugin::host::{
    PluginAgent, PluginCall, PluginContext, PluginEvent, RENDER_DEADLINE,
};
use hive_protocol::plugin::view::StatusItem;
use serde_json::{Value as Json, json};

use crate::binary::{BIN, Plugin, call, until};
use crate::components::{self, Data, HANG, OK};

/// Where a body makes a large text (1 MiB in), the pointer pairs that name it (3 MiB in), and
/// the rows that name those (3.5 MiB in); memory grown to [`PAGES`] for them.
const TEXT_AT: u32 = 1 << 20;
const PAIRS_AT: u32 = 3 << 20;
const ROWS_AT: u32 = 7 << 19;
const PAGES: u32 = 64;
/// What the guest is refused once copying out of it passes 4 MiB.
const COPIED: &str = "crashed: it gave Hive more than 4 MiB at once";

/// What the hostile plugins reach of the service: two followed worktrees, a folder of
/// programs, the plugins' data, and what it was asked.
struct Seen {
    followed: Vec<PathBuf>,
    bin: PathBuf,
    data: PathBuf,
    notices: Mutex<Vec<String>>,
    refreshes: AtomicUsize,
    /// How many events were delivered, and to which plugin.
    events: AtomicUsize,
    listener: Mutex<Option<Code>>,
}

impl Service for Seen {
    fn worktree(&self, worktree: &str) -> std::io::Result<PathBuf> {
        let found = self.followed.iter().find(|dir| Path::new(worktree) == *dir);
        found.cloned().ok_or(std::io::ErrorKind::NotFound.into())
    }

    fn agents(&self) -> Pending<'_, Vec<PluginAgent>> {
        Box::pin(async { Vec::new() })
    }

    fn notify(&self, message: String) -> Pending<'_, ()> {
        self.notices.lock().unwrap().push(message);
        Box::pin(async {})
    }

    fn settings(&self, _: &str) -> BTreeMap<String, Json> {
        BTreeMap::new()
    }

    fn data(&self) -> Option<PathBuf> {
        Some(self.data.clone())
    }

    fn secrets(&self) -> Option<Arc<dyn Secrets>> {
        None
    }

    fn path(&self) -> Option<OsString> {
        Some(self.bin.clone().into())
    }

    fn code(&self, _: &str, _: &PluginEvent) -> Pending<'_, Option<(Code, u64)>> {
        self.events.fetch_add(1, Ordering::SeqCst);
        let code = self.listener.lock().unwrap().clone();
        Box::pin(async move { code.map(|code| (code, 0)) })
    }

    fn refresh(&self, _: &str, _: &str) -> Pending<'_, bool> {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { true })
    }
}

/// What a hostile plugin is up against: the service's side at the spike's limits, the
/// service it reaches, the worktrees, and a calm plugin, started, beside it.
struct Lab {
    hosts: Hosts,
    watch: tokio::task::JoinHandle<()>,
    seen: Arc<Seen>,
    /// The followed worktree, another project's (followed too), a folder of neither.
    work: PathBuf,
    other: PathBuf,
    outside: PathBuf,
    calm: (Plugin, Code),
    _tmp: tempfile::TempDir,
}

impl Lab {
    async fn new() -> Self {
        Self::with(|_| {}).await
    }

    /// [`Lab::new`], its limits changed by `change`.
    async fn with(change: impl FnOnce(&mut Config)) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        let [work, other, outside, bin, data] =
            ["work", "other", "outside", "bin", "data"].map(|name| root.join(name));
        for dir in [&work, &other, &outside, &bin, &data, &work.join(".git")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(work.join("hello"), "hi there").unwrap();
        std::fs::write(work.join(".git/config"), "[core]").unwrap();
        std::fs::write(other.join("secret"), "theirs").unwrap();
        std::fs::write(outside.join("secret"), "nobody's").unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), work.join("out")).unwrap();
        std::os::unix::fs::symlink(other.join("secret"), work.join("peer")).unwrap();
        // A program that never ends on its own.
        let sleepy = bin.join("sleepy");
        std::fs::write(&sleepy, "#!/bin/sh\nexec /bin/sleep 100\n").unwrap();
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&sleepy, executable).unwrap();
        let seen = Arc::new(Seen {
            followed: vec![work.clone(), other.clone()],
            bin,
            data,
            notices: Mutex::default(),
            refreshes: AtomicUsize::new(0),
            events: AtomicUsize::new(0),
            listener: Mutex::default(),
        });
        let mut config = Config::new(PathBuf::from(BIN));
        config.tick = Duration::from_millis(20);
        change(&mut config);
        let (hosts, _) = Hosts::new(config);
        hosts.serve(seen.clone());
        let watch = tokio::spawn(hosts.clone().watch());
        let calm = Plugin::new(&components::plugin(OK));
        let code = Code {
            id: "calm".into(),
            name: "Calm".into(),
            ..calm.code()
        };
        let lab = Lab {
            hosts,
            watch,
            seen,
            work,
            other,
            outside,
            calm: (calm, code),
            _tmp: tmp,
        };
        // Started: its first call compiles it.
        assert_eq!(lab.call(&lab.calm.1, render("list")).await, Ok(json!([])));
        lab
    }

    /// The plugin `id` ("Id" to people) whose code is `wasm`, granted nothing.
    fn plugin(&self, id: &str, wasm: &[u8]) -> (Plugin, Code) {
        let plugin = Plugin::new(wasm);
        let mut name = id.to_owned();
        name[..1].make_ascii_uppercase();
        let code = Code {
            id: id.into(),
            name,
            ..plugin.code()
        };
        (plugin, code)
    }

    async fn call(&self, code: &Code, made: PluginCall) -> Result<Json, Failure> {
        call(&self.hosts, code, made).await
    }

    /// The calm plugin still answers, within a render's deadline.
    async fn unharmed(&self) {
        let answered = tokio::time::timeout(
            RENDER_DEADLINE,
            self.hosts.call(&self.calm.1, render("list")),
        );
        assert_eq!(answered.await.map_err(drop), Ok(Ok(json!([]))));
    }

    /// `code`, which crashes each time it is called with `made` saying `why`, turned off after
    /// its third crash, and refused from then on.
    async fn crashes_until_off(&self, code: &Code, made: PluginCall, why: &str) {
        for _ in 0..3 {
            let crashed = format!("{} crashed: {why}", code.name);
            assert_eq!(
                self.call(code, made.clone()).await,
                Err(Failure::Crashed(crashed))
            );
        }
        until(|| self.hosts.turned_off().contains_key(&code.id)).await;
        let off = format!("it crashed 3 times in 10 minutes, last: {why}");
        assert_eq!(self.hosts.turned_off()[&code.id], off);
        let refused = format!("{} is turned off: {off}", code.name);
        assert_eq!(self.call(code, made).await, Err(Failure::Off(refused)));
        until(|| !self.hosts.running(&code.id)).await;
    }

    /// The context of a call made in `worktree`.
    fn at(&self, worktree: &Path) -> PluginContext {
        PluginContext {
            host: None,
            worktree: Some(worktree.display().to_string()),
        }
    }

    fn done(self) {
        self.hosts.shutdown();
        self.watch.abort();
    }
}

/// A render of the view `view`, in the worktree `/w` (no worktree the lab follows).
fn render(view: &str) -> PluginCall {
    PluginCall::RenderView {
        view: view.into(),
        context: crate::binary::context(),
    }
}

/// A render of the view `view` at `context`.
fn render_at(view: &str, context: PluginContext) -> PluginCall {
    PluginCall::RenderView {
        view: view.into(),
        context,
    }
}

/// What the plugin `name` answers when its host call ended as `outcome` (`$verdict`).
fn said(name: &str, outcome: &str) -> Result<Json, Failure> {
    Err(Failure::Said(format!("{name}: {outcome}")))
}

#[tokio::test(flavor = "multi_thread")]
async fn floods_of_host_calls_notices_and_writes_are_ended_or_capped() {
    let lab = Lab::new().await;
    // A storm of `refresh-view`: past 100 host calls in a second, ended; never more asked.
    // Each process's second begins with its first call, not its start (its compile can take
    // most of a second): each answers exactly 100.
    let storm = "(loop $l (call $refresh (i32.const 128) (i32.const 5) (i32.const 200)) (br $l)) unreachable";
    let (_storm, code) = lab.plugin("storm", &components::plugin(storm));
    let why = "it made more than 100 host calls in a second";
    lab.crashes_until_off(&code, render("list"), why).await;
    let asked = lab.seen.refreshes.load(Ordering::SeqCst);
    assert_eq!(asked, 300);
    lab.unharmed().await;
    // Five notifications in a row: the first three shown, the rest refused.
    let mut data = Data::default();
    let ((title, title_len), (body, body_len)) = (data.text("Built"), data.text("all green"));
    let notify = format!(
        "(call $notify (i32.const {title}) (i32.const {title_len}) (i32.const {body}) (i32.const {body_len}) (i32.const 200))"
    );
    let notifies = format!("{} (call $verdict (i32.const 200))", notify.repeat(5));
    let wasm = components::hostile(&[("run-command", notifies)], "", &data);
    let (_notes, mut code) = lab.plugin("notes", &wasm);
    let go = crate::binary::command();
    // Not granted: refused, nothing shown.
    assert_eq!(lab.call(&code, go.clone()).await, said("Notes", "denied"));
    code.granted.notify = true;
    let capped = said("Notes", "at most 3 notifications a minute");
    assert_eq!(lab.call(&code, go.clone()).await, capped);
    assert_eq!(lab.call(&code, go).await, capped);
    let shown = vec!["Notes: Built — all green".to_owned(); 3];
    assert_eq!(*lab.seen.notices.lock().unwrap(), shown);
    // Each a refusal, never a crash.
    assert!(!lab.hosts.turned_off().contains_key("notes"));
    lab.unharmed().await;
    // Writes to its store until one is refused: the eleventh in a second, which it is told.
    let mut data = Data::default();
    let ((key, key_len), (text, text_len)) = (data.text("k"), data.text("v"));
    let writes = format!(
        "(loop $l (call $set (i32.const {key}) (i32.const {key_len}) (i32.const 1) (i32.const {text}) (i32.const {text_len}) (i32.const 200)) (br_if $l (i32.eqz (i32.load8_u (i32.const 200))))) (call $verdict (i32.const 200))"
    );
    let wasm = components::hostile(&[("run-command", writes)], "", &data);
    let (_writer, code) = lab.plugin("writer", &wasm);
    let capped = said("Writer", "at most 10 writes to its store a second");
    assert_eq!(lab.call(&code, crate::binary::command()).await, capped);
    assert!(!lab.hosts.turned_off().contains_key("writer"));
    let stored = std::fs::read(lab.seen.data.join("writer/storage.json")).unwrap();
    assert_eq!(stored, br#"{"k":"v"}"#);
    lab.unharmed().await;
    lab.done();
}

/// The byte rate at 1 MiB a second: a build for tests moves well under the spike's 16 MiB a
/// second through `wasmtime` and the frames (that limit itself: `hive::plugins::host`'s tests).
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_bytes_ends_the_process() {
    let lab = Lab::with(|config| config.byte_rate = 1 << 20).await;
    let why = "it sent more than 1048576 bytes in a second";
    let go = crate::binary::command();
    // Its error output, 4 KiB at a time without end. Its log keeps the last 64 KiB of it.
    let shouts = format!(
        "(call $fill (i32.const {PAGES}) (i32.const {TEXT_AT}) (i32.const 4096)) (loop $l (call $shout (i32.const {TEXT_AT}) (i32.const 256)) (br $l)) unreachable"
    );
    let (_shouts, code) = lab.plugin("shouts", &components::plugin(&shouts));
    let crashed = format!("Shouts crashed: {why}");
    assert_eq!(
        lab.call(&code, go.clone()).await,
        Err(Failure::Crashed(crashed))
    );
    assert_eq!(lab.hosts.log("shouts"), vec![b'a'; 64 << 10]);
    lab.unharmed().await;
    // `log` lines of 1.5 MiB (within what a host call may carry, 2 MiB).
    let lines = format!(
        "(call $fill (i32.const {PAGES}) (i32.const {TEXT_AT}) (i32.const 1572864)) (loop $l (call $log (i32.const 1) (i32.const {TEXT_AT}) (i32.const 1572864)) (br $l)) unreachable"
    );
    let (_lines, code) = lab.plugin("lines", &components::plugin(&lines));
    let crashed = format!("Lines crashed: {why}");
    assert_eq!(lab.call(&code, go).await, Err(Failure::Crashed(crashed)));
    lab.unharmed().await;
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_events_is_coalesced_to_one_waiting_per_kind() {
    let lab = Lab::new().await;
    // Each event takes 1.5 s (within a render's 2 s): the flood comes while the first runs.
    let slow = "(call $sleep (i64.const 1500000000)) i32.const 0";
    let wasm = components::hostile(&[("on-event", slow.to_owned())], "", &Data::default());
    let (_ears, code) = lab.plugin("ears", &wasm);
    // Started first: the events never wait for it to compile, however loaded the machine.
    let go = crate::binary::command();
    assert_eq!(lab.call(&code, go).await, Ok(Json::Null));
    *lab.seen.listener.lock().unwrap() = Some(code);
    let context = lab.at(&lab.work.clone());
    let delivered = || lab.seen.events.load(Ordering::SeqCst);
    // One of each kind, each being delivered (the second waits for the first's turn)...
    lab.hosts.event("ears", PluginEvent::Timer, context.clone());
    lab.hosts
        .event("ears", PluginEvent::WorktreeShown, context.clone());
    until(|| delivered() == 2).await;
    // ...then a thousand more of each meanwhile: only the last of each waits.
    for _ in 0..1000 {
        lab.hosts.event("ears", PluginEvent::Timer, context.clone());
        let shown = PluginEvent::WorktreeShown;
        lab.hosts.event("ears", shown, context.clone());
    }
    lab.unharmed().await;
    until(|| delivered() >= 4).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(delivered(), 4);
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_hangs_anywhere_is_stopped_at_its_deadline_and_holds_only_its_own_calls() {
    let lab = Lab::new().await;
    let context = lab.at(&lab.work.clone());
    // A command that never returns, and quick renders queued behind it.
    let wasm = components::hostile(&[("run-command", HANG.to_owned())], "", &Data::default());
    let (_stuck, stuck) = lab.plugin("stuck", &wasm);
    // An action, a status item and an event that never return, each in a process of its own.
    let bodies = [
        ("on-action", HANG.to_owned()),
        ("render-status", HANG.to_owned()),
        ("on-event", HANG.to_owned()),
    ];
    let hangs = components::hostile(&bodies, "", &Data::default());
    let (_hangs, act) = lab.plugin("act", &hangs);
    let shows = Code {
        id: "shows".into(),
        name: "Shows".into(),
        ..act.clone()
    };
    let hears = Code {
        id: "hears".into(),
        name: "Hears".into(),
        ..act.clone()
    };
    // A render that waits for a program that never ends, then for nothing.
    let mut data = Data::default();
    let (program, program_len) = data.text("sleepy");
    let waits = format!(
        "(call $run (i32.const {program}) (i32.const {program_len}) (i32.const 0) (i32.const 0) (local.get 6) (local.get 7) (i32.const 200)) {HANG}"
    );
    let wasm = components::hostile(&[("render-view", waits)], "", &data);
    let (_sleeper, mut sleeper) = lab.plugin("sleeper", &wasm);
    sleeper.granted.process = vec!["sleepy".into()];
    let go = PluginCall::RunCommand {
        command: "go".into(),
        context: context.clone(),
    };

    let action = PluginCall::OnAction {
        view: "list".into(),
        action: "stop".into(),
        context: context.clone(),
    };
    let acted = tokio::spawn({
        let (hosts, act) = (lab.hosts.clone(), act.clone());
        async move { call(&hosts, &act, action).await }
    });
    let command = tokio::spawn({
        let (hosts, stuck, go) = (lab.hosts.clone(), stuck.clone(), go.clone());
        async move { call(&hosts, &stuck, go).await }
    });
    until(|| lab.hosts.running("stuck")).await;
    let queued: Vec<_> = (0..20)
        .map(|_| {
            let (hosts, stuck) = (lab.hosts.clone(), stuck.clone());
            tokio::spawn(async move { call(&hosts, &stuck, render("list")).await })
        })
        .collect();
    let status = PluginCall::RenderStatus {
        view: "count".into(),
        context: context.clone(),
    };
    let event = PluginCall::OnEvent {
        event: PluginEvent::Timer,
        context: context.clone(),
    };
    let started = Instant::now();
    let (shown, heard, waited) = tokio::join!(
        lab.call(&shows, status),
        lab.call(&hears, event),
        lab.call(&sleeper, render_at("list", context.clone())),
    );
    let late = |name: &str, within: &str| {
        Err(Failure::NoAnswer(format!(
            "{name} did not answer within {within}"
        )))
    };
    assert_eq!(shown, late("Shows", "2s"));
    assert_eq!(heard, late("Hears", "2s"));
    // The program's wait is cut at the render's deadline, from its first host call: never its
    // own 100 s, nor the 10 s more a new process has to compile the plugin (which would end it
    // 12 s after it was sent at the earliest, however fast the compile).
    assert_eq!(waited, late("Sleeper", "2s"));
    assert!(
        started.elapsed() < Duration::from_secs(12),
        "{:?}",
        started.elapsed()
    );
    lab.unharmed().await;
    // Its process keeps 16 calls (the command and 15 renders): the others are refused at once,
    // and those wait their turn after the command.
    let (refused, waiting): (Vec<_>, Vec<_>) = queued.into_iter().partition(|r| r.is_finished());
    let busy = Err(Failure::Unavailable(
        "Stuck is busy: 16 calls wait for it".into(),
    ));
    for render in refused {
        assert_eq!(render.await.unwrap(), busy);
    }
    assert_eq!(waiting.len(), 15);
    let (acted, commanded) = (acted.await.unwrap(), command.await.unwrap());
    assert_eq!(acted, late("Act", "30s"));
    assert_eq!(commanded, late("Stuck", "30s"));
    for render in waiting {
        assert_eq!(render.await.unwrap(), Ok(json!([])));
    }
    // A deadline is not a crash: each stays on, its process running.
    assert!(lab.hosts.turned_off().is_empty());
    assert!(lab.hosts.running("stuck"));
    lab.unharmed().await;
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_grows_its_tables_or_copies_one_text_many_times_is_stopped() {
    let lab = Lab::new().await;
    // Tables, all of them together: refused at 100,000 elements, which the plugin sees.
    let tables = "(block $full (loop $l (br_if $full (i32.eq (table.grow $grown (ref.null func) (i32.const 1000)) (i32.const -1))) (br $l))) (if (i32.eq (table.size $grown) (i32.const 100000)) (then (return (i32.const 0)))) unreachable";
    let wasm = components::hostile(
        &[("render-view", tables.to_owned())],
        "(table $grown 0 funcref)",
        &Data::default(),
    );
    let (_tables, code) = lab.plugin("tables", &wasm);
    assert_eq!(lab.call(&code, render("list")).await, Ok(json!([])));
    // A table of 14 rows of the same 8 cells, each the same 1 MiB of text: 120 MiB once
    // copied, from 1 MiB of memory. Stopped while it is copied, before the process has grown
    // past its 256 MiB (which would end it saying so).
    let mut data = Data::default();
    let table = data.raw_table((PAIRS_AT, 8), (ROWS_AT, 14));
    let fill =
        format!("(call $fill (i32.const {PAGES}) (i32.const {TEXT_AT}) (i32.const 1048576))");
    let cells = format!(
        "{fill} (call $repeat (i32.const {PAIRS_AT}) (i32.const 8) (i32.const {TEXT_AT}) (i32.const 1048576)) (call $repeat (i32.const {ROWS_AT}) (i32.const 14) (i32.const {PAIRS_AT}) (i32.const 8)) i32.const {table}"
    );
    // A status item whose five texts are that same 1 MiB.
    let status = data.status(&StatusItem {
        text: "x".into(),
        icon: Some("x".into()),
        tooltip: Some("x".into()),
        state: Some("x".into()),
        command: Some("x".into()),
    });
    let texts: String = [4, 16, 28, 40, 52]
        .map(|at| {
            let at = status + at;
            format!("(i32.store (i32.const {at}) (i32.const {TEXT_AT})) (i32.store (i32.const {}) (i32.const 1048576))", at + 4)
        })
        .join(" ");
    // A program run with 100 arguments, each that same 1 MiB.
    let (program, program_len) = data.text("sleepy");
    let args = format!(
        "{fill} (call $repeat (i32.const {PAIRS_AT}) (i32.const 100) (i32.const {TEXT_AT}) (i32.const 1048576)) (call $run (i32.const {program}) (i32.const {program_len}) (i32.const {PAIRS_AT}) (i32.const 100) (local.get 6) (local.get 7) (i32.const 200)) (call $verdict (i32.const 200))"
    );
    let bodies = [
        ("render-view", cells),
        (
            "render-status",
            format!("{fill} {texts} i32.const {status}"),
        ),
        ("run-command", args),
    ];
    let wasm = components::hostile(&bodies, "", &data);
    let (_copies, code) = lab.plugin("copies", &wasm);
    let crashed = |name: &str| Err(Failure::Crashed(format!("{name} {COPIED}")));
    let status = PluginCall::RenderStatus {
        view: "count".into(),
        context: crate::binary::context(),
    };
    assert_eq!(lab.call(&code, status).await, crashed("Copies"));
    let mut granted = code.clone();
    granted.id = "args".into();
    granted.name = "Args".into();
    granted.granted.process = vec!["sleepy".into()];
    let go = PluginCall::RunCommand {
        command: "go".into(),
        context: lab.at(&lab.work.clone()),
    };
    assert_eq!(lab.call(&granted, go).await, crashed("Args"));
    lab.unharmed().await;
    let why = &COPIED["crashed: ".len()..];
    let mut table = code.clone();
    table.id = "table".into();
    table.name = "Table".into();
    lab.crashes_until_off(&table, render("list"), why).await;
    lab.unharmed().await;
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_render_of_10_mb_crashes_and_one_past_the_views_cap_says_why() {
    let lab = Lab::new().await;
    let mut data = Data::default();
    let (markdown, text) = data.raw_text(5);
    // The size of its text from the view's id: `big` 10 MiB, anything else 300 KiB.
    let big = format!(
        "(if (i32.eq (local.get 1) (i32.const 3)) (then (call $fill (i32.const 256) (i32.const {TEXT_AT}) (i32.const 10485760)) (i32.store (i32.const {}) (i32.const 10485760)) (i32.store (i32.const {text}) (i32.const {TEXT_AT})) (return (i32.const {markdown}))))",
        text + 4
    );
    let body = format!(
        "{big} (call $fill (i32.const {PAGES}) (i32.const {TEXT_AT}) (i32.const 307200)) (i32.store (i32.const {text}) (i32.const {TEXT_AT})) (i32.store (i32.const {}) (i32.const 307200)) i32.const {markdown}",
        text + 4
    );
    let wasm = components::hostile(&[("render-view", body)], "", &data);
    let (_large, code) = lab.plugin("large", &wasm);
    let crashed = format!("Large {COPIED}");
    assert_eq!(
        lab.call(&code, render("big")).await,
        Err(Failure::Crashed(crashed))
    );
    lab.unharmed().await;
    // 300 KiB: passed on, and the service shows why instead of it.
    let value = lab.call(&code, render("list")).await.unwrap();
    let size = serde_json::to_vec(&value).unwrap().len();
    assert!(size > 300 << 10, "{size}");
    let why = format!("its view is larger than 256 KiB ({size} bytes)");
    assert_eq!(hive::plugins::view::tree(&value), Err(why));
    lab.unharmed().await;
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn hosts_and_programs_not_granted_are_refused() {
    let lab = Lab::new().await;
    let mut data = Data::default();
    let (get, get_len) = data.text("GET");
    // `https-request` of the URL the view's id names, `run` of the program it names.
    let request = format!(
        "(call $https (i32.const {get}) (i32.const {get_len}) (local.get 0) (local.get 1) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 200)) (call $verdict (i32.const 200))"
    );
    let run = "(call $run (local.get 0) (local.get 1) (i32.const 0) (i32.const 0) (local.get 6) (local.get 7) (i32.const 200)) (call $verdict (i32.const 200))";
    let bodies = [("render-view", request), ("render-status", run.to_owned())];
    let wasm = components::hostile(&bodies, "", &data);
    let (_reach, mut code) = lab.plugin("reach", &wasm);
    code.granted.network = vec!["api.github.com".into(), "*.sentry.io".into()];
    code.granted.process = vec!["sleepy".into()];
    // Never a connection: refused before any lookup.
    for url in [
        "https://evil.dev/",
        "https://api.github.com.evil.dev/",
        "https://evilapi.github.com/",
        "https://sentry.io/",
        "https://a.b.sentry.io/",
        "http://api.github.com/",
        "https://user:pass@api.github.com/",
        "https://127.0.0.1/",
        "https://[::1]/",
        "https://0x7f.1/",
        "file:///etc/passwd",
        "javascript:alert(1)",
    ] {
        assert_eq!(
            lab.call(&code, render(url)).await,
            said("Reach", "denied"),
            "{url}"
        );
    }
    // Another plugin, granted none of it, asks for one of this one's hosts.
    let (_other, other) = lab.plugin("other", &wasm);
    let granted_url = render("https://api.github.com/");
    assert_eq!(lab.call(&other, granted_url).await, said("Other", "denied"));
    // A program not granted, or named by a path, even the granted one's.
    let status = |program: &str, context: PluginContext| PluginCall::RenderStatus {
        view: program.into(),
        context,
    };
    let here = lab.at(&lab.work.clone());
    for program in [
        "sh",
        "/bin/sh",
        "./sleepy",
        "../bin/sleepy",
        "sleepy/..",
        "",
        "SLEEPY",
    ] {
        let refused = lab.call(&code, status(program, here.clone())).await;
        assert_eq!(refused, said("Reach", "denied"), "{program}");
    }
    // The granted one, but in a folder Hive does not follow, or in a remote space.
    let nowhere = lab.at(&lab.outside.clone());
    let refused = lab.call(&code, status("sleepy", nowhere)).await;
    assert_eq!(refused, said("Reach", "denied"));
    let remote = PluginContext {
        host: Some("box".into()),
        ..here
    };
    let refused = lab.call(&code, status("sleepy", remote)).await;
    assert_eq!(refused, said("Reach", "unsupported"));
    assert!(lab.hosts.turned_off().is_empty());
    lab.unharmed().await;
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_outside_a_worktree_are_refused() {
    let lab = Lab::new().await;
    // `read-file` and `list-dir` of the path the view's id names, in the call's worktree.
    let read = "(call $read (local.get 6) (local.get 7) (local.get 0) (local.get 1) (i32.const 200)) (call $verdict (i32.const 200))";
    let list = "(call $list (local.get 6) (local.get 7) (local.get 0) (local.get 1) (i32.const 200)) (call $verdict (i32.const 200))";
    let bodies = [
        ("render-view", read.to_owned()),
        ("render-status", list.to_owned()),
    ];
    let wasm = components::hostile(&bodies, "", &Data::default());
    let (_paths, mut code) = lab.plugin("paths", &wasm);
    let here = lab.at(&lab.work.clone());
    // Not granted: not even its own worktree's file.
    let refused = lab.call(&code, render_at("hello", here.clone())).await;
    assert_eq!(refused, said("Paths", "denied"));
    code.granted.files = true;
    assert_eq!(
        lab.call(&code, render_at("hello", here.clone())).await,
        said("Paths", "ok")
    );
    let outside = lab.outside.join("secret").display().to_string();
    let other = lab.other.join("secret").display().to_string();
    for path in [
        "../outside/secret",
        "../other/secret",
        "x/../../outside/secret",
        outside.as_str(),
        other.as_str(),
        "/etc/passwd",
        "out",
        "peer",
        ".git/config",
        ".git",
    ] {
        let refused = lab.call(&code, render_at(path, here.clone())).await;
        assert_eq!(refused, said("Paths", "denied"), "{path}");
    }
    // `.git` in another case: the same folder where names ignore case (macOS); elsewhere no
    // such file.
    let refused = lab
        .call(&code, render_at(".GIT/config", here.clone()))
        .await;
    let outcome = match cfg!(target_os = "macos") {
        true => "denied",
        false => ".GIT/config: not found",
    };
    assert_eq!(refused, said("Paths", outcome));
    let status = |path: &str, context: PluginContext| PluginCall::RenderStatus {
        view: path.into(),
        context,
    };
    for path in ["..", "../other", "/", "out", ".git"] {
        let refused = lab.call(&code, status(path, here.clone())).await;
        assert_eq!(refused, said("Paths", "denied"), "{path}");
    }
    assert_eq!(
        lab.call(&code, status("", here.clone())).await,
        said("Paths", "ok")
    );
    // A worktree Hive does not follow, by its own path: refused.
    let nowhere = lab.at(&lab.outside.clone());
    let refused = lab.call(&code, render_at("secret", nowhere)).await;
    assert_eq!(refused, said("Paths", "denied"));
    // Another project's worktree that Hive follows, by its own path: what `files` grants.
    let theirs = lab.at(&lab.other.clone());
    assert_eq!(
        lab.call(&code, render_at("secret", theirs)).await,
        said("Paths", "ok")
    );
    assert!(lab.hosts.turned_off().is_empty());
    lab.unharmed().await;
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn links_that_are_not_https_are_refused_and_a_status_runs_only_its_own_commands() {
    let lab = Lab::new().await;
    let mut data = Data::default();
    // A Markdown node whose text is the view's id.
    let (markdown, text) = data.raw_text(5);
    let body = format!(
        "(i32.store (i32.const {text}) (local.get 0)) (i32.store (i32.const {}) (local.get 1)) i32.const {markdown}",
        text + 4
    );
    let status = data.status(&StatusItem {
        text: "3 up".into(),
        command: Some("javascript:alert(1)".into()),
        ..StatusItem::default()
    });
    let bodies = [
        ("render-view", body),
        ("render-status", format!("i32.const {status}")),
    ];
    let wasm = components::hostile(&bodies, "", &data);
    let (_links, code) = lab.plugin("links", &wasm);
    for (markdown, link) in [
        ("[a](javascript:alert(1))", "javascript:alert(1"),
        ("[a](JaVaScRiPt:alert(1))", "JaVaScRiPt:alert(1"),
        ("[a]( \n javascript:x)", "javascript:x"),
        ("[a](<javascript:x>)", "javascript:x"),
        ("<javascript:alert(1)>", "javascript:alert(1)"),
        ("[a]\n\n[a]: javascript:x", "javascript:x"),
        ("[a](java&#115;cript:x)", "java&#115;cript:x"),
        ("[a](javascript&#58;x)", "javascript&#58;x"),
        ("[a](javascript\\:x)", "javascript\\:x"),
        (
            "![a](data:image/png;base64,AAAA)",
            "data:image/png;base64,AAAA",
        ),
        ("[a](file:///etc/passwd)", "file:///etc/passwd"),
        ("[a](vbscript:x)", "vbscript:x"),
        ("[a](http://evil.dev)", "http://evil.dev"),
        ("[a](mailto:a@evil.dev)", "mailto:a@evil.dev"),
    ] {
        let value = lab.call(&code, render(markdown)).await.unwrap();
        let why = format!("node 0: its Markdown links to {link:?}: only https links open");
        assert_eq!(hive::plugins::view::tree(&value), Err(why), "{markdown}");
    }
    // An `https` one stays, and so does text that only names a scheme.
    for kept in ["[a](https://ok.dev/x)", "javascript: is a language"] {
        let value = lab.call(&code, render(kept)).await.unwrap();
        assert!(hive::plugins::view::tree(&value).is_ok(), "{kept}");
    }
    // A status item's click runs only a command of its own plugin.
    let shown = PluginCall::RenderStatus {
        view: "count".into(),
        context: crate::binary::context(),
    };
    let value = lab.call(&code, shown).await.unwrap();
    let commands = ["restart".to_owned()];
    let why = r#"its status runs "javascript:alert(1)", none of its commands"#.to_owned();
    assert_eq!(hive::plugins::view::status(&value, &commands), Err(why));
    lab.unharmed().await;
    lab.done();
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_a_plugin_keeps_or_says_reaches_another() {
    let lab = Lab::new().await;
    let mut data = Data::default();
    let (key, key_len) = data.text("token");
    // `$stored`: `ok` when nothing is kept, else `err` of what is.
    let stored = "(func $stored (param $at i32) (result i32)
      (if (i32.load8_u (local.get $at)) (then (return (call $verdict (local.get $at)))))
      (if (i32.eqz (i32.load8_u offset=4 (local.get $at))) (then (return (i32.const 0))))
      (i32.store (i32.const 596) (i32.load offset=8 (local.get $at)))
      (i32.store (i32.const 600) (i32.load offset=12 (local.get $at)))
      i32.const 592)";
    // A render keeps the view's id under `token`; an action reads it back.
    let keep = format!(
        "(call $set (i32.const {key}) (i32.const {key_len}) (i32.const 1) (local.get 0) (local.get 1) (i32.const 200)) (if (i32.load8_u (i32.const 200)) (then (return (call $verdict (i32.const 200))))) i32.const 0"
    );
    let read = format!(
        "(call $get (i32.const {key}) (i32.const {key_len}) (i32.const 200)) (call $stored (i32.const 200))"
    );
    let bodies = [
        ("render-view", keep),
        ("on-action", read),
        ("run-command", components::LOG.to_owned()),
    ];
    let wasm = components::hostile(&bodies, stored, &data);
    let (_keeper, keeper) = lab.plugin("keeper", &wasm);
    let (_other, other) = lab.plugin("other", &wasm);
    let action = PluginCall::OnAction {
        view: "list".into(),
        action: "read".into(),
        context: crate::binary::context(),
    };
    assert_eq!(lab.call(&keeper, render("s3cret")).await, Ok(json!([])));
    assert_eq!(
        lab.call(&keeper, action.clone()).await,
        said("Keeper", "s3cret")
    );
    // Another plugin's store, under the same key: empty. Its files are its own folder's.
    assert_eq!(lab.call(&other, action.clone()).await, Ok(Json::Null));
    let folders: Vec<_> = std::fs::read_dir(&lab.seen.data)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(folders, ["keeper"]);
    // Its log is its own.
    let go = crate::binary::command();
    assert_eq!(lab.call(&keeper, go).await, Ok(Json::Null));
    assert_eq!(lab.hosts.log("keeper"), b"[info] hello\n");
    assert!(lab.hosts.log("other").is_empty());
    lab.unharmed().await;
    lab.done();
}

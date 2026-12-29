//! Code intelligence's language servers (30.2a, `docs/spike/code-intelligence.md` §6): one
//! per worktree and language, started lazily when the editor opens a file of that language
//! (`code_open`), only for a project the user allowed (Q4: a server runs the project's build
//! tools), found on the login `PATH` or in the project ([`discover`]), else Hive's own copy when
//! the user installed one (38.21a). Which language a file is, and which plugin's, is
//! [`languages`]' (38.21b).
//!
//! - **The line** (38.21d, [`line`]): why no server runs for a file, in one line of the editor:
//!   the question for each project and language, the offer of Hive's server, made once for each
//!   language, its download and what it still needs.
//!
//! - **Limits:** at most `code.max_servers` running (one more stops the least recently used),
//!   each process group's resident memory polled every [`Config::memory_every`] and stopped
//!   past `code.memory_mib`, stopped once no file of its language is open for
//!   `code.idle_minutes`; a server's output is size-limited ([`lsp::Codec`]) and its error
//!   output kept in a ring for "Show log", never logged.
//! - **Crashes:** started again at once, then after 10 s and 60 s; a fourth crash in 10 minutes
//!   leaves it stopped until "Restart".
//! - **Buffers:** the service keeps each open file's text ([`text::Doc`]), applies the editor's
//!   changes (`code_edit`) and sends them on, so a server restarted gets the buffer, not the
//!   disk.
//! - **Queries** (30.2b–30.4c): [`Manager::request`] sends any request about an open file and
//!   waits for its answer, which a later [`Manager::cancel`] ends; [`capped`] cuts a list.
//! - **The sandbox** (38.21b2, [`sandbox`]): a server that only reads (`access` `read`) starts in
//!   a project never asked about, limited, when Hive has its own copy of it and this Mac can limit
//!   it ([`May`]); anywhere else the project is asked about.
//! - **Changes on disk** (38.21b2, [`watched`]): told to every server that registered files.

pub mod change;
mod completion;
mod diagnostics;
pub mod discover;
mod hover;
pub mod languages;
mod line;
pub mod lsp;
pub mod occurrences;
mod older;
pub mod outline;
mod queries;
pub mod references;
pub mod sandbox;
mod server;
mod snippet;
pub mod text;
pub mod watched;

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::{
    CODE_CHANGES, CODE_EDIT_TEXT, CODE_LOG_LIMIT, CodeChange, CodeHelp, CodeState, Control,
    Settings,
};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::ring::Ring;
/// Why Hive has no copy of a server to start.
pub use crate::servers::store::Missing as NoCopy;
use languages::{Languages, Plugged};
pub use line::Askable;
use line::Looked;
use sandbox::{Confined, Sandbox};
use server::{Event, Running};
use watched::{Watches, Watching};

/// A server's worktree and language.
pub type Key = (String, String);

/// The most files open for code intelligence at once (each up to 1 MiB of text).
pub const DOCS: usize = 256;

/// How often a server is looked for when the settings change meanwhile ([`Manager::ensure`]).
const LOOKS: usize = 4;

/// The most characters kept of why a server did not start limited ([`note`]).
const WHY_TEXT: usize = 1000;

/// A query of an app's (30.2b–30.4c): its session and its own id, to cancel it.
pub type QueryId = (u64, u64);

/// A message for the apps: to one session's (an open file's diagnostics, 30.4b), or to every
/// app's (`None`: the servers' statuses).
pub type Out = (Option<u64>, Control);

/// Where the manager reads the time (a fake one in the tests).
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

/// The machine's clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The resident memory of a server's process group, in bytes, by its id.
pub type Memory = Box<dyn Fn(u32) -> u64 + Send + Sync>;

/// Hive's own copy of a language's server (38.21a's store).
#[derive(Debug)]
pub struct Stored {
    /// The server's name, as the store has it.
    pub name: String,
    pub program: PathBuf,
    /// All of its files.
    pub folder: PathBuf,
    /// What keeps the folder there, until the server's process ended.
    pub held: Box<dyn Any + Send + Sync>,
}

/// Hive's own copy of a plugin's server, by the plugin's id; blocks on the disk.
pub type Copies = Box<dyn Fn(&str) -> Result<Stored, NoCopy> + Send + Sync>;

/// Where a worktree's files are, and the empty repository a folder project's are listed with
/// (`Projects::tree`).
pub type Tree = Box<dyn Fn(&str) -> std::io::Result<(PathBuf, Option<PathBuf>)> + Send + Sync>;

/// The folders whose programs only a project's answer lets run.
pub type Folders = Box<dyn Fn() -> Vec<PathBuf> + Send + Sync>;

/// Whether something is so of a plugin, by its id.
pub type Carried = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// What the service gives the servers (38.21b2, 38.21d).
pub struct Host {
    pub stored: Copies,
    /// How a server is limited; `None` where it cannot be: every project is asked about.
    pub sandbox: Option<Sandbox>,
    pub tree: Tree,
    /// This computer's name when the service is a remote one (`devbox`).
    pub remote: Option<String>,
    /// The system the service runs on (`std::env::consts::OS`): what the question calls it.
    pub os: &'static str,
    /// The folders of every followed project and of its worktrees; blocks (git may be asked).
    pub folders: Folders,
    /// The user's home folder, where a server may be off the `PATH` ([`Languages::reach`]).
    pub home: Option<PathBuf>,
    /// Whether [`Host::stored`] of a plugin installs its copy when it is asked for (38.21c): the
    /// app carries it, and the user neither removed it nor has to click; blocks on the disk.
    pub carried: Carried,
}

/// No copy, no sandbox, on this computer, and no project; every worktree in a repository.
impl Default for Host {
    fn default() -> Self {
        Self {
            stored: Box::new(|_| Err(NoCopy::NotInstalled)),
            sandbox: None,
            tree: Box::new(|worktree| Ok((worktree.into(), None))),
            remote: None,
            os: std::env::consts::OS,
            folders: Box::new(Vec::new),
            home: None,
            carried: Box::new(|_| false),
        }
    }
}

/// The manager's timings.
#[derive(Debug, Clone)]
pub struct Config {
    /// How long a server has to end after `shutdown`, and again after SIGTERM.
    pub grace: Duration,
    /// How long a server has to answer `initialize`.
    pub start_time: Duration,
    /// How long a query waits for its answer.
    pub query_time: Duration,
    /// How often the restarts, idle servers and memory are looked at.
    pub tick: Duration,
    /// How often each server's memory is read.
    pub memory_every: Duration,
    /// The crashes counted: those within this long.
    pub crash_window: Duration,
    /// How long after its second and its third crash a server starts again.
    pub restart_after: [Duration; 2],
    /// How long after a file opened or changed its diagnostics are pulled (30.4b), so typing
    /// pulls once it pauses.
    pub pull_after: Duration,
    /// How long after a worktree could not be watched (38.21b2) it is tried again.
    pub watch_again: Duration,
    /// How long a worktree is still watched once no server that runs there has files registered.
    pub watch_kept: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            grace: Duration::from_secs(2),
            start_time: Duration::from_secs(120),
            query_time: Duration::from_secs(30),
            tick: Duration::from_secs(1),
            memory_every: Duration::from_secs(10),
            crash_window: Duration::from_secs(600),
            restart_after: [Duration::from_secs(10), Duration::from_secs(60)],
            pull_after: Duration::from_millis(300),
            watch_again: Duration::from_secs(30),
            watch_kept: Duration::from_secs(10),
        }
    }
}

/// Why a query got no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    /// No server answers for the file now: its state (the features fall back to text).
    NoServer(CodeState),
    /// The server's error, or why it gave none.
    Failed(String),
    /// The text changed since the `seq` asked about: an answer would be about another text.
    Outdated,
    /// `cancel_query` ended it (30.2b): no answer is wanted.
    Cancelled,
}

/// A query registered ([`Manager::run_query`], [`Manager::request`]): it waits for its work or its cancel, and is
/// forgotten once it ends, whichever way (answered, cancelled, or dropped with its task), so
/// none is left waiting.
pub struct Query {
    manager: Manager,
    id: QueryId,
    cancelled: queries::Cancelled,
}

impl Query {
    /// `work`'s output, or `None` once the query is cancelled (`work` dropped then).
    pub async fn run<T>(mut self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            out = work => Some(out),
            () = &mut self.cancelled => None,
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        self.manager.state().queries.end(self.id);
    }
}

/// A file [`Manager::open`] opened, for [`Manager::start`].
#[derive(Debug)]
pub struct Opening {
    key: Key,
    project: String,
    path: String,
    /// Whether its server is to be found and started.
    start: bool,
}

/// The language servers of every worktree.
#[derive(Clone)]
pub struct Manager {
    inner: Arc<Inner>,
}

/// The settings as they were when [`Manager::read`], and which reading it was: one that comes
/// after a newer one changes nothing.
pub struct Read {
    settings: Settings,
    turn: u64,
}

/// What [`Manager::run`] works from: the servers' events.
pub struct Driver {
    events: mpsc::UnboundedReceiver<Event>,
}

struct Inner {
    clock: Box<dyn Clock>,
    memory: Memory,
    config: Config,
    host: Mutex<Arc<Host>>,
    /// The statuses for every app, and the diagnostics for a session's.
    out: mpsc::UnboundedSender<Out>,
    events: mpsc::UnboundedSender<Event>,
    /// How many times the settings were read ([`Manager::read`]).
    reads: AtomicU64,
    state: Mutex<State>,
    /// The servers being stopped.
    stopping: Mutex<JoinSet<()>>,
    /// Ends [`Manager::run`] ([`Manager::shutdown`]).
    ended: tokio::sync::Notify,
}

#[derive(Default)]
struct State {
    settings: Settings,
    /// Which reading they are ([`Read`]).
    turn: u64,
    /// The languages in use, and those told since ([`Manager::set_languages`]), in use from the
    /// next [`Manager::take`].
    languages: Languages,
    told: Option<Languages>,
    /// The login `PATH`, for finding and starting servers.
    path: OsString,
    /// The open files, by worktree and path.
    docs: BTreeMap<(String, String), Doc>,
    servers: HashMap<Key, Server>,
    /// What was found, by server, when it was last looked for (38.21d); there for every one of
    /// `servers`.
    looked: HashMap<Key, line::Looked>,
    /// What can be installed and what was offered (38.21d).
    offers: line::Offers,
    /// [`Host::remote`].
    remote: Option<String>,
    /// [`Host::os`].
    os: &'static str,
    next_generation: u64,
    /// The last LSP version given an open file's text: one counter for every file, so a file
    /// opened again never repeats a version a late answer could still be about (30.4b).
    versions: i64,
    /// When the memory was last read.
    memory_read: Option<Instant>,
    /// Whether this service can limit a server ([`Host::sandbox`]).
    confines: bool,
    /// The worktrees watched for their servers (38.21b2).
    watching: HashMap<String, Watching>,
    /// Held by a worktree's watch for as long as it lives: one at a time.
    turns: HashMap<String, watched::Turn>,
    /// The last status said of each server, to every app or to the one that asked: an app with
    /// a line for it has this one.
    sent: HashMap<Key, Status>,
    /// The app's queries waiting, and the cancels that came before theirs.
    queries: queries::Queries,
    /// The paths outside the worktrees each session's definitions named (30.3, Q5).
    named: HashMap<u64, std::collections::VecDeque<PathBuf>>,
    /// Each session's last completion, its items as the server gave them, for their docs
    /// (31.5).
    completions: HashMap<u64, completion::Kept>,
    /// How many copies of Hive's were removed ([`Manager::store_changed`]).
    removals: u64,
    /// The servers whose files' TypeScript is being read ([`Manager::read_all_older`]), and
    /// whether that was asked again since.
    reading: HashMap<Key, bool>,
    /// The servers whose files' errors the user asked for although they would be hidden
    /// ([`Manager::show_errors`]).
    shown: HashSet<Key>,
}

/// An open file.
struct Doc {
    project: String,
    language: String,
    /// Its text; `None` when no server may see it (binary, too large, an edit that did not fit).
    text: Option<text::Doc>,
    /// The sessions (apps) that have it open, each with its last `code_edit`'s `seq`: two apps
    /// on one file share it, and it is closed at its server once none has it.
    sessions: BTreeMap<u64, u64>,
    /// The LSP version last sent.
    version: i64,
    /// Whether the server has it open (`didOpen` sent).
    synced: bool,
    /// Whether its sessions were last sent diagnostics (30.4b), to take away when its server
    /// stops.
    diagnosed: bool,
    /// How many times it changed at its server, so a pull waits for the last (30.4b).
    pull: u64,
    /// Its diagnostics its server pushed, and those it answered a pull with (30.4b): kept
    /// apart, so one never takes the other's place.
    pushed: Vec<hive_protocol::CodeDiagnostic>,
    pulled: Vec<hive_protocol::CodeDiagnostic>,
    /// Why they are hidden when Hive's own copy serves it ([`older`]), once that was `read`: until
    /// then that copy's are `held`.
    hidden: Option<String>,
    read: bool,
    held: bool,
}

struct Server {
    project: String,
    generation: u64,
    phase: Phase,
    found: discover::Server,
    /// The language it was found from, when no entry of the settings names its server.
    language: Option<Arc<Plugged>>,
    /// Hive's own copy, when it is one, and what the user's answer let it do.
    stored: Option<Arc<Stored>>,
    may: May,
    /// The limits it runs in: always with [`May::Read`].
    confined: Option<Arc<Confined>>,
    /// The files it registered (38.21b2).
    watches: Arc<Watches>,
    running: Option<Arc<Running>>,
    progress: Option<String>,
    crashes: Vec<Instant>,
    last_used: Instant,
    /// Since when no file of its language is open.
    idle_since: Option<Instant>,
    log: Arc<Mutex<Ring>>,
}

impl Server {
    /// Whether it is a server that never looks for the files changed on disk (`server.told` of its
    /// manifest, 38.21e): Hive's own copy, or the user's own of the same one, started as that is.
    fn never_looks(&self) -> bool {
        let known = self.language.as_ref().map(|l| &l.language.server);
        known.is_some_and(|server| server.told && server.args == self.found.args)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Starting,
    Up {
        incremental: bool,
    },
    /// Crashed; starts again at this time.
    Waiting(Instant, String),
    /// Stopped for this reason; `restart` says whether opening a file starts it again.
    Stopped {
        message: String,
        restart: bool,
    },
    /// Crashed too often; waits for "Restart".
    Crashed(String),
}

/// What a server may do in a project, by the user's answer for it (38.21b2, spike §6.4); refused,
/// nothing starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum May {
    /// Allowed: whatever the user may.
    Run,
    /// Never asked, and the server only reads: Hive's own copy, in the sandbox.
    Read,
}

/// A status as `code_status` carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Status {
    state: CodeState,
    message: Option<String>,
    progress: Option<String>,
    help: Option<CodeHelp>,
}

impl Status {
    /// `state`, with the line `message`.
    fn new(state: CodeState, message: impl Into<Option<String>>) -> Self {
        Self {
            state,
            message: message.into(),
            progress: None,
            help: None,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A server's log, empty.
fn new_log() -> Arc<Mutex<Ring>> {
    Arc::new(Mutex::new(Ring::new(CODE_LOG_LIMIT)))
}

/// `bytes` in GiB, one decimal ("3.1 GiB").
fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / f64::from(1u32 << 30))
}

/// The first `most` items of the list `value`, and whether there were more (a server's answer
/// is untrusted: 30.2b–30.4c cap each list, spike §6.3). Anything but a list is empty.
pub fn capped(value: Value, most: usize) -> (Vec<Value>, bool) {
    match value {
        Value::Array(mut items) => {
            let more = items.len() > most;
            items.truncate(most);
            (items, more)
        }
        _ => (Vec::new(), false),
    }
}

/// Whether a server's `capabilities` (its answer to `initialize`) offer `provider`: `true` or
/// its options; absent, `false` or anything else is no (every query kind, 30.2b–30.4c).
pub fn provides(capabilities: &Value, provider: &str) -> bool {
    matches!(
        capabilities.get(provider),
        Some(Value::Bool(true) | Value::Object(_))
    )
}

impl State {
    /// The language `id` a server is found from: `None` when an entry of the settings names its
    /// server, or nothing does.
    fn language(&self, id: &str) -> Option<&Arc<Plugged>> {
        let own = discover::own(&self.settings.code, id);
        match own {
            Some(_) => None,
            None => self.languages.get(&self.settings.code, id),
        }
    }

    /// Whether what `found` and `language` were found from is still what serves `id`: a plugin
    /// turned off, or its program no longer granted, is not.
    fn serves(&self, id: &str, found: &discover::Server, language: Option<&Arc<Plugged>>) -> bool {
        found.own.as_ref() == discover::own(&self.settings.code, id)
            && language == self.language(id)
    }

    /// A generation never used before (a server started, or stopped).
    fn generation(&mut self) -> u64 {
        self.next_generation += 1;
        self.next_generation
    }
}

/// Keeps `why`, what a server or the system said, at the end of the server's `log`.
fn note(log: &Mutex<Ring>, why: &str) {
    let why = server::clipped(why, WHY_TEXT);
    lock(log).push(format!("\nhive: {why}\n").as_bytes());
}

impl Manager {
    /// A manager sending every app's statuses (and a session's diagnostics) to `out`;
    /// [`Manager::run`] drives it.
    pub fn new(
        out: mpsc::UnboundedSender<Out>,
        config: Config,
        clock: Box<dyn Clock>,
        memory: Memory,
    ) -> (Self, Driver) {
        let (events, rx) = mpsc::unbounded_channel();
        let inner = Inner {
            clock,
            memory,
            config,
            host: Mutex::default(),
            out,
            events,
            reads: AtomicU64::default(),
            state: Mutex::default(),
            stopping: Mutex::default(),
            ended: tokio::sync::Notify::new(),
        };
        let manager = Self {
            inner: Arc::new(inner),
        };
        (manager, Driver { events: rx })
    }

    /// A manager on the machine's clock and processes.
    pub fn system(out: mpsc::UnboundedSender<Out>) -> (Self, Driver) {
        let memory = |pid: u32| {
            let pgrp = i32::try_from(pid).unwrap_or_default();
            crate::procs::group_memory(crate::procs::Source::System, pgrp)
        };
        Self::new(
            out,
            Config::default(),
            Box::new(SystemClock),
            Box::new(memory),
        )
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.inner.state)
    }

    fn now(&self) -> Instant {
        self.inner.clock.now()
    }

    /// What the service gives the servers, before any file is opened (38.21b2).
    pub fn set_host(&self, host: Host) {
        let mut state = self.state();
        state.confines = host.sandbox.is_some();
        state.remote = host.remote.clone();
        state.os = host.os;
        drop(state);
        *lock(&self.inner.host) = Arc::new(host);
    }

    fn host(&self) -> Arc<Host> {
        lock(&self.inner.host).clone()
    }

    /// The servers' caches of the followed `projects` stay, for the plugins in use; every other
    /// is deleted. Blocks on the disk.
    pub fn keep_caches(&self, projects: &BTreeSet<String>) {
        let plugins = self.languages().iter().map(|l| l.plugin.clone()).collect();
        if let Some(sandbox) = &self.host().sandbox {
            sandbox.caches().keep(projects, &plugins);
        }
    }

    /// Handles the servers' events and looks at the restarts, idle servers and memory every
    /// [`Config::tick`], until [`Manager::shutdown`].
    pub async fn run(&self, mut driver: Driver) {
        let mut every = tokio::time::interval(self.inner.config.tick);
        // One look at the servers' memory and caches at a time, beside their events: a cache may
        // hold many files.
        let mut looks = JoinSet::new();
        let ended = self.inner.ended.notified();
        tokio::pin!(ended);
        loop {
            tokio::select! {
                Some(event) = driver.events.recv() => self.handle(event),
                _ = every.tick() => {
                    // Read outside the lock and off the runtime (a scan of `/proc` on Linux).
                    let (due, manager) = (self.tick(), self.clone());
                    if looks.is_empty() && !due.is_empty() {
                        looks.spawn_blocking(move || manager.memory(due));
                    }
                }
                Some(read) = looks.join_next() => self.over_memory(read.unwrap_or_default()),
                () = &mut ended => return,
            }
        }
    }

    /// The settings and the login `PATH` in use from now on, and the languages last told. A
    /// server found from an entry of `code.servers` or a language that is no longer there (a
    /// plugin turned off or its program no longer granted, 31.2c; the user's own changed) is
    /// stopped and forgotten: it is never started again, by a crash, a file opened or
    /// "Restart", before it is found again. So is one that may now do less or more than when it
    /// was found (a project allowed since leaves the sandbox).
    fn take(&self, state: &mut State, read: &Read, path: OsString) {
        // One read before those in use is an answer the user has changed since.
        if read.turn >= state.turn {
            state.turn = read.turn;
            state.settings = read.settings.clone();
            if let Some(told) = state.told.take() {
                state.languages = told;
            }
        }
        if !path.is_empty() {
            state.path = path;
        }
        // What was found of it is no longer so.
        let mut looked = std::mem::take(&mut state.looked);
        looked.retain(|key, looked| looked.stands(state, &key.1));
        state.looked = looked;
        let stale: Vec<Key> = (state.servers.iter())
            .filter(|(key, s)| {
                let now = state.may_run(key, &s.project);
                !state.serves(&key.1, &s.found, s.language.as_ref())
                    || now.is_some_and(|now| now != s.may)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in &stale {
            self.remove(state, key);
        }
    }

    /// The settings as `settings` reads them, to hand on to [`Manager::open`] or
    /// [`Manager::settings_changed`].
    pub fn read(&self, settings: impl FnOnce() -> Settings) -> Read {
        // Numbered first: read by the last, they are at least as new as its own change.
        let turn = self.inner.reads.fetch_add(1, Ordering::Relaxed) + 1;
        Read {
            settings: settings(),
            turn,
        }
    }

    /// The languages in use from the next change of the settings or file opened on (38.21b): the
    /// plugins changed, and [`Manager::settings_changed`] follows.
    pub fn set_languages(&self, languages: Languages) {
        self.state().told = Some(languages);
    }

    /// The languages in use, the ones last told: which one a file is of ([`Languages::pick`]),
    /// its plugin and its server ([`Languages::get`]).
    pub fn languages(&self) -> Languages {
        let state = self.state();
        state.told.as_ref().unwrap_or(&state.languages).clone()
    }

    /// `code_open` of the session `session`: the editor shows `path` of `worktree` (of
    /// `project`), whose buffer is `text` (`None`: not a text a server may see). Opened at once,
    /// so the edits that follow find it; the answer, which may wait for a server to be found,
    /// is [`Manager::start`]'s, or the one given now.
    pub fn open(
        &self,
        session: u64,
        (worktree, project, path): (&str, &str, &str),
        text: Option<String>,
        read: &Read,
    ) -> Result<Opening, Box<Control>> {
        let now = self.now();
        // The markers are looked for on the disk: never under the lock.
        let languages = self.languages();
        let language = languages.pick(&read.settings.code, Path::new(worktree), path);
        let mut state = self.state();
        self.take(&mut state, read, OsString::new());
        let id = (worktree.to_owned(), path.to_owned());
        let Some(language) = language else {
            self.leave(&mut state, session, &id);
            return Err(Box::new(unsupported(worktree, project, path)));
        };
        // Opened again (a reload): closed at its server, then opened with the new text.
        let mut sessions = (state.docs.get(&id).map(|d| d.sessions.clone())).unwrap_or_default();
        self.forget_doc(&mut state, worktree, path);
        if state.docs.len() >= DOCS {
            return Err(Box::new(Control::Error {
                message: format!("Code intelligence follows at most {DOCS} open files"),
            }));
        }
        sessions.insert(session, 0);
        let doc = Doc {
            project: project.to_owned(),
            language: language.clone(),
            text: text.as_deref().map(text::Doc::new),
            sessions,
            version: 0,
            synced: false,
            diagnosed: false,
            pull: 0,
            pushed: Vec::new(),
            pulled: Vec::new(),
            hidden: None,
            read: false,
            held: false,
        };
        // No server is started for a file it may not see.
        let start = doc.text.is_some();
        state.docs.insert(id.clone(), doc);
        state.end_offers(now);
        if !start {
            return Err(Box::new(unsupported(worktree, project, path)));
        }
        let key = (worktree.to_owned(), language);
        let start = self.wanted(&mut state, &key, project, now);
        if let Some(server) = state.servers.get_mut(&key) {
            server.idle_since = None;
        }
        self.sync(&mut state, &id);
        Ok(Opening {
            key,
            project: project.to_owned(),
            path: path.to_owned(),
            start,
        })
    }

    /// The answer to [`Manager::open`]'s `code_open`: its server found and started first when
    /// none is there (a version check may run a program: never on the frame loop), with the
    /// login `PATH` `login` (empty: the one known).
    pub fn start(&self, opening: Opening, login: OsString) -> Control {
        let Opening {
            key,
            project,
            path,
            start,
        } = opening;
        if !login.is_empty() {
            self.state().path = login;
        }
        if start {
            self.ensure(&key, &project);
        }
        self.read_older(&key, &path);
        let mut state = self.state();
        self.status(&mut state, &key, &project, Some(&path))
    }

    /// Whether `key`'s server is to be looked for, for a file just opened: not refused nor off,
    /// and none runs (or one stopped only for another one). Marks it used.
    fn wanted(&self, state: &mut State, key: &Key, project: &str, now: Instant) -> bool {
        if !state.sought(key, project) {
            return false;
        }
        // What may no longer run as it does (38.21d) is found again.
        self.unless_allowed(state, key);
        let look = state.to_look(key, project);
        match state.servers.get_mut(key) {
            None => look,
            Some(server) => {
                server.last_used = now;
                let again = matches!(server.phase, Phase::Stopped { restart: true, .. });
                if again {
                    self.spawn(state, key, now);
                }
                false
            }
        }
    }

    /// Reads, off the frame loop and outside the lock, whether the project of `key`'s open file
    /// `path` is on an older TypeScript ([`older`]), unless that is known: only of that file, so
    /// none waits for another's slow disk. What that changes of the diagnostics shown is sent.
    fn read_older(&self, key: &Key, path: &str) {
        let id = (key.0.clone(), path.to_owned());
        let unread = self.state().docs.get(&id).is_some_and(|d| !d.read);
        if unread {
            self.older_read(key, &id, older::hidden(&key.1, Path::new(&key.0), path));
        }
    }

    /// [`Manager::read_older`] of all of `key`'s open files, known or not. One pass at a time for
    /// a server: asked during one, another follows it.
    fn read_all_older(&self, key: &Key) {
        // The one on its way sees it.
        if self.state().reading.insert(key.clone(), true).is_some() {
            return;
        }
        while self.next_pass(key) {
            let ids: Vec<(String, String)> = (self.state().docs.iter())
                .filter(|((w, _), d)| *w == key.0 && d.language == key.1)
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                self.older_read(key, &id, older::hidden(&key.1, Path::new(&id.0), &id.1));
            }
        }
    }

    /// Whether a pass over `key`'s files was asked for since the last began; forgotten if not.
    fn next_pass(&self, key: &Key) -> bool {
        let mut state = self.state();
        let asked = state.reading.get_mut(key).is_some_and(std::mem::take);
        if !asked {
            state.reading.remove(key);
        }
        asked
    }

    /// Why the open file `id`'s diagnostics are `hidden`, just read; it may have closed meanwhile.
    fn older_read(&self, key: &Key, id: &(String, String), hidden: Option<String>) {
        let mut state = self.state();
        // Turned off meanwhile, nothing is shown.
        let shown = diagnostics::copied(&state, key) && Self::diagnosing(&state, &key.1);
        let hidden = hidden.filter(|_| !state.shown.contains(key));
        let Some(doc) = (state.docs.get_mut(id)).filter(|d| d.language == key.1) else {
            return;
        };
        let changed = doc.diagnosed && doc.hidden != hidden;
        doc.hidden = hidden;
        doc.read = true;
        let held = std::mem::take(&mut doc.held);
        if shown && (held || changed) {
            self.send_diagnostics(id, doc, true);
        }
    }

    /// `show_code_errors`: the diagnostics of `language`'s files in `worktree` are no longer
    /// hidden, however old its TypeScript, until the service ends.
    pub fn show_errors(&self, worktree: &str, language: &str) {
        let key = (worktree.to_owned(), language.to_owned());
        let mut state = self.state();
        // Nothing is kept for what no file of was open: any app can ask.
        if !(state.docs.iter()).any(|((w, _), d)| *w == key.0 && d.language == key.1) {
            return;
        }
        state.shown.insert(key.clone());
        let sent = diagnostics::copied(&state, &key) && Self::diagnosing(&state, &key.1);
        for (id, doc) in &mut state.docs {
            let hidden = id.0 == key.0 && doc.language == key.1 && doc.hidden.take().is_some();
            if hidden && sent {
                self.send_diagnostics(id, doc, true);
            }
        }
    }

    /// Hive's own copy of `language`'s server, to start with its own arguments. Only of a language
    /// that comes with Hive: another author's plugin never runs one, whatever its id. Nor one of
    /// another server than its manifest names (what another version of Hive installed for the
    /// plugin): the arguments are not its own.
    fn stored(&self, language: &Plugged) -> Result<(discover::Server, Arc<Stored>), NoCopy> {
        if !language.shipped {
            return Err(NoCopy::NotInstalled);
        }
        let stored = (self.host().stored)(&language.plugin)?;
        if stored.name != language.language.server.name {
            return Err(NoCopy::NotInstalled);
        }
        let found = discover::Server {
            program: stored.program.clone(),
            args: language.language.server.args.clone(),
            own: None,
        };
        Ok((found, Arc::new(stored)))
    }

    /// The limits `key`'s server of `project`, Hive's own copy `stored`, runs in.
    fn confine(
        &self,
        (key, project): (&Key, &str),
        language: &Plugged,
        stored: Arc<Stored>,
    ) -> std::io::Result<Arc<Confined>> {
        let host = self.host();
        let sandbox = (host.sandbox.as_ref()).ok_or(std::io::ErrorKind::Unsupported)?;
        let place = (project, language.plugin.as_str(), key.1.as_str());
        let confined = sandbox.confine(stored, Path::new(&key.0), place)?;
        Ok(Arc::new(confined))
    }

    /// `key`'s server did not start limited, for `why` (Hive's own words; `said` is the server's
    /// or the system's): it is not started without the limits, and its project is asked about.
    /// Both are in its log; the user answers by neither.
    fn unconfined(
        &self,
        state: &mut State,
        (key, project): (&Key, &str),
        why: &'static str,
        said: &str,
    ) {
        let log = state.servers.get(key).map(|server| server.log.clone());
        let log = log.unwrap_or_else(new_log);
        note(&log, &format!("not limited to this project: {why}: {said}"));
        // There as long as its server is ([`Manager::look`]).
        state.looked.entry(key.clone()).and_modify(|looked| {
            looked.unconfined = true;
            looked.log = Some(log);
        });
        self.remove(state, key);
        self.publish(state, key, project);
    }

    /// Looks for `key`'s server unless one is there, then starts it when what was found may run
    /// and lacks nothing. In a project never asked about it, nothing of the project runs: whether
    /// to ask, or to offer one, depends on what is found (38.21d).
    fn ensure(&self, key: &Key, project: &str) {
        // Looked for again when the settings changed meanwhile, which looks for it too.
        for _ in 0..LOOKS {
            if self.look(key, project) {
                return;
            }
        }
    }

    /// One look of [`Manager::ensure`], outside the lock (a version check runs a program);
    /// `false` when it was made for an answer, a language or a copy that is no longer so: nothing
    /// starts.
    fn look(&self, key: &Key, project: &str) -> bool {
        let (code, path, languages, language, checks, first, removals) = {
            let state = self.state();
            // Answered meanwhile: told by who asked.
            if !state.sought(key, project) {
                return true;
            }
            let language = state.language(&key.1).cloned();
            let code = state.settings.code.clone();
            let checks = state.checks(&key.1, project);
            // Never asked, Hive's own copy is the only one that can run, in its limits.
            let first = !checks && state.limits(&key.1);
            let languages = state.languages.clone();
            let path = state.path.clone();
            (
                code,
                path,
                languages,
                language,
                checks,
                first,
                state.removals,
            )
        };
        let root = Some(Path::new(&key.0));
        // Nothing of this project runs unasked, nor of another one, wherever it was found.
        let may = |program: &Path| {
            let here = [Path::new(&key.0), Path::new(project)];
            checks
                || !(here.iter().any(|folder| discover::inside(folder, program))
                    || self.in_projects(program))
        };
        let reach = languages.reach(Some(&key.1), &path, self.host().home.as_deref());
        let theirs = || {
            let found = languages.look(&code, (&key.1, root), &reach, &may);
            found.map(|found| (found, None))
        };
        let mut refused = None;
        let mut copy = || match self.stored(language.as_deref()?) {
            Ok((found, stored)) => Some((found, Some(stored))),
            Err(why) => {
                if let NoCopy::Refused(why) = why {
                    refused = Some(why);
                }
                None
            }
        };
        let found = match first {
            true => copy().or_else(theirs),
            false => theirs().or_else(copy),
        };
        let needs = language.iter().flat_map(|l| &l.language.server.needs);
        let lacks = { needs }.find(|need| discover::which(&need.program, &path).is_none());
        let stored = found.as_ref().and_then(|(_, stored)| stored.clone());
        let log = refused.as_ref().map(|why| {
            let log = new_log();
            note(&log, why);
            log
        });
        let mut looked = Looked {
            found: found.map(|(found, _)| found),
            language: language.clone(),
            copy: stored.is_some(),
            lacks: lacks.cloned(),
            checked: checks,
            unconfined: false,
            refused,
            log,
        };
        // One that ran before Hive knew what it needs goes on running.
        if looked.was_there() {
            looked.lacks = None;
        }
        let ready = looked.lacks.is_none();
        let verdict = self.state().may(key, project, &looked).ok();
        // Outside the lock too: it writes on the disk.
        let limited = match (verdict, &language, &stored) {
            (Some(May::Read), Some(language), Some(stored)) if ready => {
                Some(self.confine((key, project), language, stored.clone()))
            }
            _ => None,
        };
        let now = self.now();
        let mut state = self.state();
        if state.servers.contains_key(key) {
            return true;
        }
        let same = state.sought(key, project)
            && state.checks(&key.1, project) == checks
            && state.may(key, project, &looked).ok() == verdict
            // Its entry gone meanwhile: a plugin revoked, or another in its place.
            && looked.stands(&state, &key.1)
            // Hive's copy may be the one just removed.
            && (stored.is_none() || state.removals == removals);
        if !same {
            return false;
        }
        let found = looked.found.clone();
        state.looked.insert(key.clone(), looked);
        // Never without its limits, one that may only read.
        let may = verdict.filter(|may| *may == May::Run || limited.is_some());
        let (Some(found), Some(may)) = (found.filter(|_| ready), may) else {
            return true;
        };
        let confined = match limited.transpose() {
            Ok(confined) => confined,
            Err(said) => {
                const WHY: &str = "macOS's sandbox could not be set up for it";
                self.unconfined(&mut state, (key, project), WHY, &said.to_string());
                return true;
            }
        };
        let server = Server {
            project: project.to_owned(),
            generation: 0,
            phase: Phase::Starting,
            found,
            language,
            stored,
            may,
            confined,
            watches: Arc::default(),
            running: None,
            progress: None,
            crashes: Vec::new(),
            last_used: now,
            // Its file may have closed while it was looked for.
            idle_since: (!open_for(&state, key)).then_some(now),
            log: new_log(),
        };
        state.servers.insert(key.clone(), server);
        self.spawn(&mut state, key, now);
        // Not waited for: what the copy says is held until its file was read.
        let copy = state.servers.get(key).is_some_and(|s| s.stored.is_some());
        drop(state);
        if copy {
            let (manager, key) = (self.clone(), key.clone());
            tokio::task::spawn_blocking(move || manager.read_all_older(&key));
        }
        true
    }

    /// Looks for each of `keys`' servers ([`Manager::look_again`]) off this thread, none waiting
    /// for another: one may wait for its copy to be installed. Closed once each is done.
    fn look_each(&self, keys: Vec<(Key, String, Status)>) -> std::sync::mpsc::Receiver<()> {
        let (doing, done) = std::sync::mpsc::channel();
        for (key, project, before) in keys {
            let (manager, doing) = (self.clone(), doing.clone());
            tokio::task::spawn_blocking(move || {
                manager.look_again(&key, &project, &before);
                drop(doing);
            });
        }
        done
    }

    /// Stops and forgets `key`'s server when it is not what may run there now: every start of one
    /// asks here.
    fn unless_allowed(&self, state: &mut State, key: &Key) {
        let server = state.servers.get(key);
        if server.is_some_and(|s| state.may_run(key, &s.project) != Some(s.may)) {
            self.remove(state, key);
        }
    }

    /// Starts `key`'s server process, if its entry is there and may run
    /// ([`Manager::unless_allowed`]), first stopping the least recently used ones past
    /// `code.max_servers`.
    fn spawn(&self, state: &mut State, key: &Key, now: Instant) {
        self.unless_allowed(state, key);
        let Some(server) = state.servers.get(key) else {
            return;
        };
        let (project, may) = (server.project.clone(), server.may);
        let most = state.settings.code.max_servers.max(1) as usize;
        let mut others: Vec<(Instant, Key)> = (state.servers.iter())
            .filter(|(k, s)| *k != key && s.running.is_some())
            .map(|(k, s)| (s.last_used, k.clone()))
            .collect();
        others.sort();
        // With this one, those past `most` stop, the least recently used first.
        let over = (others.len() + 1).saturating_sub(most);
        for (_, oldest) in others.into_iter().take(over) {
            let message = format!(
                "{} server stopped: at most {most} servers run at once",
                state.languages.name(&oldest.1)
            );
            let phase = Phase::Stopped {
                message,
                restart: true,
            };
            self.stop(state, &oldest, phase);
        }
        let generation = state.generation();
        let path = state.path.clone();
        let name = state.languages.name(&key.1);
        let started = (state.servers.get_mut(key))
            .map(|server| self.launch((server, &name), key, generation, path, now));
        self.unsync(state, key);
        match started {
            Some(Err(said)) if may == May::Read => {
                const WHY: &str = "macOS's sandbox could not be started";
                self.unconfined(state, (key, &project), WHY, &said);
            }
            _ => self.publish(state, key, &project),
        }
    }

    /// Starts `server`'s process as `generation` of `key`; why it could not.
    fn launch(
        &self,
        (server, name): (&mut Server, &str),
        key: &Key,
        generation: u64,
        path: OsString,
        now: Instant,
    ) -> Result<(), String> {
        let spec = server::Spec {
            program: server.found.program.clone(),
            args: server.found.args.clone(),
            root: PathBuf::from(&key.0),
            path,
            confined: server.confined.clone(),
            // In the sandbox none sees macOS's file events. Outside it one that would watch for
            // itself may stop once it is offered this, and see less.
            told: server.confined.is_some() || server.never_looks(),
            stored: server.stored.clone(),
        };
        server.generation = generation;
        server.progress = None;
        server.last_used = now;
        let events = self.inner.events.clone();
        match server::spawn(
            &spec,
            (key.clone(), generation),
            events.clone(),
            server.log.clone(),
        ) {
            Ok(running) => {
                let language = server.language.as_ref().map(|l| &l.language.server);
                if let Some(init) = language.and_then(|server| server.init.as_ref()) {
                    running.tell(init);
                }
                server.phase = Phase::Starting;
                server.running = Some(running.clone());
                let (key, root) = (key.clone(), key.0.clone());
                let time = self.inner.config.start_time;
                tokio::spawn(async move {
                    if let Some(incremental) = running.start(&root, time).await {
                        let _ = events.send(Event::Up {
                            key,
                            generation,
                            incremental,
                        });
                    }
                });
                Ok(())
            }
            Err(err) => {
                server.phase = Phase::Stopped {
                    message: format!("{name} server could not start: {err}"),
                    restart: false,
                };
                Err(err.to_string())
            }
        }
    }

    /// Stops `key`'s server, which is then in `phase`; its files are no longer open at it.
    /// Every app is told.
    fn stop(&self, state: &mut State, key: &Key, phase: Phase) {
        // A generation of its own, so what its process still says (a late `initialize`
        // answer, progress) is ignored.
        let generation = state.generation();
        if let Some(server) = state.servers.get_mut(key) {
            server.generation = generation;
            server.phase = phase;
            server.progress = None;
            self.end(server.running.take());
            let project = server.project.clone();
            self.unsync(state, key);
            self.publish(state, key, &project);
        }
    }

    /// Stops `key`'s server and forgets it; nobody is told (what follows says why).
    fn remove(&self, state: &mut State, key: &Key) {
        self.end(state.servers.remove(key).and_then(|server| server.running));
        self.unsync(state, key);
    }

    /// Ends `running`, if any, in the background ([`Manager::shutdown`] waits for it).
    fn end(&self, running: Option<Arc<Running>>) {
        let Some(running) = running else {
            return;
        };
        let grace = self.inner.config.grace;
        let mut stopping = lock(&self.inner.stopping);
        // Those ended are dropped, so the set holds only the servers still ending.
        while stopping.try_join_next().is_some() {}
        stopping.spawn(async move { running.stop(grace).await });
    }

    /// Sends the open file `id` to its server when it is up and has not got it.
    fn sync(&self, state: &mut State, id: &(String, String)) {
        let language = state.docs.get(id).map(|doc| doc.language.clone());
        let key = (id.0.clone(), language.unwrap_or_default());
        let running = up(state, &key).map(|(running, _)| running);
        let doc = state
            .docs
            .get_mut(id)
            .filter(|d| !d.synced && d.text.is_some());
        let (Some(running), Some(doc)) = (running, doc) else {
            return;
        };
        let text = doc.text.as_ref().map(text::Doc::text).unwrap_or_default();
        doc.synced = true;
        state.versions += 1;
        doc.version = state.versions;
        let file = PathBuf::from(&id.0).join(&id.1);
        let item = json!({
            "uri": lsp::uri(&file.to_string_lossy()),
            "languageId": discover::language_id(&doc.language, &id.1),
            "version": doc.version,
            "text": text,
        });
        running.notify("textDocument/didOpen", json!({ "textDocument": item }));
        self.pull_later(state, id, &running.capabilities());
    }

    /// `key`'s open files are sent to its server anew, closed then opened at a new version
    /// (30.4b): a server that only pushes its diagnostics (pyright) says them again, one that
    /// serves them is asked.
    fn resync(&self, state: &mut State, key: &Key) {
        let running = up(state, key).map(|(running, _)| running);
        let ids: Vec<(String, String)> = (state.docs.iter_mut())
            .filter(|((w, _), d)| *w == key.0 && d.language == key.1 && d.synced)
            .map(|(id, d)| {
                d.synced = false;
                id.clone()
            })
            .collect();
        for id in ids {
            let uri = lsp::uri(&PathBuf::from(&id.0).join(&id.1).to_string_lossy());
            let close = json!({"textDocument": {"uri": uri}});
            running
                .iter()
                .for_each(|r| r.notify("textDocument/didClose", close.clone()));
            self.sync(state, &id);
        }
    }

    /// Forgets the open file `path` of `worktree`, closing it at its server.
    fn forget_doc(&self, state: &mut State, worktree: &str, path: &str) {
        let id = (worktree.to_owned(), path.to_owned());
        let Some(doc) = state.docs.remove(&id) else {
            return;
        };
        let key = (id.0.clone(), doc.language.clone());
        if let Some((running, _)) = up(state, &key).filter(|_| doc.synced) {
            let uri = lsp::uri(&PathBuf::from(&id.0).join(&id.1).to_string_lossy());
            running.notify(
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri}}),
            );
        }
        let open = open_for(state, &key);
        let now = self.now();
        if let Some(server) = state.servers.get_mut(&key).filter(|_| !open) {
            server.idle_since = Some(now);
        }
    }

    /// `code_edit` of the session `session`: the buffer's changes since its last one. Refused
    /// past its limits, for a file it has not open, or an older `seq`; a change that does not
    /// fit closes the file at its server until it is opened again.
    pub fn edit(
        &self,
        session: u64,
        (worktree, path): (&str, &str),
        seq: u64,
        changes: &[CodeChange],
    ) -> Result<(), String> {
        if changes.len() > CODE_CHANGES {
            return Err(format!("more than {CODE_CHANGES} changes"));
        }
        let bytes = changes
            .iter()
            .map(|c| c.text.len())
            .fold(0, usize::saturating_add);
        if bytes > CODE_EDIT_TEXT {
            return Err("more than 1 MiB of text".to_owned());
        }
        let now = self.now();
        let mut state = self.state();
        let not_open = || format!("{path} is not open");
        let id = (worktree.to_owned(), path.to_owned());
        let Some(doc) = state.docs.get_mut(&id) else {
            return Err(not_open());
        };
        let Some(last) = doc.sessions.get_mut(&session) else {
            return Err(not_open());
        };
        if seq <= *last {
            return Err(format!("edit {seq} came after {last}"));
        }
        *last = seq;
        let Some(text) = doc.text.as_mut() else {
            return Ok(());
        };
        let applied = text.apply_all(changes);
        let key = (worktree.to_owned(), doc.language.clone());
        let uri = lsp::uri(&PathBuf::from(worktree).join(path).to_string_lossy());
        let sent: Vec<Value> = match applied {
            Ok(ranges) => (ranges.into_iter().zip(changes))
                .map(|((start, end), change)| {
                    json!({"range": {"start": start.json(), "end": end.json()}, "text": change.text})
                })
                .collect(),
            Err(why) => {
                doc.text = None;
                self.unshow(&id, doc);
                let synced = std::mem::replace(&mut doc.synced, false);
                if let Some((running, _)) = up(&state, &key).filter(|_| synced) {
                    running.notify(
                        "textDocument/didClose",
                        json!({"textDocument": {"uri": uri}}),
                    );
                }
                return Err(why);
            }
        };
        diagnostics::follow(doc, changes);
        let synced = doc.synced;
        used(&mut state, &key, now);
        let server = up(&state, &key).filter(|_| synced);
        let state = &mut *state;
        if let (Some((running, incremental)), Some(doc)) = (server, state.docs.get_mut(&id)) {
            state.versions += 1;
            doc.version = state.versions;
            let changes = match (&doc.text, incremental) {
                (Some(text), false) => json!([{ "text": text.text() }]),
                _ => Value::Array(sent),
            };
            let params = json!({
                "textDocument": {"uri": uri, "version": doc.version},
                "contentChanges": changes,
            });
            running.notify("textDocument/didChange", params);
            self.pull_later(state, &id, &running.capabilities());
        }
        Ok(())
    }

    /// `code_close` of the session `session`: its editor no longer shows `path`; closed at its
    /// server once no session has it open.
    pub fn close(&self, session: u64, worktree: &str, path: &str) {
        let id = (worktree.to_owned(), path.to_owned());
        self.leave(&mut self.state(), session, &id);
    }

    /// The session `session` ended (an app quit, a remote link dropped): the files it had open
    /// are its no more.
    pub fn forget_session(&self, session: u64) {
        let mut state = self.state();
        state.queries.forget(session);
        state.named.remove(&session);
        state.completions.remove(&session);
        let ids: Vec<(String, String)> = (state.docs.iter())
            .filter(|(_, doc)| doc.sessions.contains_key(&session))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.leave(&mut state, session, &id);
        }
    }

    /// The session `session` no longer has `id` open; forgotten once no session has it, and
    /// with the last file of its language, soon, what is offered for it (38.21d).
    fn leave(&self, state: &mut State, session: u64, id: &(String, String)) {
        let Some(doc) = state.docs.get_mut(id) else {
            return;
        };
        doc.sessions.remove(&session);
        if doc.sessions.is_empty() {
            self.forget_doc(state, &id.0, &id.1);
            state.end_offers(self.now());
        }
    }

    /// Whether `restart_code_server` of `key` would look for a server that is not there: the
    /// user may have installed one, or what it needs, since the login `PATH` was asked for.
    pub fn absent(&self, worktree: &str, language: &str) -> bool {
        let key = (worktree.to_owned(), language.to_owned());
        !self.state().servers.contains_key(&key)
    }

    /// `restart_code_server`: `key`'s server found (on the login `PATH` `login`; empty: the one
    /// known) and started again, its crashes forgotten. The status to answer with.
    pub fn restart(&self, worktree: &str, language: &str, login: OsString) -> Option<Control> {
        let key = (worktree.to_owned(), language.to_owned());
        let (project, sought) = {
            let mut state = self.state();
            if !login.is_empty() {
                state.path = login;
            }
            let open = (state.docs.iter())
                .find(|((w, _), d)| *w == key.0 && d.language == key.1)
                .map(|(_, d)| d.project.clone());
            let project = open.or_else(|| state.servers.get(&key).map(|s| s.project.clone()))?;
            self.remove(&mut state, &key);
            // Looked for again, it is tried in its limits again.
            let sought = state.sought(&key, &project);
            (project, sought)
        };
        if sought {
            self.ensure(&key, &project);
        }
        let mut state = self.state();
        Some(self.status(&mut state, &key, &project, None))
    }

    /// The settings changed (a project allowed or not, a language turned off, the limits):
    /// servers no longer allowed stop, the open files' servers now allowed start, and every
    /// app hears of each change.
    pub fn settings_changed(&self, read: &Read, login: OsString) {
        let starts: Vec<(Key, String, Status)> = {
            let mut state = self.state();
            let quiet = state.settings.code.diagnostics_off.clone();
            // A file no server may see keeps none running.
            let open = state.open();
            // Every app hears only of what these settings change: a status that stays as it
            // was is not sent again (it would come before a `code_open`'s own answer).
            let before: HashMap<Key, Status> = (open.iter())
                .map(|(key, project)| (key.clone(), self.current(&mut state, key, project)))
                .collect();
            self.take(&mut state, read, login);
            let gone: Vec<Key> = (state.servers.iter())
                .filter(|(key, s)| state.may_run(key, &s.project).is_none())
                .map(|(key, _)| key.clone())
                .collect();
            for key in &gone {
                self.remove(&mut state, key);
            }
            for (key, project) in &open {
                let now = self.current(&mut state, key, project);
                if before.get(key) != Some(&now) {
                    self.publish(&mut state, key, project);
                }
                self.clear_diagnostics(&mut state, key, true);
                // Turned on again: its files are sent anew, so its server says them again.
                let on = !state.settings.code.diagnostics_off.contains(&key.1);
                if on && quiet.contains(&key.1) {
                    self.resync(&mut state, key);
                }
            }
            (open.into_iter())
                .filter(|(key, project)| {
                    !state.servers.contains_key(key) && state.to_look(key, project)
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|(key, project)| {
                    let now = self.current(&mut state, &key, &project);
                    (key, project, now)
                })
                .collect()
        };
        // Nothing is ever sent: it ends with the last of them.
        let _ = self.look_each(starts).recv();
    }

    /// Looks for `key`'s server ([`Manager::ensure`]); every app hears of what changed since
    /// `before`.
    fn look_again(&self, key: &Key, project: &str, before: &Status) {
        self.ensure(key, project);
        let mut state = self.state();
        if self.current(&mut state, key, project) != *before {
            self.publish(&mut state, key, project);
        }
    }

    /// Only the worktrees in `followed` keep their servers and files (a worktree removed, a
    /// project no longer followed).
    pub fn retain(&self, followed: &HashSet<String>) {
        let mut state = self.state();
        state
            .docs
            .retain(|(worktree, _), _| followed.contains(worktree));
        let gone: Vec<Key> = (state.servers.keys())
            .filter(|(worktree, _)| !followed.contains(worktree))
            .cloned()
            .collect();
        for key in gone {
            self.remove(&mut state, &key);
        }
        (state.sent).retain(|(worktree, _), _| followed.contains(worktree));
        (state.looked).retain(|(worktree, _), _| followed.contains(worktree));
        (state.shown).retain(|(worktree, _)| followed.contains(worktree));
        state.end_offers(self.now());
    }

    /// What `key`'s server answered `initialize` it can do, while it is up (30.2b–30.4c).
    pub fn capabilities(&self, worktree: &str, language: &str) -> Option<Value> {
        let key = (worktree.to_owned(), language.to_owned());
        up(&self.state(), &key).map(|(running, _)| running.capabilities())
    }

    /// `get_code_log`: the last of `key`'s server's error output.
    pub fn log(&self, worktree: &str, language: &str) -> Control {
        let key = (worktree.to_owned(), language.to_owned());
        let state = self.state();
        let log = state.servers.get(&key).map(|server| &server.log);
        // Of one that did not start, why.
        let log = log.or_else(|| state.looked.get(&key)?.log.as_ref());
        let text = log.map(|log| {
            let ring = lock(log);
            let bytes = ring.since(ring.start()).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        });
        Control::CodeLog {
            worktree: key.0,
            language: key.1,
            text: text.unwrap_or_default(),
        }
    }

    /// Stops every server and waits until each ended (the service ends); [`Manager::run`]
    /// returns.
    pub async fn shutdown(&self) {
        self.inner.ended.notify_one();
        {
            let mut state = self.state();
            let keys: Vec<Key> = state.servers.keys().cloned().collect();
            for key in keys {
                self.remove(&mut state, &key);
            }
        }
        let mut stopping = std::mem::take(&mut *lock(&self.inner.stopping));
        while stopping.join_next().await.is_some() {}
    }

    /// Sends `method` about the file `path` of `worktree` the session `session` has open, at its
    /// edit `seq`, to its server, with `params` and the file as `textDocument`, and waits for the
    /// answer (30.2b–30.4c); `id`, when given, lets [`Manager::cancel`] end it. Refused when the
    /// text moved past `seq` (an answer about another text).
    pub async fn request(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        method: &str,
        params: Map<String, Value>,
        id: Option<u64>,
    ) -> Result<Value, QueryError> {
        let place = (worktree, path);
        self.ask((session, seq), place, method, (params, true, true), id)
            .await
    }

    /// [`Manager::request`], the file named in `params` as `textDocument` only with `named`
    /// (31.5: `completionItem/resolve`'s parameters are the item alone), and its server used by it
    /// only with `by_user` (`code.max_servers` stops the one the user used longest ago, whatever Hive
    /// asks by itself).
    async fn ask(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        method: &str,
        (mut params, named, by_user): (Map<String, Value>, bool, bool),
        id: Option<u64>,
    ) -> Result<Value, QueryError> {
        let id = id.map(|id| (session, id));
        let (running, lsp_id, answer, query) = {
            let now = self.now();
            let mut state = self.state();
            let doc = state.docs.get(&(worktree.to_owned(), path.to_owned()));
            let Some((doc, &last)) = doc.and_then(|d| Some((d, d.sessions.get(&session)?))) else {
                return Err(QueryError::NoServer(CodeState::Unsupported));
            };
            if last != seq {
                return Err(QueryError::Outdated);
            }
            let (key, project) = (
                (worktree.to_owned(), doc.language.clone()),
                doc.project.clone(),
            );
            let synced = doc.synced;
            let Some((running, _)) = up(&state, &key).filter(|_| synced) else {
                let state_now = self.current(&mut state, &key, &project).state;
                return Err(QueryError::NoServer(state_now));
            };
            if by_user {
                used(&mut state, &key, now);
            }
            // Cancelled before it started: its server never hears of it.
            let query = match id {
                Some(id) => Some(self.query(&mut state, id).ok_or(QueryError::Cancelled)?),
                None => None,
            };
            if named {
                let uri = lsp::uri(&PathBuf::from(worktree).join(path).to_string_lossy());
                params.insert("textDocument".to_owned(), json!({ "uri": uri }));
            }
            let (lsp_id, answer) = running.send(method, Value::Object(params));
            (running, lsp_id, answer, query)
        };
        let answer = tokio::time::timeout(self.inner.config.query_time, answer);
        let answer = match query {
            Some(query) => query.run(answer).await,
            None => Some(answer.await),
        };
        let Some(answer) = answer else {
            running.cancel(lsp_id);
            return Err(QueryError::Cancelled);
        };
        match answer {
            Ok(answer) => {
                (answer.unwrap_or(Err("the server stopped".to_owned()))).map_err(QueryError::Failed)
            }
            Err(_) => {
                running.cancel(lsp_id);
                Err(QueryError::Failed("no answer in time".to_owned()))
            }
        }
    }

    /// `cancel_query`: the query `id` is no longer wanted; whatever it waits for is ended (its
    /// server told), or, not started yet, it never starts.
    pub fn cancel(&self, id: QueryId) {
        self.state().queries.cancel(id);
    }

    /// Registers the query `id` in `state`; `None` when its cancel came first. Never kept past
    /// the lock: its end takes it.
    fn query(&self, state: &mut State, id: QueryId) -> Option<Query> {
        let cancelled = state.queries.start(id)?;
        let manager = self.clone();
        Some(Query {
            manager,
            id,
            cancelled,
        })
    }

    /// `work` as the query `id` (work of its own, as the text search of 30.3): its output, or
    /// `None` when it is cancelled, before it starts too (`work` never runs then).
    pub async fn run_query<T>(&self, id: QueryId, work: impl Future<Output = T>) -> Option<T> {
        let query = self.query(&mut self.state(), id)?;
        query.run(work).await
    }

    /// Whether the query `id` was cancelled before it started, for a query answered without
    /// registering (no file, no server, an older text): that cancel is used up, and it is not
    /// answered.
    pub fn cancelled_early(&self, id: QueryId) -> bool {
        self.state().queries.cancelled_early(id)
    }

    /// `f` of the file `path` of `worktree`'s text and language, the session `session` having
    /// it open at `seq` (every query kind, 30.2b–30.4c): `None` when it has not (or no server
    /// may see its text), refused as [`QueryError::Outdated`] when the text moved past `seq`.
    fn with_text<T>(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        f: impl FnOnce(&text::Doc, &str) -> T,
    ) -> Result<Option<T>, QueryError> {
        let state = self.state();
        let Some(doc) = state.docs.get(&(worktree.to_owned(), path.to_owned())) else {
            return Ok(None);
        };
        match doc.sessions.get(&session) {
            Some(&last) if last != seq => Err(QueryError::Outdated),
            Some(_) => Ok(doc.text.as_ref().map(|text| f(text, &doc.language))),
            None => Ok(None),
        }
    }

    /// A server's event.
    fn handle(&self, event: Event) {
        let now = self.now();
        let mut state = self.state();
        match event {
            Event::Up {
                key,
                generation,
                incremental,
            } => {
                let Some(server) = current(&mut state, &key, generation) else {
                    return;
                };
                server.phase = Phase::Up { incremental };
                let project = server.project.clone();
                // Only its files can be waiting for it: `sync` passes over the others.
                let ids: Vec<(String, String)> = state.docs.keys().cloned().collect();
                for id in ids {
                    self.sync(&mut state, &id);
                }
                self.publish(&mut state, &key, &project);
            }
            Event::Progress {
                key,
                generation,
                text,
            } => {
                let Some(server) = current(&mut state, &key, generation) else {
                    return;
                };
                // Done indexing: a pull that failed meanwhile is asked again (30.4b).
                let indexed = server.progress.is_some() && text.is_none();
                server.progress = text;
                let project = server.project.clone();
                self.publish(&mut state, &key, &project);
                if indexed {
                    self.repull(&mut state, &key);
                }
            }
            // `publishDiagnostics`, the only one handed on.
            Event::Notified {
                key,
                generation,
                params,
                ..
            } => self.pushed(&mut state, (&key, generation), params),
            Event::Watches {
                key,
                generation,
                watches,
            } => {
                if current(&mut state, &key, generation).is_some() {
                    self.registered(&mut state, &key, watches);
                }
            }
            Event::Exited {
                key,
                generation,
                why,
            } => {
                let window = self.inner.config.crash_window;
                let after = self.inner.config.restart_after;
                let name = state.languages.name(&key.1);
                // One stopped or removed has a generation of its own: its end is no crash.
                let Some(server) = current(&mut state, &key, generation) else {
                    return;
                };
                let why = why.as_deref().unwrap_or("it ended");
                // In the sandbox and never up: whatever it lacks there, it may have outside.
                if server.may == May::Read && server.phase == Phase::Starting {
                    let project = server.project.clone();
                    const WHY: &str = "it ended before it was ready";
                    return self.unconfined(&mut state, (&key, &project), WHY, why);
                }
                server.running = None;
                server.progress = None;
                server.crashes.retain(|&at| now.duration_since(at) < window);
                server.crashes.push(now);
                let crashes = server.crashes.len();
                server.phase = match crashes {
                    1 => Phase::Starting,
                    2 | 3 => {
                        let wait = after[crashes - 2];
                        let message = format!(
                            "{name} server crashed ({why}): starting again in {} s",
                            wait.as_secs()
                        );
                        Phase::Waiting(now + wait, message)
                    }
                    n => Phase::Crashed(format!(
                        "{name} server crashed {n} times in {} minutes ({why})",
                        window.as_secs() / 60
                    )),
                };
                let project = server.project.clone();
                self.unsync(&mut state, &key);
                if crashes == 1 {
                    self.spawn(&mut state, &key, now);
                } else {
                    self.publish(&mut state, &key, &project);
                }
            }
        }
    }

    /// Looks at the restarts due and the idle servers; the servers whose memory is to be read
    /// (every [`Config::memory_every`]).
    fn tick(&self) -> Vec<Due> {
        let now = self.now();
        let mut state = self.state();
        let due: Vec<Key> = (state.servers.iter())
            .filter(|(_, s)| matches!(s.phase, Phase::Waiting(at, _) if at <= now))
            .map(|(key, _)| key.clone())
            .collect();
        for key in due {
            self.spawn(&mut state, &key, now);
        }
        let idle = Duration::from_secs(u64::from(state.settings.code.idle_minutes) * 60);
        let gone: Vec<Key> = (state.servers.iter())
            .filter(|(_, s)| {
                s.idle_since
                    .is_some_and(|at| now.duration_since(at) >= idle)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in gone {
            self.remove(&mut state, &key);
            state.sent.remove(&key);
            state.looked.remove(&key);
        }
        let kept = self.inner.config.watch_kept;
        (state.watching).retain(|_, watching| !watching.unused(now, kept));
        let read = state.memory_read;
        if read.is_some_and(|at| now.duration_since(at) < self.inner.config.memory_every) {
            return Vec::new();
        }
        state.memory_read = Some(now);
        (state.servers.iter())
            .filter_map(|(key, s)| {
                Some(Due {
                    key: key.clone(),
                    generation: s.generation,
                    pid: s.running.as_ref()?.pid,
                    cache: s.confined.as_ref().map(|c| c.cache.clone()),
                })
            })
            .collect()
    }

    /// What each of `due` ([`Manager::tick`]) uses: its resident memory, and whether its cache is
    /// past its limit, which is then deleted (38.21b2).
    fn memory(&self, due: Vec<Due>) -> Vec<(Due, u64, bool)> {
        let host = self.host();
        let caches = host.sandbox.as_ref().map(Sandbox::caches);
        // Two worktrees of one project share theirs: each is looked at before any is deleted.
        let read: Vec<(Due, u64, bool)> = (due.into_iter())
            .map(|due| {
                let full = (caches.zip(due.cache.as_ref())).is_some_and(|(c, dir)| c.over(dir));
                let used = (self.inner.memory)(due.pid);
                (due, used, full)
            })
            .collect();
        let full = read.iter().filter(|(_, _, full)| *full);
        let full = full.filter_map(|(due, _, _)| caches.zip(due.cache.as_ref()));
        full.for_each(|(caches, cache)| caches.clear(cache));
        read
    }

    /// Stops the servers [`Manager::memory`] found past `code.memory_mib` or their cache's limit
    /// (those still running as read).
    fn over_memory(&self, read: Vec<(Due, u64, bool)>) {
        let mut state = self.state();
        let most = u64::from(state.settings.code.memory_mib) << 20;
        let over: Vec<(Key, String)> = (read.into_iter())
            .filter(|(due, used, full)| {
                (*full || *used > most) && current(&mut state, &due.key, due.generation).is_some()
            })
            .map(|(due, used, full)| match full {
                true => (due.key, "its cache passed 256 MiB".to_owned()),
                false => (due.key, format!("used {}", gib(used))),
            })
            .collect();
        for (key, why) in over {
            let message = format!("{} server stopped: {why}", state.languages.name(&key.1));
            self.stop(
                &mut state,
                &key,
                Phase::Stopped {
                    message,
                    restart: false,
                },
            );
        }
    }

    /// `key`'s open files are no longer open at its server: their diagnostics go. Nor is it told
    /// of the files it registered: the one that starts next registers its own.
    fn unsync(&self, state: &mut State, key: &Key) {
        self.registered(state, key, Arc::default());
        self.clear_diagnostics(state, key, false);
        for ((worktree, _), doc) in state.docs.iter_mut() {
            if *worktree == key.0 && doc.language == key.1 {
                doc.synced = false;
            }
        }
    }

    /// `key`'s status: its server's, else why none runs ([`line`]).
    fn current(&self, state: &mut State, key: &Key, project: &str) -> Status {
        if let Some(status) = state.gate(key, project) {
            return status;
        }
        let name = state.languages.name(&key.1);
        let Some(server) = state.servers.get(key) else {
            return state.idle(key, project);
        };
        match &server.phase {
            Phase::Starting => starting(&name),
            Phase::Up { .. } => match &server.progress {
                Some(progress) => Status {
                    progress: Some(progress.clone()),
                    ..Status::new(CodeState::Indexing, format!("{name}: indexing…"))
                },
                None => Status::new(CodeState::Ready, None),
            },
            Phase::Waiting(_, message) | Phase::Crashed(message) => {
                Status::new(CodeState::Crashed, message.clone())
            }
            Phase::Stopped { message, .. } => Status::new(CodeState::Stopped, message.clone()),
        }
    }

    /// `key`'s `code_status`, for the app that asked: the answer to `code_open` of `path` when
    /// given. Another app with a line for it hears what changed since.
    fn status(&self, state: &mut State, key: &Key, project: &str, path: Option<&str>) -> Control {
        if state.sent.contains_key(key) {
            self.publish(state, key, project);
        }
        let now = self.current(state, key, project);
        self.said(state, (key, project, path), now)
    }

    /// The `code_status` that says `now` of `key`. An offer is made its one time by it.
    fn said(
        &self,
        state: &mut State,
        (key, project, path): (&Key, &str, Option<&str>),
        now: Status,
    ) -> Control {
        state.sent.insert(key.clone(), now.clone());
        if now.state == CodeState::Offer {
            state.offers.make(&key.1);
        }
        Control::CodeStatus {
            worktree: key.0.clone(),
            project: project.to_owned(),
            path: path.map(str::to_owned),
            language: Some(key.1.clone()),
            state: now.state,
            message: now.message,
            progress: now.progress,
            help: now.help,
        }
    }

    /// Tells every app `key`'s status, unless it is the one said last.
    fn publish(&self, state: &mut State, key: &Key, project: &str) {
        let now = self.current(state, key, project);
        if state.sent.get(key) == Some(&now) {
            return;
        }
        let status = self.said(state, (key, project, None), now);
        let _ = self.inner.out.send((None, status));
    }
}

/// A server whose memory and cache are to be looked at.
struct Due {
    key: Key,
    generation: u64,
    /// Its process group.
    pid: u32,
    cache: Option<PathBuf>,
}

/// `key`'s server when it is up: its process, and whether it takes incremental changes.
fn up(state: &State, key: &Key) -> Option<(Arc<Running>, bool)> {
    let server = state.servers.get(key)?;
    match server.phase {
        Phase::Up { incremental } => Some((server.running.clone()?, incremental)),
        _ => None,
    }
}

/// Whether a file of `key`'s worktree and language is open, with a text its server may see.
fn open_for(state: &State, key: &Key) -> bool {
    (state.docs.iter()).any(|((w, _), d)| *w == key.0 && d.language == key.1 && d.text.is_some())
}

/// `key`'s server, if any, was used at `now`.
fn used(state: &mut State, key: &Key, now: Instant) {
    if let Some(server) = state.servers.get_mut(key) {
        server.last_used = now;
    }
}

/// `key`'s server, when it is still generation `generation`.
fn current<'s>(state: &'s mut State, key: &Key, generation: u64) -> Option<&'s mut Server> {
    state
        .servers
        .get_mut(key)
        .filter(|s| s.generation == generation)
}

/// The answer to `code_open` for a file no server is known for.
fn unsupported(worktree: &str, project: &str, path: &str) -> Control {
    Control::CodeStatus {
        worktree: worktree.to_owned(),
        project: project.to_owned(),
        path: Some(path.to_owned()),
        language: None,
        state: CodeState::Unsupported,
        message: None,
        progress: None,
        help: None,
    }
}

/// `name`'s server is being started.
fn starting(name: &str) -> Status {
    Status::new(CodeState::Starting, format!("{name}: starting…"))
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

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

mod completion;
mod diagnostics;
pub mod discover;
mod hover;
pub mod languages;
mod line;
pub mod lsp;
pub mod occurrences;
pub mod outline;
mod queries;
pub mod references;
mod server;
mod snippet;
pub mod text;

use std::any::Any;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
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
use languages::{Languages, Plugged};
pub use line::Askable;
use server::{Event, Running};

/// A server's worktree and language.
pub type Key = (String, String);

/// The most files open for code intelligence at once (each up to 1 MiB of text).
pub const DOCS: usize = 256;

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
    pub program: PathBuf,
    /// What keeps its files there, until the server's process ended.
    pub held: Box<dyn Any + Send + Sync>,
}

/// Hive's own copy of a plugin's server, by the plugin's id; blocks on the disk.
pub type Copies = Box<dyn Fn(&str) -> Option<Stored> + Send + Sync>;

/// The folders whose programs only a project's answer lets run.
pub type Folders = Box<dyn Fn() -> Vec<PathBuf> + Send + Sync>;

/// What the service gives the servers.
pub struct Host {
    pub stored: Copies,
    /// This computer's name when the service is a remote one (`devbox`).
    pub remote: Option<String>,
    /// The folders of every followed project and of its worktrees; blocks (git may be asked).
    pub folders: Folders,
}

/// No copy, on this Mac, and no project.
impl Default for Host {
    fn default() -> Self {
        Self {
            stored: Box::new(|_| None),
            remote: None,
            folders: Box::new(Vec::new),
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
    state: Mutex<State>,
    /// The servers being stopped.
    stopping: Mutex<JoinSet<()>>,
    /// Ends [`Manager::run`] ([`Manager::shutdown`]).
    ended: tokio::sync::Notify,
}

#[derive(Default)]
struct State {
    settings: Settings,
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
    next_generation: u64,
    /// The last LSP version given an open file's text: one counter for every file, so a file
    /// opened again never repeats a version a late answer could still be about (30.4b).
    versions: i64,
    /// When the memory was last read.
    memory_read: Option<Instant>,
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
}

struct Server {
    project: String,
    generation: u64,
    phase: Phase,
    found: discover::Server,
    /// The language it was found from, when no entry of the settings names its server.
    language: Option<Arc<Plugged>>,
    /// Hive's own copy, when it is one.
    stored: Option<Arc<Stored>>,
    running: Option<Arc<Running>>,
    progress: Option<String>,
    crashes: Vec<Instant>,
    last_used: Instant,
    /// Since when no file of its language is open.
    idle_since: Option<Instant>,
    log: Arc<Mutex<Ring>>,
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

    /// What the service gives the servers, before any file is opened.
    pub fn set_host(&self, host: Host) {
        self.state().remote = host.remote.clone();
        *lock(&self.inner.host) = Arc::new(host);
    }

    fn host(&self) -> Arc<Host> {
        lock(&self.inner.host).clone()
    }

    /// Handles the servers' events and looks at the restarts, idle servers and memory every
    /// [`Config::tick`], until [`Manager::shutdown`].
    pub async fn run(&self, mut driver: Driver) {
        let mut every = tokio::time::interval(self.inner.config.tick);
        let ended = self.inner.ended.notified();
        tokio::pin!(ended);
        loop {
            tokio::select! {
                Some(event) = driver.events.recv() => self.handle(event),
                _ = every.tick() => {
                    // Read outside the lock and off the runtime (a scan of `/proc` on Linux).
                    let (due, manager) = (self.tick(), self.clone());
                    let read = tokio::task::spawn_blocking(move || manager.memory(due)).await;
                    self.over_memory(read.unwrap_or_default());
                }
                () = &mut ended => return,
            }
        }
    }

    /// The settings and the login `PATH` in use from now on, and the languages last told. A
    /// server found from an entry of `code.servers` or a language that is no longer there (a
    /// plugin turned off or its program no longer granted, 31.2c; the user's own changed) is
    /// stopped and forgotten: it is never started again, by a crash, a file opened or
    /// "Restart", before it is found again.
    fn take(&self, state: &mut State, settings: &Settings, path: OsString) {
        state.settings = settings.clone();
        if let Some(told) = state.told.take() {
            state.languages = told;
        }
        if !path.is_empty() {
            state.path = path;
        }
        // What was found of it is no longer so.
        let mut looked = std::mem::take(&mut state.looked);
        looked.retain(|key, looked| looked.stands(state, &key.1));
        state.looked = looked;
        let stale: Vec<Key> = (state.servers.iter())
            .filter(|(key, s)| !state.serves(&key.1, &s.found, s.language.as_ref()))
            .map(|(key, _)| key.clone())
            .collect();
        for key in &stale {
            self.remove(state, key);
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
        settings: &Settings,
    ) -> Result<Opening, Box<Control>> {
        let now = self.now();
        // The markers are looked for on the disk: never under the lock.
        let languages = self.languages();
        let language = languages.pick(&settings.code, Path::new(worktree), path);
        let mut state = self.state();
        self.take(&mut state, settings, OsString::new());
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
        let mut state = self.state();
        self.status(&mut state, &key, &project, Some(&path))
    }

    /// Whether `key`'s server is to be looked for, for a file just opened: not refused nor off,
    /// and none runs (or one stopped only for another one). Marks it used.
    fn wanted(&self, state: &mut State, key: &Key, project: &str, now: Instant) -> bool {
        if !state.sought(key, project) {
            return false;
        }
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

    /// Hive's own copy of `language`'s server, to start with its own arguments.
    fn stored(&self, language: &Plugged) -> Option<(discover::Server, Arc<Stored>)> {
        let stored = (self.host().stored)(&language.plugin)?;
        let found = discover::Server {
            program: stored.program.clone(),
            args: language.language.server.args.clone(),
            own: None,
        };
        Some((found, Arc::new(stored)))
    }

    /// Looks for `key`'s server unless one is there (outside the lock: a version check runs a
    /// program), then starts it when what was found is allowed and lacks nothing. In a project
    /// never asked about it is only looked for, and nothing of the project runs: whether to ask,
    /// or to offer one, depends on it (38.21d).
    fn ensure(&self, key: &Key, project: &str) {
        let (code, path, languages, language, checks) = {
            let state = self.state();
            let language = state.language(&key.1).cloned();
            let code = state.settings.code.clone();
            let checks = state.checks(&key.1, project);
            let languages = state.languages.clone();
            (code, state.path.clone(), languages, language, checks)
        };
        let root = Some(Path::new(&key.0));
        // Nothing of this project runs unasked, nor of another one, wherever it was found.
        let may = |program: &Path| {
            let here = [Path::new(&key.0), Path::new(project)];
            checks
                || !(here.iter().any(|folder| discover::inside(folder, program))
                    || self.in_projects(program))
        };
        let theirs = languages.look(&code, (&key.1, root), &path, &may);
        let theirs = theirs.map(|found| (found, None));
        let found = theirs.or_else(|| {
            let (found, stored) = self.stored(language.as_deref()?)?;
            Some((found, Some(stored)))
        });
        let needs = language.iter().flat_map(|l| &l.language.server.needs);
        let lacks = { needs }.find(|need| discover::which(&need.program, &path).is_none());
        let now = self.now();
        let mut state = self.state();
        if state.servers.contains_key(key) {
            return;
        }
        // Its entry gone meanwhile (a plugin revoked while it was looked for): never started.
        let found = found.filter(|(found, _)| state.serves(&key.1, found, language.as_ref()));
        let mut looked = line::Looked {
            found: found.as_ref().map(|(found, _)| found.clone()),
            language: language.clone(),
            copy: found.as_ref().is_some_and(|(_, stored)| stored.is_some()),
            lacks: lacks.cloned(),
        };
        // One that ran before Hive knew what it needs goes on running.
        if looked.was_there() {
            looked.lacks = None;
        }
        let ready = looked.lacks.is_none();
        state.looked.insert(key.clone(), looked);
        // As the user's answer is now, for what was found.
        let ready = ready && state.allowed(key, project);
        let Some((found, stored)) = found.filter(|_| ready) else {
            return;
        };
        let server = Server {
            project: project.to_owned(),
            generation: 0,
            phase: Phase::Starting,
            found,
            language,
            stored,
            running: None,
            progress: None,
            crashes: Vec::new(),
            last_used: now,
            // Its file may have closed while it was looked for.
            idle_since: (!open_for(&state, key)).then_some(now),
            log: Arc::new(Mutex::new(Ring::new(CODE_LOG_LIMIT))),
        };
        state.servers.insert(key.clone(), server);
        self.spawn(&mut state, key, now);
    }

    /// Starts `key`'s server process (its entry is there), first stopping the least recently
    /// used ones past `code.max_servers`.
    fn spawn(&self, state: &mut State, key: &Key, now: Instant) {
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
        if let Some(server) = state.servers.get_mut(key) {
            self.launch((server, &name), key, generation, path, now);
            let project = server.project.clone();
            self.unsync(state, key);
            self.publish(state, key, &project);
        }
    }

    /// Starts `server`'s process as `generation` of `key`.
    fn launch(
        &self,
        (server, name): (&mut Server, &str),
        key: &Key,
        generation: u64,
        path: OsString,
        now: Instant,
    ) {
        let spec = server::Spec {
            program: server.found.program.clone(),
            args: server.found.args.clone(),
            root: PathBuf::from(&key.0),
            path,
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
            }
            Err(err) => {
                server.phase = Phase::Stopped {
                    message: format!("{name} server could not start: {err}"),
                    restart: false,
                };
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
    pub fn settings_changed(&self, settings: &Settings, login: OsString) {
        let starts: Vec<(Key, String)> = {
            let mut state = self.state();
            let quiet = state.settings.code.diagnostics_off.clone();
            // A file no server may see keeps none running.
            let open = state.open();
            // Every app hears only of what these settings change: a status that stays as it
            // was is not sent again (it would come before a `code_open`'s own answer).
            let before: HashMap<Key, Status> = (open.iter())
                .map(|(key, project)| (key.clone(), self.current(&mut state, key, project)))
                .collect();
            self.take(&mut state, settings, login);
            let gone: Vec<Key> = (state.servers.iter())
                .filter(|(key, s)| !state.allowed(key, &s.project))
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
                .collect()
        };
        for (key, project) in starts {
            self.look_again(&key, &project);
        }
    }

    /// Looks for `key`'s server ([`Manager::ensure`]); every app hears of what changed.
    fn look_again(&self, key: &Key, project: &str) {
        let before = self.current(&mut self.state(), key, project);
        self.ensure(key, project);
        let mut state = self.state();
        if self.current(&mut state, key, project) != before {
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
        let text = state.servers.get(&key).map(|s| {
            let ring = lock(&s.log);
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
        self.ask((session, seq), place, method, (params, true), id)
            .await
    }

    /// [`Manager::request`], the file named in `params` as `textDocument` only with `named`
    /// (31.5: `completionItem/resolve`'s parameters are the item alone).
    async fn ask(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        method: &str,
        (mut params, named): (Map<String, Value>, bool),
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
            used(&mut state, &key, now);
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
                server.running = None;
                server.progress = None;
                server.crashes.retain(|&at| now.duration_since(at) < window);
                server.crashes.push(now);
                let why = why.as_deref().unwrap_or("it ended");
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
    /// (every [`Config::memory_every`]): key, generation and process group.
    fn tick(&self) -> Vec<(Key, u64, u32)> {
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
        let read = state.memory_read;
        if read.is_some_and(|at| now.duration_since(at) < self.inner.config.memory_every) {
            return Vec::new();
        }
        state.memory_read = Some(now);
        (state.servers.iter())
            .filter_map(|(key, s)| Some((key.clone(), s.generation, s.running.as_ref()?.pid)))
            .collect()
    }

    /// The resident memory of each of `due` ([`Manager::tick`]).
    fn memory(&self, due: Vec<(Key, u64, u32)>) -> Vec<(Key, u64, u64)> {
        (due.into_iter())
            .map(|(key, generation, pid)| (key, generation, (self.inner.memory)(pid)))
            .collect()
    }

    /// Stops the servers [`Manager::memory`] found past `code.memory_mib` (those still running
    /// as read).
    fn over_memory(&self, read: Vec<(Key, u64, u64)>) {
        let mut state = self.state();
        let most = u64::from(state.settings.code.memory_mib) << 20;
        let over: Vec<(Key, u64)> = (read.into_iter())
            .filter(|(key, generation, used)| {
                *used > most && current(&mut state, key, *generation).is_some()
            })
            .map(|(key, _, used)| (key, used))
            .collect();
        for (key, used) in over {
            let message = format!(
                "{} server stopped: used {}",
                state.languages.name(&key.1),
                gib(used)
            );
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

    /// `key`'s open files are no longer open at its server: their diagnostics go.
    fn unsync(&self, state: &mut State, key: &Key) {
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

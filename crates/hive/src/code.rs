//! Code intelligence's language servers (30.2a, `docs/spike/code-intelligence.md` §6): one
//! per worktree and language, started lazily when the editor opens a file of that language
//! (`code_open`), only for a project the user allowed (Q4: a server runs the project's build
//! tools), found on the login `PATH` or in the project ([`discover`]) and never installed.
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

pub mod discover;
pub mod lsp;
mod server;
pub mod text;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::{
    CODE_CHANGES, CODE_EDIT_TEXT, CODE_LOG_LIMIT, CodeChange, CodeState, Control, Settings,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::ring::Ring;
use server::{Event, Running};

/// A server's worktree and language.
pub type Key = (String, String);

/// The most files open for code intelligence at once (each up to 1 MiB of text).
pub const DOCS: usize = 256;

/// A query of an app's (30.2b–30.4c): its session and its own id, to cancel it.
pub type QueryId = (u64, u64);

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
    /// The statuses for every app.
    out: mpsc::UnboundedSender<Control>,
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
    /// The login `PATH`, for finding and starting servers.
    path: OsString,
    /// The open files, by worktree and path.
    docs: BTreeMap<(String, String), Doc>,
    servers: HashMap<Key, Server>,
    next_generation: u64,
    /// When the memory was last read.
    memory_read: Option<Instant>,
    /// The last status every app was sent, by server.
    sent: HashMap<Key, Status>,
    /// The queries waiting, with their server and the server's request id.
    queries: HashMap<QueryId, (Key, u64)>,
    /// The files whose `code_open` is on its way ([`Manager::opening`]): its token, and the
    /// edits that came meanwhile.
    opening: HashMap<(String, String), (u64, Vec<Held>)>,
    next_token: u64,
}

/// An open file.
struct Doc {
    project: String,
    language: String,
    /// Its text; `None` when no server may see it (binary, too large, an edit that did not fit).
    text: Option<text::Doc>,
    /// The last `code_edit`'s.
    seq: u64,
    /// The LSP version last sent.
    version: i64,
    /// Whether the server has it open (`didOpen` sent).
    synced: bool,
}

struct Server {
    project: String,
    generation: u64,
    phase: Phase,
    found: discover::Server,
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

/// An edit that came while its file was read: its `seq` and changes.
type Held = (u64, Vec<CodeChange>);

/// A status as `code_status` carries it.
type Status = (CodeState, Option<String>, Option<String>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `bytes` in GiB, one decimal ("3.1 GiB").
fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / f64::from(1u32 << 30))
}

/// Why no server runs for `language` in `project`, as the settings say: never asked, not
/// allowed, or off.
fn gate(settings: &Settings, project: &str, language: &str) -> Option<Status> {
    let name = discover::name(language);
    let trusted = settings.projects.get(project).and_then(|p| p.code);
    match trusted {
        None => Some((
            CodeState::Ask,
            Some("Code intelligence runs this project's build tools".to_owned()),
            None,
        )),
        Some(false) => Some((
            CodeState::NotTrusted,
            Some("Not allowed for this project".to_owned()),
            None,
        )),
        Some(true) if settings.code.off.iter().any(|off| off == language) => Some((
            CodeState::Off,
            Some(format!("{name}: off in Settings")),
            None,
        )),
        Some(true) => None,
    }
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

impl Manager {
    /// A manager sending every app's statuses to `out`; [`Manager::run`] drives it.
    pub fn new(
        out: mpsc::UnboundedSender<Control>,
        config: Config,
        clock: Box<dyn Clock>,
        memory: Memory,
    ) -> (Self, Driver) {
        let (events, rx) = mpsc::unbounded_channel();
        let inner = Inner {
            clock,
            memory,
            config,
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
    pub fn system(out: mpsc::UnboundedSender<Control>) -> (Self, Driver) {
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

    /// Handles the servers' events and looks at the restarts, idle servers and memory every
    /// [`Config::tick`], until [`Manager::shutdown`].
    pub async fn run(&self, mut driver: Driver) {
        let mut every = tokio::time::interval(self.inner.config.tick);
        let ended = self.inner.ended.notified();
        tokio::pin!(ended);
        loop {
            tokio::select! {
                Some(event) = driver.events.recv() => self.handle(event),
                _ = every.tick() => self.tick(),
                () = &mut ended => return,
            }
        }
    }

    /// The settings and the login `PATH` in use from now on.
    fn take(&self, state: &mut State, settings: &Settings, path: OsString) {
        state.settings = settings.clone();
        if !path.is_empty() {
            state.path = path;
        }
    }

    /// `code_open`: the editor shows `path` of `worktree` (of `project`), whose text is `text`
    /// (`None`: not a text a server may see). The status to answer with.
    pub fn open(
        &self,
        place: (&str, &str, &str),
        text: Option<String>,
        settings: &Settings,
        login: OsString,
    ) -> Control {
        let token = self.opening(place.0, place.2);
        self.open_as(token, place, text, settings, login)
    }

    /// `code_open` of `path` of `worktree` came, its file not read yet: the edits and the close
    /// that come meanwhile wait for [`Manager::open_as`] with the token answered, and an older
    /// open still on its way is superseded.
    pub fn opening(&self, worktree: &str, path: &str) -> u64 {
        let mut state = self.state();
        state.next_token += 1;
        let token = state.next_token;
        let id = (worktree.to_owned(), path.to_owned());
        state.opening.insert(id, (token, Vec::new()));
        token
    }

    /// [`Manager::open`] of the file [`Manager::opening`] gave `token`; nothing is opened when
    /// it was closed or opened again meanwhile.
    pub fn open_as(
        &self,
        token: u64,
        (worktree, project, path): (&str, &str, &str),
        text: Option<String>,
        settings: &Settings,
        login: OsString,
    ) -> Control {
        let now = self.now();
        let mut state = self.state();
        self.take(&mut state, settings, login);
        let id = (worktree.to_owned(), path.to_owned());
        let current = state.opening.get(&id).is_some_and(|(t, _)| *t == token);
        // A newer open of it keeps its own wait.
        let held = current.then(|| state.opening.remove(&id)).flatten();
        let Some((_, held)) = held else {
            return unsupported(worktree, project, path);
        };
        let Some(language) = discover::language(&state.settings.code, path) else {
            self.forget_doc(&mut state, worktree, path);
            return unsupported(worktree, project, path);
        };
        self.forget_doc(&mut state, worktree, path);
        if state.docs.len() >= DOCS {
            return Control::Error {
                message: format!("Code intelligence follows at most {DOCS} open files"),
            };
        }
        let doc = Doc {
            project: project.to_owned(),
            language: language.clone(),
            text: text.as_deref().map(text::Doc::new),
            seq: 0,
            version: 0,
            synced: false,
        };
        state.docs.insert(id.clone(), doc);
        // An edit that does not fit was the app's to get right: the file is then closed at its
        // server ([`Manager::edit_in`]).
        for (seq, changes) in held {
            let _ = self.edit_in(&mut state, &id, (seq, &changes), now);
        }
        let key = (worktree.to_owned(), language);
        let start = self.wanted(&mut state, &key, project, now);
        if let Some(server) = state.servers.get_mut(&key) {
            server.idle_since = None;
        }
        self.sync(&mut state, &id);
        drop(state);
        if start {
            self.ensure(&key, project);
        }
        let mut state = self.state();
        let mut status = self.status(&mut state, &key, project);
        if let Control::CodeStatus { path: asked, .. } = &mut status {
            *asked = Some(path.to_owned());
        }
        status
    }

    /// Whether `key`'s server should be started for a file just opened: allowed, and none runs
    /// (or one stopped only for another one). Marks it used.
    fn wanted(&self, state: &mut State, key: &Key, project: &str, now: Instant) -> bool {
        if gate(&state.settings, project, &key.1).is_some() {
            return false;
        }
        match state.servers.get_mut(key) {
            None => true,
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

    /// Starts `key`'s server unless one is there: found first (outside the lock: a version
    /// check runs a program), or `missing` told to every app.
    fn ensure(&self, key: &Key, project: &str) {
        let (code, path) = {
            let state = self.state();
            (state.settings.code.clone(), state.path.clone())
        };
        let root = PathBuf::from(&key.0);
        let found = discover::find(&code, &key.1, &root, &path);
        let now = self.now();
        let mut state = self.state();
        if state.servers.contains_key(key) {
            return;
        }
        let Some(found) = found else {
            self.publish(&mut state, key, project);
            return;
        };
        let server = Server {
            project: project.to_owned(),
            generation: 0,
            phase: Phase::Starting,
            found,
            running: None,
            progress: None,
            crashes: Vec::new(),
            last_used: now,
            idle_since: None,
            log: Arc::new(Mutex::new(Ring::new(CODE_LOG_LIMIT))),
        };
        state.servers.insert(key.clone(), server);
        self.spawn(&mut state, key, now);
    }

    /// Starts `key`'s server process (its entry is there), first stopping the least recently
    /// used ones past `code.max_servers`.
    fn spawn(&self, state: &mut State, key: &Key, now: Instant) {
        let most = state.settings.code.max_servers.max(1) as usize;
        loop {
            let running = (state.servers.iter())
                .filter(|(k, s)| *k != key && s.running.is_some())
                .min_by_key(|(_, s)| s.last_used)
                .map(|(k, _)| k.clone());
            let count = (state.servers.iter())
                .filter(|(k, s)| *k != key && s.running.is_some())
                .count();
            match running.filter(|_| count >= most) {
                Some(oldest) => {
                    let message = format!(
                        "{} server stopped: at most {most} servers run at once",
                        discover::name(&oldest.1)
                    );
                    self.stop(
                        state,
                        &oldest,
                        Phase::Stopped {
                            message,
                            restart: true,
                        },
                    );
                }
                None => break,
            }
        }
        state.next_generation += 1;
        let generation = state.next_generation;
        let path = state.path.clone();
        if let Some(server) = state.servers.get_mut(key) {
            self.start(server, key, generation, path, now);
            let project = server.project.clone();
            unsync(state, key);
            self.publish(state, key, &project);
        }
    }

    /// Starts `server`'s process as `generation` of `key`.
    fn start(&self, server: &mut Server, key: &Key, generation: u64, path: OsString, now: Instant) {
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
                let name = discover::name(&key.1);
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
        if let Some(server) = state.servers.get_mut(key) {
            server.phase = phase;
            server.progress = None;
            if let Some(running) = server.running.take() {
                self.end(running);
            }
            let project = server.project.clone();
            unsync(state, key);
            self.publish(state, key, &project);
        }
    }

    /// Stops `key`'s server and forgets it; nobody is told (what follows says why).
    fn remove(&self, state: &mut State, key: &Key) {
        let running = state.servers.remove(key).and_then(|server| server.running);
        if let Some(running) = running {
            self.end(running);
        }
        unsync(state, key);
    }

    /// Ends `running` in the background ([`Manager::shutdown`] waits for it).
    fn end(&self, running: Arc<Running>) {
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
        doc.version += 1;
        let file = PathBuf::from(&id.0).join(&id.1);
        let item = json!({
            "uri": lsp::uri(&file.to_string_lossy()),
            "languageId": discover::language_id(&doc.language, &id.1),
            "version": doc.version,
            "text": text,
        });
        running.notify("textDocument/didOpen", json!({ "textDocument": item }));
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
        let open = (state.docs.iter()).any(|((w, _), d)| *w == key.0 && d.language == key.1);
        let now = self.now();
        if let Some(server) = state.servers.get_mut(&key).filter(|_| !open) {
            server.idle_since = Some(now);
        }
    }

    /// `code_edit`: the buffer's changes since `seq`'s last one. Refused past its limits, for a
    /// file not open, or an older `seq`; a change that does not fit closes the file at its
    /// server until it is opened again.
    pub fn edit(
        &self,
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
        let id = (worktree.to_owned(), path.to_owned());
        // Its `code_open` is on its way: applied once it is open.
        if let Some((_, held)) = state.opening.get_mut(&id) {
            held.push((seq, changes.to_vec()));
            return Ok(());
        }
        self.edit_in(&mut state, &id, (seq, changes), now)
    }

    /// Applies an edit of the open file `id` ([`Manager::edit`]) and sends it on.
    fn edit_in(
        &self,
        state: &mut State,
        id: &(String, String),
        (seq, changes): (u64, &[CodeChange]),
        now: Instant,
    ) -> Result<(), String> {
        let Some(doc) = state.docs.get_mut(id) else {
            return Err(format!("{} is not open", id.1));
        };
        if seq <= doc.seq {
            return Err(format!("edit {seq} came after {}", doc.seq));
        }
        doc.seq = seq;
        let language = doc.language.clone();
        let Some(text) = doc.text.as_mut() else {
            return Ok(());
        };
        let mut sent = Vec::with_capacity(changes.len());
        let mut failed = None;
        for change in changes {
            match text.apply(change) {
                Ok((start, end)) => sent.push(json!({
                    "range": {"start": start.json(), "end": end.json()},
                    "text": change.text,
                })),
                Err(why) => {
                    failed = Some(why);
                    break;
                }
            }
        }
        let key = (id.0.clone(), language);
        let uri = lsp::uri(&PathBuf::from(&id.0).join(&id.1).to_string_lossy());
        if let Some(why) = failed {
            doc.text = None;
            let synced = std::mem::replace(&mut doc.synced, false);
            if let Some((running, _)) = up(state, &key).filter(|_| synced) {
                running.notify(
                    "textDocument/didClose",
                    json!({"textDocument": {"uri": uri}}),
                );
            }
            return Err(why);
        }
        let synced = doc.synced;
        if let Some(server) = state.servers.get_mut(&key) {
            server.last_used = now;
        }
        let server = up(state, &key).filter(|_| synced);
        if let (Some((running, incremental)), Some(doc)) = (server, state.docs.get_mut(id)) {
            doc.version += 1;
            let changes = match (&doc.text, incremental) {
                (Some(text), false) => json!([{ "text": text.text() }]),
                _ => Value::Array(sent),
            };
            let params = json!({
                "textDocument": {"uri": uri, "version": doc.version},
                "contentChanges": changes,
            });
            running.notify("textDocument/didChange", params);
        }
        Ok(())
    }

    /// `code_close`: the editor no longer shows `path`.
    pub fn close(&self, worktree: &str, path: &str) {
        let mut state = self.state();
        state
            .opening
            .remove(&(worktree.to_owned(), path.to_owned()));
        self.forget_doc(&mut state, worktree, path);
    }

    /// `restart_code_server`: `key`'s server found and started again, its crashes forgotten.
    /// The status to answer with.
    pub fn restart(&self, worktree: &str, language: &str) -> Option<Control> {
        let key = (worktree.to_owned(), language.to_owned());
        let (project, allowed) = {
            let mut state = self.state();
            let open = (state.docs.iter())
                .find(|((w, _), d)| *w == key.0 && d.language == key.1)
                .map(|(_, d)| d.project.clone());
            let project = open.or_else(|| state.servers.get(&key).map(|s| s.project.clone()))?;
            self.remove(&mut state, &key);
            let allowed = gate(&state.settings, &project, language).is_none();
            (project, allowed)
        };
        if allowed {
            self.ensure(&key, &project);
        }
        let mut state = self.state();
        Some(self.status(&mut state, &key, &project))
    }

    /// The settings changed (a project allowed or not, a language turned off, the limits):
    /// servers no longer allowed stop, the open files' servers now allowed start, and every
    /// app hears of each change.
    pub fn settings_changed(&self, settings: &Settings, login: OsString) {
        let starts: Vec<(Key, String)> = {
            let mut state = self.state();
            self.take(&mut state, settings, login);
            let gone: Vec<Key> = (state.servers.iter())
                .filter(|(key, s)| gate(&state.settings, &s.project, &key.1).is_some())
                .map(|(key, _)| key.clone())
                .collect();
            for key in &gone {
                self.remove(&mut state, key);
            }
            let open: BTreeMap<Key, String> = (state.docs.iter())
                .map(|((w, _), d)| ((w.clone(), d.language.clone()), d.project.clone()))
                .collect();
            for (key, project) in &open {
                self.publish(&mut state, key, project);
            }
            (open.into_iter())
                .filter(|(key, project)| {
                    !state.servers.contains_key(key)
                        && gate(&state.settings, project, &key.1).is_none()
                })
                .collect()
        };
        for (key, project) in starts {
            self.ensure(&key, &project);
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
            state.sent.remove(&key);
        }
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

    /// Sends `method` about the open file `path` of `worktree` to its server, with `params` and
    /// the file as `textDocument`, and waits for the answer (30.2b–30.4c); `id`, when given,
    /// lets [`Manager::cancel`] end it.
    pub async fn request(
        &self,
        (worktree, path): (&str, &str),
        method: &str,
        mut params: Value,
        id: Option<QueryId>,
    ) -> Result<Value, QueryError> {
        let (running, lsp_id, answer) = {
            let now = self.now();
            let mut state = self.state();
            let doc = state.docs.get(&(worktree.to_owned(), path.to_owned()));
            let Some(doc) = doc else {
                return Err(QueryError::NoServer(CodeState::Unsupported));
            };
            let (key, project) = (
                (worktree.to_owned(), doc.language.clone()),
                doc.project.clone(),
            );
            let synced = doc.synced;
            let Some((running, _)) = up(&state, &key).filter(|_| synced) else {
                let (state_now, _, _) = self.current(&mut state, &key, &project);
                return Err(QueryError::NoServer(state_now));
            };
            if let Some(server) = state.servers.get_mut(&key) {
                server.last_used = now;
            }
            let uri = lsp::uri(&PathBuf::from(worktree).join(path).to_string_lossy());
            if let Value::Object(fields) = &mut params {
                fields.insert("textDocument".to_owned(), json!({ "uri": uri }));
            }
            let (lsp_id, answer) = running.send(method, params);
            if let Some(id) = id {
                state.queries.insert(id, (key.clone(), lsp_id));
            }
            (running, lsp_id, answer)
        };
        let answer = tokio::time::timeout(self.inner.config.query_time, answer).await;
        if let Some(id) = id {
            self.state().queries.remove(&id);
        }
        match answer {
            Ok(answer) => (answer.unwrap_or_else(|_| Err("the server stopped".to_owned())))
                .map_err(QueryError::Failed),
            Err(_) => {
                running.cancel(lsp_id);
                Err(QueryError::Failed("no answer in time".to_owned()))
            }
        }
    }

    /// `cancel_query`: the query `id` is no longer wanted; its server is told.
    pub fn cancel(&self, id: QueryId) {
        let mut state = self.state();
        let Some((key, lsp_id)) = state.queries.remove(&id) else {
            return;
        };
        if let Some((running, _)) = up(&state, &key) {
            running.cancel(lsp_id);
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
                let ids: Vec<(String, String)> = (state.docs.iter())
                    .filter(|((w, _), d)| *w == key.0 && d.language == key.1)
                    .map(|(id, _)| id.clone())
                    .collect();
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
                server.progress = text;
                let project = server.project.clone();
                self.publish(&mut state, &key, &project);
            }
            Event::Exited {
                key,
                generation,
                why,
            } => {
                let window = self.inner.config.crash_window;
                let after = self.inner.config.restart_after;
                let Some(server) = current(&mut state, &key, generation) else {
                    return;
                };
                let stopped = server.running.as_ref().is_none_or(|r| r.stopping());
                if stopped {
                    return;
                }
                server.running = None;
                server.progress = None;
                server.crashes.retain(|&at| now.duration_since(at) < window);
                server.crashes.push(now);
                let name = discover::name(&key.1);
                let why = why.unwrap_or_else(|| "it ended".to_owned());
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
                unsync(&mut state, &key);
                if crashes == 1 {
                    self.spawn(&mut state, &key, now);
                } else {
                    self.publish(&mut state, &key, &project);
                }
            }
        }
    }

    /// Looks at the restarts due, the idle servers and (every [`Config::memory_every`]) the
    /// servers' memory.
    pub fn tick(&self) {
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
        }
        let read = state.memory_read;
        if read.is_some_and(|at| now.duration_since(at) < self.inner.config.memory_every) {
            return;
        }
        state.memory_read = Some(now);
        let most = u64::from(state.settings.code.memory_mib) << 20;
        let over: Vec<(Key, u64)> = (state.servers.iter())
            .filter_map(|(key, s)| {
                let used = (self.inner.memory)(s.running.as_ref()?.pid);
                (used > most).then(|| (key.clone(), used))
            })
            .collect();
        for (key, used) in over {
            let message = format!(
                "{} server stopped: used {}",
                discover::name(&key.1),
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

    /// `key`'s status: its server's, else why none runs.
    fn current(&self, state: &mut State, key: &Key, project: &str) -> Status {
        if let Some(status) = gate(&state.settings, project, &key.1) {
            return status;
        }
        let name = discover::name(&key.1);
        let Some(server) = state.servers.get(key) else {
            let program = discover::program(&state.settings.code, &key.1);
            let message = format!("No {name} server: {program} not found on PATH");
            return (CodeState::Missing, Some(message), None);
        };
        match &server.phase {
            Phase::Starting => (
                CodeState::Starting,
                Some(format!("{name}: starting…")),
                None,
            ),
            Phase::Up { .. } => match &server.progress {
                Some(progress) => (
                    CodeState::Indexing,
                    Some(format!("{name}: indexing…")),
                    Some(progress.clone()),
                ),
                None => (CodeState::Ready, None, None),
            },
            Phase::Waiting(_, message) | Phase::Crashed(message) => {
                (CodeState::Crashed, Some(message.clone()), None)
            }
            Phase::Stopped { message, .. } => (CodeState::Stopped, Some(message.clone()), None),
        }
    }

    /// `key`'s `code_status`.
    fn status(&self, state: &mut State, key: &Key, project: &str) -> Control {
        let (code_state, message, progress) = self.current(state, key, project);
        Control::CodeStatus {
            worktree: key.0.clone(),
            project: project.to_owned(),
            path: None,
            language: Some(key.1.clone()),
            state: code_state,
            message,
            progress,
        }
    }

    /// Tells every app `key`'s status, unless it is the one they have.
    fn publish(&self, state: &mut State, key: &Key, project: &str) {
        let now = self.current(state, key, project);
        if state.sent.get(key) == Some(&now) {
            return;
        }
        state.sent.insert(key.clone(), now);
        let status = self.status(state, key, project);
        let _ = self.inner.out.send(status);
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

/// `key`'s open files are no longer open at its server.
fn unsync(state: &mut State, key: &Key) {
    for ((worktree, _), doc) in state.docs.iter_mut() {
        if *worktree == key.0 && doc.language == key.1 {
            doc.synced = false;
        }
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
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

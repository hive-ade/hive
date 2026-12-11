//! The plugins' processes (31.2f, `docs/spike/plugins.md` §4.2–§4.6): the service's side of
//! `hive-plugins`. A plugin's code runs in a process of its own, `hive-plugins host <id>
//! <plugin.wasm>` (separate arguments, at nice 10, in a process group of its own), started on
//! the first call that needs it, never at start, and stopped after [`IDLE`] without a call
//! (unless held, by a view in sight), when it is turned off, removed or updated, and with the
//! service. At most [`MOST_RUNNING`] run at once: one more stops the one idle longest.
//!
//! Everything the process says is untrusted: its frames and error output are capped at
//! [`CALL_RATE`] host calls and [`BYTE_RATE`] bytes a second, its memory at [`MEMORY_LIMIT`]
//! (watched every [`Config::tick`]), and a call it does not answer within its deadline and
//! [`GRACE`] ends it. Each of those, a trap, and a process that ends unasked is a crash; after
//! [`CRASHES`] in [`CRASH_WINDOW`] the plugin is turned off until the service starts again (or
//! [`Hosts::reset`]), with why. Its error output and its `log` calls are its log (the last
//! [`LOG_SIZE`] bytes), never the service's.
//!
//! Its other host calls (31.2g) are answered by [`super::calls`], judged by the grants of the
//! call running ([`Code::granted`], from the catalog the service read), never by what the
//! process says; the call carries its `network` grant for the process's own requests. Events
//! ([`Hosts::event`]) are coalesced: at most one waits per plugin and kind.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use hive_protocol::plugin::Permissions;
use hive_protocol::plugin::host::{
    Answer, FromPlugin, PluginCall, PluginContext, PluginEvent, RENDER_DEADLINE, ToPlugin, frame,
    message,
};
use hive_protocol::{FrameCodec, MAX_PAYLOAD};
use serde_json::Value as Json;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::codec::{FramedRead, FramedWrite};

use super::calls::{self, Current, Limits, Service};
use super::manifest::Setting;
use crate::ring::Ring;

/// How long a process may sit without a call before it is stopped.
pub const IDLE: Duration = Duration::from_secs(300);
/// The most plugin processes at once.
pub const MOST_RUNNING: usize = 8;
/// Crashes within [`CRASH_WINDOW`] that turn a plugin off.
pub const CRASHES: usize = 3;
pub const CRASH_WINDOW: Duration = Duration::from_secs(600);
/// The most host calls a process may make in a second.
pub const CALL_RATE: u64 = 100;
/// The most bytes a process may send in a second, frames and error output (16 MiB).
pub const BYTE_RATE: u64 = 16 << 20;
/// The most memory of a process (256 MiB).
pub const MEMORY_LIMIT: u64 = 256 << 20;
/// The most of a plugin's log kept (64 KiB).
pub const LOG_SIZE: usize = 64 << 10;
/// How much longer than a call's own deadline the process has to answer it: past that, the
/// process itself is stuck.
pub const GRACE: Duration = Duration::from_secs(1);
/// What a new process's first call has on top, to compile the plugin.
pub const START: Duration = Duration::from_secs(10);
/// What a call after a trap or a timeout has on top: the process starts a new instance first,
/// which may take a render's deadline.
pub const RESTART: Duration = RENDER_DEADLINE;
/// The most calls of one plugin waiting or running at once: past them, a call is refused.
pub const WAITING: usize = 16;
/// The most characters of a log line, or of what a process said, kept.
const LINE_CHARS: usize = 1024;
/// Where the program that lowers a process's priority is (nice 10, spike §4.2).
const NICE: &str = "/usr/bin/nice";

/// How the processes are run.
#[derive(Clone)]
pub struct Config {
    /// `hive-plugins`, run as `<program> <args…> host <id> <plugin.wasm>`.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// `nice`, when it is there.
    pub nice: Option<PathBuf>,
    pub idle: Duration,
    pub most: usize,
    pub grace: Duration,
    pub start: Duration,
    pub call_rate: u64,
    pub byte_rate: u64,
    pub memory_limit: u64,
    /// The memory of a process group, by its id.
    pub memory: fn(u32) -> u64,
    /// How often idle processes and memory are looked at.
    pub tick: Duration,
}

impl Config {
    /// `program` with the spike's limits.
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            args: Vec::new(),
            nice: cfg!(unix).then(|| PathBuf::from(NICE)),
            idle: IDLE,
            most: MOST_RUNNING,
            grace: GRACE,
            start: START,
            call_rate: CALL_RATE,
            byte_rate: BYTE_RATE,
            memory_limit: MEMORY_LIMIT,
            memory: system_memory,
            tick: Duration::from_secs(1),
        }
    }
}

/// Whether `program` is a file this service may run (on Unix, one with an execute bit).
fn runnable(program: &std::path::Path) -> bool {
    let meta = std::fs::metadata(program);
    #[cfg(unix)]
    let ok = {
        use std::os::unix::fs::PermissionsExt;
        meta.is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    #[cfg(windows)]
    let ok = meta.is_ok_and(|meta| meta.is_file());
    ok
}

/// The memory of the process group `pgid` on this machine.
pub(crate) fn system_memory(pgid: u32) -> u64 {
    let pgrp = i32::try_from(pgid).unwrap_or_default();
    crate::procs::group_memory(crate::procs::Source::System, pgrp)
}

/// `hive-plugins` beside the service's own program, where the app bundle and a build put it.
pub fn program() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.with_file_name(format!("hive-plugins{}", std::env::consts::EXE_SUFFIX)))
}

/// A plugin's code: its id, its name for people, its `plugin.wasm`, what the user granted it
/// (within what it asks) and the settings its manifest declares (31.2g).
#[derive(Debug, Clone, PartialEq)]
pub struct Code {
    pub id: String,
    pub name: String,
    pub wasm: PathBuf,
    pub granted: Permissions,
    pub settings: Vec<Setting>,
}

/// Why a call has no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The plugin said why (its own `err`).
    Said(String),
    /// It did not answer in time.
    NoAnswer(String),
    /// It crashed (a trap, or its process ended or was ended).
    Crashed(String),
    /// It is turned off, with why.
    Off(String),
    /// Its process could not be started (`hive-plugins` missing), or [`MOST_RUNNING`] are busy.
    Unavailable(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Failure::Said(text)
        | Failure::NoAnswer(text)
        | Failure::Crashed(text)
        | Failure::Off(text)
        | Failure::Unavailable(text)) = self;
        f.write_str(text)
    }
}

/// A plugin turned off after its crashes: its id and why, for the apps (a notice, and
/// `stopped` in its `plugins` entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnedOff {
    pub id: String,
    pub why: String,
}

/// Every plugin's process. Cheap to clone.
#[derive(Clone)]
pub struct Hosts {
    inner: Arc<Inner>,
}

struct Inner {
    config: Config,
    state: Mutex<State>,
    off: mpsc::UnboundedSender<TurnedOff>,
    /// What the host calls reach, once the service serves ([`Hosts::serve`]).
    service: OnceLock<Arc<dyn Service>>,
    /// The events waiting, by plugin and kind.
    events: Mutex<HashMap<(String, &'static str), Waiting>>,
}

/// A plugin's event of one kind: the latest one not delivered yet, and whether one is being.
#[derive(Default)]
struct Waiting {
    next: Option<(PluginEvent, PluginContext)>,
    running: bool,
}

#[derive(Default)]
struct State {
    slots: HashMap<String, Slot>,
    /// The number of the last process started.
    generation: u64,
    /// How many times the plugins changed ([`Hosts::retain`]).
    changes: u64,
}

/// One plugin's process, crashes and log.
struct Slot {
    process: Option<Arc<Process>>,
    crashes: VecDeque<Instant>,
    off: Option<String>,
    held: bool,
    log: Arc<Mutex<Ring>>,
    /// Its rates, across its processes.
    limits: Arc<Mutex<Limits>>,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            process: None,
            crashes: VecDeque::new(),
            off: None,
            held: false,
            log: Arc::new(Mutex::new(Ring::new(LOG_SIZE))),
            limits: Arc::default(),
        }
    }
}

/// A running process.
struct Process {
    generation: u64,
    pid: u32,
    out: mpsc::UnboundedSender<ToPlugin>,
    /// The calls waiting for their answer; `None` once it ended.
    pending: Mutex<Option<HashMap<u64, oneshot::Sender<Answer>>>>,
    next: AtomicU64,
    /// One call at a time: the process serves them in turn.
    turn: tokio::sync::Mutex<()>,
    busy: AtomicUsize,
    /// When it was last called, or started.
    last: Mutex<Instant>,
    /// Whether it answered a call yet (the first one also compiles the plugin).
    answered: AtomicBool,
    /// Whether its last answer left it to start a new instance (a trap, a timeout).
    restart: AtomicBool,
    /// Why it is being ended: a crash's reason, or `None` when asked (idle, turned off).
    why: Mutex<Option<String>>,
    /// Set when the service ends it on purpose (not a crash).
    asked: AtomicBool,
    /// The last line of its error output (`hive-plugins` says there why it stopped).
    said: Mutex<String>,
    kill: Mutex<Option<oneshot::Sender<()>>>,
    /// The call it runs, which its host calls are judged by.
    current: Mutex<Option<Current>>,
    limits: Arc<Mutex<Limits>>,
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `text` on one line without control or invisible characters, at most [`LINE_CHARS`]
/// characters.
fn clipped(text: &str) -> String {
    let shown = |c: char| if crate::adapter::invisible(c) { ' ' } else { c };
    let text: String = (text.chars().map(shown)).take(LINE_CHARS).collect();
    text
}

impl Process {
    /// Ends it, `why` the crash it is (`None`: asked, not a crash).
    fn end(&self, why: Option<String>) {
        match why {
            Some(why) => {
                lock(&self.why).get_or_insert(why);
            }
            None => self.asked.store(true, Ordering::SeqCst),
        }
        // Taken once: a second end has nothing more to do.
        let kill = lock(&self.kill).take();
        let _ = kill.map(|kill| kill.send(()));
    }

    /// Whether it is being ended: no call is given to it any more.
    fn ending(&self) -> bool {
        lock(&self.kill).is_none()
    }
}

/// What a process sent within the current second: the first begins with the first thing it
/// sends, not at its start (compiling the plugin may take most of a second, spike §4.6's rate
/// is about what the plugin sends).
#[derive(Default)]
struct Rate {
    since: Option<Instant>,
    calls: u64,
    bytes: u64,
}

impl Rate {
    fn new() -> Self {
        Self::default()
    }

    /// Counts `calls` and `bytes` more, sent at `now`; why that is past `config`'s rates, if
    /// it is.
    fn add(&mut self, (calls, bytes): (u64, u64), config: &Config, now: Instant) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        if now.duration_since(since) >= Duration::from_secs(1) {
            *self = Rate {
                since: Some(now),
                ..Rate::default()
            };
        }
        self.calls += calls;
        self.bytes += bytes;
        if self.calls > config.call_rate {
            return Some(format!(
                "it made more than {} host calls in a second",
                config.call_rate
            ));
        }
        (self.bytes > config.byte_rate)
            .then(|| format!("it sent more than {} bytes in a second", config.byte_rate))
    }
}

impl Hosts {
    /// No process yet; a plugin turned off is told on the receiver.
    pub fn new(config: Config) -> (Self, mpsc::UnboundedReceiver<TurnedOff>) {
        let (off, turned_off) = mpsc::unbounded_channel();
        let inner = Inner {
            config,
            state: Mutex::default(),
            off,
            service: OnceLock::new(),
            events: Mutex::default(),
        };
        let hosts = Self {
            inner: Arc::new(inner),
        };
        (hosts, turned_off)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.inner.state)
    }

    /// The host calls reach `service` from now on (once: the service's own).
    pub fn serve(&self, service: Arc<dyn Service>) {
        let _ = self.inner.service.set(service);
    }

    /// Where the plugins' secrets are kept, once the service serves (a removed plugin's go
    /// with it).
    pub fn secrets(&self) -> Option<Arc<dyn super::secrets::Secrets>> {
        self.inner.service.get()?.secrets()
    }

    /// Calls `code` with `call`, starting its process when none runs.
    pub async fn call(&self, code: &Code, call: PluginCall) -> Result<Json, Failure> {
        self.call_at(code, call, None).await
    }

    /// [`Hosts::call`], but only while the plugins have not changed since `seen`, when given:
    /// `code` was read then, and may be gone (turned off, removed, a grant revoked).
    pub async fn call_at(
        &self,
        code: &Code,
        call: PluginCall,
        seen: Option<u64>,
    ) -> Result<Json, Failure> {
        let name = &code.name;
        // Too large for a frame: never sent, and no fault of the plugin's. Measured with the
        // largest id it may have.
        let size = frame(&ToPlugin::Call {
            id: u64::MAX,
            call: call.clone(),
            network: code.granted.network.clone(),
        })
        .payload
        .len();
        if size > MAX_PAYLOAD {
            let why =
                format!("{name} cannot be called: the call is larger than {MAX_PAYLOAD} bytes");
            return Err(Failure::Unavailable(why));
        }
        let process = self.process(code, seen)?;
        let answer = self.ask(&process, code, call).await;
        *lock(&process.last) = Instant::now();
        process.busy.fetch_sub(1, Ordering::SeqCst);
        match answer {
            Ok(Answer::Value(value)) => Ok(value),
            Ok(Answer::Error(why)) => Err(Failure::Said(format!("{name}: {}", clipped(&why)))),
            Ok(Answer::Timeout(within)) => Err(Failure::NoAnswer(format!(
                "{name} did not answer within {}",
                clipped(&within)
            ))),
            Ok(Answer::Trap(why)) => {
                let why = clipped(&why);
                self.crashed(&code.id, &why);
                Err(Failure::Crashed(format!("{name} crashed: {why}")))
            }
            // Its end is counted where it is seen ending.
            Err(why) => Err(Failure::Crashed(format!("{name} crashed: {why}"))),
        }
    }

    /// `call` sent to `process` in its turn; its answer, or why the process ended first (or was
    /// ended for not answering in time).
    async fn ask(
        &self,
        process: &Arc<Process>,
        code: &Code,
        call: PluginCall,
    ) -> Result<Answer, String> {
        let _turn = process.turn.lock().await;
        let id = process.next.fetch_add(1, Ordering::SeqCst);
        let mut within = call.deadline();
        if !process.answered.load(Ordering::SeqCst) {
            within += self.inner.config.start;
        }
        if process.restart.load(Ordering::SeqCst) {
            within += RESTART;
        }
        let deadline = within + self.inner.config.grace;
        let (tx, rx) = oneshot::channel();
        // Ended since it was found: the call is dropped at once, and its end says why.
        lock(&process.pending)
            .as_mut()
            .map(|pending| pending.insert(id, tx));
        *lock(&process.current) = Some(Current {
            id: code.id.clone(),
            name: code.name.clone(),
            granted: code.granted.clone(),
            settings: code.settings.clone(),
            context: call.context().clone(),
            until: Instant::now() + within,
            deadline: call.deadline(),
        });
        let network = code.granted.network.clone();
        let _ = process.out.send(ToPlugin::Call { id, call, network });
        let answered = tokio::time::timeout(deadline, rx).await;
        *lock(&process.current) = None;
        match answered {
            Ok(Ok(answer)) => {
                process.answered.store(true, Ordering::SeqCst);
                let restarts = matches!(answer, Answer::Trap(_) | Answer::Timeout(_));
                process.restart.store(restarts, Ordering::SeqCst);
                Ok(answer)
            }
            // Its end dropped the call, once it said why.
            Ok(Err(_)) => Err(lock(&process.why).clone().unwrap_or_default()),
            Err(_) => {
                lock(&process.pending)
                    .as_mut()
                    .map(|pending| pending.remove(&id));
                let why = format!("it did not answer within {deadline:?}");
                process.end(Some(why.clone()));
                Err(why)
            }
        }
    }

    /// `code`'s running process, or a new one, counted busy with one more call (under the
    /// lock, so no idle look stops it meanwhile); an error when it is turned off, has
    /// [`WAITING`] calls already, cannot run, or the plugins changed since `seen`.
    fn process(&self, code: &Code, seen: Option<u64>) -> Result<Arc<Process>, Failure> {
        let name = &code.name;
        let mut state = self.state();
        if seen.is_some_and(|seen| seen != state.changes) {
            let why = format!("{name} changed since it was looked up");
            return Err(Failure::Unavailable(why));
        }
        let slot = state.slots.entry(code.id.clone()).or_default();
        if let Some(why) = &slot.off {
            return Err(Failure::Off(format!("{name} is turned off: {why}")));
        }
        // One being ended (idle, over its memory) is gone: a new one starts.
        if slot
            .process
            .as_ref()
            .is_some_and(|process| process.ending())
        {
            slot.process = None;
        }
        if let Some(process) = &slot.process {
            if process.busy.load(Ordering::SeqCst) >= WAITING {
                let why = format!("{name} is busy: {WAITING} calls wait for it");
                return Err(Failure::Unavailable(why));
            }
            process.busy.fetch_add(1, Ordering::SeqCst);
            return Ok(process.clone());
        }
        // Not there (not installed beside `hive`): no process, and no crash of the plugin's.
        let program = &self.inner.config.program;
        if !runnable(program) {
            let why = format!(
                "{name} cannot start: hive-plugins is not installed at {}",
                program.display()
            );
            return Err(Failure::Unavailable(why));
        }
        let running: Vec<(String, Arc<Process>, bool)> = (state.slots.iter())
            .filter_map(|(id, slot)| Some((id.clone(), slot.process.clone()?, slot.held)))
            .collect();
        if running.len() >= self.inner.config.most {
            let idle = (running.iter())
                .filter(|(_, process, held)| !held && process.busy.load(Ordering::SeqCst) == 0)
                .min_by_key(|(_, process, _)| *lock(&process.last));
            let Some((id, oldest, _)) = idle else {
                let most = self.inner.config.most;
                return Err(Failure::Unavailable(format!(
                    "{} cannot start: {most} plugins are running, each busy or showing a view",
                    code.name
                )));
            };
            oldest.end(None);
            state.slots.entry(id.clone()).or_default().process = None;
        }
        state.generation += 1;
        let generation = state.generation;
        let slot = state.slots.entry(code.id.clone()).or_default();
        let kept = (slot.log.clone(), slot.limits.clone());
        let process = self.spawn(code, generation, kept).map_err(|e| {
            Failure::Unavailable(format!("{} cannot start: hive-plugins: {e}", code.name))
        })?;
        process.busy.fetch_add(1, Ordering::SeqCst);
        state.slots.entry(code.id.clone()).or_default().process = Some(process.clone());
        Ok(process)
    }

    /// Starts `code`'s process as `generation`, its error output and log calls kept in `log`,
    /// its rates in `limits`.
    fn spawn(
        &self,
        code: &Code,
        generation: u64,
        (log, limits): (Arc<Mutex<Ring>>, Arc<Mutex<Limits>>),
    ) -> std::io::Result<Arc<Process>> {
        let config = &self.inner.config;
        let mut command = match config.nice.as_ref().filter(|nice| nice.is_file()) {
            Some(nice) => {
                let mut command = Command::new(nice);
                command.args(["-n", "10", "--"]).arg(&config.program);
                command
            }
            None => Command::new(&config.program),
        };
        command
            .args(&config.args)
            .arg("host")
            .arg(&code.id)
            .arg(&code.wasm)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            // Nothing of the service's environment: the plugin's code sees none anyway. Nor its
            // folder: it needs none (and a coverage build's process writes its data there).
            .env_clear()
            .current_dir(std::env::temp_dir());
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command.spawn()?;
        let pid = child.id().unwrap_or_default();
        let (stdin, stdout, stderr) = piped(&mut child)?;
        let (out, to_write) = mpsc::unbounded_channel();
        let (kill, killed) = oneshot::channel();
        let process = Arc::new(Process {
            generation,
            pid,
            out,
            pending: Mutex::new(Some(HashMap::new())),
            next: AtomicU64::new(1),
            turn: tokio::sync::Mutex::new(()),
            busy: AtomicUsize::new(0),
            last: Mutex::new(Instant::now()),
            answered: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            why: Mutex::default(),
            asked: AtomicBool::new(false),
            said: Mutex::default(),
            kill: Mutex::new(Some(kill)),
            current: Mutex::default(),
            limits,
        });
        let rate = Arc::new(Mutex::new(Rate::new()));
        tokio::spawn(write(Box::new(stdin), to_write, process.clone()));
        let errors = tokio::spawn(keep_log(
            stderr,
            log.clone(),
            (process.clone(), rate.clone()),
            config.clone(),
        ));
        let service = self.inner.service.get().cloned();
        let reader = tokio::spawn(read(
            stdout,
            (log, service),
            (process.clone(), rate),
            config.clone(),
        ));
        let hosts = self.clone();
        let (id, watched) = (code.id.clone(), process.clone());
        tokio::spawn(async move {
            let status = wait(child, killed).await;
            // What it said before it ended is still read.
            let _ = tokio::join!(reader, errors);
            let asked = watched.asked.load(Ordering::SeqCst);
            // An end it was not asked for says what it said last, if anything.
            let said = lock(&watched.said).clone();
            let status = match said.is_empty() {
                true => status,
                false => format!("{status}: {said}"),
            };
            let why = lock(&watched.why).clone().unwrap_or(status);
            *lock(&watched.why) = Some(why.clone());
            // Its end taken first (its slot emptied, its crash counted), so a call answered by it
            // that calls again starts a new process instead of reading this one's end at once.
            hosts.ended(&id, &watched, (!asked).then_some(why));
            // Every call still waiting ends, and reads why; none waits on it from now on.
            *lock(&watched.pending) = None;
        });
        Ok(process)
    }

    /// `process` of `id` ended, a crash with `why` unless asked.
    fn ended(&self, id: &str, process: &Process, why: Option<String>) {
        {
            let mut state = self.state();
            let slot = state.slots.get_mut(id);
            let generation = |p: &Arc<Process>| p.generation == process.generation;
            if let Some(slot) = slot.filter(|slot| slot.process.as_ref().is_some_and(generation)) {
                slot.process = None;
            }
        }
        if let Some(why) = why {
            self.crashed(id, &why);
        }
    }

    /// A crash of `id`, for `why`: counted, and past [`CRASHES`] in [`CRASH_WINDOW`] the plugin
    /// is turned off (its process ended) and the apps told.
    fn crashed(&self, id: &str, why: &str) {
        self.crashed_at(id, why, Instant::now());
    }

    /// [`Hosts::crashed`] at `now`.
    fn crashed_at(&self, id: &str, why: &str, now: Instant) {
        let mut state = self.state();
        let slot = state.slots.entry(id.to_owned()).or_default();
        slot.crashes.push_back(now);
        while (slot.crashes.front()).is_some_and(|at| now.duration_since(*at) > CRASH_WINDOW) {
            slot.crashes.pop_front();
        }
        if slot.crashes.len() < CRASHES || slot.off.is_some() {
            return;
        }
        let off = format!("it crashed {CRASHES} times in 10 minutes, last: {why}");
        slot.off = Some(off.clone());
        if let Some(process) = slot.process.take() {
            process.end(None);
        }
        let _ = self.inner.off.send(TurnedOff {
            id: id.to_owned(),
            why: off,
        });
    }

    /// Calls plugin `id` for `event` (spike §5.6) in the background, starting its process if
    /// need be. Coalesced: while one of its kind is delivered, only the latest one after it
    /// waits. Its code is looked up when it is delivered ([`Service::code`]): one turned off,
    /// removed or no longer granted what the event needs by then gets nothing.
    pub fn event(&self, id: &str, event: PluginEvent, context: PluginContext) {
        let key = (id.to_owned(), kind(&event));
        let mut events = lock(&self.inner.events);
        let waiting = events.entry(key.clone()).or_default();
        waiting.next = Some((event, context));
        if waiting.running {
            return;
        }
        waiting.running = true;
        let hosts = self.clone();
        tokio::spawn(async move { hosts.deliver(key).await });
    }

    /// Delivers the events waiting under `key`, one after the other, until none is left.
    async fn deliver(&self, key: (String, &'static str)) {
        loop {
            let next = {
                let mut events = lock(&self.inner.events);
                let next = (events.get_mut(&key)).and_then(|waiting| waiting.next.take());
                if next.is_none() {
                    events.remove(&key);
                }
                next
            };
            let Some((event, context)) = next else {
                return;
            };
            // Before the service serves, no plugin is in use.
            let Some(service) = self.inner.service.get().cloned() else {
                continue;
            };
            let Some((code, seen)) = service.code(&key.0, &event).await else {
                continue;
            };
            // How it went is the plugin's: its crashes are counted where they are seen. A
            // change of the plugins since its code was read drops it.
            let call = PluginCall::OnEvent { event, context };
            let _ = self.call_at(&code, call, Some(seen)).await;
        }
    }

    /// Why each plugin turned off is off, by id.
    pub fn turned_off(&self) -> std::collections::BTreeMap<String, String> {
        let state = self.state();
        (state.slots.iter())
            .filter_map(|(id, slot)| Some((id.clone(), slot.off.clone()?)))
            .collect()
    }

    /// `id` may run again (the user turned it on again, 31.2i): its crashes are forgotten.
    pub fn reset(&self, id: &str) {
        if let Some(slot) = self.state().slots.get_mut(id) {
            slot.off = None;
            slot.crashes.clear();
        }
    }

    /// Whether `id`'s process is kept running while idle (a view or status item in sight, 31.2h).
    pub fn hold(&self, id: &str, held: bool) {
        let mut state = self.state();
        match held {
            true => state.slots.entry(id.to_owned()).or_default().held = true,
            // Letting go of one never held makes no slot for it.
            false => {
                if let Some(slot) = state.slots.get_mut(id) {
                    slot.held = false;
                }
            }
        }
    }

    /// Whether `id`'s process is held ([`Hosts::hold`]).
    #[cfg(all(test, unix))]
    pub(crate) fn held(&self, id: &str) -> bool {
        let state = self.state();
        (state.slots.get(id)).is_some_and(|slot| slot.held)
    }

    /// Whether `id` has a process running.
    pub fn running(&self, id: &str) -> bool {
        let state = self.state();
        (state.slots.get(id)).is_some_and(|slot| slot.process.is_some())
    }

    /// The last of `id`'s log (its error output and `log` calls).
    pub fn log(&self, id: &str) -> Vec<u8> {
        let state = self.state();
        let Some(slot) = state.slots.get(id) else {
            return Vec::new();
        };
        let log = lock(&slot.log);
        log.read(log.start(), LOG_SIZE).unwrap_or_default()
    }

    /// How many times the plugins changed: read with the catalog, a later change means what
    /// was read may be gone.
    pub fn changes(&self) -> u64 {
        self.state().changes
    }

    /// Ends the processes of the plugins `keep` does not keep (turned off, removed, or a new
    /// version: each starts again on its next call). When the plugins `changed`, a call of code
    /// read before is no longer made ([`Hosts::changes`]); one only turned off for its crashes
    /// changes nothing: its calls are refused anyway.
    pub fn retain(&self, mut keep: impl FnMut(&str) -> bool, changed: bool) {
        let mut state = self.state();
        state.changes += u64::from(changed);
        for (id, slot) in state.slots.iter_mut() {
            if !keep(id)
                && let Some(process) = slot.process.take()
            {
                process.end(None);
            }
        }
    }

    /// Ends every process (the service is ending).
    pub fn shutdown(&self) {
        self.retain(|_| false, true);
    }

    /// Stops the processes idle for longer than [`Config::idle`] and those past
    /// [`Config::memory_limit`], every [`Config::tick`]; runs until it is dropped.
    pub async fn watch(self) {
        let mut every = tokio::time::interval(self.inner.config.tick);
        loop {
            every.tick().await;
            // Off the runtime: a scan of `/proc` on Linux.
            let hosts = self.clone();
            let _ = tokio::task::spawn_blocking(move || hosts.look()).await;
        }
    }

    /// One look at every process: idle, or over its memory. An idle one is taken from its
    /// slot under the lock, so no call is given to it meanwhile.
    fn look(&self) {
        let config = &self.inner.config;
        let mut running = Vec::new();
        for slot in self.state().slots.values_mut() {
            let Some(process) = slot.process.clone() else {
                continue;
            };
            let idle = lock(&process.last).elapsed() >= config.idle;
            if idle && !slot.held && process.busy.load(Ordering::SeqCst) == 0 {
                slot.process = None;
                process.end(None);
                continue;
            }
            running.push(process);
        }
        for process in running {
            let used = (config.memory)(process.pid);
            if used > config.memory_limit {
                let most = config.memory_limit >> 20;
                process.end(Some(format!("it used more than {most} MiB of memory")));
            }
        }
    }
}

/// The kind of `event`, which events are coalesced by.
fn kind(event: &PluginEvent) -> &'static str {
    match event {
        PluginEvent::WorktreeShown => "worktree-shown",
        PluginEvent::FileSaved { .. } => "file-saved",
        PluginEvent::AgentState { .. } => "agent-state",
        PluginEvent::Timer => "timer",
    }
}

/// Waits for `child` to end, ending it when `kill` says so; why, when it was not a plain exit.
async fn wait(mut child: Child, kill: oneshot::Receiver<()>) -> String {
    let pid = child.id().unwrap_or_default();
    let status = tokio::select! {
        status = child.wait() => status,
        _ = kill => {
            // Its group too (what its children left holds its output open), while it is not
            // reaped yet: its id is still its own.
            #[cfg(unix)]
            end_group(pid);
            #[cfg(windows)]
            let _ = pid;
            let _ = child.start_kill();
            child.wait().await
        }
    };
    // A wait that fails (never, for a child of ours) says nothing more.
    let status = status.map(|status| status.to_string()).unwrap_or_default();
    format!("it ended ({status})")
}

/// Kills every process of the group `pgid` (the process's own, made at its start); never the
/// service's group, nor `kill(-1)`.
#[cfg(unix)]
pub(crate) fn end_group(pgid: u32) {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    // Past `i32` it is no group: 0 is never signalled.
    let group = i32::try_from(pgid).unwrap_or(0);
    let _ = may_signal(group).then(|| killpg(Pid::from_raw(group), Signal::SIGKILL));
}

/// Whether the group `group` may be signalled: not 0 (the service's own), not 1 (`kill(-1)`:
/// every process), not the service's group.
#[cfg(unix)]
fn may_signal(group: i32) -> bool {
    group > 1 && nix::unistd::Pid::from_raw(group) != nix::unistd::getpgrp()
}

/// Writes each message to `process`'s input (each one fits a frame: a call is measured before it
/// is sent, an answer by [`fitted`]); an input that breaks ends it, saying so.
async fn write(
    stdin: Box<dyn tokio::io::AsyncWrite + Send + Unpin>,
    mut messages: mpsc::UnboundedReceiver<ToPlugin>,
    process: Arc<Process>,
) {
    let mut out = FramedWrite::new(stdin, FrameCodec);
    // Until it is gone, or its input is.
    while let Some(message) = messages.recv().await {
        if let Err(e) = out.send(frame(&message)).await {
            process.end(Some(format!("its input broke: {e}")));
            return;
        }
    }
}

/// The answer `answer` to the host call `id`, as sent: one too large for a frame says so
/// instead (a program's output, a file's text or a folder's names grow when escaped).
pub(crate) fn fitted(id: u64, answer: Answer) -> ToPlugin {
    let message = ToPlugin::Result { id, answer };
    match frame(&message).payload.len() <= MAX_PAYLOAD {
        true => message,
        false => {
            let why = format!("its answer is larger than {MAX_PAYLOAD} bytes");
            let answer = Answer::Error(why);
            ToPlugin::Result { id, answer }
        }
    }
}

/// The pipes of `child`, started with all three piped; a child without them (never) is
/// killed, so none is left running unseen.
fn piped(
    child: &mut Child,
) -> std::io::Result<(
    tokio::process::ChildStdin,
    tokio::process::ChildStdout,
    tokio::process::ChildStderr,
)> {
    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
        let _ = child.start_kill();
        return Err(std::io::ErrorKind::BrokenPipe.into());
    };
    Ok((stdin, stdout, stderr))
}

/// Keeps the process's error output in `log`, counted against the rates.
async fn keep_log(
    mut stderr: tokio::process::ChildStderr,
    log: Arc<Mutex<Ring>>,
    (process, rate): (Arc<Process>, Arc<Mutex<Rate>>),
    config: Config,
) {
    let mut buf = vec![0; 8192];
    while let Ok(n) = stderr.read(&mut buf).await {
        if n == 0 {
            break;
        }
        lock(&log).push(&buf[..n]);
        let text = String::from_utf8_lossy(&buf[..n]);
        if let Some(line) = text.lines().rfind(|line| !line.trim().is_empty()) {
            *lock(&process.said) = clipped(line.trim());
        }
        if let Some(why) = lock(&rate).add((0, n as u64), &config, Instant::now()) {
            process.end(Some(why));
            break;
        }
    }
}

/// Reads the process's frames: answers to calls go to their caller; host calls are answered
/// in turn (`log` into `log`, the others by [`calls::answer`] with `service`). Frames past the
/// rates, or that are not the protocol's, end the process.
async fn read(
    stdout: tokio::process::ChildStdout,
    (log, service): (Arc<Mutex<Ring>>, Option<Arc<dyn Service>>),
    (process, rate): (Arc<Process>, Arc<Mutex<Rate>>),
    config: Config,
) {
    let mut frames = FramedRead::new(stdout, FrameCodec);
    while let Some(read) = frames.next().await {
        let message = read.and_then(|frame| {
            let size = frame.payload.len() as u64 + 9;
            let calls = message::<FromPlugin>(&frame)?;
            Ok((calls, size))
        });
        let (message, size) = match message {
            Ok(read) => read,
            Err(e) => {
                process.end(Some(format!("it broke the frames: {e}")));
                return;
            }
        };
        let calls = u64::from(matches!(message, FromPlugin::Host { .. }));
        if let Some(why) = lock(&rate).add((calls, size), &config, Instant::now()) {
            process.end(Some(why));
            return;
        }
        match message {
            FromPlugin::Result { id, answer } => {
                let waiting = lock(&process.pending).as_mut().and_then(|p| p.remove(&id));
                if let Some(waiting) = waiting {
                    let _ = waiting.send(answer);
                }
            }
            FromPlugin::Host { id, call, args } => {
                let answer = match call.as_str() {
                    "log" => log_line(&args, &log),
                    _ => {
                        let current = lock(&process.current).as_mut().map(|current| {
                            current.asked(Instant::now());
                            current.clone()
                        });
                        let asked = (call.as_str(), &args);
                        calls::answer(service.clone(), current, &process.limits, asked).await
                    }
                };
                let _ = process.out.send(fitted(id, answer));
            }
        }
    }
}

/// `log {level, message}`: a line of the plugin's log.
fn log_line(args: &Json, log: &Mutex<Ring>) -> Answer {
    let level = args["level"].as_str().unwrap_or("info");
    let text = args["message"].as_str().unwrap_or_default();
    let line = format!("[{}] {}\n", clipped(level), clipped(text));
    lock(log).push(line.as_bytes());
    Answer::Value(Json::Null)
}

#[cfg(test)]
mod tests;

//! One running language server (30.2a, spike §6.3): its process, in a process group of its own
//! at a lower priority, and the tasks that write its requests, read its answers and keep the
//! last of its error output. Everything it says is untrusted ([`super::lsp::Codec`]'s limits);
//! its error output is never logged.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::codec::{FramedRead, FramedWrite};

use super::Stored;
use super::lsp::Codec;
use super::sandbox::Confined;
use super::watched::Watches;
use crate::ring::Ring;

/// Where the program that lowers a server's priority is (nice 10, spike §6.3).
const NICE: &str = "/usr/bin/nice";
/// The most characters of a server's error message kept.
const ERROR_TEXT: usize = 300;
/// The most characters of a progress line.
const PROGRESS_TEXT: usize = 120;
/// The most progress tokens followed at once, and the most characters of one kept.
const TOKENS: usize = 64;
const TOKEN_TEXT: usize = 64;
/// The most items a `workspace/configuration` request is answered for.
const CONFIG_ITEMS: usize = 100;
/// The most bytes waiting to be written to a server: one that reads slower is broken.
const QUEUE: usize = 32 << 20;
/// The server's notifications handed on ([`Event::Notified`]).
const NOTIFIED: &[&str] = &["textDocument/publishDiagnostics"];

/// How to start a server.
#[derive(Debug, Clone)]
pub struct Spec {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The worktree, its working folder and root.
    pub root: PathBuf,
    /// The login `PATH` it is given.
    pub path: OsString,
    /// The limits it starts in, which name the program again and leave out `path` (38.21b2).
    pub confined: Option<Arc<Confined>>,
    /// Whether it may register files, and is told of their changes on disk (38.21b2).
    pub told: bool,
    /// Hive's own copy it is, whose folder stays until its process ended.
    pub stored: Option<Arc<Stored>>,
}

/// What a server's tasks tell the manager, with the generation of the server they belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `initialize` was answered; whether it takes incremental changes.
    Up {
        key: super::Key,
        generation: u64,
        incremental: bool,
    },
    /// The server's progress (`$/progress`), `None` once every one ended.
    Progress {
        key: super::Key,
        generation: u64,
        text: Option<String>,
    },
    /// A notification of the server's (one of [`NOTIFIED`]: diagnostics pushed, 30.4b).
    Notified {
        key: super::Key,
        generation: u64,
        method: String,
        params: Value,
    },
    /// It registered the files it wants to be told of, or no longer wants some: every one it has
    /// (38.21b2).
    Watches {
        key: super::Key,
        generation: u64,
        watches: Arc<Watches>,
    },
    /// The process ended (or was ended): why, when it broke the protocol or did not start.
    Exited {
        key: super::Key,
        generation: u64,
        why: Option<String>,
    },
}

/// A request's answer: its result, or the server's error message.
pub type Answer = Result<Value, String>;

/// A running server.
pub struct Running {
    /// Its process's id, which is also its process group's.
    pub pid: u32,
    out: Outbox,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>,
    next: AtomicU64,
    exited: watch::Receiver<bool>,
    /// What it answered `initialize` it can do (30.2b–30.4c ask before they use a feature).
    capabilities: Mutex<Value>,
    /// What it is told in `initialize` alone ([`options`], [`Running::tell`]).
    options: Mutex<Option<Value>>,
    /// Whether it runs in the sandbox.
    confined: bool,
    /// Whether it may register files ([`Spec::told`]).
    told: bool,
}

/// What is written to a server: each message's text, `None` to close its input; at most
/// [`QUEUE`] bytes waiting, past which it is ended as broken, with why.
#[derive(Clone)]
struct Outbox {
    tx: mpsc::UnboundedSender<Option<String>>,
    queued: Arc<AtomicUsize>,
    pid: u32,
    why: Arc<Mutex<Option<String>>>,
}

impl Outbox {
    /// Queues `message`; false when it cannot go (the server ended, or is ended now for
    /// reading too slowly).
    fn post(&self, message: &Value) -> bool {
        let text = message.to_string();
        let queued = self.queued.fetch_add(text.len(), Ordering::SeqCst) + text.len();
        if queued > QUEUE {
            *lock(&self.why) = Some("it read too slowly (32 MiB waited for it)".to_owned());
            kill(self.pid);
            return false;
        }
        self.tx.send(Some(text)).is_ok()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `text` cut at `most` characters, without control characters.
pub fn clipped(text: &str, most: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(most)
        .collect()
}

/// The command starting `spec`: through `nice` (at `nice`, when it is there), in a process
/// group of its own, with the login `PATH`, its error output piped (never inherited by the
/// service's log). One that is confined starts through the program that limits it, with the
/// environment of its limits alone ([`Confined::env`]).
pub(super) fn command(spec: &Spec, nice: Option<&std::path::Path>) -> Command {
    let confined = spec.confined.as_deref();
    let program = confined.map_or(&*spec.program, Confined::exec);
    let mut command = match nice.filter(|nice| nice.is_file()) {
        Some(nice) => {
            let mut nice = Command::new(nice);
            nice.args(["-n", "10", "--"]).arg(program);
            nice
        }
        None => Command::new(program),
    };
    match confined {
        Some(confined) => {
            command.args(confined.args());
            command.env_clear().envs(confined.env());
        }
        None => {
            command.env("PATH", &spec.path);
        }
    }
    // It would ask its publisher for a newer version at each start; Hive says when there is one.
    if named(&spec.program) == Some("deno") {
        command.env("DENO_NO_UPDATE_CHECK", "1");
    }
    command
        .args(&spec.args)
        .current_dir(&spec.root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(false);
    #[cfg(unix)]
    command.process_group(0);
    command
}

/// Signals every process of the group `pgid` (unix); never the service's own or `kill(-1)`.
#[cfg(unix)]
pub fn signal_group(pgid: u32, signal: nix::sys::signal::Signal) {
    use nix::unistd::Pid;
    // Past `i32` it is no group: 0 is never signalled.
    let group = i32::try_from(pgid).unwrap_or(0);
    let _ = may_signal(group).then(|| nix::sys::signal::killpg(Pid::from_raw(group), signal));
}

/// Whether the group `group` may be signalled: not 0 (the service's own), not 1 (`kill(-1)`:
/// every process), not the service's group.
#[cfg(unix)]
fn may_signal(group: i32) -> bool {
    group > 1 && nix::unistd::Pid::from_raw(group) != nix::unistd::getpgrp()
}

/// Asks the group `pid` to end.
fn terminate(pid: u32) {
    #[cfg(unix)]
    signal_group(pid, nix::sys::signal::Signal::SIGTERM);
    #[cfg(windows)]
    // `taskkill` is a program: never waited for on the runtime.
    drop(tokio::task::spawn_blocking(move || {
        crate::windows::kill_tree(pid)
    }));
}

/// Ends the group `pid` at once.
fn kill(pid: u32) {
    #[cfg(unix)]
    signal_group(pid, nix::sys::signal::Signal::SIGKILL);
    #[cfg(windows)]
    // `taskkill` is a program: never waited for on the runtime.
    drop(tokio::task::spawn_blocking(move || {
        crate::windows::kill_tree(pid)
    }));
}

/// Starts `spec`'s server as generation `generation` of `key`, its error output kept in `log`;
/// its tasks tell `events` what happens. Answers `initialize` itself ([`Running::start`]).
pub fn spawn(
    spec: &Spec,
    (key, generation): (super::Key, u64),
    events: mpsc::UnboundedSender<Event>,
    log: Arc<Mutex<Ring>>,
) -> std::io::Result<Arc<Running>> {
    let nice = cfg!(unix).then_some(std::path::Path::new(NICE));
    let mut child = command(spec, nice).spawn()?;
    let pid = child.id().unwrap_or_default();
    let (stdin, stdout, stderr) = piped(&mut child)?;
    let (tx, to_write) = mpsc::unbounded_channel();
    let (exited_tx, exited) = watch::channel(false);
    let out = Outbox {
        tx,
        queued: Arc::default(),
        pid,
        why: Arc::default(),
    };
    let running = Arc::new(Running {
        pid,
        out: out.clone(),
        pending: Arc::default(),
        next: AtomicU64::new(1),
        exited,
        capabilities: Mutex::new(Value::Null),
        options: Mutex::new(options(&spec.program)),
        confined: spec.confined.is_some(),
        told: spec.told,
    });
    tokio::spawn(write(stdin, to_write, out.queued.clone()));
    tokio::spawn(keep_log(stderr, log));
    let reading = Reading {
        key: key.clone(),
        generation,
        events: events.clone(),
        pending: running.pending.clone(),
        out: out.clone(),
        root: spec.root.to_string_lossy().into_owned(),
        progress: HashMap::new(),
        reports: 0,
        told: running.told,
        watches: Arc::default(),
    };
    let reader = tokio::spawn(reading.run(stdout, pid));
    let why = out.why.clone();
    let pending = running.pending.clone();
    let held = (spec.stored.clone(), spec.confined.clone());
    tokio::spawn(async move {
        let status = wait(&mut child).await;
        drop(held);
        // What its children left: ended with it (they hold its output open).
        kill(pid);
        let _ = tokio::time::timeout(Duration::from_secs(2), reader).await;
        fail_all(&pending, "the server stopped");
        let _ = exited_tx.send(true);
        let why = lock(&why).clone().or(status);
        let _ = events.send(Event::Exited {
            key,
            generation,
            why,
        });
    });
    Ok(running)
}

/// The pipes of `child`, started with all three piped; a child without them (never) is
/// killed, so none is left running unseen.
fn piped(child: &mut Child) -> std::io::Result<(ChildStdin, ChildStdout, ChildStderr)> {
    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
        let _ = child.start_kill();
        return Err(std::io::ErrorKind::BrokenPipe.into());
    };
    Ok((stdin, stdout, stderr))
}

/// Waits for `child`; why it ended, when it was not a plain exit.
async fn wait(child: &mut Child) -> Option<String> {
    // A wait that fails (never for a child of ours) reads as a plain end.
    let status = child.wait().await.ok();
    status
        .filter(|status| !status.success())
        .map(|status| format!("it ended ({status})"))
}

/// Writes each message to the server's input, counting it out of `queued`; `None` closes it.
async fn write(
    stdin: ChildStdin,
    mut messages: mpsc::UnboundedReceiver<Option<String>>,
    queued: Arc<AtomicUsize>,
) {
    let mut out = FramedWrite::new(stdin, Codec);
    while let Some(Some(text)) = messages.recv().await {
        let len = text.len();
        if out.send(text).await.is_err() {
            break;
        }
        queued.fetch_sub(len, Ordering::SeqCst);
    }
}

/// Keeps the last of the server's error output in `log`, never logging it (spike §6.3).
async fn keep_log(mut stderr: ChildStderr, log: Arc<Mutex<Ring>>) {
    let mut buf = vec![0; 8192];
    while let Ok(n) = stderr.read(&mut buf).await {
        if n == 0 {
            break;
        }
        lock(&log).push(&buf[..n]);
    }
}

/// Answers every request still waiting with `why`.
fn fail_all(pending: &Mutex<HashMap<u64, oneshot::Sender<Answer>>>, why: &str) {
    for (_, answer) in lock(pending).drain() {
        let _ = answer.send(Err(why.to_owned()));
    }
}

/// What the reader of a server's output needs.
struct Reading {
    key: super::Key,
    generation: u64,
    events: mpsc::UnboundedSender<Event>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>,
    out: Outbox,
    root: String,
    /// Each progress token's title, last line, and the report that set it (the latest shows).
    progress: HashMap<String, (String, String, u64)>,
    /// The progress reports so far.
    reports: u64,
    /// Whether it was told it may register files ([`Spec::told`]).
    told: bool,
    /// The files it registered.
    watches: Arc<Watches>,
}

impl Reading {
    async fn run(mut self, stdout: ChildStdout, pid: u32) {
        let mut messages = FramedRead::new(stdout, Codec);
        while let Some(message) = messages.next().await {
            match message {
                Ok(message) => self.message(message),
                Err(err) => {
                    *lock(&self.out.why) = Some(format!("it sent {err}"));
                    // Broken: dropped at once.
                    kill(pid);
                    break;
                }
            }
        }
    }

    fn message(&mut self, message: Value) {
        let method = message["method"].as_str().map(str::to_owned);
        match (method, message.get("id")) {
            (None, Some(id)) => self.answer(id, &message),
            (Some(method), Some(id)) => self.asked(&method, id.clone(), &message["params"]),
            (Some(method), None) if method == "$/progress" => self.progress(&message["params"]),
            (Some(method), None) if NOTIFIED.contains(&method.as_str()) => {
                let _ = self.events.send(Event::Notified {
                    key: self.key.clone(),
                    generation: self.generation,
                    method,
                    params: message["params"].clone(),
                });
            }
            _ => {}
        }
    }

    /// The answer to one of the service's requests.
    fn answer(&self, id: &Value, message: &Value) {
        let Some(waiting) = id.as_u64().and_then(|id| lock(&self.pending).remove(&id)) else {
            return;
        };
        let answer = match message.get("error") {
            Some(error) => {
                let text = error["message"].as_str().unwrap_or("an error");
                Err(clipped(text, ERROR_TEXT))
            }
            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = waiting.send(answer);
    }

    /// The files the server registered, told once they changed.
    fn watches(&self) {
        let _ = self.events.send(Event::Watches {
            key: self.key.clone(),
            generation: self.generation,
            watches: self.watches.clone(),
        });
    }

    /// A request of the server's: answered as a client that offers nothing more.
    fn asked(&mut self, method: &str, id: Value, params: &Value) {
        let result = match method {
            // Never offered: nothing it registers is done.
            "client/registerCapability" | "client/unregisterCapability" if !self.told => {
                Some(Value::Null)
            }
            // Read off the runtime's workers: it is as long as the server likes, up to its limits.
            "client/registerCapability" => match tokio::task::block_in_place(|| {
                Arc::make_mut(&mut self.watches).register(params)
            }) {
                Ok(files) => {
                    files.then(|| self.watches());
                    Some(Value::Null)
                }
                Err(why) => {
                    let error = json!({"code": -32602, "message": why});
                    self.out
                        .post(&json!({"jsonrpc": "2.0", "id": id, "error": error}));
                    return;
                }
            },
            "client/unregisterCapability" => {
                let files = Arc::make_mut(&mut self.watches).unregister(params);
                files.then(|| self.watches());
                Some(Value::Null)
            }
            "workspace/configuration" => {
                let items = params["items"].as_array().into_iter().flatten();
                Some(items.take(CONFIG_ITEMS).map(setting).collect())
            }
            "workspace/workspaceFolders" => {
                let uri = super::lsp::uri(&self.root);
                Some(json!([{"uri": uri, "name": "root"}]))
            }
            "window/workDoneProgress/create" => Some(Value::Null),
            _ => None,
        };
        let reply = match result {
            Some(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            None => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not supported"}})
            }
        };
        self.out.post(&reply);
    }

    /// `$/progress`: a token begins, reports or ends.
    fn progress(&mut self, params: &Value) {
        let token = match &params["token"] {
            Value::String(token) => clipped(token, TOKEN_TEXT),
            token => clipped(&token.to_string(), TOKEN_TEXT),
        };
        let value = &params["value"];
        self.reports += 1;
        let report = self.reports;
        match value["kind"].as_str() {
            Some("begin") if self.progress.len() < TOKENS => {
                let title = clipped(value["title"].as_str().unwrap_or("Working"), PROGRESS_TEXT);
                let line = line(value, &title);
                self.progress.insert(token, (title, line, report));
            }
            Some("report") => {
                let Some((title, last, at)) = self.progress.get_mut(&token) else {
                    return;
                };
                *last = line(value, title);
                *at = report;
            }
            Some("end") => {
                self.progress.remove(&token);
            }
            _ => return,
        }
        let latest = self.progress.values().max_by_key(|(_, _, at)| *at);
        let text = latest.map(|(_, line, _)| line.clone());
        let _ = self.events.send(Event::Progress {
            key: self.key.clone(),
            generation: self.generation,
            text,
        });
    }
}

/// A progress line: its title, then its message and percentage ("Indexing: 1/2 (50%)").
fn line(value: &Value, title: &str) -> String {
    let mut line = title.to_owned();
    let message = value["message"].as_str().filter(|m| !m.is_empty());
    let percent = value["percentage"]
        .as_u64()
        .map(|p| format!("({}%)", p.min(100)));
    let rest: Vec<String> = [message.map(str::to_owned), percent]
        .into_iter()
        .flatten()
        .collect();
    if !rest.is_empty() {
        line = format!("{line}: {}", rest.join(" "));
    }
    clipped(&line, PROGRESS_TEXT)
}

impl Running {
    /// Sends a notification.
    pub fn notify(&self, method: &str, params: Value) {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.out.post(&message);
    }

    /// Waits, until `until` at most, while more than half of [`QUEUE`] waits to be read: for who
    /// has much to tell at once, which a server that reads is not to be ended for.
    pub async fn paced(&self, until: Instant) {
        let waits = || self.out.queued.load(Ordering::SeqCst) > QUEUE / 2;
        // One that ended reads no more.
        while waits() && !self.out.tx.is_closed() && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Sends a request; its id and where its answer comes.
    pub fn send(&self, method: &str, params: Value) -> (u64, oneshot::Receiver<Answer>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        lock(&self.pending).insert(id, tx);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if !self.out.post(&message) || *self.exited.borrow() {
            fail_all(&self.pending, "the server stopped");
        }
        (id, rx)
    }

    /// Sends a request and waits for its answer, at most `time`.
    pub async fn request(&self, method: &str, params: Value, time: Duration) -> Answer {
        let (id, answer) = self.send(method, params);
        match tokio::time::timeout(time, answer).await {
            Ok(answer) => answer.unwrap_or(Err("the server stopped".to_owned())),
            Err(_) => {
                lock(&self.pending).remove(&id);
                Err(format!("no answer to {method} in {} s", time.as_secs()))
            }
        }
    }

    /// Cancels the request `id`: its answer is "cancelled", and the server is told.
    pub fn cancel(&self, id: u64) {
        if let Some(waiting) = lock(&self.pending).remove(&id) {
            let _ = waiting.send(Err("cancelled".to_owned()));
            self.notify("$/cancelRequest", json!({"id": id}));
        }
    }

    /// Adds `init` (`server.init` of a manifest of Hive's, 38.21b) to what [`Running::start`] tells the
    /// server; what Hive tells it itself ([`options`]) stays.
    pub fn tell(&self, init: &Map<String, Value>) {
        let mut told = init.clone();
        let mut options = lock(&self.options);
        if let Some(Value::Object(hives)) = options.take() {
            told.extend(hives);
        }
        *options = Some(Value::Object(told));
    }

    /// `initialize`, then `initialized`; on no answer (or an error) within `time`, the server is
    /// ended with why. Whether it takes incremental changes; `None` when it did not start.
    pub async fn start(&self, root: &str, time: Duration) -> Option<bool> {
        let mut params = initialize(root, lock(&self.options).as_ref());
        if self.confined {
            // The sandbox lets it look at no other process: one that looks for its client's would
            // take it for gone, and end.
            params["processId"] = Value::Null;
        }
        if self.told {
            // Hive tells it of the files it registers (38.21b2).
            params["capabilities"]["workspace"]["didChangeWatchedFiles"] =
                json!({"dynamicRegistration": true, "relativePatternSupport": true});
        }
        let answer = self.request("initialize", params, time).await;
        match answer {
            Ok(result) => {
                self.notify("initialized", json!({}));
                let sync = &result["capabilities"]["textDocumentSync"];
                let kind = sync["change"].as_u64().or_else(|| sync.as_u64());
                *lock(&self.capabilities) = result["capabilities"].clone();
                Some(kind == Some(2))
            }
            Err(why) => {
                *lock(&self.out.why) = Some(format!("it did not start: {why}"));
                kill(self.pid);
                None
            }
        }
    }

    /// What it answered `initialize` it can do (`null` until then).
    pub fn capabilities(&self) -> Value {
        lock(&self.capabilities).clone()
    }

    /// Whether the process ended.
    pub fn exited(&self) -> bool {
        *self.exited.borrow()
    }

    /// Ends the server (spike §6.3): `shutdown` and `exit`, then SIGTERM to its group after
    /// `grace`, then SIGKILL after `grace` again; returns once it ended.
    pub async fn stop(&self, grace: Duration) {
        if !self.exited() {
            let _ = self.request("shutdown", Value::Null, grace).await;
            self.notify("exit", Value::Null);
            let _ = self.out.tx.send(None);
        }
        if self.ended(grace).await {
            return;
        }
        terminate(self.pid);
        if self.ended(grace).await {
            return;
        }
        kill(self.pid);
        self.ended(grace).await;
    }

    /// Whether the process ended within `grace`.
    async fn ended(&self, grace: Duration) -> bool {
        let mut exited = self.exited.clone();
        tokio::time::timeout(grace, exited.wait_for(|&done| done))
            .await
            .is_ok()
    }
}

/// The setting a `workspace/configuration` item asks for: none is set (`null`), but the
/// TypeScript servers are told not to fetch type packages by themselves (37.21; Hive never
/// installs anything), by the name TypeScript 7 gives it and by the one before it. `vtsls`
/// asks for every setting at once, the section "".
fn setting(item: &Value) -> Value {
    let unified = json!({"tsserver": {"automaticTypeAcquisition": {"enabled": false}}});
    let classic = json!({"disableAutomaticTypeAcquisition": true});
    match item["section"].as_str() {
        Some("js/ts") => unified,
        Some("typescript") => classic,
        Some("") => json!({"js/ts": unified, "typescript": classic}),
        _ => Value::Null,
    }
}

/// The name `program` is known by.
fn named(program: &std::path::Path) -> Option<&str> {
    program.file_stem().and_then(|name| name.to_str())
}

/// `program`'s `initializationOptions`: none, but for `typescript-language-server`, which asks
/// for no setting and takes the same switch here (37.21). By name, so for one the user's
/// settings name too; never to another server (gopls complains of an option it does not know).
fn options(program: &std::path::Path) -> Option<Value> {
    match named(program) {
        Some("typescript-language-server") => {
            Some(json!({"disableAutomaticTypingAcquisition": true}))
        }
        _ => None,
    }
}

/// `initialize`'s parameters: the worktree as the root, and what Hive can take (positions in
/// UTF-16, progress, the queries of 30.2b–30.4c).
fn initialize(root: &str, options: Option<&Value>) -> Value {
    let uri = super::lsp::uri(root);
    let mut params = json!({
        "processId": std::process::id(),
        "clientInfo": {"name": "Hive", "version": crate::VERSION},
        "rootUri": uri,
        "rootPath": root,
        "workspaceFolders": [{"uri": uri, "name": "root"}],
        "capabilities": {
            "general": {"positionEncodings": ["utf-16"]},
            "window": {"workDoneProgress": true},
            "workspace": {"configuration": true, "workspaceFolders": true},
            "textDocument": {
                "synchronization": {"dynamicRegistration": false, "didSave": false},
                "documentHighlight": {},
                "references": {},
                "definition": {"linkSupport": false},
                "hover": {"contentFormat": ["markdown", "plaintext"]},
                // 31.5: snippets are taken and made plain text; an item's docs and imports
                // may come when it is resolved.
                "completion": {
                    "completionItem": {
                        "snippetSupport": true,
                        "documentationFormat": ["markdown", "plaintext"],
                        "insertReplaceSupport": true,
                        "labelDetailsSupport": true,
                        "resolveSupport": {
                            "properties": ["documentation", "detail", "additionalTextEdits"]
                        }
                    },
                    "contextSupport": true,
                    "completionList": {"itemDefaults": ["editRange", "insertTextFormat"]}
                },
                "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                "publishDiagnostics": {},
                "diagnostic": {}
            }
        }
    });
    if let Some(options) = options {
        params["initializationOptions"] = options.clone();
    }
    params
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

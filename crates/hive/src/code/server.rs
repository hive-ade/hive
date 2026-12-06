//! One running language server (30.2a, spike §6.3): its process, in a process group of its own
//! at a lower priority, and the tasks that write its requests, read its answers and keep the
//! last of its error output. Everything it says is untrusted ([`super::lsp::Codec`]'s limits);
//! its error output is never logged.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::codec::{FramedRead, FramedWrite};

use super::lsp::Codec;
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

/// How to start a server.
#[derive(Debug, Clone)]
pub struct Spec {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The worktree, its working folder and root.
    pub root: PathBuf,
    /// The login `PATH` it is given.
    pub path: OsString,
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
    writer: mpsc::UnboundedSender<Value>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>,
    next: AtomicU64,
    exited: watch::Receiver<bool>,
    /// Why it ended, once the reader or the start knows (broken output, no answer).
    why: Arc<Mutex<Option<String>>>,
    stopping: AtomicBool,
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
/// service's log).
fn command(spec: &Spec, nice: Option<&std::path::Path>) -> Command {
    let mut command = match nice.filter(|nice| nice.is_file()) {
        Some(nice) => {
            let mut nice = Command::new(nice);
            nice.args(["-n", "10", "--"]).arg(&spec.program);
            nice
        }
        None => Command::new(&spec.program),
    };
    command
        .args(&spec.args)
        .current_dir(&spec.root)
        .env("PATH", &spec.path)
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

/// Ends the process `pid` and its children (Windows: no process groups).
#[cfg(windows)]
fn kill_tree(pid: u32) {
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .output();
}

/// Asks the group `pid` to end.
fn terminate(pid: u32) {
    #[cfg(unix)]
    signal_group(pid, nix::sys::signal::Signal::SIGTERM);
    #[cfg(windows)]
    kill_tree(pid);
}

/// Ends the group `pid` at once.
fn kill(pid: u32) {
    #[cfg(unix)]
    signal_group(pid, nix::sys::signal::Signal::SIGKILL);
    #[cfg(windows)]
    kill_tree(pid);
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
    // Piped, so always there.
    let no_pipe = std::io::ErrorKind::BrokenPipe;
    let stdin = child.stdin.take().ok_or(no_pipe)?;
    let stdout = child.stdout.take().ok_or(no_pipe)?;
    let stderr = child.stderr.take().ok_or(no_pipe)?;
    let (writer, to_write) = mpsc::unbounded_channel();
    let (exited_tx, exited) = watch::channel(false);
    let running = Arc::new(Running {
        pid,
        writer,
        pending: Arc::default(),
        next: AtomicU64::new(1),
        exited,
        why: Arc::default(),
        stopping: AtomicBool::new(false),
    });
    tokio::spawn(write(stdin, to_write));
    tokio::spawn(keep_log(stderr, log));
    let reading = Reading {
        key: key.clone(),
        generation,
        events: events.clone(),
        pending: running.pending.clone(),
        writer: running.writer.clone(),
        why: running.why.clone(),
        root: spec.root.to_string_lossy().into_owned(),
        progress: HashMap::new(),
    };
    let reader = tokio::spawn(reading.run(stdout, pid));
    let why = running.why.clone();
    let pending = running.pending.clone();
    tokio::spawn(async move {
        let status = wait(&mut child).await;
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

/// Waits for `child`; why it ended, when it was not a plain exit.
async fn wait(child: &mut Child) -> Option<String> {
    // A wait that fails (never for a child of ours) reads as a plain end.
    let status = child.wait().await.ok();
    status
        .filter(|status| !status.success())
        .map(|status| format!("it ended ({status})"))
}

/// Writes each message to the server's input; `Value::Null` closes it.
async fn write(stdin: tokio::process::ChildStdin, mut messages: mpsc::UnboundedReceiver<Value>) {
    let mut out = FramedWrite::new(stdin, Codec);
    while let Some(message) = messages.recv().await {
        if message.is_null() || out.send(message).await.is_err() {
            break;
        }
    }
}

/// Keeps the last of the server's error output in `log`, never logging it (spike §6.3).
async fn keep_log(mut stderr: tokio::process::ChildStderr, log: Arc<Mutex<Ring>>) {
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
    writer: mpsc::UnboundedSender<Value>,
    why: Arc<Mutex<Option<String>>>,
    root: String,
    /// Each progress token's title and last line.
    progress: HashMap<String, (String, String)>,
}

impl Reading {
    async fn run(mut self, stdout: tokio::process::ChildStdout, pid: u32) {
        let mut messages = FramedRead::new(stdout, Codec);
        while let Some(message) = messages.next().await {
            match message {
                Ok(message) => self.message(message),
                Err(err) => {
                    *lock(&self.why) = Some(format!("it sent {err}"));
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

    /// A request of the server's: answered as a client that offers nothing more.
    fn asked(&self, method: &str, id: Value, params: &Value) {
        let result = match method {
            "workspace/configuration" => {
                let items = params["items"].as_array().map_or(0, Vec::len);
                Some(Value::Array(vec![Value::Null; items.min(CONFIG_ITEMS)]))
            }
            "workspace/workspaceFolders" => {
                let uri = super::lsp::uri(&self.root);
                Some(json!([{"uri": uri, "name": "root"}]))
            }
            "window/workDoneProgress/create"
            | "client/registerCapability"
            | "client/unregisterCapability" => Some(Value::Null),
            _ => None,
        };
        let reply = match result {
            Some(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            None => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not supported"}})
            }
        };
        let _ = self.writer.send(reply);
    }

    /// `$/progress`: a token begins, reports or ends.
    fn progress(&mut self, params: &Value) {
        let token = match &params["token"] {
            Value::String(token) => clipped(token, TOKEN_TEXT),
            token => clipped(&token.to_string(), TOKEN_TEXT),
        };
        let value = &params["value"];
        match value["kind"].as_str() {
            Some("begin") if self.progress.len() < TOKENS => {
                let title = clipped(value["title"].as_str().unwrap_or("Working"), PROGRESS_TEXT);
                let line = line(value, &title);
                self.progress.insert(token, (title, line));
            }
            Some("report") => {
                let Some((title, last)) = self.progress.get_mut(&token) else {
                    return;
                };
                *last = line(value, title);
            }
            Some("end") => {
                self.progress.remove(&token);
            }
            _ => return,
        }
        let lines = self.progress.values().map(|(_, line)| line);
        let text = lines.min().cloned();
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
        let _ = self.writer.send(message);
    }

    /// Sends a request; its id and where its answer comes.
    pub fn send(&self, method: &str, params: Value) -> (u64, oneshot::Receiver<Answer>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        lock(&self.pending).insert(id, tx);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if self.writer.send(message).is_err() || *self.exited.borrow() {
            fail_all(&self.pending, "the server stopped");
        }
        (id, rx)
    }

    /// Sends a request and waits for its answer, at most `time`.
    pub async fn request(&self, method: &str, params: Value, time: Duration) -> Answer {
        let (id, answer) = self.send(method, params);
        match tokio::time::timeout(time, answer).await {
            Ok(answer) => answer.unwrap_or_else(|_| Err("the server stopped".to_owned())),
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

    /// `initialize`, then `initialized`; on no answer (or an error) within `time`, the server is
    /// ended with why. Whether it takes incremental changes; `None` when it did not start.
    pub async fn start(&self, root: &str, time: Duration) -> Option<bool> {
        let answer = self.request("initialize", initialize(root), time).await;
        match answer {
            Ok(result) => {
                self.notify("initialized", json!({}));
                let sync = &result["capabilities"]["textDocumentSync"];
                let kind = sync["change"].as_u64().or_else(|| sync.as_u64());
                Some(kind == Some(2))
            }
            Err(why) => {
                *lock(&self.why) = Some(format!("it did not start: {why}"));
                kill(self.pid);
                None
            }
        }
    }

    /// Whether [`Running::stop`] was asked.
    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// Whether the process ended.
    pub fn exited(&self) -> bool {
        *self.exited.borrow()
    }

    /// Ends the server (spike §6.3): `shutdown` and `exit`, then SIGTERM to its group after
    /// `grace`, then SIGKILL after `grace` again; returns once it ended.
    pub async fn stop(&self, grace: Duration) {
        self.stopping.store(true, Ordering::SeqCst);
        if !self.exited() {
            let _ = self.request("shutdown", Value::Null, grace).await;
            self.notify("exit", Value::Null);
            let _ = self.writer.send(Value::Null);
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

/// `initialize`'s parameters: the worktree as the root, and what Hive can take (positions in
/// UTF-16, progress, the queries of 30.2b–30.4c).
fn initialize(root: &str) -> Value {
    let uri = super::lsp::uri(root);
    json!({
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
                "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                "publishDiagnostics": {},
                "diagnostic": {}
            }
        }
    })
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

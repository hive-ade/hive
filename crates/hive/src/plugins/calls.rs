//! A plugin's host calls, as the service answers them (31.2g, `docs/spike/plugins.md` §5.7, §6):
//! every one but `log` (kept by [`super::host`]) and `https-request` (made by `hive-plugins`
//! itself, within the `network` the call was granted). Each is judged by the grants of the call
//! that is running ([`Current`], what the service sent, never what the plugin says) and answers
//! a value, or `denied` (not granted, or past the grant), `unsupported` (`files` and `process`
//! in a remote space, Q7; a secret with no Keychain), `timeout`, or why it failed.
//!
//! What a call may reach: `files` the followed worktrees' files (inside them after resolving
//! links, never `.git`, text of at most [`crate::file::TEXT_LIMIT`]); `process` its granted
//! programs by name on the login `PATH`, with separate arguments and no shell, a bounded
//! environment, time and output; `agents` their states, titles and activity (Q12); `notify` a
//! toast, [`NOTIFY_RATE`] a minute; its own settings and secrets; its own store, one file of at
//! most [`STORAGE_LIMIT`] bytes in `~/.hive/plugins-data/<id>/`, never a path the plugin gave,
//! written [`STORE_RATE`] times a second at most.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hive_protocol::plugin::Permissions;
use hive_protocol::plugin::host::{
    Answer, DENIED, HOST_CALLS, PluginAgent, PluginContext, PluginEvent, TIMEOUT, UNSUPPORTED,
};
use serde_json::{Value as Json, json};
use tokio::io::AsyncReadExt;
use tokio::process::{ChildStderr, ChildStdout};
use tokio::time::Instant;

use super::host::Code;
use super::manifest::{Setting, SettingKind};
use super::secrets::Secrets;
use crate::paths::canonical;

/// The most entries of a folder `list-dir` answers.
pub const ENTRY_LIMIT: usize = 4096;
/// The most arguments of a program, and bytes of one.
pub const ARG_COUNT: usize = 256;
pub const ARG_LIMIT: usize = 4096;
/// The most bytes of a program's arguments together (128 KiB, well within every system's).
pub const ARGS_TOTAL: usize = 128 << 10;
/// The most bytes a program may print, both outputs together (4 MiB).
pub const OUTPUT_LIMIT: usize = 4 << 20;
/// The longest a program may run.
pub const RUN_TIME: Duration = Duration::from_secs(60);
/// The most notifications of a plugin within [`NOTIFY_WINDOW`].
pub const NOTIFY_RATE: usize = 3;
pub const NOTIFY_WINDOW: Duration = Duration::from_secs(60);
/// The most writes of a plugin's store within [`STORE_WINDOW`] (31.2m): each one reads, parses
/// and writes the whole store again, up to [`STORAGE_LIMIT`].
pub const STORE_RATE: usize = 10;
pub const STORE_WINDOW: Duration = Duration::from_secs(1);
/// The most characters of a notification's title and body (26.19's lengths).
pub const TITLE_CHARS: usize = 256;
pub const BODY_CHARS: usize = 1024;
/// The most bytes of a plugin's store (1 MiB), of one of its keys, and the most keys.
pub const STORAGE_LIMIT: usize = 1 << 20;
pub const KEY_LIMIT: usize = 256;
pub const KEY_COUNT: usize = 1024;
/// The store's file, in the plugin's own folder of `~/.hive/plugins-data`.
pub const STORAGE_FILE: &str = "storage.json";
/// The environment a program gets of the service's, beside the login `PATH`.
const PROGRAM_ENV: [&str; 6] = ["HOME", "USER", "LOGNAME", "LANG", "LC_ALL", "TMPDIR"];

/// A future of the service's.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the host calls reach of the service.
pub trait Service: Send + Sync {
    /// The folder of `worktree` (its path), when the service follows it here.
    fn worktree(&self, worktree: &str) -> io::Result<PathBuf>;
    /// Every live agent: its state, title and activity only.
    fn agents(&self) -> Pending<'_, Vec<PluginAgent>>;
    /// Shows `message` to the user (a toast).
    fn notify(&self, message: String) -> Pending<'_, ()>;
    /// What the settings keep of plugin `id`'s own (`plugins.<id>.settings`).
    fn settings(&self, id: &str) -> BTreeMap<String, Json>;
    /// The plugins' data, `~/.hive/plugins-data`; none once the service is gone.
    fn data(&self) -> Option<PathBuf>;
    /// The Keychain, where there is one.
    fn secrets(&self) -> Option<Arc<dyn Secrets>>;
    /// The login `PATH` programs are found on.
    fn path(&self) -> Option<OsString>;
    /// Plugin `id`'s code as the catalog has it now, when it is in use, asked for `event` and
    /// was granted what it needs: an event is delivered only then. With it, the plugins'
    /// changes ([`super::host::Hosts::changes`]) read with the catalog: one after it means the
    /// code may be gone, and the event is dropped.
    fn code(&self, id: &str, event: &PluginEvent) -> Pending<'_, Option<(Code, u64)>>;
    /// Renders plugin `id`'s view or status item `view` again wherever it is shown (31.2h);
    /// false when it has no such view or status item in use. None here by default.
    fn refresh(&self, id: &str, view: &str) -> Pending<'_, bool> {
        let _ = (id, view);
        Box::pin(async { false })
    }
}

/// The call of a plugin's code that is running: whose, granted what, where, and until when.
#[derive(Debug, Clone)]
pub struct Current {
    pub id: String,
    pub name: String,
    pub granted: Permissions,
    /// The settings its manifest declares.
    pub settings: Vec<Setting>,
    /// Where the user is, as the service checked it.
    pub context: PluginContext,
    /// When the call's own deadline is past: no host call outlasts it.
    pub until: Instant,
    /// The call's own deadline: a host call made at `t` comes from the running call, so its
    /// `until` is at most `t` + this ([`Current::asked`]).
    pub deadline: Duration,
}

impl Current {
    /// A host call came at `now`: the call is running by then, so what its deadline gave a new
    /// process to compile the plugin or start an instance is spent.
    pub fn asked(&mut self, now: Instant) {
        self.until = self.until.min(now + self.deadline);
    }
}

/// What a plugin may still do within its rates, kept across its processes.
#[derive(Debug, Default)]
pub struct Limits {
    /// When it last notified, at most [`NOTIFY_RATE`].
    notified: VecDeque<Instant>,
    /// When it last wrote its store, at most [`STORE_RATE`].
    stored: VecDeque<Instant>,
}

impl Limits {
    /// One more notification at `now`, unless [`NOTIFY_RATE`] were within [`NOTIFY_WINDOW`].
    fn notify(&mut self, now: Instant) -> bool {
        room(&mut self.notified, now, (NOTIFY_RATE, NOTIFY_WINDOW))
    }

    /// One more write of its store at `now`, unless [`STORE_RATE`] were within [`STORE_WINDOW`].
    fn store(&mut self, now: Instant) -> bool {
        room(&mut self.stored, now, (STORE_RATE, STORE_WINDOW))
    }
}

/// One more of what was done at `times`, at `now`, unless `most` were within `window`.
fn room(times: &mut VecDeque<Instant>, now: Instant, (most, window): (usize, Duration)) -> bool {
    while (times.front()).is_some_and(|at| now.duration_since(*at) >= window) {
        times.pop_front();
    }
    let room = times.len() < most;
    if room {
        times.push_back(now);
    }
    room
}

/// Why a host call did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Denied,
    Unsupported,
    Timeout,
    Failed(String),
}

impl Refusal {
    fn failed(why: impl std::fmt::Display) -> Self {
        Refusal::Failed(super::clip(&why.to_string()))
    }

    /// As an answer's error text.
    pub fn text(self) -> String {
        match self {
            Refusal::Denied => DENIED.to_owned(),
            Refusal::Unsupported => UNSUPPORTED.to_owned(),
            Refusal::Timeout => TIMEOUT.to_owned(),
            Refusal::Failed(why) => why,
        }
    }
}

type Done = Result<Json, Refusal>;

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The answer to the host call `call` with `args`, made while `current` runs; with no call
/// running (or no service yet) nothing is granted.
pub async fn answer(
    service: Option<Arc<dyn Service>>,
    current: Option<Current>,
    limits: &Mutex<Limits>,
    (call, args): (&str, &Json),
) -> Answer {
    // A call Hive does not have (`https-request` is the process's own).
    if !HOST_CALLS.contains(&call) || call == "log" {
        return Answer::Error(UNSUPPORTED.to_owned());
    }
    let (Some(service), Some(current)) = (service, current) else {
        return Answer::Error(DENIED.to_owned());
    };
    let done = match call {
        "list-dir" => files(service, &current, args, list_dir).await,
        "read-file" => files(service, &current, args, read_file).await,
        "run" => run(service, &current, args).await,
        "list-agents" => agents(&*service, &current).await,
        "notify" => notify(&*service, &current, args, limits).await,
        "get-setting" => setting(service, &current, args).await,
        "storage-get" => storage(service, &current, args, None).await,
        "storage-set" => storage(service, &current, args, Some(limits)).await,
        // `refresh-view`, the last of them.
        _ => refresh(&*service, &current, args).await,
    };
    match done {
        Ok(value) => Answer::Value(value),
        Err(refusal) => Answer::Error(refusal.text()),
    }
}

/// The text `args` has as `key`.
fn text<'a>(args: &'a Json, key: &str) -> Result<&'a str, Refusal> {
    let value = args.get(key).and_then(Json::as_str);
    value.ok_or_else(|| Refusal::Failed(format!("it needs {key:?} as text")))
}

/// `work` off the runtime's threads; one that panicked failed.
async fn blocking(work: impl FnOnce() -> Done + Send + 'static) -> Done {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(Refusal::failed)?
}

/// `files`: `read` of the `path` of `args`' worktree, a local one the service follows.
async fn files(
    service: Arc<dyn Service>,
    current: &Current,
    args: &Json,
    read: fn(&Path, &str) -> Done,
) -> Done {
    if !current.granted.files {
        return Err(Refusal::Denied);
    }
    if current.context.host.is_some() {
        return Err(Refusal::Unsupported);
    }
    let worktree = text(args, "worktree")?.to_owned();
    let path = text(args, "path")?.to_owned();
    blocking(move || {
        let dir = service.worktree(&worktree).map_err(|_| Refusal::Denied)?;
        read(&dir, &path)
    })
    .await
}

/// The folder or file `path` (relative, `""` the root) of the worktree at `root` (canonical),
/// resolved: never outside it after following links, never a `.git` (any case, at any depth:
/// `open_file`'s rule, [`crate::file::not_git`]) or inside one.
fn inside(root: &Path, path: &str) -> Result<PathBuf, Refusal> {
    if path.is_empty() {
        return Ok(root.to_path_buf());
    }
    let rel = crate::file::relative(path).map_err(|_| Refusal::Denied)?;
    let real = canonical(&root.join(rel)).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => Refusal::Failed(format!("{path}: not found")),
        _ => Refusal::failed(format_args!("{path}: {e}")),
    })?;
    match real.starts_with(root) {
        true => crate::file::not_git(root, real).map_err(|_| Refusal::Denied),
        false => Err(Refusal::Denied),
    }
}

/// `list-dir`: the entries of the folder `path` of the worktree at `dir`, by name, at most
/// [`ENTRY_LIMIT`]; names that are not UTF-8, and a `.git`, left out.
fn list_dir(dir: &Path, path: &str) -> Done {
    listed(dir, path, ENTRY_LIMIT)
}

/// [`list_dir`] of at most `most` entries. The folder listed is the one checked: opened without
/// following a link anywhere on its path ([`crate::file::list_plain`]).
fn listed(dir: &Path, path: &str, most: usize) -> Done {
    let root = canonical(dir).map_err(Refusal::failed)?;
    let folder = inside(&root, path)?;
    let read = crate::file::list_plain(&folder, most);
    let read = read.map_err(|e| Refusal::failed(format_args!("{path}: {e}")))?;
    let entry = |(name, is_folder): (OsString, bool)| Some((name.into_string().ok()?, is_folder));
    let mut entries: Vec<(String, bool)> = (read.into_iter().filter_map(entry))
        .filter(|(name, _)| !name.eq_ignore_ascii_case(".git"))
        .collect();
    entries.sort();
    let listed = entries
        .into_iter()
        .map(|(name, folder)| json!({"name": name, "folder": folder}));
    Ok(Json::Array(listed.collect()))
}

/// `read-file`: the text of the file `path` of the worktree at `dir`.
fn read_file(dir: &Path, path: &str) -> Done {
    // A file, never the worktree itself.
    if path.is_empty() {
        return Err(Refusal::Denied);
    }
    let root = canonical(dir).map_err(Refusal::failed)?;
    let real = inside(&root, path)?;
    // The file checked, opened without following a link: one swapped in since leads nowhere.
    let rel = real.strip_prefix(&root).unwrap_or(&real);
    let opened = crate::file::open_plain(&root, rel);
    let mut file = opened.map_err(|e| Refusal::failed(format_args!("{path}: {e}")))?;
    let read = crate::file::limited(&mut file).map_err(Refusal::failed)?;
    let crate::file::Side::Bytes(bytes) = read else {
        let limit = crate::file::TEXT_LIMIT;
        return Err(Refusal::Failed(format!(
            "{path}: larger than {limit} bytes"
        )));
    };
    let text =
        String::from_utf8(bytes).map_err(|_| Refusal::Failed(format!("{path}: not text")))?;
    Ok(Json::String(text))
}

/// The program `program` on `path`: the first executable file of that name in one of its
/// folders (absolute ones only).
fn find(program: &str, path: Option<&OsString>) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(program))
        .find(|at| executable(at))
}

/// Whether `at` is a file this service may run.
fn executable(at: &Path) -> bool {
    let meta = std::fs::metadata(at);
    #[cfg(unix)]
    let ok = {
        use std::os::unix::fs::PermissionsExt;
        meta.is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    #[cfg(windows)]
    let ok = meta.is_ok_and(|meta| meta.is_file());
    ok
}

/// The arguments of `args`: at most [`ARG_COUNT`] texts of at most [`ARG_LIMIT`] bytes each and
/// [`ARGS_TOTAL`] together, without a NUL.
fn arguments(args: &Json) -> Result<Vec<String>, Refusal> {
    let bad = || {
        Refusal::Failed(format!(
            "its arguments must be at most {ARG_COUNT} texts of at most {ARG_LIMIT} bytes, {ARGS_TOTAL} in all"
        ))
    };
    let list = args.get("args").and_then(Json::as_array).ok_or_else(bad)?;
    if list.len() > ARG_COUNT {
        return Err(bad());
    }
    let arg = |value: &Json| {
        let text = value
            .as_str()
            .filter(|t| t.len() <= ARG_LIMIT && !t.contains('\0'));
        text.map(str::to_owned).ok_or_else(bad)
    };
    let argv: Vec<String> = list.iter().map(arg).collect::<Result<_, _>>()?;
    match argv.iter().map(String::len).sum::<usize>() <= ARGS_TOTAL {
        true => Ok(argv),
        false => Err(bad()),
    }
}

/// `process`: the granted program of `args`, by name, in the followed worktree `cwd`.
async fn run(service: Arc<dyn Service>, current: &Current, args: &Json) -> Done {
    let program = text(args, "program")?;
    // A name the grant holds (the manifest's names have no `/`); never a path.
    let named =
        !program.contains(['/', '\\']) && current.granted.process.iter().any(|p| p == program);
    if !named {
        return Err(Refusal::Denied);
    }
    if current.context.host.is_some() {
        return Err(Refusal::Unsupported);
    }
    let argv = arguments(args)?;
    let (cwd, name) = (text(args, "cwd")?.to_owned(), program.to_owned());
    // Off the runtime's threads: the worktree resolved, the program looked for on the path.
    let looked = tokio::task::spawn_blocking(move || {
        let path = service.path();
        let found = find(&name, path.as_ref());
        (service.worktree(&cwd), found, path)
    });
    let (cwd, found, path) = looked.await.map_err(Refusal::failed)?;
    let cwd = cwd.map_err(|_| Refusal::Denied)?;
    let Some(found) = found else {
        return Err(Refusal::Failed(format!(
            "{program} is not on the login PATH"
        )));
    };
    let mut command = std::process::Command::new(found);
    command
        .args(argv)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The path it was found on.
    command.envs(path.map(|path| ("PATH", path)));
    // Those of them the service has.
    let kept = PROGRAM_ENV.map(|name| Some((name, std::env::var_os(name)?)));
    command.envs(kept.into_iter().flatten());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let left = current.until.saturating_duration_since(Instant::now());
    ran(tokio::process::Command::from(command), left.min(RUN_TIME)).await
}

/// Runs `command` for at most `time`, its outputs together at most [`OUTPUT_LIMIT`]; past
/// either it is killed. Its group is killed in any case once it is done: nothing it started
/// outlives it.
async fn ran(mut command: tokio::process::Command, time: Duration) -> Done {
    let mut child = command
        .kill_on_drop(true)
        .spawn()
        .map_err(Refusal::failed)?;
    let pid = child.id().unwrap_or_default();
    let (mut stdout, mut stderr) = outputs(&mut child)?;
    let outputs = async {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let (mut out_open, mut err_open) = (true, true);
        while out_open || err_open {
            let (mut one, mut two) = ([0; 8192], [0; 8192]);
            let (n, chunk, into, open) = tokio::select! {
                n = stdout.read(&mut one), if out_open => (n, &one, &mut out, &mut out_open),
                n = stderr.read(&mut two), if err_open => (n, &two, &mut err, &mut err_open),
            };
            // A read that fails ends that output.
            let n = n.unwrap_or_default();
            *open = n > 0;
            into.extend_from_slice(&chunk[..n]);
            if out.len() + err.len() > OUTPUT_LIMIT {
                return Err(Refusal::Failed(format!(
                    "it printed more than {OUTPUT_LIMIT} bytes"
                )));
            }
        }
        Ok((out, err))
    };
    let done = async {
        let (out, err) = outputs.await?;
        let status = child.wait().await.map_err(Refusal::failed)?;
        Ok(json!({
            "status": status.code(),
            "stdout": String::from_utf8_lossy(&out),
            "stderr": String::from_utf8_lossy(&err),
        }))
    };
    let done = match tokio::time::timeout(time, done).await {
        Ok(done) => done,
        Err(_) => Err(Refusal::Timeout),
    };
    // What it started too, its group its own.
    #[cfg(unix)]
    super::host::end_group(pid);
    #[cfg(windows)]
    let _ = pid;
    done
}

/// The outputs of `child`, started with both piped.
fn outputs(child: &mut tokio::process::Child) -> Result<(ChildStdout, ChildStderr), Refusal> {
    let pipes = child.stdout.take().zip(child.stderr.take());
    pipes.ok_or(Refusal::Failed("its output could not be read".into()))
}

/// `agents`: every live agent.
async fn agents(service: &dyn Service, current: &Current) -> Done {
    if !current.granted.agents {
        return Err(Refusal::Denied);
    }
    let agents = service.agents().await;
    serde_json::to_value(agents).map_err(Refusal::failed)
}

/// `text` without control or invisible characters, trimmed, at most `chars` characters.
fn shown(text: &str, chars: usize) -> String {
    let visible = |c: char| if crate::adapter::invisible(c) { ' ' } else { c };
    let text: String = text.chars().map(visible).take(chars).collect();
    text.trim().to_owned()
}

/// `notify`: a toast, "<name>: <title> — <body>", at most [`NOTIFY_RATE`] a minute.
async fn notify(
    service: &dyn Service,
    current: &Current,
    args: &Json,
    limits: &Mutex<Limits>,
) -> Done {
    if !current.granted.notify {
        return Err(Refusal::Denied);
    }
    let title = shown(text(args, "title")?, TITLE_CHARS);
    let body = shown(text(args, "body")?, BODY_CHARS);
    if title.is_empty() {
        return Err(Refusal::Failed("a notification needs a title".into()));
    }
    if !lock(limits).notify(Instant::now()) {
        return Err(Refusal::Failed(format!(
            "at most {NOTIFY_RATE} notifications a minute"
        )));
    }
    let name = &current.name;
    let message = match body.is_empty() {
        true => format!("{name}: {title}"),
        false => format!("{name}: {title} — {body}"),
    };
    service.notify(message).await;
    Ok(Json::Null)
}

/// `get-setting`: the setting `key` its manifest declares: the user's value when it fits the
/// declared type and range, else its default; a secret from the Keychain.
async fn setting(service: Arc<dyn Service>, current: &Current, args: &Json) -> Done {
    let key = text(args, "key")?;
    let Some(declared) = current.settings.iter().find(|s| s.key == key) else {
        return Err(Refusal::Failed(format!(
            "{key:?} is not one of its settings"
        )));
    };
    if declared.kind == SettingKind::Secret {
        let Some(secrets) = service.secrets() else {
            return Err(Refusal::Unsupported);
        };
        let (id, key) = (current.id.clone(), key.to_owned());
        // Within the call: a locked keychain's prompt would wait for ever.
        let left = current.until.saturating_duration_since(Instant::now());
        return blocking(move || {
            let secret = secrets.get(&id, &key, left).map_err(|e| match e.kind() {
                io::ErrorKind::TimedOut => Refusal::Timeout,
                _ => Refusal::failed(e),
            })?;
            Ok(secret.map_or(Json::Null, Json::String))
        })
        .await;
    }
    let stored = service
        .settings(&current.id)
        .remove(key)
        .unwrap_or_default();
    Ok(value(&declared.kind, &stored))
}

/// `stored` as the setting `kind` reads it: itself when it fits, else the default.
fn value(kind: &SettingKind, stored: &Json) -> Json {
    match kind {
        SettingKind::Boolean { default } => Json::Bool(stored.as_bool().unwrap_or(*default)),
        SettingKind::Number { min, max, default } => {
            let number = stored.as_f64().filter(|n| (*min..=*max).contains(n));
            json!(number.unwrap_or(*default))
        }
        SettingKind::Text { default } => {
            let text = stored
                .as_str()
                .filter(|t| super::manifest::is_text_setting(t));
            Json::String(text.unwrap_or(default).to_owned())
        }
        SettingKind::Choice { choices, default } => {
            let choice = stored.as_str().filter(|c| choices.iter().any(|x| x == c));
            Json::String(choice.unwrap_or(default).to_owned())
        }
        // Never in the settings: [`setting`] asks the Keychain.
        SettingKind::Secret => Json::Null,
    }
}

/// `storage-get` (no `limits`) or `storage-set` of `args`' key, in the plugin's own store, at
/// most [`STORE_RATE`] writes a second by its `limits`.
/// `refresh-view {id}` (31.2h): its view or status item `id` rendered again wherever it is
/// shown, in the background (the render waits for this call to end).
async fn refresh(service: &dyn Service, current: &Current, args: &Json) -> Done {
    let id = text(args, "id")?;
    match service.refresh(&current.id, id).await {
        true => Ok(Json::Null),
        false => {
            let id = super::clip(id);
            Err(Refusal::Failed(format!(
                "{id:?} is none of its views or status items in use"
            )))
        }
    }
}

async fn storage(
    service: Arc<dyn Service>,
    current: &Current,
    args: &Json,
    limits: Option<&Mutex<Limits>>,
) -> Done {
    let set = limits.is_some();
    let key = text(args, "key")?.to_owned();
    if key.is_empty() || key.len() > KEY_LIMIT || key.chars().any(char::is_control) {
        return Err(Refusal::Failed(format!(
            "a key is 1 to {KEY_LIMIT} bytes without control characters"
        )));
    }
    let value = match (set, args.get("value")) {
        (false, _) => None,
        (true, Some(Json::Null) | None) => Some(None),
        (true, Some(Json::String(value))) => Some(Some(value.clone())),
        (true, Some(_)) => return Err(Refusal::Failed("a value is text".into())),
    };
    if limits.is_some_and(|limits| !lock(limits).store(Instant::now())) {
        return Err(Refusal::Failed(format!(
            "at most {STORE_RATE} writes to its store a second"
        )));
    }
    // The catalog's id, never a path of the plugin's; no folder once the service is gone.
    let data = service.data().ok_or(Refusal::Unsupported)?;
    let folder = data.join(&current.id);
    blocking(move || {
        let mut store = read_store(&folder)?;
        let Some(value) = value else {
            return Ok(store.remove(&key).map_or(Json::Null, Json::String));
        };
        match value {
            Some(value) => store.insert(key, value),
            None => store.remove(&key),
        };
        write_store(&folder, &store)?;
        Ok(Json::Null)
    })
    .await
}

/// The store in `folder`: none yet is empty.
fn read_store(folder: &Path) -> Result<BTreeMap<String, String>, Refusal> {
    let file = folder.join(STORAGE_FILE);
    let bytes = match super::read(&file, STORAGE_LIMIT as u64) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(Refusal::failed(format_args!("its store: {e}"))),
    };
    serde_json::from_slice(&bytes).map_err(|e| Refusal::failed(format_args!("its store: {e}")))
}

/// Writes `store` into `folder` (0700, made when missing) as its file (0600), whole: a new file
/// renamed over the old one.
fn write_store(folder: &Path, store: &BTreeMap<String, String>) -> Result<(), Refusal> {
    let bytes = serde_json::to_vec(store).map_err(Refusal::failed)?;
    if bytes.len() > STORAGE_LIMIT || store.len() > KEY_COUNT {
        return Err(Refusal::Failed(format!(
            "its store would hold more than {STORAGE_LIMIT} bytes or {KEY_COUNT} keys"
        )));
    }
    let written = (|| {
        let mut folders = std::fs::DirBuilder::new();
        folders.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
        folders.create(folder)?;
        let new = folder.join(format!("{STORAGE_FILE}.new"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::io::Write::write_all(&mut options.open(&new)?, &bytes)?;
        std::fs::rename(&new, folder.join(STORAGE_FILE))
    })();
    written.map_err(|e| Refusal::failed(format_args!("its store: {e}")))
}

#[cfg(test)]
mod tests;

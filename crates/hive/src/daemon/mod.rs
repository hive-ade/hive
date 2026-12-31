//! `hive daemon`: the service. Lives exactly as long as the app connection; a remote one
//! (26.15: the app's `hello` gave `keep_secs`) for that long after it drops.
//!
//! Split by job (9.20): this module holds the service's `State`, its start and end, and
//! the projects, health and files-panel work; `app` serves the connections (the app's
//! frames and hook calls) and writes to the app; `session` is each app connection's session
//! (29.13a) and `roles` what a teammate's may ask for and is sent; `terminals` runs the PTYs;
//! `agents` follows the agents detected in them.

mod agents;
mod alerting;
mod app;
mod archiving;
#[cfg(unix)]
mod claim;
mod code;
mod code_change;
mod conflicts;
mod drive;
mod history;
mod hold;
mod listing;
mod notes;
mod paths;
mod plugins;
mod presence;
#[cfg(unix)]
mod prompts;
mod reminding;
mod resources;
mod restoring;
mod roles;
mod servers;
mod session;
#[cfg(unix)]
mod share;
mod silencing;
mod terminals;
mod timeline;
mod usage;

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use hive_protocol::{Control, DiffBase, Frame, GhAccount, OpenSession, Project};
#[cfg(unix)]
use tokio::net::{UnixListener as Listener, UnixStream};
#[cfg(unix)]
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{Mutex, mpsc};

#[cfg(windows)]
use crate::windows::{Claim, Listener, accept};

use crate::files::{Listing, Watcher};
use crate::paths::Paths;
use crate::power;
use crate::projects::{self, Projects};
use crate::registry::{Changed, Registry};
use crate::scripts::{self, Ports};
use crate::session_watch;
use crate::sessions::{self, Sessions};
use crate::settings;
use crate::spaces::Spaces;
use crate::states::Agent;
use crate::terminal::{self, Terminal};
use crate::{bridge, changes, health, hook, procs, uninstall, wrapper};
use app::connection;
#[cfg(unix)]
use claim::Claim;
use session::{Scope, Session};
use terminals::watch_terminals;

/// How often a service waiting for the lock tries it again.
const LOCK_RETRY: Duration = Duration::from_millis(20);

/// How often the service checks that its lock and socket are still in place ([`Claim::keep`]).
const CLAIM_CHECK: Duration = Duration::from_secs(2);

/// How long the service, as it ends, waits for a removed account's folder still being deleted
/// (32.8n, [`wait_deletes`]).
const DELETE_WAIT: Duration = Duration::from_secs(5);

/// How often it looks whether that delete is done.
const DELETE_POLL: Duration = Duration::from_millis(20);

/// How long a resume waits for its session's log to move (32.8q; the app waited as long,
/// 21.10): past it the resume fails, and the move may still end, unwaited.
const MOVE_WAIT: Duration = Duration::from_secs(30);

/// What `resume_session` asks (32.8q): the session, whether it forks, the account asked
/// ("Continue in") and the terminal's size.
pub(super) struct Resume {
    pub(super) id: String,
    pub(super) fork: bool,
    /// Only typed: the user presses Enter (38.13).
    pub(super) typed: bool,
    pub(super) account: Option<hive_protocol::AccountDir>,
    pub(super) size: (u16, u16),
}

/// `remote`: a remote service (`hive daemon --remote`), which on Linux may be shared (29.12).
pub async fn run(paths: &Paths, remote: bool) -> io::Result<()> {
    // Started by `hive bridge`: leave its session, so the service outlives nothing but the
    // app connection. Fails harmlessly for a group leader (e.g. started from a shell).
    // (On Windows the bridge starts it detached.)
    #[cfg(unix)]
    let _ = nix::unistd::setsid();
    // Its console is every program's it runs (16.4): a Ctrl+Break from one must not end it.
    #[cfg(windows)]
    crate::windows::ignore_ctrl()?;
    // Before any terminal, watch or socket: a GUI app's 256 runs out (17.6).
    #[cfg(unix)]
    crate::fds::raise_at_start(&crate::fds::Process, &mut io::stderr());
    paths.prepare_runtime()?;
    let lock = lock(paths).await?;
    // With the lock, so after the service before it and its terminals ended (22.1).
    #[cfg(unix)]
    let mut moved = paths.clone();
    #[cfg(unix)]
    let warning = Paths::legacy(|key| std::env::var_os(key)).and_then(|(data, config)| {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        crate::legacy::migrate(&mut moved, &data, &config, home.as_deref())
    });
    #[cfg(unix)]
    let paths = &moved;
    #[cfg(windows)]
    let warning = None;
    // Private on every start (22.3), also when `HIVE_HOME` names it or it was there already: an
    // existing folder keeps its mode.
    crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700)
        .create(paths.accounts_dir())?;
    // So the watch has a folder and "Open themes folder" always opens (30.5c); a remote
    // service has no themes (they are this Mac's, spike §3).
    let themes_dir = (!remote).then(|| paths.settings().with_file_name("themes"));
    if let Some(Err(err)) = themes_dir.as_deref().map(crate::theme::folder::make) {
        eprintln!("hive: warning: cannot make the themes folder: {err}");
    }
    // The plugins' folder (31.2a), this Mac's too.
    let plugins_dir = (!remote).then(|| crate::plugins::dir(&paths.settings()));
    if let Some(Err(err)) = plugins_dir.as_deref().map(crate::plugins::make) {
        eprintln!("hive: warning: cannot make the plugins folder: {err}");
    }
    // What an install or a removal of the last service left half done (31.2i).
    if let Some(dir) = &plugins_dir {
        crate::plugins::install::sweep(dir);
    }
    // Whether Hive ever ran here, asked before this start writes its hooks file; a new install's
    // themes are written before that file, so a start that stops early still leaves them (33.20).
    let fresh = !paths.used();
    settings::first_start(&paths.settings(), fresh);
    wrapper::install(paths, &std::env::current_exe()?)?;
    // Handle SIGTERM before anyone can connect, so an early one still cleans up.
    #[cfg(unix)]
    let mut terminate = signal(SignalKind::terminate())?;
    #[cfg(unix)]
    let terminated = async move {
        terminate.recv().await;
    };
    // Nothing signals a service started detached: it ends with the app connection.
    #[cfg(windows)]
    let terminated = std::future::pending();
    #[cfg(unix)]
    let (hold, listener) = Claim::take(paths, lock)?;
    // A new pipe, named in the runtime folder.
    #[cfg(windows)]
    let (hold, listener) = (
        Claim {
            lock,
            socket: paths.socket(),
        },
        Listener::bind(paths)?,
    );
    // The terminals' locale (D18.2), read once now, in the background: `defaults` may be slow.
    #[cfg(unix)]
    std::thread::spawn(crate::terminal::locale_env);
    // The git to run (D18.3), resolved once now, in the background: `xcrun` may be slow.
    std::thread::spawn(crate::git::resolved);
    let (home, own) = protected(paths, |key| std::env::var_os(key));
    let projects = Projects::load(paths.spaces(), &paths.projects()).protect(home.clone(), own);
    let sessions = Sessions::new(sessions::root(|key| std::env::var_os(key)));
    let settings = settings::Store::open(paths.settings(), fresh)
        .with_accounts(paths.accounts_dir())
        .with_home(home);
    projects.migrate_accounts(&mut |legacy, gh| settings.migrate(legacy, gh));
    // The account selected before 22.5 becomes every space's.
    settings.migrate_account(&mut |dir| {
        projects.change_spaces(|s| {
            s.take_account(dir);
            Ok(())
        })
    });
    // Each account's `CLAUDE.md` imports the user's (33.22); a failure is logged.
    settings.ensure_instructions();
    #[cfg(unix)]
    own_editor(&paths.bin_dir(), &settings);
    let ports = Ports::new(paths.ports());
    let restore = Restore {
        file: paths.open_sessions(),
        pending: Mutex::new(sessions::take_open(&paths.open_sessions())),
    };
    // Only macOS keeps the computer awake (17.17); the tests' services never do.
    #[cfg(target_os = "macos")]
    let power = crate::macos::power::system(std::env::var_os(crate::power::OFF));
    #[cfg(not(target_os = "macos"))]
    let power = None;
    let state = State::new(
        paths.bin_dir(),
        projects,
        sessions,
        settings,
        ports,
        crate::offers::Offers::new(paths.offers()),
        restore,
    )
    .with_power(power)
    .with_usage(usage::Usage::load(paths.usage()))
    .with_snapshots(crate::snapshot::Snapshots::new(paths.snapshots()))
    .with_radar(crate::conflicts::Radar::new(paths.radar()))
    .with_archives(crate::archive::Archives::new(paths.archives()));
    // What a stopped service left half archived goes too, in the background.
    let archives = state.archives.clone();
    std::thread::spawn(move || archives.sweep());
    // Snapshots past their age, or of a worktree or repository that is gone (27.2), go now, in
    // the background.
    let snapshots = state.snapshots.clone();
    std::thread::spawn(move || snapshots.sweep(crate::hook::now_ms()));
    #[cfg(unix)]
    let places = crate::uninstall::Places::from_env(paths);
    #[cfg(windows)]
    let places = None;
    // What a service before 26.11 left, gone before this one's first terminal.
    crate::browser_cleanup::clean(&paths.bin_dir(), &paths.runtime);
    let provenance = crate::provenance::Provenance::new(Some(paths.data.join("provenance")));
    // Only a remote Linux service may be shared (29.12, Stage 26 Q5).
    #[cfg(unix)]
    let share = share::Share::new(
        crate::sharing::Store::load(paths.data.join("sharing.json")),
        Arc::new(crate::sharing::System),
        crate::sharing::root(|key| std::env::var_os(key)),
        remote && cfg!(target_os = "linux"),
    );
    let state = Arc::new(State {
        warning,
        places,
        provenance,
        #[cfg(unix)]
        share,
        themes_dir,
        plugins_dir,
        ..state
    });
    // What the last service was downloading or deleting (38.21a), before anything is installed;
    // a remote service has no servers of its own.
    if state.plugins_dir.is_some() {
        state.server_store.sweep();
    }
    (state.code).set_host(code::host(&state, paths.cache(), remote));
    serve(listener, hold, terminated, state).await
}

/// Single-instance guard: an exclusive lock held for the daemon's whole life. A service that
/// is still ending holds it for up to its grace period, so the lock is tried again for as long
/// as the bridge waits for a new service.
async fn lock(paths: &Paths) -> io::Result<File> {
    let file = open_lock(paths)?;
    let retry = async {
        loop {
            match file.try_lock() {
                Err(TryLockError::WouldBlock) => tokio::time::sleep(LOCK_RETRY).await,
                locked => return locked,
            }
        }
    };
    let locked = tokio::time::timeout(bridge::START_TIMEOUT, retry)
        .await
        .unwrap_or_else(|_| file.try_lock());
    locked.map_err(|err| lock_error(paths, err))?;
    name_holder(&file)?;
    Ok(file)
}

/// Writes this service's process id into its locked lockfile, for `hive bridge --replace`
/// (26.17) to end it.
fn name_holder(mut file: &File) -> io::Result<()> {
    use std::io::Write as _;
    file.set_len(0)?;
    write!(file, "{}", std::process::id())
}

/// The lockfile, created private, not yet locked.
fn open_lock(paths: &Paths) -> io::Result<File> {
    crate::mode::private(File::options().create(true).truncate(false).write(true))
        .open(paths.lock())
}

fn lock_error(paths: &Paths, err: TryLockError) -> io::Error {
    io::Error::other(format!(
        "cannot lock {}: {err}; is another hive daemon running?",
        paths.lock().display()
    ))
}

/// The next connection to the service.
#[cfg(unix)]
async fn accept(listener: &mut Listener) -> io::Result<UnixStream> {
    listener.accept().await.map(|(stream, _)| stream)
}

/// The process at the other end of a connection just made to the service, and when it started: its
/// pid may be another's later.
#[cfg(unix)]
fn peer(stream: &UnixStream, state: &State) -> Option<crate::resources::Id> {
    let pid = stream.peer_cred().ok()?.pid()?;
    Some((pid, state.table.as_ref()?.started(pid)?))
}

/// None is asked for on native Windows (D17.0).
#[cfg(windows)]
fn peer<S>(_: &S, _: &State) -> Option<crate::resources::Id> {
    None
}

/// How long a failed accept on the owner's socket waits before the next.
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// The connection `accepted` gives, or `None` after a short wait when its failure passes (out
/// of file descriptors for now, a peer gone before it was accepted: a flood of connections on
/// the shared socket must never end the service and its terminals); any other failure ends it.
///
/// The first such failure is logged, then at most once every [`ACCEPT_LOG_EVERY`] (`logged`: when
/// one last was).
async fn taken<S>(
    accepted: io::Result<S>,
    logged: &mut Option<std::time::Instant>,
) -> io::Result<Option<S>> {
    match accepted {
        Ok(stream) => Ok(Some(stream)),
        Err(err) if transient(&err) => {
            if log_due(logged, std::time::Instant::now()) {
                eprintln!("hive: cannot accept a connection ({err}); trying again");
            }
            tokio::time::sleep(ACCEPT_RETRY).await;
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

/// How often a failed accept that passes is logged at most.
const ACCEPT_LOG_EVERY: Duration = Duration::from_secs(60);

/// Whether a failed accept at `now` is logged: the first, then one [`ACCEPT_LOG_EVERY`] or more
/// after the last logged (`logged`, noted when it is).
fn log_due(logged: &mut Option<std::time::Instant>, now: std::time::Instant) -> bool {
    let due = logged.is_none_or(|at| now.saturating_duration_since(at) >= ACCEPT_LOG_EVERY);
    if due {
        *logged = Some(now);
    }
    due
}

/// Whether an accept's failure `err` passes: `EMFILE`, `ENFILE`, `ECONNABORTED`.
fn transient(err: &io::Error) -> bool {
    #[cfg(unix)]
    let passing = [nix::libc::EMFILE, nix::libc::ENFILE].contains(&err.raw_os_error().unwrap_or(0));
    #[cfg(windows)]
    let passing = false;
    passing || err.kind() == io::ErrorKind::ConnectionAborted
}

/// How an app connection ended, for the service's life.
#[derive(Debug, PartialEq)]
enum Gone {
    /// The service ends with it (#18).
    End,
    /// Its terminals are kept this long (26.15): the service ends if no app comes back by then.
    Keep(Duration),
}

/// The longest a remote service keeps its terminals without an app (Q3: 7 days).
const MAX_KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

/// How long a connection's `keep_secs` keeps the terminals, at most [`MAX_KEEP`].
fn keep_for(secs: u64) -> Duration {
    Duration::from_secs(secs).min(MAX_KEEP)
}

/// Serves until the app connection ends (or, when it kept the terminals, until no app came
/// back in time), a SIGTERM, or a failure: accepting, or keeping the lock and socket in place
/// ([`Claim::keep`]). Ends the terminals whatever the reason.
async fn serve(
    mut listener: Listener,
    mut hold: Claim,
    terminated: impl Future<Output = ()>,
    state: Arc<State>,
) -> io::Result<()> {
    let (app_gone, mut app_gone_rx) = mpsc::channel::<Gone>(1);
    // A teammate's session ends through it too (29.13a).
    let _ = state.life.set(app_gone.clone());
    let watcher = tokio::spawn(watch_terminals(
        state.clone(),
        procs::SystemScan::default(),
        crate::watch::INTERVAL,
    ));
    let every = health::interval(std::env::var_os(health::INTERVAL_MS).as_deref());
    let health = tokio::spawn(watch_health(state.clone(), every));
    let radar = conflicts::watch(state.clone(), crate::conflicts::SETTLE);
    let radar = tokio::spawn(radar);
    let registry = tokio::spawn(watch_registry(state.clone(), Registry::new()));
    let logs = tokio::spawn(watch_sessions(state.clone(), session_watch::Watch::new()));
    let provenance = tokio::spawn(keep_provenance(state.clone()));
    let texts = tokio::spawn(sweep_seen_texts(state.clone()));
    let code = tokio::spawn(code::drive(state.clone()));
    let usage = tokio::spawn(history::drive(
        state.clone(),
        history::FIRST,
        history::EVERY,
    ));
    // The plugins' processes, none at start (31.2f); a remote service has no plugins.
    let plugin_tasks = (state.plugins_dir.is_some()).then(|| {
        state.serve_plugins();
        let watch = tokio::spawn(state.plugin_hosts.clone().watch());
        let timers = tokio::spawn(plugins::timers(state.clone()));
        [watch, tokio::spawn(plugins::drive(state.clone())), timers]
    });
    let servers = tokio::spawn(servers::drive(state.clone()));
    let listing = tokio::spawn(listing::drive(state.clone()));
    let themes = match state.themes_dir() {
        Ok(dir) => {
            let watch = crate::theme::folder::Watch::new(&dir);
            // After the watch starts, so a change meanwhile is read again.
            state.reload_themes().await;
            Some(tokio::spawn(watch_themes(state.clone(), watch)))
        }
        Err(_) => None,
    };
    // In the background: a dev plugin's folder on a mount that no longer answers must never
    // keep the service from serving, nor from ending.
    let plugins = tokio::spawn({
        let state = state.clone();
        // Then again each time a dev plugin's folder changes (31.2i).
        async move {
            loop {
                state.reload_plugins().await;
                state.plugins_poke.notified().await;
            }
        }
    });
    let mut check = tokio::time::interval(CLAIM_CHECK);
    // Its shared socket, when sharing is on (29.12); group lookups may block.
    #[cfg(unix)]
    tokio::task::block_in_place(|| state.apply_sharing());
    tokio::pin!(terminated);
    // When the terminals kept after the app dropped end, unless an app is back by then.
    let mut kept_until: Option<tokio::time::Instant> = None;
    // When a failed accept was last logged.
    let mut accept_logged = None;
    let ended = async {
        loop {
            let until = kept_until;
            let deadline = async move {
                match until {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                accepted = accept(&mut listener) => {
                    let stream = taken(accepted, &mut accept_logged).await?;
                    let _ = stream.map(|stream| {
                        let peer = peer(&stream, &state);
                        tokio::spawn(connection(stream, peer, state.clone(), app_gone.clone()))
                    });
                }
                _ = check.tick() => if let Some(bound) = hold.keep()? {
                    listener = bound;
                },
                gone = app_gone_rx.recv() => match gone {
                    Some(Gone::Keep(keep)) => {
                        kept_until = Some(tokio::time::Instant::now() + keep);
                    }
                    _ => return Ok(()),
                },
                () = deadline => {
                    if state.apps.lock().is_empty() {
                        return Ok(());
                    }
                    // An app came back meanwhile: it keeps them, until it drops in turn.
                    kept_until = None;
                }
                () = state.ending.notified() => return Ok(()),
                () = &mut terminated => return Ok(()),
            }
        }
    }
    .await;
    // The sessions that end from here on end with the service: they keep their reminders (36.9).
    state.reminders.end();
    // Released before the terminals end: an app started again meanwhile gets a new service
    // (waiting for the lock) instead of a listen queue nobody accepts.
    drop(listener);
    hold.release();
    #[cfg(unix)]
    state.end_sharing();
    // Every language server ended, its children with it (30.2a); their driver ends with them.
    state.code.shutdown().await;
    // Every plugin's process too (31.2f).
    state.plugin_hosts.shutdown();
    // And every download (38.21a): nothing is written in Hive's folder any more.
    tokio::task::block_in_place(|| state.server_store.leave());
    state.server_store.lists().leave();
    let files = watches_left(&state).await;
    let dev_plugins = std::mem::take(&mut *state.plugin_watches.lock().await).into_values();
    state.radar.stop();
    let tasks = [
        watcher, health, radar, registry, logs, provenance, texts, code, usage, plugins, servers,
        listing,
    ];
    for task in tasks
        .into_iter()
        .chain(themes)
        .chain(files)
        .chain(dev_plugins)
        .chain(plugin_tasks.into_iter().flatten())
    {
        stop(task).await;
    }
    // A removed account's folder still being deleted (off the frame loop, 32.8n) is not cut.
    wait_deletes(&|| state.settings.deleting(), DELETE_WAIT).await;
    // What changed since the last write; nothing when Hive is being uninstalled.
    if state.uninstalling().is_none() {
        tokio::task::block_in_place(|| state.provenance.flush());
    }
    let uninstall = state.uninstalling().clone();
    // Before the terminals end (and their sessions with them): what to resume next time;
    // nothing when Hive is being uninstalled.
    if uninstall.is_none() {
        state.save_open().await;
    }
    let sessions: Vec<i32> = state
        .terminals
        .lock()
        .await
        .values()
        .map(|t| t.session)
        .collect();
    terminal::end_sessions(&sessions).await;
    if let Some(choice) = uninstall {
        // Once the terminals ended and the socket is gone, so nothing puts back the runtime
        // folder; then the service waits for the app to quit.
        let failed = tokio::task::block_in_place(|| state.uninstall(&choice));
        state.to_app(0, &Control::Uninstalled { failed }).await;
        app_gone_rx.recv().await;
    }
    // The lock goes last, with `hold`.
    ended
}

/// Waits while `deleting`, at most `wait`; past it, says that what is left of the folder stays
/// set aside (a new account of its name can still be made, [`settings::Store`]). Not generic:
/// the service and the tests share one copy, whose coverage the tests give.
async fn wait_deletes(deleting: &(dyn Fn() -> bool + Sync), wait: Duration) {
    let done = async {
        while deleting() {
            tokio::time::sleep(DELETE_POLL).await;
        }
    };
    if tokio::time::timeout(wait, done).await.is_err() {
        eprintln!(
            "hive: warning: ending while a removed account's folder is still being deleted: \
             what is left stays in Hive's accounts folder"
        );
    }
}

/// The tasks of the files panels' watches, and those reading processes (37.7), still running as
/// the service ends (a session still connected, e.g. at a SIGTERM), taken from their sessions, to
/// stop.
async fn watches_left(state: &State) -> Vec<tokio::task::JoinHandle<()>> {
    let mut tasks = Vec::new();
    for session in state.apps.all() {
        let watching = session.watching.lock().await.take();
        tasks.extend(watching.map(|watching| watching.task));
        tasks.extend(session.take_resources());
    }
    tasks
}

/// Writes the line provenance store's changes every [`PROVENANCE_FLUSH`] (27.5).
async fn keep_provenance(state: Arc<State>) {
    let mut every = tokio::time::interval(PROVENANCE_FLUSH);
    // Stopped before an uninstall removes Hive's folder, so nothing is written after it.
    loop {
        every.tick().await;
        tokio::task::block_in_place(|| state.provenance.flush());
    }
}

/// Drops the texts of files marked seen that no mark names or that are past their age (37.12),
/// at start and every [`SEEN_SWEEP`].
async fn sweep_seen_texts(state: Arc<State>) {
    let mut every = tokio::time::interval(SEEN_SWEEP);
    loop {
        every.tick().await;
        tokio::task::block_in_place(|| state.seen.sweep());
    }
}

/// Stops a background task and waits until it has. One caught in blocking work
/// (`block_in_place`) finishes it and polls its next timer while the runtime still runs:
/// polling a timer once the runtime shuts down panics.
async fn stop(task: tokio::task::JoinHandle<()>) {
    task.abort();
    let _ = task.await;
}

/// The worktree of the app's files panel: the task watching it, and the ignored folders open
/// in its tree (14.2), which that task follows.
struct Watching {
    path: String,
    task: tokio::task::JoinHandle<()>,
    open: tokio::sync::watch::Sender<Vec<String>>,
}

/// The service's state. Lock order, when one task holds several: `terminals` → `agents` →
/// a session's `watching`. `agents` is held across slow work (placing an agent runs git, reading
/// a session log or a transcript), so a terminal's input and output never take an async lock
/// (9.13): they go through `inputs` and [`terminal::LastOutput`]. The std locks (`inputs`,
/// `sent`, `sessions` and each session's) are never held across an await.
struct State {
    /// The app connections' sessions (29.13a): the owner's, one or two (two only while
    /// sharing is on, D29.10), and the teammates'.
    apps: session::Sessions,
    /// The last session's id given.
    next_session: AtomicU64,
    /// The owner's keep time (26.15), from the owner's last app: how long the terminals are
    /// kept once no session is left (spike §4).
    owner_keep: std::sync::Mutex<Option<Duration>>,
    /// The terminals teammates opened (29.13b), by the service's id, until they exit: never
    /// any other session's, not even once their session ended (the orchestrator's default until
    /// 29.14).
    foreign: std::sync::Mutex<HashSet<u32>>,
    /// Every terminal open (29.14a), as `terminals` lists it.
    listed: std::sync::Mutex<
        std::collections::BTreeMap<u32, hive_protocol::multiplayer::SharedTerminal>,
    >,
    /// Every terminal id given while the service runs (29.14a): never given again.
    issued: std::sync::Mutex<HashSet<u32>>,
    /// Who drives each terminal, and the asks to (29.14b).
    drives: drive::Drives,
    /// The closed terminals held for their Undo (36.20).
    holds: hold::Holds,
    /// Claude's prompts open in the app (38.11).
    #[cfg(unix)]
    prompts: prompts::Prompts,
    /// Where the sessions list reads which `claude` runs: this machine's processes, else (tests)
    /// a `/proc`-shaped folder, never the real process table.
    procs_dir: Option<PathBuf>,
    /// Reads the processes the resources view shows (37.7; none on native Windows, D17.0), and
    /// which are its terminals'.
    table: Option<Arc<dyn procs::Table>>,
    terminal_keys: crate::resources::Keys,
    /// The terminals in the shared scope (29.14a, [`State::rescope`]).
    in_scope: std::sync::Mutex<HashSet<u32>>,
    /// Tells the service's life that a session ended (set by [`serve`]).
    life: std::sync::OnceLock<mpsc::Sender<Gone>>,
    /// Open terminals by the service's id, which is also the `HIVE_TERMINAL_ID`; each session
    /// knows them by its own channels ([`session::Channels`]).
    terminals: Mutex<HashMap<u32, Terminal>>,
    /// Each open terminal's input queue and output (for the app's acknowledgements), by channel.
    inputs: std::sync::Mutex<HashMap<u32, (terminal::Typing, terminal::Output)>>,
    /// The worktree each open terminal opened in, by channel, when it is one: a subagent's
    /// own worktree with a terminal of the human's is not only the subagent's (9.35).
    terminal_worktrees: std::sync::Mutex<HashMap<u32, String>>,
    /// Where each terminal with a ring (26.15) runs, by channel, for `terminals_kept` (26.16);
    /// its `offset` is read from the ring when sent.
    kept: std::sync::Mutex<HashMap<u32, hive_protocol::KeptTerminal>>,
    /// Detected agents by session id, with their terminal and state; followed by [`agents`].
    agents: Mutex<HashMap<String, Agent>>,
    /// Whether an app window is visible (each session's `view`): the health check waits while
    /// every one is hidden (D18.11).
    visible: tokio::sync::watch::Sender<bool>,
    bin_dir: PathBuf,
    projects: Projects,
    /// Claude Code's session logs of the followed projects.
    sessions: Sessions,
    settings: settings::Store,
    /// The themes as last read and what the apps were sent (30.5c); held while the folder is
    /// read again, so two reloads never send out of order. No terminal path takes it.
    themes: Mutex<crate::theme::folder::Sent>,
    /// `~/.hive/themes` (30.5c), beside the settings file; `None` on a remote service, which
    /// reads no themes (spike §3).
    themes_dir: Option<PathBuf>,
    /// The plugins as last read and what the apps were sent (31.2a); held while they are read
    /// again, so two reloads never send out of order. No terminal path takes it.
    plugins: Mutex<crate::plugins::Sent>,
    /// Held while the plugins are read again, so two reloads never send out of order; the read
    /// itself never holds [`State::plugins`], which a new app waits on.
    plugins_reload: Mutex<()>,
    /// `~/.hive/plugins` (31.2a), beside the settings file; `None` on a remote service, which
    /// has no plugins (spike §4.7).
    plugins_dir: Option<PathBuf>,
    /// The installs waiting for the user's answer (31.2i); held while `plugins.json` is
    /// changed, so two changes never write over each other.
    plugin_changes: Mutex<crate::plugins::install::Reviews>,
    /// The dev plugins' folders watched (31.2i), each by its task.
    plugin_watches: Mutex<std::collections::BTreeMap<PathBuf, tokio::task::JoinHandle<()>>>,
    /// Poked when a dev plugin's folder changed: the plugins are read again.
    plugins_poke: tokio::sync::Notify,
    /// The language servers of the plugins in use (31.2c), after the settings' own
    /// `code.servers` ([`State::code_view`]).
    plugin_servers: std::sync::Mutex<Vec<crate::code::discover::PluginServer>>,
    /// Whether the plugins were read once (31.2c): until then a new app's themes, a theme
    /// setting and a file's language server wait for them, at most [`PLUGINS_WAIT`].
    plugins_read: tokio::sync::watch::Sender<bool>,
    /// The one change of today's settings (38.21e), once the plugins were read.
    code_change: tokio::sync::watch::Sender<code_change::Change>,
    ports: Ports,
    /// The pull requests already offered for removing their worktree (17.27).
    offers: crate::offers::Offers,
    /// The files marked seen in each worktree's diff (27.1).
    seen: crate::seen::Seen,
    /// The review comments of each worktree (27.3).
    comments: crate::comments::Comments,
    /// The user's notes on worktrees and sessions (36.12).
    notes: crate::notes::Notes,
    /// Held from listing the notes to queuing them: two sends never pass each other.
    notes_sent: std::sync::Mutex<()>,
    /// The people the review comments of shared spaces mention (29.17).
    mentions: crate::mentions::Mentions,
    /// Held from listing a person's mentions to queuing them (29.17): two sends never pass each
    /// other, so an app's last list is the newest.
    mentions_sent: std::sync::Mutex<()>,
    /// What each person asked of the agents that wait for them (36.9), across restarts.
    reminders: crate::reminders::Reminders,
    /// The spaces the owner silenced (36.15), across restarts.
    silences: crate::silences::Silences,
    /// Held from changing or listing the silences to queuing them (36.15), as `mentions_sent`:
    /// an app's last `silences` is the newest, and each answer says what its request set.
    silences_sent: tokio::sync::Mutex<()>,
    /// The agents that stop together for one cause (36.11).
    bursts: std::sync::Mutex<crate::bursts::Bursts>,
    /// The alert rules' latest alerts with a tone or an OS notification (37.9).
    loud: std::sync::Mutex<crate::rules::Loud>,
    restore: Restore,
    /// The worktree statuses the apps have, so only changes are sent.
    sent: std::sync::Mutex<health::Sent>,
    /// The last `subagent_worktrees` sent, so only changes are sent.
    owned: std::sync::Mutex<Vec<String>>,
    /// Woken when the current space's projects change, so their registries are watched.
    refollow: tokio::sync::Notify,
    /// Woken when another space becomes the current one: as [`State::refollow`], and its
    /// worktrees get their health (D19.3); a project added or removed has its statuses
    /// already (R32.2.3).
    space_switched: tokio::sync::Notify,
    /// Woken when the app asks for the sessions, so the accounts' Claude folders are watched.
    sessions_follow: tokio::sync::Notify,
    /// Woken when an agent of Hive's terminals is detected or ends, so the list (its `running`)
    /// is sent again with the next burst of log changes.
    sessions_poke: tokio::sync::Notify,
    /// Held while [`State::worktrees_changed`] lists and sends.
    changing: Mutex<()>,
    /// The sessions whose logs are being moved for a resume (32.8q): one move of a session at
    /// a time, held until the move really ends ([`moved_within`]).
    moving: Moving,
    /// The user's `PATH` ([`wrapper::user_path`]), asked for when first needed (diagnostics,
    /// `gh`), never at start (9.20), and again, in the background, while no `claude` is on it.
    /// Once known, git and the scripts get it too ([`crate::login_path`], 17.5).
    user_path: tokio::sync::watch::Sender<Option<wrapper::UserPath>>,
    /// Whether the user's `PATH` is being asked for.
    asking_path: std::sync::atomic::AtomicBool,
    /// The pull requests lists fetched (9.31).
    pulls: crate::github::Lists,
    /// The Actions runs lists fetched (9.32).
    runs: crate::github::Lists,
    /// The usage windows `hive statusline` reported (12.1, 15.3; kept across restarts, 21.8),
    /// and the ones the app has.
    usage: Mutex<usage::Usage>,
    /// The tokens used by day, project and worktree (37.10), and the apps waiting for them.
    usage_history: crate::usage_history::UsageHistory,
    usage_asks: history::Asks,
    /// The power assertion held while agents work (17.17).
    awake: std::sync::Mutex<power::Awake>,
    /// Wakes the terminals' tick, asleep while [`State::ticking`] is false (19.3): a terminal
    /// opened, the usage sent.
    tick: tokio::sync::Notify,
    /// Why the old folders are still in use (22.1, [`crate::legacy::migrate`]), sent in
    /// `welcome` for the status bar.
    warning: Option<String>,
    /// Where Hive's things are, for uninstalling it (23.5); `None` without a `HOME`.
    places: Option<uninstall::Places>,
    /// Which session wrote each line (27.5).
    provenance: crate::provenance::Provenance,
    /// What to uninstall, once the app asked (`uninstall`): the service then ignores the app
    /// and ends ([`State::ending`]).
    uninstalling: std::sync::Mutex<Option<uninstall::Choice>>,
    /// Woken to end the service (an `uninstall`).
    ending: tokio::sync::Notify,
    /// The worktrees' snapshots at each agent turn (27.2).
    snapshots: Arc<crate::snapshot::Snapshots>,
    /// The archived worktrees (38.13), and who measures the others.
    archives: Arc<crate::archive::Archives>,
    measuring: Mutex<()>,
    /// Held while a `get_moved` is worked out (37.16): one at a time.
    moved_busy: Mutex<()>,
    /// Which worktrees would conflict (37.11).
    radar: crate::conflicts::Radar,
    /// What the apps were told of it, by project: what a new one is told.
    conflicts: Mutex<std::collections::BTreeMap<String, Vec<hive_protocol::WorktreeConflicts>>>,
    /// Sharing with teammates (29.12): its settings, the shared socket and who is connected.
    #[cfg(unix)]
    share: share::Share,
    /// Where each app is on a shared service, and what each was sent (29.15).
    presence: presence::Presence,
    /// Code intelligence's language servers (30.2a).
    code: crate::code::Manager,
    /// What drives them, and their statuses for the apps, until [`serve`] takes them.
    code_driver: std::sync::Mutex<
        Option<(
            crate::code::Driver,
            mpsc::UnboundedReceiver<crate::code::Out>,
        )>,
    >,
    /// The plugins' processes (31.2f): every call of a plugin's code goes through them.
    plugin_hosts: crate::plugins::host::Hosts,
    /// The language servers Hive downloads (38.21a), in `~/.hive/servers`.
    server_store: crate::servers::fetch::Servers,
    /// Each change of one, until [`serve`] takes them.
    servers_changed: Mutex<Option<mpsc::UnboundedReceiver<crate::servers::fetch::Changed>>>,
    /// What an app was told of Hive's list of plugins, and its installs (39.12f); the list itself
    /// is `server_store`'s.
    listing: listing::Listing,
    /// The plugins turned off for their crashes, until [`serve`] takes them.
    plugins_off: std::sync::Mutex<Option<mpsc::UnboundedReceiver<crate::plugins::host::TurnedOff>>>,
    /// The followed worktree the owner's app shows, for the plugins' events (31.2g).
    plugin_shown: std::sync::Mutex<Option<String>>,
    /// The plugin views and status items each app shows, and their renders (31.2h).
    plugin_views: std::sync::Mutex<crate::plugins::shown::Shown<std::sync::Weak<Session>>>,
}

/// An app connection's link (26.15): what its `hello` asked for.
#[derive(Default)]
struct Link {
    /// The app launch's id, so a new connection of it takes over this one.
    app_id: Option<String>,
    /// How long the terminals are kept once it drops without `bye {end: true}`; `None`: they
    /// end with it (#18).
    keep: Option<Duration>,
}

/// The sessions running in Hive's terminals when the app last closed.
struct Restore {
    /// Where they are kept between runs.
    file: PathBuf,
    /// Read at start, sent to the first app that connects.
    pending: Mutex<Vec<OpenSession>>,
}

/// How often the line provenance store writes what changed (27.5).
const PROVENANCE_FLUSH: Duration = Duration::from_secs(2);
/// How often the texts kept of files marked seen are looked through (37.12).
const SEEN_SWEEP: Duration = Duration::from_secs(3600);

/// How long a new app's themes, a theme setting and a file's language server wait for the
/// plugins' first read (31.2c).
const PLUGINS_WAIT: Duration = Duration::from_secs(1);

impl State {
    fn new(
        bin_dir: PathBuf,
        projects: Projects,
        sessions: Sessions,
        settings: settings::Store,
        ports: Ports,
        offers: crate::offers::Offers,
        restore: Restore,
    ) -> Self {
        // Hive's folder in production (`with_snapshots`), the test's folder in tests.
        let bin_dir_snapshots = bin_dir.join("snapshots");
        let bin_dir_archives = bin_dir.join("archives");
        let bin_dir_radar = bin_dir.join("radar");
        #[cfg(unix)]
        let restore_file = restore.file.clone();
        let (statuses, code_statuses) = mpsc::unbounded_channel();
        let (code, code_driver) = crate::code::Manager::system(statuses);
        // `hive-plugins` beside this program (31.2f), in the app bundle as in a build.
        let program = crate::plugins::host::program();
        let program = program.unwrap_or_default();
        let (plugin_hosts, plugins_off) =
            crate::plugins::host::Hosts::new(crate::plugins::host::Config::new(program.clone()));
        // The list the plugins and their servers follow (39.12f), read by the same program.
        let list = crate::plugins::listed::lists::file(settings.file());
        let (lists, lists_changed) =
            crate::plugins::listed::lists::Lists::new(list, program.clone());
        let (server_store, servers_changed) = crate::servers::fetch::Servers::new(
            crate::servers::store::Store::new(crate::servers::store::dir(settings.file())),
            lists,
            crate::servers::fetch::Config::new(program),
        );
        #[cfg(unix)]
        let table: Option<Arc<dyn procs::Table>> = Some(Arc::new(procs::SystemTable));
        #[cfg(windows)]
        let table: Option<Arc<dyn procs::Table>> = None;
        let settings_themes = settings.file().with_file_name("themes");
        let settings_plugins = crate::plugins::dir(settings.file());
        // The user's own layout from the start, before the plugins are read (31.2e).
        let plugins = crate::plugins::Sent::new(&settings.get().0.layout.0);
        let spaces: HashSet<String> =
            (projects.space_choices().into_iter().map(|space| space.id)).collect();
        Self {
            apps: Default::default(),
            next_session: AtomicU64::new(0),
            owner_keep: Default::default(),
            foreign: Default::default(),
            listed: Default::default(),
            issued: Default::default(),
            drives: Default::default(),
            holds: Default::default(),
            #[cfg(unix)]
            prompts: Default::default(),
            in_scope: Default::default(),
            procs_dir: None,
            terminal_keys: self::resources::keys(table.as_deref(), &bin_dir),
            table,
            life: Default::default(),
            terminals: Mutex::new(HashMap::new()),
            inputs: Default::default(),
            terminal_worktrees: Default::default(),
            kept: Default::default(),
            agents: Mutex::new(HashMap::new()),
            visible: tokio::sync::watch::Sender::new(true),
            bin_dir,
            projects,
            sessions,
            settings,
            themes: Default::default(),
            themes_dir: Some(settings_themes),
            plugins: Mutex::new(plugins),
            plugins_reload: Default::default(),
            plugins_dir: Some(settings_plugins),
            plugin_changes: Default::default(),
            plugin_watches: Default::default(),
            plugins_poke: Default::default(),
            plugin_servers: Default::default(),
            plugins_read: tokio::sync::watch::Sender::new(false),
            code_change: Default::default(),
            ports,
            offers,
            // In Hive's folder, with the open sessions: `<data>/seen.json`.
            seen: crate::seen::Seen::new(restore.file.with_file_name("seen.json")),
            comments: crate::comments::Comments::new(restore.file.with_file_name("comments.json")),
            notes: crate::notes::Notes::new(restore.file.with_file_name("notes.json")),
            notes_sent: std::sync::Mutex::default(),
            mentions: crate::mentions::Mentions::load(restore.file.with_file_name("mentions.json")),
            mentions_sent: std::sync::Mutex::default(),
            reminders: crate::reminders::Reminders::load(
                restore.file.with_file_name("reminders.json"),
                crate::hook::now_ms(),
            ),
            silences_sent: tokio::sync::Mutex::default(),
            usage_history: crate::usage_history::UsageHistory::new(
                restore.file.with_file_name("usage-history.json"),
            ),
            usage_asks: Default::default(),
            silences: crate::silences::Silences::load(
                restore.file.with_file_name("silences.json"),
                crate::hook::now_ms(),
                |space| spaces.contains(space),
            ),
            bursts: Default::default(),
            loud: Default::default(),
            restore,
            sent: Default::default(),
            owned: Default::default(),
            refollow: Default::default(),
            space_switched: Default::default(),
            sessions_follow: Default::default(),
            sessions_poke: Default::default(),
            changing: Mutex::new(()),
            moving: Default::default(),
            user_path: tokio::sync::watch::Sender::new(None),
            asking_path: Default::default(),
            pulls: Default::default(),
            runs: Default::default(),
            usage: Default::default(),
            awake: std::sync::Mutex::new(power::Awake::new(None)),
            tick: Default::default(),
            warning: None,
            places: None,
            provenance: Default::default(),
            uninstalling: Default::default(),
            ending: Default::default(),
            snapshots: Arc::new(crate::snapshot::Snapshots::new(bin_dir_snapshots)),
            archives: Arc::new(crate::archive::Archives::new(bin_dir_archives)),
            measuring: Mutex::new(()),
            moved_busy: Mutex::new(()),
            radar: crate::conflicts::Radar::new(bin_dir_radar),
            conflicts: Default::default(),
            // Never shared but by `run` (a remote Linux service); in tests, Hive's folder is
            // the test's.
            #[cfg(unix)]
            share: share::Share::new(
                crate::sharing::Store::load(restore_file.with_file_name("sharing.json")),
                Arc::new(crate::sharing::System),
                crate::sharing::root(|key| std::env::var_os(key)),
                false,
            ),
            presence: Default::default(),
            code,
            code_driver: std::sync::Mutex::new(Some((code_driver, code_statuses))),
            plugin_hosts,
            server_store,
            listing: listing::Listing::new(lists_changed),
            servers_changed: Mutex::new(Some(servers_changed)),
            plugins_off: std::sync::Mutex::new(Some(plugins_off)),
            plugin_shown: Default::default(),
            plugin_views: Default::default(),
        }
    }

    fn uninstalling(&self) -> std::sync::MutexGuard<'_, Option<uninstall::Choice>> {
        self.uninstalling
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What uninstalling with `choice` removes (nothing without a `HOME`).
    fn uninstall_plan(&self, choice: &uninstall::Choice) -> uninstall::Plan {
        (self.places.as_ref())
            .map_or_else(Default::default, |places| uninstall::plan(places, choice))
    }

    /// Removes what uninstalling with `choice` removes; what could not go. A turn or a run of the
    /// radar still queued would make its folder again.
    fn uninstall(&self, choice: &uninstall::Choice) -> Vec<hive_protocol::UninstallFailure> {
        self.snapshots.leave();
        self.radar.leave();
        self.archives.leave();
        let plan = self.uninstall_plan(choice);
        (self.places.as_ref()).map_or_else(Vec::new, |places| {
            uninstall::remove(&plan, &places.paths, &uninstall::System)
        })
    }

    /// Keeps the turn snapshots in `snapshots` (27.2).
    fn with_snapshots(mut self, snapshots: crate::snapshot::Snapshots) -> Self {
        self.snapshots = Arc::new(snapshots);
        self
    }

    /// Keeps the archived worktrees in `archives` (38.13).
    fn with_archives(mut self, archives: crate::archive::Archives) -> Self {
        self.archives = Arc::new(archives);
        self
    }

    /// Compares the worktrees in `radar`'s stores (37.11).
    fn with_radar(mut self, radar: crate::conflicts::Radar) -> Self {
        self.radar = radar;
        self
    }

    /// The plugins' processes run by `config` (tests).
    #[cfg(all(test, unix))]
    fn with_plugin_hosts(mut self, config: crate::plugins::host::Config) -> Self {
        let (hosts, off) = crate::plugins::host::Hosts::new(config);
        self.plugin_hosts = hosts;
        self.plugins_off = std::sync::Mutex::new(Some(off));
        self
    }

    /// The language servers of `servers` (tests), with what tells their changes.
    #[cfg(all(test, unix))]
    fn with_servers(
        mut self,
        (servers, changed): (
            crate::servers::fetch::Servers,
            mpsc::UnboundedReceiver<crate::servers::fetch::Changed>,
        ),
        lists: mpsc::UnboundedReceiver<crate::plugins::listed::lists::Changed>,
    ) -> Self {
        self.server_store = servers;
        self.listing = listing::Listing::new(lists);
        self.servers_changed = Mutex::new(Some(changed));
        self
    }

    /// Holds `power`'s assertion while agents work (17.17); none without it.
    fn with_power(mut self, power: Option<Box<dyn power::Power>>) -> Self {
        self.awake = std::sync::Mutex::new(power::Awake::new(power));
        self
    }

    /// The processes the sessions list reads: this machine's, or (tests) `dir`'s.
    fn procs(&self) -> procs::Source<'_> {
        match &self.procs_dir {
            Some(dir) => procs::Source::Dir(dir),
            None => procs::Source::System,
        }
    }

    /// Starts from `usage`'s windows, kept across restarts (21.8).
    fn with_usage(mut self, usage: usage::Usage) -> Self {
        self.usage = Mutex::new(usage);
        self
    }

    /// Asks for the user's `PATH` in the background, unless it is already being asked for.
    fn ask_user_path(self: &Arc<Self>) {
        if self.asking_path.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = self.clone();
        tokio::spawn(async move {
            let var = std::env::var_os;
            #[cfg(unix)]
            let shell = Some(wrapper::path_shell());
            // No shell config changes it on Windows: the service's is the user's.
            #[cfg(windows)]
            let shell = None;
            let (home, timeout) = (var(crate::dirs::HOME), wrapper::SHELL_TIMEOUT);
            let path = wrapper::user_path(shell, var("PATH"), home, timeout).await;
            // Done before the answer wakes anyone waiting for it.
            state.asking_path.store(false, Ordering::SeqCst);
            // Every program the service starts from now on gets it (17.5).
            crate::login_path::set(path.path.clone());
            state.user_path.send_replace(Some(path));
        });
    }

    /// The user's `PATH`: asked for the first time it is needed, then the last answer.
    async fn users_path(self: &Arc<Self>) -> OsString {
        let path = self.users_path_known().await;
        path.map(|path| path.path).unwrap_or_default()
    }

    /// [`State::users_path`], with whether the user's shell said it.
    async fn users_path_known(self: &Arc<Self>) -> Option<wrapper::UserPath> {
        let mut known = self.user_path.subscribe();
        let unknown = known.borrow().is_none();
        if unknown {
            self.ask_user_path();
        }
        let path = known.wait_for(Option::is_some).await.ok();
        path.and_then(|path| path.clone())
    }

    /// The user's `PATH`, asked for again: it may have changed since.
    async fn users_path_now(self: &Arc<Self>) -> OsString {
        let mut known = self.user_path.subscribe();
        known.mark_unchanged();
        self.ask_user_path();
        // The sender is this state's: it is never gone.
        let _ = known.changed().await;
        let path = known.borrow().clone();
        path.map(|path| path.path).unwrap_or_default()
    }

    /// The real `claude` the user's terminals would run (waits only for the user's first
    /// `PATH`). None found: the `PATH` is asked for again, for the next time.
    async fn user_claude(self: &Arc<Self>) -> Option<PathBuf> {
        let path = self.users_path().await;
        let claude = wrapper::real_claude(Some(&path), &self.bin_dir);
        if claude.is_none() {
            self.ask_user_path();
        }
        claude
    }

    /// The folder every Claude account shares (21.9), beside the bin folder in Hive's data.
    fn shared_dir(&self) -> PathBuf {
        self.bin_dir.with_file_name(crate::shared::FOLDER)
    }

    fn sent(&self) -> std::sync::MutexGuard<'_, health::Sent> {
        self.sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn inputs(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<u32, (terminal::Typing, terminal::Output)>> {
        self.inputs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<u32, hive_protocol::KeptTerminal>> {
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The one place the followed projects' worktrees are known to have changed outside
    /// Hive's own requests: a worktree hook, or git's registry (9.36). Each session gets the
    /// projects again, with health, unless they are what it has (both saw the same change);
    /// a teammate's, those of the shared spaces only. Only the projects `changed` names are
    /// listed and checked again (R32.2.4); the current space's others carry the statuses last
    /// sent, which the health tick keeps current.
    async fn worktrees_changed(&self, changed: Changed) {
        // One change at a time, so the second of two at once sees what the first sent.
        let _turn = self.changing.lock().await;
        let sessions = self.apps.all();
        let scope = self.scope(&sessions);
        let reply = tokio::task::block_in_place(|| {
            let fresh = match changed {
                Changed::Every => {
                    self.projects.forget();
                    None
                }
                Changed::Roots(mut ids) => {
                    ids.iter().for_each(|id| self.projects.forget_one(id));
                    // Those git could not list try again, as at any change before.
                    ids.extend(self.projects.forget_failed());
                    Some(ids)
                }
            };
            let projects = self.projects.list();
            // A worktree removed, a project no longer followed: its language servers end.
            let followed = (projects.iter())
                .flat_map(|p| std::iter::once(&p.path).chain(p.worktrees.iter().map(|w| &w.path)))
                .cloned()
                .collect();
            self.code.retain(&followed);
            let unknown: Vec<_> = (sessions.iter())
                .filter(|s| !s.known(&s.view(&projects, scope.as_ref())))
                .collect();
            if unknown.is_empty() {
                return None;
            }
            let mut reply = Control::Projects { projects };
            let all = unknown.len() == sessions.len();
            self.with_health_of(&mut reply, all, fresh.as_ref());
            Some((reply, unknown))
        });
        if let Some((reply, unknown)) = reply {
            for session in unknown {
                session.reply(0, &reply, scope.as_ref());
            }
        }
    }

    /// What a `WorktreeCreate` or `WorktreeRemove` hook changed (R32.2.4): the project of the
    /// first of `places` (its worktree, then the agent's `cwd`) that a followed repository
    /// holds; every project when none does. Lists the projects not known yet (git).
    fn hooked(&self, places: &[Option<String>]) -> Changed {
        let projects = self.projects.list();
        let holder = |place: &String| {
            // A worktree removed is no folder any more: its path, as listed.
            let listed = (projects.iter()).find(|p| p.worktrees.iter().any(|w| &w.path == place));
            listed.or_else(|| projects::holder(&projects, Path::new(place)).map(|(p, _)| p))
        };
        let found = places.iter().flatten().find_map(holder);
        let Some(found) = found.filter(|p| !p.group) else {
            return Changed::Every;
        };
        // Every project of that repository (one followed twice), as the registry maps its
        // git dir: the same main worktree.
        let main = |p: &Project| (p.worktrees.iter().find(|w| w.main)).map(|w| w.path.clone());
        let same = |p: &&Project| main(p).is_some() && main(p) == main(found);
        let ids = projects.iter().filter(same).map(|p| p.id.clone());
        Changed::Roots(ids.chain([found.id.clone()]).collect())
    }

    /// Gives the worktrees of the projects in a reply their status (git, so on a blocking
    /// thread). A list of every space's projects gets only the current space's (D19.3): no
    /// view shows another's, which a space switch refreshes. Each session notes the projects
    /// it is sent as it is sent them ([`Session::reply`]); the statuses are noted as the apps'
    /// only when the reply goes to `all` of them, so none misses a status it was not sent.
    fn with_health(&self, reply: &mut Control, all: bool) {
        self.with_health_of(reply, all, None);
    }

    /// [`State::with_health`]; with `fresh`, the current space's projects not in it whose
    /// every worktree had a status sent get those instead (R32.2.4), with no git run.
    fn with_health_of(&self, reply: &mut Control, all: bool, fresh: Option<&BTreeSet<String>>) {
        let (projects, every) = match reply {
            Control::Projects { projects } => (projects.as_mut_slice(), true),
            Control::ProjectAdded { project }
            | Control::ProjectCreated { project, .. }
            | Control::WorktreeCreated { project, .. }
            | Control::WorktreeRemoved { project, .. }
            | Control::WorktreeRenamed { project, .. }
            | Control::BroughtBack { project, .. } => (std::slice::from_mut(project), false),
            _ => return,
        };
        // The owner's current space's, and each teammate's selected one's (29.13b).
        let selected: Vec<String> = (self.apps.all().iter()).filter_map(|s| s.space()).collect();
        let mut checked = Vec::new();
        for project in projects.iter_mut() {
            let shown = |space: &String| self.projects.in_space(project, space);
            let current = self.projects.in_current(project);
            let wanted = !every || current || selected.iter().any(shown);
            // Unchanged, and kept current by the tick (only the current space's is).
            let kept = fresh.is_some_and(|fresh| !fresh.contains(&project.id)) && current;
            if wanted && !(kept && self.last_sent(project)) {
                checked.push(project);
            }
        }
        health::fill(checked);
        if all {
            projects.iter().for_each(|project| self.note_sent(project));
        }
    }

    /// Gives `project`'s worktrees the statuses last sent, when every one had one: whether it
    /// did (else nothing changes).
    fn last_sent(&self, project: &mut Project) -> bool {
        let sent = self.sent();
        let known: Option<Vec<_>> = (project.worktrees.iter())
            .map(|w| sent.get(&w.path))
            .collect();
        let Some(known) = known else {
            return false;
        };
        for (w, status) in project.worktrees.iter_mut().zip(known) {
            w.status = status;
        }
        true
    }

    /// The statuses of `project`'s worktrees are the apps' from now on.
    fn note_sent(&self, project: &Project) {
        let mut sent = self.sent();
        for w in &project.worktrees {
            sent.changed(&w.path, &w.status);
        }
    }

    fn listed(
        &self,
    ) -> std::sync::MutexGuard<
        '_,
        std::collections::BTreeMap<u32, hive_protocol::multiplayer::SharedTerminal>,
    > {
        self.listed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn in_scope(&self) -> std::sync::MutexGuard<'_, HashSet<u32>> {
        self.in_scope
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn issued(&self) -> std::sync::MutexGuard<'_, HashSet<u32>> {
        self.issued
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the service is shared now (29.12; never on Windows).
    fn shared_now(&self) -> bool {
        #[cfg(unix)]
        return self.shared();
        #[cfg(windows)]
        return false;
    }

    /// Who `session` is, by name: a teammate's display name (the Sharing list's), or the owner's
    /// login.
    fn name_of(&self, session: &Session) -> String {
        match &session.who {
            Some(guest) => guest.display.clone(),
            None => self.owner_author().login,
        }
    }

    /// Who `session` is, by login: a teammate's, or the owner's own.
    fn login_of(&self, session: &Session) -> String {
        match &session.who {
            Some(guest) => guest.name.clone(),
            None => self.owner_author().login,
        }
    }

    fn foreign(&self) -> std::sync::MutexGuard<'_, HashSet<u32>> {
        self.foreign
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The git author of what a teammate's `session` commits (D29.2): their Sharing entry's
    /// name and e-mail, set last so they win over the space's; none for the owner's.
    fn git_author(&self, session: &Session) -> Vec<(&'static str, String)> {
        #[cfg(unix)]
        let author = (session.guest()).map(|guest| self.share.store.git_author_env(guest));
        #[cfg(windows)]
        let author = session.who.as_ref().map(|_| Vec::new());
        author.unwrap_or_default()
    }

    /// Who writes `session`'s comments (29.17): the teammate the kernel said, or the owner by
    /// their login (`Share.owner`; the service's user on Windows), never a name the app sends
    /// (spike §8).
    fn author(&self, session: &Session) -> crate::comments::Author {
        match &session.who {
            Some(guest) => crate::comments::Author::person(&guest.name, &guest.display),
            None => self.owner_author(),
        }
    }

    /// The owner as an author: their login, with no display name.
    fn owner_author(&self) -> crate::comments::Author {
        #[cfg(unix)]
        return crate::comments::Author::person(self.share.owner(), "");
        #[cfg(windows)]
        return crate::comments::author();
    }

    /// Who `session` is when it asks to change a comment (29.17).
    fn asking(&self, session: &Session) -> crate::comments::Asking {
        let login = self.author(session).login;
        // The owner's comments of before 29.17 are the service's user's (`USER`).
        let before = crate::comments::author().login;
        let also = (session.owner() && before != login).then_some(before);
        crate::comments::Asking {
            login,
            owner: session.owner(),
            also,
        }
    }

    /// Whose seen marks `session`'s `changes` carry (29.17), and whose are counted: the owner's
    /// and those of the people on the Sharing list now.
    fn marking(&self, session: &Session) -> crate::seen::Marking {
        crate::seen::Marking {
            guest: session.who.as_ref().map(|guest| guest.name.clone()),
            owner: self.owner_author().login,
            people: self.listed_people(),
        }
    }

    /// The logins on the Sharing list now (none on Windows, never shared).
    fn listed_people(&self) -> Vec<String> {
        #[cfg(unix)]
        return (self.share.store.get().people.into_iter())
            .map(|person| person.login)
            .collect();
        #[cfg(windows)]
        return Vec::new();
    }

    /// Whether at most one app is connected: a reply to it goes to every app.
    fn alone(&self) -> bool {
        self.apps.lock().len() <= 1
    }

    /// Sends `worktree_status` for every worktree of the current space (D19.3) whose status is
    /// not the one the app has.
    async fn refresh_health(&self) {
        let changed =
            tokio::task::block_in_place(|| self.health_changed(&self.projects.current(), None));
        for message in changed {
            self.to_app(0, &message).await;
        }
    }

    /// The `worktree_status` of every worktree of `projects` (only the one at `only`, when
    /// given, with its changed files when counted) whose status is not the one the app has.
    fn health_changed(
        &self,
        projects: &[Project],
        only: Option<(&str, Option<changes::Totals>)>,
    ) -> Vec<Control> {
        let shared: Vec<&Project> = projects.iter().collect();
        let mut changed = Vec::new();
        for (_, _, w, status) in health::statuses(&shared, only) {
            self.radar.noted(&w.path, &status);
            if self.sent().changed(&w.path, &status) {
                let path = w.path.clone();
                changed.push(Control::WorktreeStatus { path, status });
            }
        }
        changed
    }

    /// What the shared spaces hold, when a teammate's session is among `sessions` (only they
    /// need it).
    fn scope(&self, sessions: &[Arc<Session>]) -> Option<Scope> {
        self.scope_if(sessions.iter().any(|s| !s.owner()))
    }

    /// What the shared spaces hold, when `needed`.
    fn scope_if(&self, needed: bool) -> Option<Scope> {
        needed.then(|| self.shared_scope())
    }

    /// What the shared spaces hold now.
    fn shared_scope(&self) -> Scope {
        Scope::new(&self.projects.every_space(), &self.shared_spaces())
    }

    /// The ids of the spaces shared with teammates (29.12); none on Windows.
    fn shared_spaces(&self) -> Vec<String> {
        #[cfg(unix)]
        return self.share.spaces();
        #[cfg(windows)]
        return Vec::new();
    }

    /// Sends a message of the service's terminal `channel` (0: of the service) to every session:
    /// the shared state (spike §4), each session as it may see it ([`Session::deliver`]). Of a
    /// closed terminal held for its Undo (36.20), only its badge, kept by its app.
    async fn to_app(&self, channel: u32, message: &Control) {
        if self.holds.has(channel) && !matches!(message, Control::Badge { .. }) {
            return;
        }
        let sessions = self.apps.all();
        let scope = self.scope(&sessions);
        let taken = self.held_terminals(&sessions);
        for session in &sessions {
            let message = self.with_rights(session, message);
            session.deliver(channel, &message, (scope.as_ref(), &taken));
        }
        self.presence_after(message);
        self.health_after(message);
    }

    /// `message` went to the apps: a worktree's status sent is the one a teammate's project
    /// list gives from then on (29.18), never an older one read before.
    fn health_after(&self, message: &Control) {
        #[cfg(unix)]
        if let Control::WorktreeStatus { path, status } = message {
            self.share
                .health_sent(path, status, std::time::Instant::now());
        }
        #[cfg(windows)]
        let _ = message;
    }

    /// The terminals some of `sessions` has, and the teammates' (29.13b): only theirs get its
    /// messages.
    fn held_terminals(&self, sessions: &[Arc<Session>]) -> HashSet<u32> {
        let mut taken: HashSet<u32> = (sessions.iter())
            .flat_map(|s| s.channels().mapped().collect::<Vec<_>>())
            .collect();
        taken.extend(self.foreign().iter().copied());
        taken
    }

    /// `message` as `session` gets it: a worktree's comments each with what it may do to them
    /// (29.17), a teammate's without those on a file in `.git` (R32.5.3: their lines are of a
    /// file it may not read); anything else as it is.
    fn with_rights<'m>(&self, session: &Session, message: &'m Control) -> Cow<'m, Control> {
        let Control::Comments { path, comments } = message else {
            return Cow::Borrowed(message);
        };
        let by = self.asking(session);
        let mut comments = comments.clone();
        comments.retain(|c| by.sees(c));
        by.rights(&mut comments);
        Cow::Owned(Control::Comments {
            path: path.clone(),
            comments,
        })
    }

    /// Answers a request of `session`'s on its own `channel`: to it only.
    fn reply(&self, session: &Session, channel: u32, message: &Control) {
        let scope = self.scope_if(!session.owner());
        let rights = self.with_rights(session, message);
        session.reply(channel, &rights, scope.as_ref());
        self.presence_after(message);
        self.health_after(message);
    }

    /// The answer to a request of `session`'s that changed what every session has (the spaces,
    /// the settings, the Sharing settings, a worktree's comments): to every session (each as it
    /// may see it), so a change one app made shows in the others; a refusal to it only.
    async fn changed(&self, session: &Session, message: &Control) {
        match message {
            Control::Spaces { .. }
            | Control::Settings { .. }
            | Control::Sharing { .. }
            | Control::Comments { .. } => self.to_app(0, message).await,
            _ => self.reply(session, 0, message),
        }
        // What the shared spaces hold may have changed: so may the terminals teammates watch
        // (29.14a).
        if matches!(message, Control::Spaces { .. }) {
            self.terminals_changed().await;
        }
    }

    /// Whether the terminal `channel` (the service's id) is in view in a focused app window.
    fn watches(&self, channel: u32) -> bool {
        !self.watchers(channel).is_empty()
    }

    /// The settings, then why the settings file was ignored, if it was, to `session`.
    async fn send_settings(&self, session: &Session) {
        let (settings, warning) = self.settings.get();
        self.reply(session, 0, &self.settings.message(settings));
        if let Some(message) = warning {
            self.reply(session, 0, &Control::SettingsFailed { message });
        }
    }

    /// The themes folder, or why there is none (a remote service).
    fn themes_dir(&self) -> Result<PathBuf, String> {
        let remote = || "Themes are this Mac's: a remote host has none".to_owned();
        self.themes_dir.clone().ok_or_else(remote)
    }

    /// The themes, then the theme to show, to `session` (after the settings); nothing from a
    /// remote service.
    async fn send_themes(&self, session: &Session) {
        // A plugin's theme set in the settings is not shown as missing while they are read.
        self.plugins_settled().await;
        let sent = self.themes.lock().await;
        let local = self.themes_dir.is_some();
        for message in sent.messages().into_iter().filter(|_| local) {
            self.reply(session, 0, message);
        }
    }

    /// Reads the themes folder and the plugins' themes again, off the runtime's threads, and
    /// sends every app what changed.
    async fn reload_themes(&self) {
        let mut sent = self.themes.lock().await;
        let Ok(dir) = self.themes_dir() else { return };
        // Under the themes' lock, so the last read has the last plugins (31.2c).
        let plugins = self.plugins.lock().await.catalog().themes();
        let read =
            tokio::task::spawn_blocking(move || crate::theme::Catalog::read_with(&dir, &plugins));
        // A read that panicked keeps the catalog as it was.
        self.themes_changed(&mut sent, read.await.ok()).await;
    }

    /// Sends every app what changed of the themes (`catalog`: the folder read again) with the
    /// settings in use.
    async fn themes_changed(
        &self,
        sent: &mut crate::theme::folder::Sent,
        catalog: Option<crate::theme::Catalog>,
    ) {
        if self.themes_dir.is_none() {
            return;
        }
        let appearance = self.settings.get().0.appearance;
        for message in sent.update(catalog, &appearance) {
            self.to_app(0, &message).await;
        }
    }

    /// The plugins, their problems, then the layout, to `session` (after the themes); nothing
    /// from a remote service.
    async fn send_plugins(&self, session: &Session) {
        let sent = self.plugins.lock().await;
        let local = self.plugins_dir.is_some();
        if local {
            self.reply(session, 0, &self.withdrawals());
        }
        for message in sent.messages().into_iter().filter(|_| local) {
            self.reply(session, 0, message);
        }
    }

    /// Reads the plugins again (the folder and `plugins.json`), off the runtime's threads, and
    /// sends every app what changed; a remote service has none. When the commands of the
    /// plugins in use changed, the settings follow, their keymap's problems checked again
    /// (31.2d). Their servers are kept for the files opened next, and their themes are read
    /// again when those changed (31.2c).
    async fn reload_plugins(self: &Arc<Self>) {
        let Some(dir) = self.plugins_dir.clone() else {
            return;
        };
        let _reloading = self.plugins_reload.lock().await;
        let file = dir.with_extension("json");
        let servers = self.server_store.clone();
        let read = tokio::task::spawn_blocking(move || {
            let (installed, _) = crate::plugins::store::Installed::load(&file);
            // Those the list installed may have a server of it too (39.12f).
            servers.follow(installed.listed());
            let offers = (
                servers.all(),
                installed.offered,
                installed.languages_changed,
            );
            (crate::plugins::Catalog::read(&dir, &file), offers)
        });
        let mut change = false;
        let read = read
            .await
            .ok()
            .map(|(catalog, (servers, offered, changed))| {
                // Before the servers follow the plugins: what the editor's line may offer (38.21d),
                // and what the projects' answers mean (38.21e).
                self.code.set_offers(servers, offered);
                change = self.code_change_due(changed);
                catalog
            });
        self.plugins_changed(read).await;
        if change {
            tokio::spawn(self.clone().change_code());
        }
        // Read once (or failed): nothing waits for them any longer.
        self.plugins_read.send_replace(true);
    }

    /// Takes the plugins read again (`None`: a read that panicked keeps the catalog as it
    /// was): every app gets what changed, the settings, servers and themes follow (31.2c), and a
    /// plugin turned off, removed or changed (a new version, new grants) runs again only on its
    /// next call, as it is now (31.2f).
    async fn plugins_changed(self: &Arc<Self>, catalog: Option<crate::plugins::Catalog>) {
        let Some(mut catalog) = catalog else { return };
        // Its dev plugins' folders are watched, so their edits are read again (31.2i).
        self.watch_dev_plugins(catalog.watched()).await;
        catalog.set_stopped(&self.plugin_hosts.turned_off());
        catalog.set_withdrawn(&self.server_store.lists().list());
        let (themes, servers) = (catalog.themes(), catalog.servers());
        let languages = catalog.languages().clone();
        let mut sent = self.plugins.lock().await;
        let before = sent.catalog().clone();
        let themed = before.themes() != themes;
        self.send_plugins_catalog(&mut sent, catalog).await;
        let now = sent.catalog();
        // The plugins that changed (on, off, removed, a new version or grants).
        let ids = (before.plugins().iter().chain(now.plugins())).map(|p| p.info.id.clone());
        let changed: std::collections::BTreeSet<String> =
            ids.filter(|id| before.find(id) != now.find(id)).collect();
        let moved =
            (changed.iter()).any(|id| !crate::plugins::only_stopped(before.find(id), now.find(id)));
        let keep = |id: &str| {
            let plugin = now.find(id).filter(|plugin| plugin.enabled().is_some());
            plugin.is_some_and(|plugin| before.find(id) == Some(plugin))
        };
        self.plugin_hosts.retain(keep, moved);
        // Their views are rendered again as each is now (31.2h).
        drop(sent);
        for id in changed {
            self.refresh_views(&id, None);
        }
        // The servers follow at once: one whose plugin or grant is gone stops, and is never
        // started again (`code::Manager::settings_changed`).
        *self.plugin_servers_held() = servers;
        self.code.set_languages(languages);
        self.code_settings();
        // And their caches, at the service's start too (38.21b2).
        self.keep_code_caches().await;
        if themed {
            self.reload_themes().await;
        }
    }

    /// Takes `catalog` as the plugins: every app gets what changed, and the settings too when
    /// the commands of the plugins in use changed (31.2d).
    async fn send_plugins_catalog(
        &self,
        sent: &mut crate::plugins::Sent,
        catalog: crate::plugins::Catalog,
    ) {
        // Read under the lock, as `relayout` does: the last one sent has the latest layout
        // (31.2e).
        let user = self.settings.get().0.layout;
        for message in sent.update(catalog, &user.0) {
            self.to_app(0, &message).await;
        }
        if self.settings.set_plugin_commands(sent.catalog().commands()) {
            let settings = self.settings.message(self.settings.get().0);
            self.to_app(0, &settings).await;
        }
    }

    /// Sends every app the layout when the settings' own `layout` changed it (31.2e); a remote
    /// service has none.
    async fn relayout(&self) {
        if self.plugins_dir.is_none() {
            return;
        }
        let mut sent = self.plugins.lock().await;
        let user = self.settings.get().0.layout;
        if let Some(message) = sent.relayout(&user.0) {
            self.to_app(0, &message).await;
        }
    }

    /// Answers `run_plugin_command` (31.2d): the command of a plugin in use runs in its code
    /// (31.2f, `context` where the user is); `plugin_command_failed` says why it did not run.
    async fn run_plugin_command(
        &self,
        session: &Session,
        (plugin, command): (String, String),
        context: hive_protocol::plugin::host::PluginContext,
    ) {
        // Where the user is, as this service knows it (31.2g): never taken on the app's word.
        let found = match self.plugin_place(&context, "the command runs") {
            Ok(()) => self.plugin_command(&plugin, &command).await,
            Err(why) => Err(why),
        };
        self.run_plugin_code(session, (plugin, command), context, found)
            .await;
    }

    /// Runs the command `found` (its code, and the plugins' changes when it was found), unless
    /// the plugins changed since (31.2m); `plugin_command_failed` says why it did not run.
    async fn run_plugin_code(
        &self,
        session: &Session,
        (plugin, command): (String, String),
        context: hive_protocol::plugin::host::PluginContext,
        found: Result<(crate::plugins::host::Code, u64), String>,
    ) {
        let message = match found {
            Err(message) => message,
            Ok((code, seen)) => {
                let call = hive_protocol::plugin::host::PluginCall::RunCommand {
                    command: command.clone(),
                    context,
                };
                match self.plugin_hosts.call_at(&code, call, Some(seen)).await {
                    Ok(_) => return,
                    Err(failure) => failure.to_string(),
                }
            }
        };
        let failed = Control::PluginCommandFailed {
            plugin,
            command,
            message,
        };
        self.reply(session, 0, &failed);
    }

    /// Waits until the plugins were read once, at most [`PLUGINS_WAIT`] (a dev plugin's folder
    /// on a mount that no longer answers never holds anything longer), and only the first time:
    /// a wait that ran out marks them settled, so nothing waits again; at once on a remote
    /// service, which has none.
    async fn plugins_settled(&self) {
        if self.plugins_dir.is_none() {
            return;
        }
        let mut read = self.plugins_read.subscribe();
        let waited = tokio::time::timeout(PLUGINS_WAIT, read.wait_for(|read| *read)).await;
        if waited.is_err() {
            self.plugins_read.send_replace(true);
        }
    }

    /// The settings as code intelligence uses them: `code.servers` with the plugins' servers
    /// after the user's own (31.2c, `discover::view`), and the projects' answers as they mean
    /// since they were changed (38.21e).
    fn code_view(&self) -> hive_protocol::Settings {
        let (mut settings, _) = self.settings.get();
        let plugins = self.plugin_servers_held();
        settings.code = crate::code::discover::view(&settings.code, &plugins);
        match self.code_changed() {
            true => crate::code::change::changed(settings),
            false => settings,
        }
    }

    /// The plugins' language servers.
    fn plugin_servers(&self) -> Vec<crate::code::discover::PluginServer> {
        self.plugin_servers_held().clone()
    }

    fn plugin_servers_held(
        &self,
    ) -> std::sync::MutexGuard<'_, Vec<crate::code::discover::PluginServer>> {
        let held = self.plugin_servers.lock();
        held.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The code that runs the command `command` of the plugin in use `plugin`, with the plugins'
    /// changes read with it (31.2m: a change since, a grant revoked, drops the call), or why
    /// there is none: a remote service has no plugins, and a command that opens a view runs no
    /// code.
    async fn plugin_command(
        &self,
        plugin: &str,
        command: &str,
    ) -> Result<(crate::plugins::host::Code, u64), String> {
        if self.plugins_dir.is_none() {
            return Err("Plugins are this Mac's: a remote host has none".to_owned());
        }
        let sent = self.plugins.lock().await;
        let changes = self.plugin_hosts.changes();
        let found = sent.catalog().find(plugin);
        let manifest = found.and_then(|found| Some((found, found.enabled()?)));
        // In use: it has its code.
        let entry = manifest.and_then(|(found, manifest)| {
            let entry = manifest.commands.iter().find(|c| c.id == command)?;
            Some((found, entry, found.code()?))
        });
        let Some((found, entry, code)) = entry else {
            let named = crate::plugins::clip(&format!("{plugin}.{command}"));
            return Err(format!("No plugin in use has the command {named:?}"));
        };
        let name = &found.info.name;
        // The app opens such a view itself (31.2h): its command runs no code.
        if entry.view.is_some() {
            let label = &entry.label;
            return Err(format!("{name}: {label} opens a view, which the app shows"));
        }
        Ok((code, changes))
    }

    /// The `HIVE_*` environment (6.8) of a process in the `place` (`projects::place`) of its
    /// cwd: none outside the followed worktrees, nor in a group's folder (its scripts and ports
    /// are not asked for, 14.1), and no `HIVE_PORT` or `PORT` when its block cannot be given;
    /// no `PORT` either when the service has one of its own (D22.14), which the process keeps.
    fn hive_env(&self, place: Option<(String, String)>) -> Vec<(&'static str, String)> {
        let Some((root, worktree)) = place.filter(|(root, _)| !self.projects.is_group(root)) else {
            return Vec::new();
        };
        let port = self.ports.port(&worktree).inspect_err(|err| {
            eprintln!("hive: warning: no ports for {worktree}: {err}");
        });
        let inherited = std::env::var_os("PORT");
        scripts::env(&root, &worktree, port.ok(), inherited.as_deref())
    }

    /// Before `worktree` goes: counts its usage (37.10), then runs the archive script of the
    /// project `root`, if it has one, in it (6.8).
    fn archive(&self, root: &str, worktree: &str) -> io::Result<()> {
        self.leave_usage(worktree);
        let Some(script) = self.settings.scripts(root).archive else {
            return Ok(());
        };
        let env = self.hive_env(projects::place(&self.projects.list(), worktree));
        let shell = self.settings.get().0.terminal.shell;
        let (dir, time) = (Path::new(worktree), scripts::ARCHIVE_TIME);
        scripts::run(&script, dir, &env, time, shell)
    }

    /// Answers a project request of `session`'s off the frame loop, since git can take a while.
    fn projects(
        self: &Arc<Self>,
        session: &Arc<Session>,
        request: impl FnOnce(&Projects) -> Control + Send + 'static,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move { state.answer(&session, request).await });
    }

    /// Answers `get_moved` off the frame loop (37.16), one at a time whoever asks: what each holds
    /// in memory never adds up, and those that wait hold no thread. A session's newest replaces
    /// the ones it asked before, and none is left once it ended.
    fn moved(
        self: &Arc<Self>,
        session: &Arc<Session>,
        request: impl FnOnce(&Projects, &crate::snapshot::Snapshots) -> Control + Send + 'static,
    ) {
        let turn = session.moves.next();
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let latest = || session.moves.latest(turn);
            let read = Box::new(|| request(&state.projects, &state.snapshots));
            let reply = in_turn(&state.moved_busy, &latest, read).await;
            state.reply_newest(&session, reply);
        });
    }

    /// Answers `search_files` off the frame loop. One search a session (R32.2.7): a newer one
    /// stops this one's git, and this one is not answered (the app shows the newer one's).
    fn search(self: &Arc<Self>, session: &Arc<Session>, worktree: String, query: String) {
        let turn = session.searches.next();
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let stop = || !session.searches.latest(turn);
            let reply = tokio::task::block_in_place(|| {
                crate::file::answer::search(&state.projects, worktree, query, &stop)
            });
            state.reply_newest(&session, (!stop()).then_some(reply));
        });
    }

    /// Answers a request of which a session's newest alone is answered: with nothing when a newer
    /// one replaced it. (Apart from its callers, where only the timing tells which it is.)
    fn reply_newest(&self, session: &Session, reply: Option<Control>) {
        if let Some(reply) = reply {
            self.reply(session, 0, &reply);
        }
    }

    /// Answers `read_file` (24.2) off the frame loop: its `file_range`, then the bytes in a data
    /// frame, in that order on the control queue (another answer may come between).
    fn read_file(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (id, token, path): (u32, String, String),
        range: (u64, u32),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let (reply, bytes) = tokio::task::block_in_place(|| {
                crate::file::answer::read(&state.projects, id, &token, &path, range)
            });
            state.reply(&session, 0, &reply);
            if let Some(bytes) = bytes {
                session.frame(Frame::data(id, bytes));
            }
        });
    }

    /// [`State::projects`] for a request that changes worktrees, or lists them afresh: in turn
    /// with [`State::worktrees_changed`], which then finds the change already sent to `session`
    /// (and never sends a list older than this answer after it).
    fn change_worktrees(
        self: &Arc<Self>,
        session: &Arc<Session>,
        request: impl FnOnce(&Projects) -> Control + Send + 'static,
    ) {
        let never = |_: &Projects| Err(io::Error::other("no worktree goes"));
        self.change_worktrees_going(session, never, request);
    }

    /// [`State::change_worktrees`] for a request that takes worktrees away: the closed terminals
    /// held there (36.20) end first. `going` names them, or fails as the request will by what it
    /// is refused for whatever runs there: then none ends.
    fn change_worktrees_going(
        self: &Arc<Self>,
        session: &Arc<Session>,
        going: impl FnOnce(&Projects) -> io::Result<Vec<String>> + Send + 'static,
        request: impl FnOnce(&Projects) -> Control + Send + 'static,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            if let Ok(going) = tokio::task::block_in_place(|| going(&state.projects)) {
                state.end_held_in(&going).await;
            }
            let _turn = state.changing.lock().await;
            state.answer(&session, request).await;
        });
    }

    async fn answer(&self, session: &Session, request: impl FnOnce(&Projects) -> Control) {
        // The daemon's runtime is multi-threaded, so other tasks keep running meanwhile.
        let reply = tokio::task::block_in_place(|| {
            let mut reply = request(&self.projects);
            self.with_health(&mut reply, self.alone());
            reply
        });
        if new_to(session, &reply) {
            self.reply(session, 0, &reply);
        }
    }

    /// Goes on with a listed session in a new terminal on `session`'s `channel` (32.8q, #37), or
    /// starts a new session from it, off the frame loop (its log may take a while to move):
    /// `terminal_opened`, its resume command typed into it, or `resume_session_failed`.
    fn resume_session(self: &Arc<Self>, session: &Arc<Session>, channel: u32, resume: Resume) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let id = resume.id.clone();
            let failed = move |message| Control::ResumeSessionFailed {
                id: id.clone(),
                message,
            };
            match state.resuming(&session, &resume).await {
                Ok((cwd, account, line)) => {
                    let refused = |why| failed(format!("Cannot open a terminal in {cwd}: {why}"));
                    let opening = (&cwd[..], resume.size);
                    let typed = (&refused as &terminals::Refusal<'_>, Some(line));
                    (state.open_as(&session, channel, opening, Some(account), typed)).await;
                }
                Err(message) => state.reply(&session, channel, &failed(message)),
            }
        });
    }

    /// Where, as which Claude account and with which line the session `resume` names goes on
    /// (32.8q): the account [`sessions::resume_account`] picks, into whose folder its log moves
    /// first; why not, as the app shows it.
    async fn resuming(
        self: &Arc<Self>,
        session: &Session,
        resume: &Resume,
    ) -> Result<(String, hive_protocol::AccountDir, bytes::Bytes), String> {
        let id = &resume.id;
        if !sessions::valid_id(id) {
            return Err("Cannot resume: not a session id".to_owned());
        }
        // Hive's terminals: their hooks name their sessions.
        let mut running: HashSet<String> = self.agents.lock().await.keys().cloned().collect();
        let found = tokio::task::block_in_place(|| {
            let sessions = self.accounts_sessions(None);
            // Claude keeps a record of each running `claude` beside its projects folder.
            running.extend(procs::claude_sessions(self.procs(), &sessions.records()));
            // Any followed project's, else wherever it ran (32.8q2): the launch's restore
            // resumes every space's, and those a terminal ran in a folder no project follows.
            sessions.resumable(&self.projects.list(), id)
        });
        let mut found = found.map_err(|err| format!("Cannot resume the session: {err}"))?;
        found.running = running.contains(id);
        let cwd = found.cwd.clone();
        // Shared, its project's space's account (D22.5; one no account has is the default).
        let space = self.settings.get().0.claude.share_sessions.then(|| {
            let space = tokio::task::block_in_place(|| self.projects.space_env(&found.cwd));
            self.settings.known(space.claude_account)
        });
        // A remote app's session keeps its account (26.18): only a remote link keeps terminals.
        let remote = session.keep.is_some();
        let asked = (resume.account.clone(), space);
        let dir = sessions::resume_account(&found, resume.fork, asked, remote)?;
        let account = hive_protocol::AccountDir { config_dir: dir };
        let dir = (self.settings.claude_dir(Some(account), None))
            .map_err(|err| format!("Cannot resume the session: {err}"))?;
        // Only `claude` and the session's id, checked above (the orchestrator's default after
        // the security review): the terminal opens in its folder with its account's
        // `CLAUDE_CONFIG_DIR` already, so no folder name is ever typed into the user's shell.
        let fork = if resume.fork { " --fork-session" } else { "" };
        let enter = if resume.typed { "" } else { "\r" };
        let line = format!("claude --resume {id}{fork}{enter}");
        // Claude Code resumes only a log in its own account's folder (21.10).
        if dir != found.config_dir {
            let (state, to) = (self.clone(), dir.clone());
            let job: MoveJob = Box::new(move || {
                let sessions = state.accounts_sessions(None);
                let projects = state.projects.list();
                let files = &sessions::System;
                state.counted_first(&found.log, || {
                    sessions.move_to(&projects, &found.id, to.as_deref(), &running, files)
                })
            });
            moved_within(&self.moving, (id, MOVE_WAIT), job).await?;
        }
        let account = hive_protocol::AccountDir { config_dir: dir };
        Ok((cwd, account, line.into()))
    }

    /// Sends `session` the sessions list, unless it is the one it has.
    fn list_sessions(self: &Arc<Self>, session: &Arc<Session>) {
        // Resume commands for the terminals' shell: native Windows' own, else POSIX.
        #[cfg(windows)]
        let shell = Some(self.settings.get().0.terminal.shell);
        #[cfg(not(windows))]
        let shell = None;
        let state = self.clone();
        // Hive's terminals: their hooks name their sessions.
        self.sessions(session, move |projects, sessions, mut running| {
            let provenance = &state.provenance;
            // Claude keeps a record of each running `claude` beside its projects folder.
            let records = sessions.records();
            running.extend(procs::claude_sessions(state.procs(), &records));
            let (mut sessions, truncated, error) = sessions.list(projects, &running);
            let changed = provenance.files_changed(projects, hook::now_ms());
            for session in &mut sessions {
                session.resume_command = crate::sessions::resume_command(session, shell);
                session.files_changed = changed.get(&session.id).copied().unwrap_or(0);
            }
            Control::Sessions {
                sessions,
                error,
                truncated,
            }
        })
    }

    /// Sends the sessions list again when it changed (D19.4), to each session that has one: an
    /// app asks when its Sessions tab opens, and only changes are pushed after that.
    fn sessions_changed(self: &Arc<Self>) {
        for session in self.apps.all() {
            if session.listed().is_some() {
                self.list_sessions(&session);
            }
        }
    }

    /// Answers a request on the current space's projects and their Claude sessions (in every
    /// account's Claude folder, 12.2) off the frame loop, since reading logs can take a while too.
    /// The request also gets the sessions of the detected agents, read off the frame loop
    /// too: typing never waits for the agents lock (9.13).
    fn sessions(
        self: &Arc<Self>,
        session: &Arc<Session>,
        request: impl FnOnce(&[Project], &Sessions, HashSet<String>) -> Control + Send + 'static,
    ) {
        self.sessions_answer(session, Box::new(request));
    }

    /// [`State::sessions`]' work, one copy for every request (one coverage record).
    fn sessions_answer(self: &Arc<Self>, session: &Arc<Session>, request: SessionsRequest) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let agents = state.agents.lock().await.keys().cloned().collect();
            let asked = state.clone();
            // A teammate's are its selected space's (D29.9), never the owner's current one.
            let space = session.space();
            // In this task, which holds the request's places (its app's, its person's git
            // budget's, 29.18): never a task of its own.
            let answer = move |projects: &Projects| {
                let shown = space_projects(projects, space.as_deref());
                request(&shown, &asked.accounts_sessions(None), agents)
            };
            state.answer(&session, answer).await;
        });
    }

    /// The sessions of `first`'s Claude config folder (a terminal's; `None`: the default
    /// account's), then of the default account and every other account (12.2).
    fn accounts_sessions(&self, first: Option<&str>) -> Sessions {
        let dirs = self.settings.account_dirs();
        let others = dirs.iter().map(|dir| Some(dir.as_str()));
        let dirs: Vec<Option<&str>> = [first, None].into_iter().chain(others).collect();
        self.sessions.at(&dirs)
    }

    /// Applies a space request (6.14) of `session`'s: answers the spaces (every session gets
    /// them), or why nothing changed.
    async fn change_spaces(
        &self,
        session: &Session,
        change: impl FnOnce(&mut Spaces) -> Result<(), String>,
    ) {
        let before = self.projects.current_space();
        let changed = tokio::task::block_in_place(|| self.projects.change_spaces(change));
        self.spaces_changed(session, changed, &before).await;
    }

    /// [`State::change_spaces`]' answer, the current space being `before` until then. (Not
    /// generic: every request shares one copy of it, whose coverage the tests give.)
    async fn spaces_changed(&self, session: &Session, changed: Result<(), String>, before: &str) {
        let reply = match changed {
            Ok(()) => {
                // A space switch changes the projects followed, and the statuses shown; a
                // space made, renamed or given another environment, neither (R32.2.3).
                match self.projects.current_space() != before {
                    true => self.space_switched.notify_one(),
                    false => self.refollow.notify_one(),
                }
                // Before the spaces: a deleted one's id may be given to a new one (36.15).
                self.forget_silences().await;
                self.projects.spaces_message()
            }
            Err(message) => Control::SpaceFailed { message },
        };
        self.changed(session, &reply).await;
        // The current space's account's windows (22.5), also while the tick sleeps.
        self.send_usage().await;
    }

    /// The Claude config folder whose usage the status bar shows (12.1): the current space's
    /// account's (22.5), else the one the service's terminals get (the default account).
    fn account(&self) -> Option<PathBuf> {
        let space = self.projects.current_env().claude_account;
        let selected = self.settings.known(space).map(OsString::from);
        sessions::claude_dir(|key| match key {
            "CLAUDE_CONFIG_DIR" => selected.clone().or_else(|| std::env::var_os(key)),
            _ => std::env::var_os(key),
        })
    }

    /// Sends the current account's windows (5-hour, 7-day) when they are not the ones the app
    /// has: after a report or a settings change (an account switch), and every tick for their
    /// resets and pace; then any alert they raise (17.23).
    async fn send_usage(&self) {
        let account = self.account();
        let mut usage = self.usage.lock().await;
        let now = hook::now_ms() / 1000;
        for message in usage.changed(account.as_deref(), now) {
            self.to_app(0, &message).await;
        }
        // A window shown now needs the tick for its reset and pace.
        self.tick.notify_one();
    }

    /// `gh` on the user's `PATH` (waits only for the first answer).
    async fn gh(self: &Arc<Self>) -> crate::gh::Gh {
        crate::gh::Gh::on(self.users_path().await)
    }

    /// Answers `claude_logins` (21.6) off the frame loop: each account's config file is read,
    /// with each account's name and whether a `claude` is found (27.11).
    fn claude_logins(self: &Arc<Self>, session: &Arc<Session>) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let claude = state.user_claude().await.is_some();
            let dirs = state.settings.account_dirs();
            let logins = tokio::task::block_in_place(|| {
                let name = |dir: Option<&str>| state.settings.account_name(dir);
                crate::logins::answer(&dirs, name, |key| std::env::var_os(key))
            });
            let answer = Control::ClaudeLogins { logins, claude };
            state.reply(&session, 0, &answer);
        });
    }

    /// Answers `gh_accounts` for `gh_config_dir` off the frame loop (`gh` asks GitHub), after
    /// making `switch` `gh`'s active account when given (9.30).
    fn gh_accounts(
        self: &Arc<Self>,
        session: &Arc<Session>,
        gh_config_dir: Option<String>,
        switch: Option<GhAccount>,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let gh = state.gh().await;
            let (accounts, problem) = tokio::task::block_in_place(|| {
                match crate::spaces::gh_config_dir(gh_config_dir.clone(), true) {
                    Ok(dir) => gh.answer(dir.as_deref(), switch.as_ref()),
                    Err(problem) => (Vec::new(), Some(problem)),
                }
            });
            let reply = Control::GhAccounts {
                gh_config_dir,
                accounts,
                problem,
            };
            state.reply(&session, 0, &reply);
        });
    }

    /// Answers `gh_identity` (or `gh_identity_failed`) for `account` off the frame loop: `gh`
    /// asks GitHub (21.5).
    fn gh_identity(
        self: &Arc<Self>,
        session: &Arc<Session>,
        gh_config_dir: Option<String>,
        account: GhAccount,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let gh = state.gh().await;
            let found = tokio::task::block_in_place(|| {
                let dir = crate::spaces::gh_config_dir(gh_config_dir, true)?;
                gh.identity(dir.as_deref(), &account)
            });
            let reply = match found {
                Ok((name, email)) => Control::GhIdentity {
                    account,
                    name,
                    email,
                },
                Err(message) => Control::GhIdentityFailed { account, message },
            };
            state.reply(&session, 0, &reply);
        });
    }

    /// Answers a git request of the Changes panel (27.6) off the frame loop: git, its hooks and
    /// a push's network may take minutes. The files watch sends the changes it made.
    fn git(self: &Arc<Self>, session: &Arc<Session>, request: Control) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let gh = state.gh().await;
            let author = state.git_author(&session);
            let replies = tokio::task::block_in_place(|| {
                crate::commit::answer(&gh, &state.projects, request, &author)
            });
            for reply in replies {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// Answers a request of the pull requests (9.31) or Actions (9.32) view off the frame
    /// loop: `gh` asks GitHub.
    fn github(self: &Arc<Self>, session: &Arc<Session>, request: Control) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            // What an open fetched is kept for teammates (29.13b).
            #[cfg(unix)]
            let key = share::open_key(&request);
            let gh = state.gh().await;
            let projects = &state.projects;
            // What an open is sent before the rest is asked for (a pull request, 38.10).
            let early = std::sync::Mutex::new(Vec::new());
            // A checkout or an issue makes a worktree: in turn with the registry watch, as
            // `change_worktrees`, once GitHub was asked and the branch fetched (R32.2.5). Kept
            // until the new worktree is sent, so no older list of the worktrees follows it.
            let send = |replies: Vec<Control>| {
                for reply in state.prepared(&session, replies) {
                    state.reply(&session, 0, &reply);
                    early
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(reply);
                }
            };
            let turn = crate::github::Turn::new(&state.changing, &send);
            let replies = match request {
                Control::RunWorkflow { .. } => {
                    let wait = crate::workflows::LOOK_EVERY;
                    crate::workflows::run(&gh, projects, &state.runs, request, wait).await
                }
                request => tokio::task::block_in_place(|| match request {
                    Control::ListRuns { .. }
                    | Control::OpenRun { .. }
                    | Control::OpenJobLog { .. }
                    | Control::ActOnRun { .. } => {
                        crate::actions::answer(&gh, projects, &state.runs, request)
                    }
                    Control::ListWorkflows { .. } => crate::workflows::answer(projects, request),
                    _ => crate::github::answer(&gh, projects, &state.pulls, &turn, request),
                }),
            };
            let replies = tokio::task::block_in_place(|| state.prepared(&session, replies));
            #[cfg(unix)]
            {
                let mut opened = early.lock().unwrap_or_else(PoisonError::into_inner);
                opened.extend_from_slice(&replies);
                state.keep_opened(key, &opened);
            }
            for reply in replies {
                state.reply(&session, 0, &reply);
            }
            drop(turn);
        });
    }

    /// A GitHub request's `replies` as `session` is sent them: each with its worktrees' health,
    /// after the offers they raise (17.27). Blocks (git).
    fn prepared(&self, session: &Session, mut replies: Vec<Control>) -> Vec<Control> {
        replies
            .iter_mut()
            .for_each(|reply| self.with_health(reply, self.alone()));
        let mut offers = self.offers_for(session, &replies);
        offers.append(&mut replies);
        offers
    }

    /// The offers `replies` raise, for `session`: the owner's alone, since raising them uses
    /// them up and keeps what was offered (a teammate's list raises none, 29.13b).
    fn offers_for(&self, session: &Session, replies: &[Control]) -> Vec<Control> {
        if !session.owner() {
            return Vec::new();
        }
        replies
            .iter()
            .flat_map(|reply| self.offers_of(reply))
            .collect()
    }

    /// The offers to remove a worktree a `pulls` reply raises (17.27), against the project's
    /// worktrees as they are now (none when it is no longer followed). Blocks (git).
    fn offers_of(&self, reply: &Control) -> Vec<Control> {
        let Control::Pulls { project, .. } = reply else {
            return Vec::new();
        };
        let followed = self.projects.followed(project);
        let worktrees = followed.map(|p| p.worktrees).unwrap_or_default();
        self.offers.raised(reply, &worktrees).unwrap_or_else(|err| {
            eprintln!("hive: warning: cannot keep the pull requests offered: {err}");
            Vec::new()
        })
    }

    /// Creates the new project's folder `name` in `parent` (23.2, [`Projects::create`]) and
    /// follows it as [`State::add_project`] does, answering `ProjectCreated` in place of
    /// `ProjectAdded`; a refusal is `AddProjectFailed`.
    async fn create_project(&self, session: &Session, parent: String, name: String, git: bool) {
        let made = tokio::task::block_in_place(|| self.projects.create(&parent, &name, git));
        match made {
            Ok(path) => self.follow(session, path, true).await,
            Err((error, message)) => {
                let path = Path::new(&parent).join(&name);
                let path = path.to_string_lossy().into_owned();
                let failed = Control::AddProjectFailed {
                    path,
                    error,
                    message,
                };
                self.reply(session, 0, &failed);
            }
        }
    }

    /// Follows the folder `path` in the current space ([`Projects::add`]: a project, a group or
    /// a folder project): answers `ProjectAdded` (after `Projects` for a group, whose
    /// repositories come in the list) and `Spaces`, or `AddProjectFailed`.
    async fn add_project(&self, session: &Session, path: String) {
        self.follow(session, path, false).await
    }

    /// [`State::add_project`]; for the folder `path` just `created`, its project comes as
    /// `ProjectCreated`.
    async fn follow(&self, session: &Session, path: String, created: bool) {
        // In turn with git's registry, whose list may not have the project yet.
        let _turn = self.changing.lock().await;
        let added = tokio::task::block_in_place(|| {
            let project = self.projects.add(&path)?;
            // A group's repositories come in the list, before it (14.1).
            let list = project.group.then(|| Control::Projects {
                projects: self.projects.list(),
            });
            let mut replies: Vec<Control> = list.into_iter().collect();
            replies.push(match created {
                true => Control::ProjectCreated {
                    project,
                    path: path.clone(),
                },
                false => Control::ProjectAdded { project },
            });
            replies
                .iter_mut()
                .for_each(|r| self.with_health(r, self.alone()));
            Ok(replies)
        });
        let replies = match added {
            Ok(replies) => {
                // It joined the current space.
                self.refollow.notify_one();
                self.changed(session, &self.projects.spaces_message()).await;
                replies
            }
            Err((error, message)) => vec![Control::AddProjectFailed {
                path,
                error,
                message,
            }],
        };
        for reply in replies {
            self.reply(session, 0, &reply);
        }
    }

    /// Drops the seen marks (27.1) of `worktrees`, removed.
    fn forget_seen(&self, worktrees: &[String]) {
        if let Err(err) = self.seen.forget(worktrees) {
            eprintln!("hive: warning: cannot drop the seen marks of removed worktrees: {err}");
        }
    }

    /// Drops the review comments (27.3) of `worktrees`, removed.
    fn forget_comments(&self, worktrees: &[String]) {
        if let Err(err) = self.comments.forget(worktrees) {
            eprintln!("hive: warning: cannot drop the comments of removed worktrees: {err}");
        }
        // Their comments' mentions go with them (29.17).
        self.forget_mentions(&|_, m| worktrees.contains(&m.worktree));
    }

    /// Drops the mentions `gone` says (29.17), and tells the people who lost some.
    fn forget_mentions(&self, gone: &dyn Fn(&str, &hive_protocol::multiplayer::Mention) -> bool) {
        match self.mentions.forget(gone) {
            Ok(changed) => self.send_mentions(&changed),
            Err(err) => eprintln!("hive: warning: cannot drop mentions: {err}"),
        }
    }

    /// Whose mentions `session` gets (29.17): its teammate's, or the owner's by their login.
    fn mentioned_login(&self, session: &Session) -> String {
        match &session.who {
            Some(guest) => guest.name.clone(),
            None => self.owner_author().login,
        }
    }

    /// Sends every session of each of `logins` its person's mentions (29.17).
    fn send_mentions(&self, logins: &[String]) {
        if logins.is_empty() {
            return;
        }
        let _sending =
            (self.mentions_sent.lock()).unwrap_or_else(std::sync::PoisonError::into_inner);
        for session in self.apps.all() {
            let login = self.mentioned_login(&session);
            if logins.contains(&login) {
                // A teammate's, of the shared worktrees only (no teammates on Windows).
                #[cfg(unix)]
                let items = self.mentions_of(&session, &login);
                #[cfg(windows)]
                let items = self.mentions.list(&login);
                let items = self.hushed_mentions(&session, items);
                self.reply(&session, 0, &Control::Mentions { items });
            }
        }
    }

    /// A new app's mentions (29.17), after its `welcome`: when its person has some.
    pub(super) fn welcome_mentions(&self, session: &Session) {
        let login = self.mentioned_login(session);
        #[cfg(unix)]
        let items = self.mentions_of(session, &login);
        #[cfg(windows)]
        let items = self.mentions.list(&login);
        if !items.is_empty() {
            self.reply(session, 0, &Control::Mentions { items });
        }
    }

    /// `session`'s person read their mention `id` (29.17), off the frame loop (the file is
    /// written): their apps are told.
    fn read_mention(self: &Arc<Self>, session: &Arc<Session>, id: String) {
        let (state, work) = (self.clone(), session.clone());
        let login = self.mentioned_login(session);
        work.spawn(async move {
            let read = tokio::task::block_in_place(|| state.mentions.read(&login, &id));
            match read {
                Ok(true) => tokio::task::block_in_place(|| state.send_mentions(&[login])),
                Ok(false) => {}
                Err(err) => eprintln!("hive: warning: cannot mark the mention read: {err}"),
            }
        });
    }

    /// After a change to the text of a comment of `path` (`texted`, among its `comments` now,
    /// 29.17): who it mentions now, in a shared space only ([`State::mentionable`]); the people
    /// whose mentions changed, to tell them.
    fn mentioned(
        &self,
        path: &str,
        texted: crate::comments::Texted,
        comments: &[hive_protocol::ReviewComment],
    ) -> Vec<String> {
        // The one added is the newest (ids start at 1: with none, no comment is found).
        let id = match texted {
            crate::comments::Texted::Newest => comments.iter().map(|c| c.id).max().unwrap_or(0),
            crate::comments::Texted::Id(id) => id,
        };
        let comment = comments.iter().find(|c| c.id == id);
        // No one to mention on Windows: a service there is never shared.
        #[cfg(unix)]
        let people = (comment.and_then(|_| self.mentionable(path))).unwrap_or_default();
        #[cfg(windows)]
        let people: Vec<(String, String)> = Vec::new();
        let people: Vec<(&str, &str)> = (people.iter())
            .map(|(login, display)| (login.as_str(), display.as_str()))
            .collect();
        let (logins, commented) = match comment {
            Some(c) => (
                crate::mentions::parse(&c.body, &people, &c.author),
                crate::mentions::Commented {
                    worktree: path,
                    id,
                    file: &c.file,
                    line: c.from,
                    by: &c.author,
                    ms: c.edited.unwrap_or(c.ms),
                },
            ),
            None => (
                Vec::new(),
                crate::mentions::Commented {
                    worktree: path,
                    id,
                    file: "",
                    line: 0,
                    by: "",
                    ms: 0,
                },
            ),
        };
        self.mentions
            .set(&commented, &logins)
            .unwrap_or_else(|err| {
                eprintln!("hive: warning: cannot keep the comment's mentions: {err}");
                Vec::new()
            })
    }

    /// Answers a request about the review comments of the worktree `path` (27.3) off the frame
    /// loop: their files are read to move them.
    fn comments(
        self: &Arc<Self>,
        session: &Arc<Session>,
        path: String,
        request: crate::comments::Request,
    ) {
        // A change (add, resolve, delete, edit) is every session's (spike §4: comments are
        // shared); the list, or a request that changed nothing (an unknown id), the asker's.
        let listed = matches!(request, crate::comments::Request::List);
        let texted = request.texted();
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            // A teammate's resolve or delete counts against their comment cap (D29.10, Q13)
            // when it changes something: counted before it runs, given back if not.
            #[cfg(unix)]
            let counted = {
                let login = session.guest().map(|guest| guest.name.as_str());
                let now = std::time::Instant::now();
                match state.share.count_change(login, &request, now) {
                    Ok(counted) => counted,
                    Err(message) => return state.reply(&session, 0, &Control::Error { message }),
                }
            };
            let worktree = path.clone();
            // Who its text mentions (29.17), kept under the comments' lock with the change.
            let mut told = Vec::new();
            let (reply, changed) = tokio::task::block_in_place(|| {
                let mut mentioned = |comments: &[hive_protocol::ReviewComment]| {
                    if let Some(texted) = texted {
                        told = state.mentioned(&worktree, texted, comments);
                    }
                };
                let (projects, kept) = (&state.projects, &state.comments);
                crate::comments::answer_then(projects, kept, path, request, &mut mentioned)
            });
            #[cfg(unix)]
            if let Some(counted) = counted.filter(|_| !changed) {
                state.share.uncount(counted);
            }
            match !listed && changed {
                false => state.reply(&session, 0, &reply),
                true => state.changed(&session, &reply).await,
            }
            // Told after everyone has the comments (a teammate's are filtered by the projects
            // listed: off the async threads).
            tokio::task::block_in_place(|| state.send_mentions(&told));
        });
    }

    /// Stops following the project `id` (9.28), a group with its repositories (14.1), unless a
    /// process of Hive's terminals (their `sessions`) works in it; their settings and their
    /// worktrees' port blocks and seen marks (27.1) go with them. A group's repositories are
    /// removed before it.
    async fn remove_project(&self, session: &Session, id: String, sessions: &HashSet<i32>) {
        let removed = tokio::task::block_in_place(|| {
            self.projects.remove(&id, procs::Source::System, sessions)
        });
        let (worktrees, inside) = match removed {
            Ok(removed) => removed,
            Err(err) => {
                let message = err.to_string();
                return self.reply(session, 0, &Control::RemoveProjectFailed { id, message });
            }
        };
        self.refollow.notify_one();
        self.changed(session, &self.projects.spaces_message()).await;
        tokio::task::block_in_place(|| self.provenance.project_removed(&id));
        if let Err(err) = tokio::task::block_in_place(|| self.ports.forget(&worktrees)) {
            eprintln!("hive: warning: cannot free the ports of {id}: {err}");
        }
        tokio::task::block_in_place(|| self.forget_seen(&worktrees));
        tokio::task::block_in_place(|| self.forget_comments(&worktrees));
        tokio::task::block_in_place(|| self.forget_notes(&worktrees));
        tokio::task::block_in_place(|| self.snapshots.forget(&worktrees));
        self.keep_code_caches().await;
        for id in inside.into_iter().chain([id]) {
            let reply = match tokio::task::block_in_place(|| self.settings.forget(&id)) {
                Ok(settings) => settings.map(|settings| self.settings.message(settings)),
                Err(message) => Some(Control::SettingsFailed { message }),
            };
            if let Some(reply) = reply {
                self.changed(session, &reply).await;
            }
            self.reply(session, 0, &Control::ProjectRemoved { id });
        }
    }

    /// Watches `path` for `session`'s files panel instead of the worktree it watched until now,
    /// if any; its changes against `base`.
    async fn watch_worktree(
        self: &Arc<Self>,
        session: &Arc<Session>,
        path: Option<(String, DiffBase)>,
    ) {
        let mut watching = session.watching.lock().await;
        if let Some(old) = watching.take() {
            old.task.abort();
        }
        // A teammate's places (its app's, its person's git budget's, 29.18) are held while the
        // watch starts: its first listing runs git.
        let held = session.take_held();
        *watching = path.map(|(path, base)| {
            let (open, folders) = tokio::sync::watch::channel(Vec::new());
            let watched = (self.clone(), session.clone(), held);
            let task = tokio::spawn(watch_files(watched, path.clone(), base, folders));
            Watching { path, task, open }
        });
    }

    /// Lists each session's watched worktree's files and changes again when it is `worktree`
    /// (any one when `None`), e.g. once a turn's snapshot is taken (27.2).
    pub(super) async fn rewatch(&self, worktree: Option<&str>) {
        for session in self.apps.all() {
            if let Some(watching) = session.watching.lock().await.as_ref()
                && worktree.is_none_or(|w| w == watching.path)
            {
                watching.open.send_modify(|_| {});
            }
        }
    }

    /// Each agent's title by session, for the turns its worktree's changes can be compared with
    /// (27.2).
    async fn titles(&self) -> HashMap<String, String> {
        let agents = self.agents.lock().await;
        let titled = |(id, agent): (&String, &Agent)| Some((id.clone(), agent.title.clone()?));
        agents.iter().filter_map(titled).collect()
    }

    /// Answers `list_changes` off the frame loop.
    fn list_changes(self: &Arc<Self>, session: &Arc<Session>, path: String, base: DiffBase) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        let marking = self.marking(&session);
        work.spawn(async move {
            let titles = state.titles().await;
            let reply = tokio::task::block_in_place(|| {
                let projects = state.projects.list();
                let snapshots = &state.snapshots;
                let asker = marking.asker(&state.seen, state.as_ref());
                changes::answer(&projects, snapshots, path, &base, &titles, asker).0
            });
            state.reply(&session, 0, &reply);
        });
    }

    /// Answers `mark_seen` (27.1) off the frame loop: the files marked, then the changes.
    fn mark_seen(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (path, base): (String, DiffBase),
        (files, seen, shown): (Vec<String>, bool, Option<String>),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        let marking = self.marking(&session);
        work.spawn(async move {
            let titles = state.titles().await;
            let reply = tokio::task::block_in_place(|| {
                let projects = state.projects.list();
                let turned = (state.snapshots.as_ref(), &titles);
                let marks = crate::seen::Asked {
                    paths: &files,
                    seen,
                    shown: shown.as_deref(),
                };
                let asker = marking.asker(&state.seen, state.as_ref());
                changes::mark(&projects, turned, path, &base, asker, marks)
            });
            state.reply(&session, 0, &reply);
        });
    }

    /// The scripts of the worktree `path` (23.4): its project's run scripts from the settings,
    /// then its repository's. Refused, as `watch_worktree` is, for a path that is no worktree
    /// of a followed project.
    fn scripts(&self, path: &str) -> Control {
        let projects = self.projects.list();
        let dir = match projects::followed(&projects, path) {
            Ok((dir, _)) => dir,
            Err(err) => return error(err),
        };
        let project = projects::place(&projects, path).map(|(project, _)| project);
        let run = self.settings.scripts(&project.unwrap_or_default()).run;
        let (scripts, problems) = scripts::repo::list(&dir, &run);
        let port = self.ports.port(path).inspect_err(|err| {
            eprintln!("hive: warning: no ports for {path}: {err}");
        });
        Control::Scripts {
            path: path.to_owned(),
            scripts,
            problems,
            port: port.ok(),
        }
    }

    /// Answers `list_scripts` off the frame loop; the answer is remembered as what `session`
    /// has, so a change to those scripts is sent unasked ([`State::rescript`]).
    fn list_scripts(self: &Arc<Self>, session: &Arc<Session>, path: String) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let reply = tokio::task::block_in_place(|| state.scripts(&path));
            *session.scripted() = scripts_only(reply.clone());
            state.reply(&session, 0, &reply);
        });
    }

    /// The scripts each session has, read again (after a change in the watched worktree
    /// `path`, or any worktree when `None`: the settings changed) and sent when they differ.
    async fn rescript(&self, path: Option<&str>) {
        for session in self.apps.all() {
            let changed = tokio::task::block_in_place(|| self.rescripted(&session, path));
            if let Some(now) = changed {
                self.reply(&session, 0, &now);
            }
        }
    }

    /// [`State::rescript`]'s reading for `session`: the scripts to send, when they changed.
    fn rescripted(&self, session: &Session, path: Option<&str>) -> Option<Control> {
        let asked = match &*session.scripted() {
            Some(Control::Scripts { path: asked, .. }) => asked.clone(),
            _ => return None,
        };
        if path.is_some_and(|path| path != asked) {
            return None;
        }
        let now = scripts_only(self.scripts(&asked));
        let had = std::mem::replace(&mut *session.scripted(), now.clone());
        now.filter(|now| had.as_ref() != Some(now))
    }

    /// The ignored folders open in the files tree of `session`'s watched worktree `path`;
    /// nothing when another one is watched (the app asked before it switched). Refused, as
    /// `watch_worktree` is, for a path that is no worktree of a followed project (a group's
    /// folder, 14.1).
    async fn expand_ignored(&self, session: &Session, path: &str, folders: Vec<String>) {
        if let Err(err) = tokio::task::block_in_place(|| self.projects.worktree(path)) {
            return self.reply(session, 0, &error(err));
        }
        if let Some(watching) = session.watching.lock().await.as_ref()
            && watching.path == path
        {
            watching.open.send_replace(folders);
        }
    }

    /// The one place a change in `session`'s watched worktree `path` is reported to its app,
    /// after the debounce: `files` when the listing changed (`None` when it did not), then its
    /// `changes` against `base` every time, since an edit changes the diff but not the list,
    /// then its status if it changed (to every session); neither without `base` (a folder
    /// project's, 23.1).
    async fn worktree_changed(
        &self,
        session: &Session,
        path: &str,
        base: Option<&DiffBase>,
        listing: Option<&Listing>,
    ) {
        if let Some(listing) = listing {
            let files = Control::Files {
                path: path.to_owned(),
                files: listing.files.clone(),
                ignored: listing.ignored.clone(),
                truncated: listing.truncated,
            };
            self.reply(session, 0, &files);
        }
        // Its comments move with their code (27.3).
        if tokio::task::block_in_place(|| self.comments.has(path)) {
            let list = crate::comments::Request::List;
            let (comments, _) = tokio::task::block_in_place(|| {
                crate::comments::answer(&self.projects, &self.comments, path.to_owned(), list)
            });
            self.reply(session, 0, &comments);
        }
        let Some(base) = base else { return };
        let titles = self.titles().await;
        let marking = self.marking(session);
        // One listing of the projects gives both the changes' base and the status, and one
        // `git status` both the changes and the status's count (9.14).
        let (changes, statuses) = tokio::task::block_in_place(|| {
            let projects = self.projects.list();
            let snapshots = &self.snapshots;
            let (changes, totals) = changes::answer(
                &projects,
                snapshots,
                path.to_owned(),
                base,
                &titles,
                marking.asker(&self.seen, self),
            );
            (
                changes,
                self.health_changed(&projects, Some((path, totals))),
            )
        });
        self.reply(session, 0, &changes);
        for message in statuses {
            self.to_app(0, &message).await;
        }
    }
}

/// Whether `session` lacks `reply`: always, except a sessions list equal to the last one it was
/// sent, which is remembered.
fn new_to(session: &Session, reply: &Control) -> bool {
    !matches!(reply, Control::Sessions { .. })
        || session.listed().replace(reply.clone()).as_ref() != Some(reply)
}

/// A list of pull requests or runs as asked, but never forced past its interval.
#[cfg(unix)]
fn unforced(request: Control) -> Control {
    match request {
        Control::ListPulls { project, .. } => Control::ListPulls {
            project,
            force: false,
        },
        Control::ListRuns {
            project, branch, ..
        } => Control::ListRuns {
            project,
            branch,
            force: false,
        },
        other => other,
    }
}

/// Sends the worktree statuses that changed, every `interval` (first right away). Paused while
/// the app window is hidden (D18.11): a tick missed then runs once it shows again, and the next
/// a whole `interval` later.
async fn watch_health(state: Arc<State>, interval: std::time::Duration) {
    let mut ticks = tokio::time::interval(interval);
    let mut visible = state.visible.subscribe();
    loop {
        ticks.tick().await;
        if !*visible.borrow_and_update() {
            // Never an error: the sender lives in `state`.
            let _ = visible.wait_for(|visible| *visible).await;
            ticks.reset();
        }
        // The worktrees as last listed: git's registry and each worktree's `HEAD` tell when
        // they change (`watch_registry`), so the tick does not list them again (19.5).
        state.refresh_health().await;
        // Stays stoppable when every tick is already late, git taking longer than `interval`
        // (as 31.7): else the service would not end until git was quick again.
        tokio::task::yield_now().await;
    }
}

/// Lists the worktree `path` now and after every change, or of the ignored folders `open` in
/// its tree, for a session's files panel, until aborted or the watch fails. Git and inotify run
/// on a blocking thread, off the frame loop.
async fn watch_files(
    (state, session, mut held): (
        Arc<State>,
        Arc<Session>,
        Vec<tokio::sync::OwnedSemaphorePermit>,
    ),
    path: String,
    base: DiffBase,
    mut open: tokio::sync::watch::Receiver<Vec<String>>,
) {
    let started = tokio::task::block_in_place(|| match state.projects.tree(&path)? {
        (root, None) => Watcher::new(&root).map(|w| (w, false)),
        // A folder project's folder (23.1), in no repository: no changes to tell.
        (root, Some(plain)) => Watcher::plain(&root, &plain).map(|w| (w, true)),
    });
    let (mut watcher, base) = match started {
        Ok((watcher, folder)) => (watcher, (!folder).then_some(base)),
        Err(err) => return state.reply(&session, 0, &error(err)),
    };
    let mut last = None;
    let mut watching = Ok(());
    while watching.is_ok() {
        watcher.open(open.borrow_and_update().iter().cloned());
        match tokio::task::block_in_place(|| watcher.list()) {
            Ok(listing) => {
                // A folder project's (no `changes` to follow, 23.1) after every change: the
                // app reads its open file again.
                let changed = last.as_ref() != Some(&listing) || base.is_none();
                let listed = changed.then_some(&listing);
                state
                    .worktree_changed(&session, &path, base.as_ref(), listed)
                    .await;
                last = Some(listing);
            }
            // E.g. the worktree was removed; it is listed again on the next change.
            Err(err) => state.reply(&session, 0, &error(err)),
        }
        // Its scripts (23.4), when the app has them, read again after every change.
        state.rescript(Some(&path)).await;
        // Started: the places it held while it did go back.
        held.clear();
        // Stays stoppable even if a wait returned at once every time (31.7): aborted with its
        // session, or with the runtime, it never keeps a worker listing git forever.
        tokio::task::yield_now().await;
        // A folder opened or closed mid-burst ends the wait too: the re-list covers both, and
        // the changes go with it as after any change.
        watching = tokio::select! {
            changed = watcher.changed() => changed,
            // Never an error: the sender outlives this task.
            Ok(()) = open.changed() => Ok(()),
        };
    }
}

/// The sessions whose logs are being moved (32.8q), shared with each move's own thread.
type Moving = Arc<std::sync::Mutex<HashSet<String>>>;

/// Session `id` taken in [`Moving`] while its move runs: let go when the move's thread ends,
/// however it ends (a panic too), never when only the wait for it does.
struct MoveTurn(Moving, String);

impl Drop for MoveTurn {
    fn drop(&mut self) {
        (self.0.lock().unwrap_or_else(PoisonError::into_inner)).remove(&self.1);
    }
}

/// What `work` answers, once nothing else holds `busy`: none, and no work done, when it is no
/// longer the `latest` by then; none either when it stopped being so meanwhile. (Not generic,
/// as [`moved_within`]: one coverage record.)
async fn in_turn(
    busy: &Mutex<()>,
    latest: &(dyn Fn() -> bool + Sync),
    work: Box<dyn FnOnce() -> Control + Send + '_>,
) -> Option<Control> {
    let _one = busy.lock().await;
    if !latest() {
        return None;
    }
    let done = tokio::task::block_in_place(work);
    latest().then_some(done)
}

/// Runs `job`, moving session `id`'s log (32.8q), on a blocking thread, one move of a session
/// at a time (`moving`: until that thread ends, R32.5's Low), and waits for it at most `wait`:
/// past that the resume fails, and the move may still end, unwaited (as the app's wait did,
/// 21.10). Why not, as the app shows it. (Not generic: one copy of it whatever moves, so one
/// coverage record.)
async fn moved_within(
    moving: &Moving,
    (id, wait): (&str, Duration),
    job: MoveJob,
) -> Result<(), String> {
    let first = (moving.lock().unwrap_or_else(PoisonError::into_inner)).insert(id.to_owned());
    if !first {
        return Err("Cannot move the session: it is already being moved".to_owned());
    }
    let turn = MoveTurn(moving.clone(), id.to_owned());
    let run = move || {
        let _turn = turn;
        job()
    };
    let moved = tokio::time::timeout(wait, tokio::task::spawn_blocking(run)).await;
    let joined = match moved {
        Ok(joined) => joined.map_err(|err| err.to_string()),
        Err(_) => Err(format!("it did not move within {} s", wait.as_secs())),
    };
    let done = joined.and_then(|moved| moved.map_err(|err| err.to_string()));
    done.map_err(|why| format!("Cannot move the session: {why}"))
}

/// A session's log moving into another account's folder ([`moved_within`]).
type MoveJob = Box<dyn FnOnce() -> io::Result<()> + Send + 'static>;

/// A request [`State::sessions`] answers: from the projects shown, the sessions and the agents.
type SessionsRequest =
    Box<dyn FnOnce(&[Project], &Sessions, HashSet<String>) -> Control + Send + 'static>;

/// The projects of the space `space` (a teammate's selected one), else of the current one.
fn space_projects(projects: &Projects, space: Option<&str>) -> Vec<Project> {
    match space {
        Some(space) => projects.of_space(space),
        None => projects.current(),
    }
}

impl crate::seen::Roster for State {
    fn people(&self) -> Vec<String> {
        self.listed_people()
    }
}

/// Watches git's worktree registry of the current space's projects (9.36), and its groups'
/// folders (14.1): however a worktree, or a group's repository, is added or removed, the app
/// gets the projects again, once per burst.
async fn watch_registry(state: Arc<State>, registry: io::Result<Registry>) {
    let mut registry = match registry {
        Ok(registry) => registry,
        // E.g. no inotify instance left: the worktrees still follow hooks and the app.
        Err(err) => return eprintln!("hive: warning: cannot watch git's worktrees: {err}"),
    };
    // What woke the watch last: nothing yet, then the change to send.
    let mut changed = None;
    let mut switched = false;
    loop {
        // A folder project `git init`ed (23.1) is kept a project from now on.
        state.projects.settle();
        let (roots, groups) = (state.projects.roots(), state.projects.groups());
        // Before listing, so a change made meanwhile is seen next time.
        tokio::task::block_in_place(|| registry.follow(&roots, &groups));
        // After a change, and after the projects followed changed: what happened in a
        // registry while it was not watched yet (e.g. right after a space switch) is sent too.
        if let Some(changed) = changed.take() {
            state.worktrees_changed(changed).await;
        }
        // A space switched to gets its health (D19.3); a status the projects just sent
        // carried is not sent again.
        if switched {
            state.refresh_health().await;
        }
        (changed, switched) = tokio::select! {
            () = state.space_switched.notified() => (Some(Changed::Every), true),
            () = state.refollow.notified() => (Some(Changed::Every), false),
            changed = registry.changed() => (Some(changed), false),
        };
    }
}

/// Watches Claude's session logs of the current space's projects and its records of running
/// `claude`s, in every account's folder (D19.4): the app gets the sessions list again when it
/// changed, once per burst.
async fn watch_sessions(state: Arc<State>, watch: io::Result<session_watch::Watch>) {
    let mut watch = match watch {
        Ok(watch) => watch,
        // E.g. no inotify instance left: the list still comes when the app asks.
        Err(err) => return eprintln!("hive: warning: cannot watch Claude's sessions: {err}"),
    };
    let mut changed = false;
    loop {
        // A group's repositories lie in its folder, so its folder covers their logs.
        let folders = || {
            let projects = &state.projects;
            let roots = projects.roots().into_iter();
            roots.chain(projects.groups()).collect::<Vec<_>>()
        };
        let sessions = state.accounts_sessions(None);
        let (roots, records) = (sessions.roots(), sessions.records());
        // Before listing, so a log folder made meanwhile (watched one by one on Linux) is
        // either listed or seen next time.
        tokio::task::block_in_place(|| watch.follow(&roots, &records, &folders()));
        if changed {
            state.sessions_changed();
        }
        // Stays stoppable even if a wait returned at once every time.
        tokio::task::yield_now().await;
        changed = tokio::select! {
            () = state.sessions_follow.notified() => false,
            // An agent detected or ended: one list for the burst.
            () = state.sessions_poke.notified() => {
                watch.poke();
                false
            }
            () = watch.changed(folders) => true,
        };
    }
}

/// Watches the themes folder (30.5c): the apps get what changed once per burst.
async fn watch_themes(state: Arc<State>, watch: io::Result<crate::theme::folder::Watch>) {
    let mut watch = match watch {
        Ok(watch) => watch,
        // E.g. no inotify instance left: the themes are read again at the next start.
        Err(err) => return eprintln!("hive: warning: cannot watch the themes folder: {err}"),
    };
    loop {
        watch.changed().await;
        state.reload_themes().await;
    }
}

/// `reply` when it is a `scripts` message (not a refusal).
fn scripts_only(reply: Control) -> Option<Control> {
    match reply {
        Control::Scripts { .. } => Some(reply),
        _ => None,
    }
}

/// The folders never followed as a group or a folder project (23.1), besides `/` and Hive's
/// own (the spaces file's): the home folder itself, and Hive's settings folder and Claude's
/// config folders (`$CLAUDE_CONFIG_DIR` and `~/.claude`) with what they hold.
fn protected(
    paths: &Paths,
    var: impl Fn(&str) -> Option<OsString>,
) -> (Option<PathBuf>, Vec<(PathBuf, &'static str)>) {
    let home = var(crate::dirs::HOME)
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let mut own = vec![(paths.config.clone(), "Hive's folder")];
    let claude = sessions::claude_dir(&var).into_iter();
    let default = home.iter().map(|home| home.join(".claude"));
    own.extend(claude.chain(default).map(|dir| (dir, "Claude's folder")));
    (home, own)
}

/// Tells the `claude` wrapper in `bin` whose editor Ctrl+G opens (38.11), as the settings say; a
/// failure is a warning: the service still refuses a prompt the settings keep from Hive.
#[cfg(unix)]
fn own_editor(bin: &Path, settings: &settings::Store) {
    if let Err(err) = wrapper::own_editor(bin, !settings.prompt_in_hive()) {
        eprintln!("hive: warning: cannot set the editor of Claude's prompts: {err}");
    }
}

fn error(err: io::Error) -> Control {
    Control::Error {
        message: err.to_string(),
    }
}

#[cfg(test)]
fn test_state(dir: &Path) -> Arc<State> {
    test_state_with(dir, None)
}

/// [`test_state`] holding `power` while agents work.
#[cfg(test)]
fn test_state_with(dir: &Path, power: Option<Box<dyn power::Power>>) -> Arc<State> {
    let restore = Restore {
        file: dir.join("open-sessions.json"),
        pending: Mutex::new(Vec::new()),
    };
    let projects = Projects::load(dir.join("spaces.json"), &dir.join("projects.json"));
    // Its sessions' logs and processes are the test's own, never `~/.claude` nor the real
    // process table.
    let mut state = State::new(
        dir.into(),
        projects,
        Sessions::new(Some(dir.join("claude-projects"))),
        settings::Store::load(dir.join("settings.json")),
        Ports::new(dir.join("ports.json")),
        crate::offers::Offers::new(dir.join("offered-pulls.json")),
        restore,
    )
    .with_power(power);
    let procs = dir.join("procs");
    let _ = std::fs::create_dir_all(&procs);
    state.procs_dir = Some(procs);
    // No process, and none signalled: a test that needs some gives its own.
    #[cfg(unix)]
    {
        state.table = Some(Arc::new(resources::tests::Fake::default()));
    }
    Arc::new(state)
}

/// A teammate's app (bob's, in `role`, `space` selected) connected to `state`, for a test, as
/// [`test_app`].
#[cfg(all(test, unix))]
fn test_guest(
    state: &State,
    role: hive_protocol::ShareRole,
    space: Option<&str>,
) -> (
    Arc<Session>,
    mpsc::UnboundedReceiver<Frame>,
    mpsc::UnboundedReceiver<Frame>,
) {
    test_guest_app(state, role, (space, None))
}

/// [`test_guest`], its app's launch `app_id` given (29.14b).
#[cfg(all(test, unix))]
fn test_guest_app(
    state: &State,
    role: hive_protocol::ShareRole,
    (space, app_id): (Option<&str>, Option<String>),
) -> (
    Arc<Session>,
    mpsc::UnboundedReceiver<Frame>,
    mpsc::UnboundedReceiver<Frame>,
) {
    let (control, control_rx) = mpsc::unbounded_channel();
    let (terminal, terminal_rx) = mpsc::unbounded_channel();
    let who = Some(hive_protocol::Guest {
        name: "bob".into(),
        display: "Bob".into(),
        role,
    });
    let space = space.map(str::to_owned);
    let session = Session::new(
        state.session_id(),
        who,
        (app_id, None),
        space,
        control,
        terminal,
    );
    let session = Arc::new(session.bounded(session::IN_FLIGHT));
    state.apps.lock().push(session.clone());
    (session, control_rx, terminal_rx)
}

/// An app of the owner's connected to `state`, for a test: its session, with `keep` (26.15),
/// then what its control queue and its terminals' queue get.
#[cfg(test)]
fn test_app(
    state: &State,
    keep: Option<Duration>,
) -> (
    Arc<Session>,
    mpsc::UnboundedReceiver<Frame>,
    mpsc::UnboundedReceiver<Frame>,
) {
    let (control, control_rx) = mpsc::unbounded_channel();
    let (terminal, terminal_rx) = mpsc::unbounded_channel();
    let who = None;
    let session = Session::new(
        state.session_id(),
        who,
        (None, keep),
        None,
        control,
        terminal,
    );
    let session = Arc::new(session);
    state.apps.lock().push(session.clone());
    (session, control_rx, terminal_rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `get_moved` (37.16): one at a time, and none for one that a newer one, or the end of its
    /// session, replaced: before its turn no work is done, during it the answer is dropped.
    #[tokio::test(flavor = "multi_thread")]
    async fn only_the_newest_is_worked_out_and_answered_once_its_turn_comes() {
        let busy = Arc::new(Mutex::new(()));
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let (latest, worked) = (AtomicBool::new(true), AtomicU32::new(0));
        let newest = || latest.load(Ordering::SeqCst);
        let work = |still: bool| {
            let (latest, worked) = (&latest, &worked);
            Box::new(move || {
                worked.fetch_add(1, Ordering::SeqCst);
                latest.store(still, Ordering::SeqCst);
                Control::Bye { end: false }
            })
        };
        let done = Some(Control::Bye { end: false });
        assert_eq!(in_turn(&busy, &newest, work(true)).await, done);
        // Replaced while it is worked out, then before its turn.
        assert_eq!(in_turn(&busy, &newest, work(false)).await, None);
        assert_eq!(worked.load(Ordering::SeqCst), 2);
        assert_eq!(in_turn(&busy, &newest, work(true)).await, None);
        assert_eq!(worked.load(Ordering::SeqCst), 2);
        // Another is being worked out: it waits.
        latest.store(true, Ordering::SeqCst);
        let held = busy.clone().lock_owned().await;
        let waits = Duration::from_millis(50);
        let waiting = tokio::time::timeout(waits, in_turn(&busy, &newest, work(true))).await;
        assert!(waiting.is_err());
        assert_eq!(worked.load(Ordering::SeqCst), 2);
        drop(held);
        assert_eq!(in_turn(&busy, &newest, work(true)).await, done);
    }

    /// What waits for its turn when Hive is uninstalled would make its folder again.
    #[test]
    fn an_uninstall_takes_no_more_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        crate::health::tests::run(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a"), "a").unwrap();
        crate::health::tests::run(&repo, &["add", "a"]);
        crate::health::tests::commit(&repo, "a");
        let id = repo.display().to_string();
        let take = |now| state.snapshots.take(&repo, &id, "s", now);
        take(1).unwrap();
        assert_eq!(state.uninstall(&uninstall::Choice::default()), []);
        let refused = take(2).unwrap_err().to_string();
        assert_eq!(refused, "Hive is being uninstalled");
    }

    #[tokio::test]
    async fn a_replaced_request_is_not_answered_the_newest_is() {
        let tmp = tempfile::tempdir().unwrap();
        let state = test_state(tmp.path());
        let (control, mut queued) = mpsc::unbounded_channel();
        let (terminal, _) = mpsc::unbounded_channel();
        let session = Session::new(1, None, (None, None), None, control, terminal);
        state.reply_newest(&session, None);
        assert!(queued.try_recv().is_err());
        let answer = Control::Silences {
            spaces: Default::default(),
        };
        state.reply_newest(&session, Some(answer.clone()));
        let frame = queued.try_recv().unwrap();
        assert_eq!((frame.channel, frame.to_control().unwrap()), (0, answer));
        assert!(queued.try_recv().is_err());
    }

    /// The plugins' first read (31.2c): waited for at most [`PLUGINS_WAIT`] and only once (a
    /// read that hangs never holds every later connect), not at all once done, nor on a remote
    /// service.
    #[tokio::test]
    async fn the_plugins_first_read_is_waited_for_at_most_a_second_and_once() {
        let tmp = tempfile::tempdir().unwrap();
        let waited = |state: Arc<State>| async move {
            let start = std::time::Instant::now();
            state.plugins_settled().await;
            start.elapsed()
        };
        // Never read (a dev plugin's folder that no longer answers): one wait, then none.
        let hung = test_state(tmp.path());
        let held = waited(hung.clone()).await;
        assert!(held >= PLUGINS_WAIT, "{held:?}");
        assert!(waited(hung.clone()).await < Duration::from_millis(100));
        // Read meanwhile: let go then, well before the deadline; then at once.
        let other = tempfile::tempdir().unwrap();
        let state = test_state(other.path());
        let read = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            read.plugins_read.send_replace(true);
        });
        let held = waited(state.clone()).await;
        assert!(
            held >= Duration::from_millis(100) && held < PLUGINS_WAIT,
            "{held:?}"
        );
        assert!(waited(state).await < Duration::from_millis(100));
        // A remote service has none to wait for.
        let third = tempfile::tempdir().unwrap();
        let mut remote = test_state(third.path());
        Arc::get_mut(&mut remote).unwrap().plugins_dir = None;
        let start = std::time::Instant::now();
        remote.plugins_settled().await;
        assert!(start.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn comments_that_cannot_be_dropped_are_only_a_warning() {
        let tmp = tempfile::tempdir().unwrap();
        let state = test_state(tmp.path());
        let worktree = tmp.path().join("w").display().to_string();
        let file = tmp.path().join("comments.json");
        let kept = serde_json::json!({ &worktree: { "next": 0, "comments": [], "files": {} } });
        std::fs::write(&file, kept.to_string()).unwrap();
        // The temporary file of the save is taken: nothing is saved.
        std::fs::create_dir_all(tmp.path().join("comments.tmp/x")).unwrap();
        state.forget_comments(std::slice::from_ref(&worktree));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), kept.to_string());
        std::fs::remove_dir_all(tmp.path().join("comments.tmp")).unwrap();
        state.forget_comments(&[worktree]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
    }

    #[test]
    fn seen_marks_that_cannot_be_dropped_are_only_a_warning() {
        let tmp = tempfile::tempdir().unwrap();
        let state = test_state(tmp.path());
        let worktree = tmp.path().join("w").display().to_string();
        let file = tmp.path().join("seen.json");
        let marks = serde_json::json!({ &worktree: { "head": { "a": "x" } } }).to_string();
        std::fs::write(&file, &marks).unwrap();
        // The temporary file of the save is taken: nothing is saved.
        std::fs::create_dir_all(tmp.path().join("seen.tmp/x")).unwrap();
        state.forget_seen(std::slice::from_ref(&worktree));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), marks);
        std::fs::remove_dir_all(tmp.path().join("seen.tmp")).unwrap();
        state.forget_seen(&[worktree]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
    }

    #[test]
    fn terminals_are_kept_for_at_most_seven_days() {
        assert_eq!(keep_for(90), Duration::from_secs(90));
        let week = 7 * 24 * 3600;
        assert_eq!(keep_for(week), Duration::from_secs(week));
        assert_eq!(keep_for(week + 1), Duration::from_secs(week));
        assert_eq!(keep_for(u64::MAX), Duration::from_secs(week));
    }

    #[test]
    fn the_home_folder_and_hives_and_claudes_folders_are_protected() {
        let paths = Paths {
            runtime: "/run".into(),
            data: "/h/.hive".into(),
            config: "/h/config".into(),
            logs: "/run".into(),
        };
        let vars = |vars: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                let found = vars.iter().find(|(k, _)| *k == key);
                found.map(|(_, v)| OsString::from(v))
            }
        };
        let hive = (PathBuf::from("/h/config"), "Hive's folder");
        let claude = |dir: &str| (PathBuf::from(dir), "Claude's folder");
        const SET: &[(&str, &str)] = &[(crate::dirs::HOME, "/h"), ("CLAUDE_CONFIG_DIR", "/c")];
        assert_eq!(
            protected(&paths, vars(SET)),
            (
                Some(PathBuf::from("/h")),
                vec![hive.clone(), claude("/c"), claude("/h/.claude")]
            )
        );
        // An empty home is none; Claude's folder is then the one set, if any.
        const EMPTY: &[(&str, &str)] = &[(crate::dirs::HOME, ""), ("CLAUDE_CONFIG_DIR", "/c")];
        assert_eq!(
            protected(&paths, vars(EMPTY)),
            (None, vec![hive.clone(), claude("/c")])
        );
        assert_eq!(protected(&paths, vars(&[])), (None, vec![hive]));
    }

    #[tokio::test]
    async fn the_service_ends_once_a_folder_being_deleted_is_gone_or_after_the_wait() {
        let ms = Duration::from_millis;
        // Nothing being deleted: no wait.
        let started = std::time::Instant::now();
        wait_deletes(&|| false, ms(5_000)).await;
        assert!(started.elapsed() < ms(2_000));
        // A delete: until it ends.
        let deleting = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let ends = deleting.clone();
        tokio::spawn(async move {
            tokio::time::sleep(ms(300)).await;
            ends.store(false, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        wait_deletes(&|| deleting.load(Ordering::SeqCst), ms(5_000)).await;
        assert!((ms(300)..ms(3_000)).contains(&started.elapsed()));
        // One that never ends: the wait, no longer.
        let started = std::time::Instant::now();
        wait_deletes(&|| true, ms(200)).await;
        assert!((ms(200)..ms(3_000)).contains(&started.elapsed()));
    }

    #[test]
    fn a_stopped_task_is_out_of_its_blocking_work_before_the_runtime_shuts_down() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let blocked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ms = std::time::Duration::from_millis;
        let work = {
            let blocked = blocked.clone();
            move || {
                tokio::task::block_in_place(|| std::thread::sleep(ms(300)));
                blocked.store(true, Ordering::SeqCst);
                ms(10_000)
            }
        };
        // Blocking work, then a timer polled in the same step (one line: the task never
        // gets past the timer, it is stopped there).
        let task = runtime.spawn(async move { tokio::time::sleep(work()).await });
        runtime.block_on(async {
            tokio::time::sleep(ms(50)).await;
            stop(task).await;
        });
        assert!(blocked.load(Ordering::SeqCst));
        runtime.shutdown_background();
    }

    #[test]
    fn scripts_are_read_again_only_for_the_worktree_the_app_has_them_of() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let had = Control::Scripts {
            path: "/x".into(),
            scripts: Vec::new(),
            problems: Vec::new(),
            port: None,
        };
        let (app, mut sent, _) = test_app(&state, None);
        let (other, _, _) = test_app(&state, None);
        runtime.block_on(async {
            // Nothing asked: nothing read.
            state.rescript(None).await;
            assert_eq!(*app.scripted(), None);
            // A change in another worktree leaves them be.
            *app.scripted() = Some(had.clone());
            *other.scripted() = Some(had.clone());
            state.rescript(Some("/y")).await;
            assert_eq!(*app.scripted(), Some(had.clone()));
            // That worktree is no longer followed: forgotten, nothing sent, for each app that
            // had them.
            state.rescript(Some("/x")).await;
            assert_eq!(*app.scripted(), None);
            assert_eq!(*other.scripted(), None);
            assert!(sent.try_recv().is_err());
        });
    }

    #[test]
    fn the_registry_watch_ends_only_without_a_watcher() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        // It ends instead of waiting for changes forever.
        let failed = Err(io::Error::other("no inotify"));
        runtime.block_on(watch_registry(state.clone(), failed));
        // With a watcher it follows the projects (again on a change of them) until stopped.
        state.refollow.notify_one();
        let watching = runtime.spawn(watch_registry(state, Registry::new()));
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!watching.is_finished());
        // Not waited for: a watch that never yields (a broken `Registry::changed`) cannot
        // hold the test up.
        runtime.shutdown_background();
    }

    /// R32.2.3: the registry watch sends a space switched to its health; the projects followed
    /// changing otherwise (`refollow`), no status.
    #[test]
    fn a_space_switch_seen_by_the_registry_watch_refreshes_the_health() {
        use crate::health::tests::{commit, run};
        let dir = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(dir.path()).unwrap();
        let (root, hive) = (top.join("r"), top.join("hive"));
        for dir in [&root, &hive] {
            std::fs::create_dir(dir).unwrap();
        }
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        let root = root.display().to_string();
        let state = test_state(&hive);
        state.projects.add(&root).unwrap();
        let (_app, mut to_app, _) = test_app(&state, None);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        // The next message the app gets within `wait`, as JSON.
        let mut next = |wait: Duration| {
            let deadline = std::time::Instant::now() + wait;
            let frame = std::iter::from_fn(|| {
                std::thread::sleep(Duration::from_millis(10));
                Some(to_app.try_recv().ok())
            })
            .take_while(|_| std::time::Instant::now() < deadline)
            .find_map(|frame| frame);
            frame.map(|f| serde_json::to_value(f.to_control().unwrap()).unwrap())
        };
        state.refollow.notify_one();
        let _watching = runtime.spawn(watch_registry(state.clone(), Registry::new()));
        let projects = next(Duration::from_secs(5)).unwrap();
        assert_eq!(projects["type"], "projects", "{projects}");
        // The app has the projects; a status it lacks is sent at a space switch only.
        state.sent().changed(&root, &None);
        state.refollow.notify_one();
        assert_eq!(next(Duration::from_secs(1)), None);
        state.space_switched.notify_one();
        let status = next(Duration::from_secs(5)).unwrap();
        assert_eq!(status["type"], "worktree_status", "{status}");
        assert_eq!(status["path"], root.as_str());
        assert_eq!(status["status"]["changes"], 0, "{status}");
        runtime.shutdown_background();
    }

    #[test]
    fn the_sessions_watch_ends_only_without_a_watcher() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        // It ends instead of waiting for changes forever.
        let failed = Err(io::Error::other("no inotify"));
        runtime.block_on(watch_sessions(state.clone(), failed));
        // With a watcher it follows the accounts' folders (again when the app asks) until
        // stopped.
        state.sessions_follow.notify_one();
        let watching = runtime.spawn(watch_sessions(state, session_watch::Watch::new()));
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!watching.is_finished());
        runtime.shutdown_background();
    }

    #[test]
    fn the_sessions_list_reads_this_machines_processes_unless_given_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = test_state(dir.path());
        let procs = dir.path().join("procs");
        assert!(matches!(state.procs(), procs::Source::Dir(d) if d == procs));
        Arc::get_mut(&mut state).unwrap().procs_dir = None;
        assert!(matches!(state.procs(), procs::Source::System));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_changed_sessions_list_is_sent_only_to_an_app_that_has_one() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (app, mut frames, _) = test_app(&state, None);
        let (_without, mut not_listed, _) = test_app(&state, None);
        let watching = tokio::spawn(watch_sessions(state.clone(), session_watch::Watch::new()));
        let wait = session_watch::QUIET + std::time::Duration::from_millis(500);
        // An agent detected before the app asked for the sessions: nothing is sent.
        state.sessions_poke.notify_one();
        tokio::time::sleep(wait).await;
        assert!(frames.try_recv().is_err());
        // Once it has a list, a burst of agents detected or ended sends the new one, once; and
        // only to it.
        *app.listed() = Some(Control::ListSessions);
        for _ in 0..3 {
            state.sessions_poke.notify_one();
        }
        let frame = tokio::time::timeout(std::time::Duration::from_secs(10), frames.recv())
            .await
            .unwrap()
            .unwrap();
        // The test's own logs and processes (none), never `~/.claude` nor the process table.
        let sessions = frame.to_control();
        let none = Control::Sessions {
            sessions: Vec::new(),
            error: None,
            truncated: false,
        };
        assert_eq!(sessions.ok(), Some(none));
        tokio::time::sleep(wait).await;
        assert!(frames.try_recv().is_err());
        assert!(not_listed.try_recv().is_err());
        watching.abort();
    }

    #[tokio::test]
    async fn an_app_hears_of_its_own_terminals_and_the_kept_ones_never_anothers() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (one, mut to_one, _) = test_app(&state, None);
        let (two, mut to_two, _) = test_app(&state, None);
        // Each opened a terminal on its channel 1: the first is terminal 1, the second 2.
        one.channels().map(1, 1);
        two.channels().map(1, 2);
        let sent = |queue: &mut mpsc::UnboundedReceiver<Frame>| {
            let frames = std::iter::from_fn(|| queue.try_recv().ok());
            frames
                .map(|f| (f.channel, f.to_control().unwrap()))
                .collect::<Vec<_>>()
        };
        state.to_app(2, &Control::UnhookedAgent).await;
        assert_eq!(sent(&mut to_two), [(1, Control::UnhookedAgent)]);
        assert_eq!(sent(&mut to_one), []);
        state.to_app(1, &Control::UnhookedAgent).await;
        assert_eq!(sent(&mut to_one), [(1, Control::UnhookedAgent)]);
        assert_eq!(sent(&mut to_two), []);
        // A kept one no app has attached yet: every app hears of it by its id.
        state.to_app(9, &Control::UnhookedAgent).await;
        assert_eq!(sent(&mut to_one), [(9, Control::UnhookedAgent)]);
        assert_eq!(sent(&mut to_two), [(9, Control::UnhookedAgent)]);
    }

    #[tokio::test]
    async fn the_watches_still_running_at_the_end_are_taken_to_stop() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (watching, _, _) = test_app(&state, None);
        let (_idle, _, _) = test_app(&state, None);
        let (open, _) = tokio::sync::watch::channel(Vec::new());
        let task = tokio::spawn(std::future::pending::<()>());
        *watching.watching.lock().await = Some(Watching {
            path: "/r".into(),
            task,
            open,
        });
        let left = watches_left(&state).await;
        assert_eq!(left.len(), 1);
        assert!(watching.watching.lock().await.is_none());
        for task in left {
            stop(task).await;
        }
        assert!(watches_left(&state).await.is_empty());
    }

    #[test]
    fn a_failed_accept_is_logged_first_then_once_a_minute_at_most() {
        let mut logged = None;
        let start = std::time::Instant::now();
        assert!(log_due(&mut logged, start));
        assert_eq!(logged, Some(start));
        let tick = Duration::from_millis(1);
        assert!(!log_due(&mut logged, start + ACCEPT_LOG_EVERY - tick));
        assert_eq!(logged, Some(start));
        assert!(log_due(&mut logged, start + ACCEPT_LOG_EVERY));
        assert_eq!(logged, Some(start + ACCEPT_LOG_EVERY));
        // A clock gone back logs nothing.
        assert!(!log_due(&mut logged, start));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn statuses_sent_to_some_apps_only_are_not_taken_as_every_apps() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::paths::canonical(dir.path()).unwrap().join("r");
        std::fs::create_dir(&root).unwrap();
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["init", "-q", "-b", "main"])
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .unwrap();
        assert!(status.success());
        let state = test_state(dir.path());
        state.projects.add(&root.display().to_string()).unwrap();
        let projects = state.projects.list();
        // One app has the projects already, the other not: only the other is sent them, so
        // the statuses they carry are not the apps' yet.
        let (known, _, _) = test_app(&state, None);
        known.reply(
            0,
            &Control::Projects {
                projects: projects.clone(),
            },
            None,
        );
        let (_new, mut to_new, _) = test_app(&state, None);
        state.worktrees_changed(Changed::Every).await;
        assert!(to_new.try_recv().is_ok());
        let unsent = tokio::task::block_in_place(|| state.health_changed(&projects, None));
        assert_eq!(unsent.len(), 1, "{unsent:?}");
        // Every app sent them: they are.
        let dir = tempfile::tempdir().unwrap();
        let alone = test_state(dir.path());
        alone.projects.add(&root.display().to_string()).unwrap();
        let (_only, mut to_only, _) = test_app(&alone, None);
        alone.worktrees_changed(Changed::Every).await;
        assert!(to_only.try_recv().is_ok());
        let unsent = tokio::task::block_in_place(|| alone.health_changed(&projects, None));
        assert_eq!(unsent, []);
    }

    /// The projects an app is sent next, by id, with their worktrees' paths and statuses.
    fn sent_projects(
        queue: &mut mpsc::UnboundedReceiver<Frame>,
    ) -> HashMap<String, Vec<(String, Option<hive_protocol::WorktreeStatus>)>> {
        let frame = queue.try_recv().unwrap();
        let sent = serde_json::to_value(frame.to_control().unwrap()).unwrap();
        assert_eq!(sent["type"], "projects", "{sent}");
        let projects: Vec<Project> = serde_json::from_value(sent["projects"].clone()).unwrap();
        let worktrees = |p: &Project| {
            let each = p
                .worktrees
                .iter()
                .map(|w| (w.path.clone(), w.status.clone()));
            each.collect()
        };
        (projects.iter())
            .map(|p| (p.id.clone(), worktrees(p)))
            .collect()
    }

    /// R32.2.4: a worktree made in one of two projects lists and checks that one again; the
    /// other carries the statuses last sent (which the tick keeps current).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_worktree_change_checks_only_its_own_project_again() {
        use crate::health::tests::{commit, run};
        let dir = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(dir.path()).unwrap();
        let [one, two] = ["one", "two"].map(|name| {
            let root = top.join(name);
            std::fs::create_dir(&root).unwrap();
            run(&root, &["init", "-q", "-b", "main"]);
            commit(&root, "a");
            root.display().to_string()
        });
        let followed = |name: &str| {
            let hive = top.join(name);
            std::fs::create_dir(&hive).unwrap();
            let state = test_state(&hive);
            for root in [&one, &two] {
                state.projects.add(root).unwrap();
            }
            state
        };
        let state = followed("hive");
        let (_app, mut to_app, _) = test_app(&state, None);
        state.worktrees_changed(Changed::Every).await;
        let first = sent_projects(&mut to_app);
        assert!(first[&one][0].1.is_some(), "{first:?}");

        // `one`'s status as the app last had it; a new worktree in `two`, which its agent
        // (in `two`) made.
        let kept = Some(hive_protocol::WorktreeStatus {
            changes: 99,
            ..first[&one][0].1.clone().unwrap()
        });
        state.sent().changed(&one, &kept);
        std::fs::write(Path::new(&one).join("new"), "").unwrap();
        let made = top.join("made").display().to_string();
        let args = ["worktree", "add", "-q", "-b", "made", &made];
        run(Path::new(&two), &args);
        let two_only = Changed::Roots(BTreeSet::from([two.clone()]));
        let places = [Some(made.clone()), Some(two.clone())];
        let hooked = tokio::task::block_in_place(|| state.hooked(&places));
        assert_eq!(hooked, two_only);
        state.worktrees_changed(two_only).await;
        let got = sent_projects(&mut to_app);
        assert_eq!(got[&one], [(one.clone(), kept.clone())]);
        let made_status = &got[&two][1];
        assert_eq!(made_status.0, made);
        assert_eq!(made_status.1.as_ref().map(|s| s.ahead), Some(Some(0)));
        // Noted as the app's.
        assert!(!state.sent().changed(&made, &made_status.1));

        // A project with a worktree no status was sent for yet is checked.
        let fresh = followed("fresh");
        let (_other, mut to_other, _) = test_app(&fresh, None);
        fresh
            .worktrees_changed(Changed::Roots(BTreeSet::new()))
            .await;
        let got = sent_projects(&mut to_other);
        assert_eq!(got[&one][0].1.as_ref().map(|s| s.changes), Some(1));
        // Every project when the change may be anywhere: `one` counted afresh.
        std::fs::write(Path::new(&one).join("other"), "").unwrap();
        let w = top.join("w").display().to_string();
        run(Path::new(&one), &["worktree", "add", "-q", "-b", "w", &w]);
        state.worktrees_changed(Changed::Every).await;
        let got = sent_projects(&mut to_app);
        assert_eq!(got[&one][0].1.as_ref().map(|s| s.changes), Some(2));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_worktree_hook_names_the_project_of_its_worktree_or_of_its_agent() {
        use crate::health::tests::{commit, run};
        let dir = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(dir.path()).unwrap();
        let root = top.join("r");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        let gone = top.join("gone");
        let gone_path = gone.display().to_string();
        run(&root, &["worktree", "add", "-q", "-b", "gone", &gone_path]);
        let [folder, hive, inside] = [top.join("folder"), top.join("hive"), root.join("x")];
        for dir in [&folder, &hive, &inside] {
            std::fs::create_dir(dir).unwrap();
        }
        let state = test_state(&hive);
        let id = root.display().to_string();
        for path in [&id, &folder.display().to_string()] {
            state.projects.add(path).unwrap();
        }
        let only = Changed::Roots(BTreeSet::from([id.clone()]));
        let at = |path: &Path| Some(path.display().to_string());
        // A worktree removed: its path as listed (before), its folder gone.
        assert_eq!(state.projects.list()[0].worktrees.len(), 2);
        std::fs::remove_dir_all(&gone).unwrap();
        tokio::task::block_in_place(|| {
            assert_eq!(state.hooked(&[Some(gone_path.clone()), None]), only);
            // Inside a worktree; else the agent's folder.
            assert_eq!(state.hooked(&[at(&root.join("x")), None]), only);
            assert_eq!(state.hooked(&[at(&top.join("x")), at(&root)]), only);
            // Nowhere followed, or in a folder project: anything may have changed.
            assert_eq!(state.hooked(&[None, at(&top)]), Changed::Every);
            assert_eq!(state.hooked(&[]), Changed::Every);
            assert_eq!(state.hooked(&[at(&folder), at(&root)]), Changed::Every);
        });

        // The repository followed twice (also through a linked worktree, as a spaces file may
        // have it): both, as the registry maps their git dir; another repository, alone.
        let kept = top.join("kept").display().to_string();
        run(&root, &["worktree", "add", "-q", "-b", "kept", &kept]);
        let other = top.join("other");
        std::fs::create_dir(&other).unwrap();
        run(&other, &["init", "-q", "-b", "main"]);
        commit(&other, "a");
        let other = other.display().to_string();
        state.projects.add(&other).unwrap();
        let twice = |spaces: &mut Spaces| {
            spaces.spaces[0].projects.push(kept.clone());
            Ok(())
        };
        state.projects.change_spaces(twice).unwrap();
        tokio::task::block_in_place(|| {
            let both = Changed::Roots(BTreeSet::from([id.clone(), kept.clone()]));
            assert_eq!(state.hooked(&[at(&inside), None]), both);
            let alone = Changed::Roots(BTreeSet::from([other.clone()]));
            assert_eq!(state.hooked(&[Some(other.clone()), None]), alone);
        });
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_accept_failure_that_passes_is_tried_again_and_any_other_ends_the_service() {
        let mut logged = None;
        let (stream, _other) = UnixStream::pair().unwrap();
        assert!(taken(Ok(stream), &mut logged).await.unwrap().is_some());
        assert_eq!(logged, None);
        let error = |code| Err::<UnixStream, _>(io::Error::from_raw_os_error(code));
        for code in [
            nix::libc::EMFILE,
            nix::libc::ENFILE,
            nix::libc::ECONNABORTED,
        ] {
            let started = std::time::Instant::now();
            let mut fresh = None;
            assert!(
                matches!(taken(error(code), &mut fresh).await, Ok(None)),
                "{code}"
            );
            assert!(started.elapsed() >= ACCEPT_RETRY);
            // Logged, the first time.
            assert!(fresh.is_some_and(|at| at >= started), "{code}");
        }
        // Logged at most once a minute.
        let first = std::time::Instant::now();
        taken(error(nix::libc::EMFILE), &mut logged).await.unwrap();
        let at = logged.unwrap();
        assert!(at >= first);
        taken(error(nix::libc::EMFILE), &mut logged).await.unwrap();
        assert_eq!(logged, Some(at));
        let long_ago = at.checked_sub(ACCEPT_LOG_EVERY).unwrap();
        logged = Some(long_ago);
        taken(error(nix::libc::EMFILE), &mut logged).await.unwrap();
        assert!(logged.unwrap() > at);
        let ended = taken(error(nix::libc::EACCES), &mut logged)
            .await
            .unwrap_err();
        assert_eq!(ended.raw_os_error(), Some(nix::libc::EACCES));
        let other = taken::<UnixStream>(Err(io::Error::other("x")), &mut logged).await;
        assert_eq!(other.unwrap_err().to_string(), "x");
    }

    #[tokio::test]
    async fn a_change_one_app_made_reaches_every_app_and_a_refusal_only_it() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (one, mut to_one, _) = test_app(&state, None);
        let (_two, mut to_two, _) = test_app(&state, None);
        let sharing = Control::Sharing {
            sharing: Default::default(),
            owner: "alice".into(),
            groups: vec![],
            spaces: vec![],
            unavailable: None,
            error: None,
        };
        let comments = Control::Comments {
            path: "/r".into(),
            comments: vec![],
        };
        let settings = state.settings.message(Default::default());
        let spaces = state.projects.spaces_message();
        for message in [&sharing, &comments, &settings, &spaces] {
            state.changed(&one, message).await;
            for queue in [&mut to_one, &mut to_two] {
                let got = queue.try_recv().unwrap().to_control().unwrap();
                assert_eq!(&got, message);
            }
        }
        let refused = Control::SpaceFailed {
            message: "no".into(),
        };
        state.changed(&one, &refused).await;
        assert_eq!(to_one.try_recv().unwrap().to_control().unwrap(), refused);
        assert!(to_two.try_recv().is_err());
    }

    #[test]
    fn a_reply_with_no_projects_is_given_no_health() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let mut reply = Control::ListSessions;
        state.with_health(&mut reply, true);
        assert_eq!(reply, Control::ListSessions);
        // One project's: its health, not noted as every app's when it is not.
        let elsewhere = tempfile::tempdir().unwrap();
        let folder = crate::paths::canonical(elsewhere.path()).unwrap().join("f");
        std::fs::create_dir(&folder).unwrap();
        let project = state.projects.add(&folder.display().to_string()).unwrap();
        let mut added = Control::ProjectAdded { project };
        state.with_health(&mut added, false);
        assert!(matches!(added, Control::ProjectAdded { .. }));
        assert!(state.sent().changed(&folder.display().to_string(), &None));

        // Every reply of one project gives its worktrees their status.
        use crate::health::tests::{commit, run};
        let root = crate::paths::canonical(elsewhere.path()).unwrap().join("r");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        let path = root.display().to_string();
        let project = state.projects.add(&path).unwrap();
        assert_eq!(project.worktrees[0].status, None);
        let replies = [
            Control::ProjectCreated {
                project: project.clone(),
                path: path.clone(),
            },
            Control::WorktreeRenamed {
                project: project.clone(),
                from: path.clone(),
                path: path.clone(),
            },
        ];
        for mut reply in replies {
            state.with_health(&mut reply, false);
            let sent = serde_json::to_value(&reply).unwrap();
            let status = &sent["project"]["worktrees"][0]["status"];
            assert_eq!(status["changes"], 0, "{sent}");
            assert_eq!(status["merged"], false, "{sent}");
        }
    }

    #[test]
    fn a_reply_to_one_app_of_several_is_not_every_apps() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        assert!(state.alone());
        let _one = test_app(&state, None);
        assert!(state.alone());
        let _two = test_app(&state, None);
        assert!(!state.alone());
    }

    #[test]
    fn a_reply_to_a_teammate_is_cut_to_the_shared_spaces() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (control, mut sent) = mpsc::unbounded_channel();
        let (terminal, _) = mpsc::unbounded_channel();
        let who = Some(hive_protocol::Guest {
            name: "bob".into(),
            display: "Bob".into(),
            role: hive_protocol::ShareRole::Viewer,
        });
        let bob = Session::new(7, who, (None, None), None, control, terminal);
        // Nothing is shared here: the spaces reach him, with none in them.
        state.reply(&bob, 0, &state.projects.spaces_message());
        let frame = sent.try_recv().unwrap();
        let spaces = Control::Spaces {
            spaces: vec![],
            current: String::new(),
        };
        assert_eq!(frame.to_control().unwrap(), spaces);
    }

    #[test]
    fn an_unchanged_sessions_list_is_not_sent_again() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (app, _, _) = test_app(&state, None);
        let (other, _, _) = test_app(&state, None);
        let list = |error: Option<&str>| Control::Sessions {
            sessions: vec![],
            error: error.map(Into::into),
            truncated: false,
        };
        assert!(new_to(&app, &list(None)));
        assert!(!new_to(&app, &list(None)));
        assert!(new_to(&app, &list(Some("x"))));
        // Anything else always goes.
        assert!(new_to(&app, &Control::ListSessions));
        assert!(new_to(&app, &Control::ListSessions));
        assert!(!new_to(&app, &list(Some("x"))));
        // Each app has its own: the other has none yet.
        assert!(new_to(&other, &list(Some("x"))));
        // A new app, or a reloaded UI, has none.
        *app.listed() = None;
        assert!(new_to(&app, &list(Some("x"))));
    }

    #[test]
    fn a_path_ask_already_running_is_not_started_again() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        state.asking_path.store(true, Ordering::SeqCst);
        // Without a runtime, starting another ask would panic.
        state.ask_user_path();
        assert!(state.asking_path.load(Ordering::SeqCst));
        assert_eq!(*state.user_path.borrow(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_health_check_can_be_stopped_when_every_tick_is_late() {
        // Git slower than the interval (30 s in the service): the next tick is always due.
        let dir = tempfile::tempdir().unwrap();
        let root = crate::paths::canonical(dir.path()).unwrap().join("r");
        std::fs::create_dir(&root).unwrap();
        crate::health::tests::run(&root, &["init", "-q"]);
        crate::health::tests::commit(&root, "a");
        let state = test_state(dir.path());
        state.projects.add(&root.display().to_string()).unwrap();
        // Aborted, a task only ends where it waits: tokio's budget, which would make a loop that
        // never waits by itself do so now and then, is left out.
        let ticking = watch_health(state, std::time::Duration::from_millis(1));
        let ticking = tokio::spawn(tokio::task::unconstrained(ticking));
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        ticking.abort();
        // The tick going on, far below a second; a loop that never waits took 5 s to over 10.
        let ended = tokio::time::timeout(std::time::Duration::from_secs(5), ticking).await;
        assert!(ended.expect("still running").unwrap_err().is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn changed_worktree_statuses_are_sent_on_every_tick() {
        // Through a real daemon this would take the 30 s interval.
        let dir = tempfile::tempdir().unwrap();
        let root = crate::paths::canonical(dir.path()).unwrap().join("r");
        std::fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "a"]);
        let state = test_state(dir.path());
        let path = root.display().to_string();
        state.projects.add(&path).unwrap();
        let (_app, mut sent, _) = test_app(&state, None);
        let ticking = tokio::spawn(watch_health(
            state.clone(),
            std::time::Duration::from_millis(50),
        ));
        let next = async |sent: &mut mpsc::UnboundedReceiver<Frame>| {
            let frame = tokio::time::timeout(std::time::Duration::from_secs(10), sent.recv());
            let control = frame
                .await
                .expect("no status")
                .unwrap()
                .to_control()
                .unwrap();
            let json = serde_json::to_value(control).unwrap();
            assert_eq!(
                (&json["type"], &json["path"]),
                (&"worktree_status".into(), &path.as_str().into())
            );
            json["status"]["changes"].as_u64().unwrap()
        };
        // Sent when first seen, then only when it changed.
        assert_eq!(next(&mut sent).await, 0);
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(sent.try_recv().is_err(), "sent again unchanged");
        std::fs::write(root.join("new"), "").unwrap();
        assert_eq!(next(&mut sent).await, 1);
        std::fs::remove_file(root.join("new")).unwrap();
        assert_eq!(next(&mut sent).await, 0);
        // A worktree made behind Hive's back is not listed by a tick (19.5)…
        let added = crate::paths::canonical(dir.path()).unwrap().join("w");
        git(&["worktree", "add", "-q", "-b", "w", added.to_str().unwrap()]);
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(sent.try_recv().is_err(), "listed by a tick");
        // …but once git's registry says the worktrees changed (`watch_registry`).
        state.projects.forget();
        let frame = tokio::time::timeout(std::time::Duration::from_secs(10), sent.recv());
        let control = frame.await.expect("no status").unwrap().to_control();
        let json = serde_json::to_value(control.unwrap()).unwrap();
        assert_eq!(json["path"], added.display().to_string());
        ticking.abort();
    }

    #[test]
    fn a_change_in_one_worktree_sends_only_its_status_with_its_totals() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::paths::canonical(dir.path()).unwrap();
        let root = base.join("r");
        std::fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "a"]);
        for name in ["w", "x"] {
            let path = base.join(name);
            git(&["worktree", "add", "-q", "-b", name, path.to_str().unwrap()]);
        }
        let state = test_state(dir.path());
        state.projects.add(&root.display().to_string()).unwrap();
        let projects = state.projects.list();
        assert_eq!(projects[0].worktrees.len(), 3);
        let sent = |only: &Path, files| {
            let path = only.display().to_string();
            let totals = changes::Totals {
                files,
                added: 2 * files,
                removed: files,
            };
            state.health_changed(&projects, Some((&path, Some(totals))))
        };
        // Its status as git reads it, with the totals counted for it.
        let expected = |name: &str, files| {
            let path = base.join(name).display().to_string();
            let w = projects[0].worktrees.iter().find(|w| w.path == path);
            let status = hive_protocol::WorktreeStatus {
                changes: files,
                added: 2 * files,
                removed: files,
                ..health::of(&projects[0], w.unwrap(), None).unwrap()
            };
            Control::WorktreeStatus {
                path,
                status: Some(status),
            }
        };
        // Only the worktree that changed, of three.
        for (name, files) in [("w", 3), ("r", 5)] {
            let statuses = sent(&base.join(name), files);
            assert_eq!(statuses, vec![expected(name, files)], "{name}");
        }
        // Unchanged since: nothing.
        assert_eq!(sent(&base.join("w"), 3), vec![]);
    }

    /// 21.10's wait, moved from `src/sessions.test.ts` (32.8q): a resume waits for its log's
    /// move at most 30 s ([`MOVE_WAIT`], 1 s here), one move of a session at a time, held until
    /// the move itself ends (a timed-out one too); past the wait the resume fails, and once the
    /// move ended the next one moves again.
    #[tokio::test]
    async fn a_move_is_waited_for_at_most_30_s_and_one_move_of_a_session_at_a_time() {
        // The moves that ran: a refused one never does (as the app asked for one move only).
        static RAN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn moves() -> io::Result<()> {
            RAN.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        let ran = || RAN.load(Ordering::SeqCst);
        assert_eq!(MOVE_WAIT, Duration::from_secs(30));
        let wait = Duration::from_secs(1);
        let moving = Moving::default();
        let (release, held) = std::sync::mpsc::channel::<()>();
        // Says so once dropped: the hung move's answer, which its thread drops (nothing waits for
        // it past the wait) only after it let the session go.
        struct Ended(std::sync::mpsc::Sender<()>);
        impl Drop for Ended {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let (ended, gone) = std::sync::mpsc::channel::<()>();
        // The move never answers within the wait, then fails.
        let hung = move || {
            let _ = held.recv();
            std::panic::panic_any(Ended(ended))
        };
        let start = std::time::Instant::now();
        let first = moved_within(&moving, ("s", wait), Box::new(hung));
        let others = async {
            tokio::task::yield_now().await;
            let again = moved_within(&moving, ("s", wait), Box::new(moves)).await;
            let refused_ran = ran();
            // Another session's move is never held up.
            let other = moved_within(&moving, ("t", wait), Box::new(moves)).await;
            (again, refused_ran, other, start.elapsed())
        };
        let (first, (again, refused_ran, other, at)) = tokio::join!(first, others);
        let already = "Cannot move the session: it is already being moved";
        assert_eq!(again, Err(already.to_owned()));
        assert_eq!(refused_ran, 0);
        assert_eq!((other, ran()), (Ok(()), 1));
        assert!(at < wait, "{at:?}");
        let late = "Cannot move the session: it did not move within 1 s";
        assert_eq!(first, Err(late.to_owned()));
        assert!(start.elapsed() >= wait);
        // Its move still runs: another of that session is refused, and never runs.
        let still = moved_within(&moving, ("s", wait), Box::new(moves)).await;
        assert_eq!((still, ran()), (Err(already.to_owned()), 1));
        // Once it ended, the next one is asked again, and its answer heard.
        release.send(()).unwrap();
        gone.recv_timeout(Duration::from_secs(10)).unwrap();
        let free = || moving.lock().unwrap().is_empty();
        assert!(free());
        assert_eq!(
            moved_within(&moving, ("s", wait), Box::new(moves)).await,
            Ok(())
        );
        assert_eq!(ran(), 2);
        let refused = || {
            Err(io::Error::other(
                "the account already has a log of session s",
            ))
        };
        let why = "Cannot move the session: the account already has a log of session s";
        let answer = moved_within(&moving, ("s", wait), Box::new(refused)).await;
        assert_eq!(answer, Err(why.to_owned()));
        // A move that panics fails its resume and holds no later one up.
        let broken = moved_within(&moving, ("s", wait), Box::new(|| panic!("broken"))).await;
        assert!(broken.is_err_and(|why| why.starts_with("Cannot move the session: ")));
        assert!(free());
    }

    /// A session id as Claude writes them (a process's arguments name only such a one).
    #[cfg(unix)]
    const SESSION: &str = "0b9c6f2e-6c55-4a0e-8d2f-1e5b0c4d7a91";

    /// A followed repository `<dir>/r` and a stopped session [`SESSION`] in it, in the default
    /// account's folder; and its folder.
    #[cfg(unix)]
    fn resumable(dir: &Path) -> (Arc<State>, String) {
        let top = crate::paths::canonical(dir).unwrap();
        let (root, hive) = (top.join("r"), top.join("hive"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir(&hive).unwrap();
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["init", "-q", "-b", "main"])
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .unwrap();
        assert!(status.success());
        let state = test_state(&hive);
        state.projects.add(&root.display().to_string()).unwrap();
        let cwd = root.display().to_string();
        let logs = hive
            .join("claude-projects")
            .join(sessions::normalized(&cwd));
        std::fs::create_dir_all(&logs).unwrap();
        let line = serde_json::json!({"type": "user", "cwd": cwd, "message": {"content": "hi"}});
        std::fs::write(logs.join(format!("{SESSION}.jsonl")), format!("{line}\n")).unwrap();
        (state, cwd)
    }

    /// The answer to resuming `id` (forked when `fork`, as `account` when given) on channel 0,
    /// where no terminal ever opens: what got past every check is refused there, so nothing
    /// these tests do runs a shell, nor `claude`.
    #[cfg(unix)]
    async fn resumed(
        state: &Arc<State>,
        (id, fork): (&str, bool),
        account: Option<&str>,
    ) -> Control {
        let (app, mut sent, _) = test_app(state, None);
        let account = account.map(|dir| hive_protocol::AccountDir {
            config_dir: Some(dir.into()),
        });
        let resume = Resume {
            id: id.into(),
            fork,
            typed: false,
            account,
            size: (80, 24),
        };
        state.resume_session(&app, 0, resume);
        let frame = tokio::time::timeout(Duration::from_secs(10), sent.recv());
        let frame = frame.await.unwrap().unwrap();
        assert_eq!(frame.channel, 0);
        frame.to_control().unwrap()
    }

    /// What the service refuses to resume (32.8q), answered on the request's channel: an id that
    /// is none, a session it does not list, one running in Hive or outside unless forked, an
    /// account asked that is none.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_resume_is_refused_on_its_channel_with_why() {
        let dir = tempfile::tempdir().unwrap();
        let (state, cwd) = resumable(dir.path());
        let failed = |id: &str, message: &str| Control::ResumeSessionFailed {
            id: id.into(),
            message: message.into(),
        };
        let bad = failed("-x", "Cannot resume: not a session id");
        assert_eq!(resumed(&state, ("-x", false), None).await, bad);
        let missing = "Cannot resume the session: no session nope";
        assert_eq!(
            resumed(&state, ("nope", false), None).await,
            failed("nope", missing)
        );
        // Past every check: only its terminal is refused (channel 0).
        let opens = format!("Cannot open a terminal in {cwd}: terminal channels start at 1");
        let opens = failed(SESSION, &opens);
        assert_eq!(resumed(&state, (SESSION, false), None).await, opens);
        // Running in a Hive terminal, or outside it: only forked.
        let running = failed(
            SESSION,
            "Cannot resume the session: it is running; fork it instead",
        );
        let agent = crate::states::Agent::new(1, std::time::Instant::now(), 0);
        state.agents.lock().await.insert(SESSION.into(), agent);
        assert_eq!(resumed(&state, (SESSION, false), None).await, running);
        assert_eq!(resumed(&state, (SESSION, true), None).await, opens);
        state.agents.lock().await.clear();
        let procs = dir.path().join("hive/procs/42");
        std::fs::create_dir_all(&procs).unwrap();
        std::fs::write(procs.join("stat"), "42 (claude) S 1 42 42 0").unwrap();
        let args = format!("claude\0--resume\0{SESSION}\0");
        std::fs::write(procs.join("cmdline"), args).unwrap();
        assert_eq!(resumed(&state, (SESSION, false), None).await, running);
        assert_eq!(resumed(&state, (SESSION, true), None).await, opens);
        std::fs::remove_dir_all(&procs).unwrap();
        // An account asked that no account has.
        let unknown = "Cannot resume the session: No Claude account has the folder /nope";
        let asked = resumed(&state, (SESSION, false), Some("/nope")).await;
        assert_eq!(asked, failed(SESSION, unknown));
    }

    /// What a session used before its log moves to the account it goes on in stays the first
    /// one's (37.10).
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_resumed_in_another_account_is_counted_before_its_log_moves() {
        let dir = tempfile::tempdir().unwrap();
        let (state, cwd) = resumable(dir.path());
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        let work = work.display().to_string();
        let mut settings = hive_protocol::Settings::default();
        settings.claude.accounts.push(hive_protocol::Account {
            name: "Work".into(),
            config_dir: work.clone(),
            hive_folder: false,
        });
        state.settings.set(settings).unwrap();
        resumed(&state, (SESSION, false), Some(&work)).await;
        let log = Path::new(&work)
            .join("projects")
            .join(sessions::normalized(&cwd))
            .join(format!("{SESSION}.jsonl"));
        assert!(log.exists());
        let kept = std::fs::read_to_string(dir.path().join("hive/usage-history.json")).unwrap();
        assert!(kept.contains(&format!("{SESSION}.jsonl")), "{kept}");
        assert!(kept.contains("claude-projects"), "{kept}");
    }

    /// D22.5, as `src/sessions.test.ts` had it (32.8q): sessions shared, a space's account no
    /// account has (a hand-edited `spaces.json`) is the default one: the session resumes as it,
    /// nothing moved.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_account_no_account_has_resumes_as_the_default_one_nothing_moved() {
        let dir = tempfile::tempdir().unwrap();
        let (state, cwd) = resumable(dir.path());
        let mut settings = hive_protocol::Settings::default();
        settings.claude.share_sessions = true;
        state.settings.set(settings).unwrap();
        let gone = |spaces: &mut Spaces| {
            for space in &mut spaces.spaces {
                space.env.claude_account = Some("/gone".into());
            }
            Ok(())
        };
        state.projects.change_spaces(gone).unwrap();
        let opens = Control::ResumeSessionFailed {
            id: SESSION.into(),
            message: format!("Cannot open a terminal in {cwd}: terminal channels start at 1"),
        };
        assert_eq!(resumed(&state, (SESSION, false), None).await, opens);
        let logs = dir.path().join("hive/claude-projects");
        let log = logs
            .join(sessions::normalized(&cwd))
            .join(format!("{SESSION}.jsonl"));
        assert!(log.exists());
    }

    /// Placing it would open it, which sends the user's credentials to its host.
    #[cfg(windows)]
    #[tokio::test]
    async fn on_windows_no_terminal_opens_in_a_network_folder() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (app, mut sent, _) = test_app(&state, None);
        state.open(&app, 1, r"\\host\share", (80, 24), None).await;
        let frame = sent.try_recv().unwrap();
        let message = r"\\host\share: network and device paths are not supported: use a drive path such as C:\…";
        let error = Control::Error {
            message: message.into(),
        };
        assert_eq!((frame.channel, frame.to_control().unwrap()), (1, error));
        assert!(state.terminals.lock().await.is_empty());
    }
}

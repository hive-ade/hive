//! Git always runs as the `git` executable with separate arguments, output size-limited.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

#[cfg(unix)]
use nix::sys::signal::{Signal, killpg};
#[cfg(unix)]
use nix::unistd::Pid;

/// Most bytes [`output`] reads, e.g. from `git status` or `git diff`.
const OUTPUT_LIMIT: u64 = 16_777_216; // 16 MiB
/// Most bytes read from one git command's stderr.
const STDERR_LIMIT: u64 = 67_108_864; // 64 MiB
/// Most bytes read from a pipe at a time.
const CHUNK: usize = 65_536;
/// How many reads may wait to be taken: a command printing faster waits for them.
const QUEUE: usize = 16;
/// How often a running command that prints nothing is asked whether it said enough
/// ([`ran_until`]).
const POLL: Duration = Duration::from_millis(50);
/// The longest a git command may take unless it is given its own limit: every read (e.g. on a
/// hung network drive, or through a repository's hung filter driver).
pub const TIME_LIMIT: Duration = Duration::from_secs(10);
/// The longest a git write of refs alone may take (a branch renamed or deleted, a ref
/// removed): it runs the repository's `reference-transaction` hook.
pub const WRITE_TIME: Duration = Duration::from_secs(60);
/// How long a command's output may take to end once it exited or was stopped: a process a
/// hook or a filter left in the background may hold the pipes open; they are then abandoned
/// (R32.5.24, as `scripts::run` does).
pub const OUTPUT_GRACE: Duration = Duration::from_millis(500);

/// Which git the service runs (D18.3), worked out once at start by [`resolved`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// `git` as found on `PATH` (every system but macOS).
    OnPath,
    /// The git Apple's `/usr/bin/git` stub runs (`xcrun -f git`), run directly in the stub's
    /// place: the stub costs about 5 ms a call.
    Apple(PathBuf),
    /// Apple's Command Line Tools are missing: the stub would ask to install them at every call.
    Missing,
}

/// Apple's git stub, which looks for the Command Line Tools at each call.
pub const STUB: &str = "/usr/bin/git";

/// Why no git runs while Apple's tools are missing (Diagnostics shows it).
pub const MISSING: &str = "Hive runs no git: Apple's Command Line Tools are not installed. \
    Install them (xcode-select --install in a terminal), then restart Hive's service.";

/// The git resolved at start, or now on first need (the CLI). The daemon asks at start, on a
/// thread of its own: `xcrun` may be slow (at most [`crate::macos::XCRUN_TIMEOUT`]).
pub fn resolved() -> &'static Resolved {
    static RESOLVED: std::sync::OnceLock<Resolved> = std::sync::OnceLock::new();
    RESOLVED.get_or_init(|| {
        #[cfg(target_os = "macos")]
        let resolved =
            crate::macos::apple_git(crate::macos::xcrun_git(), crate::macos::XCRUN_TIMEOUT);
        #[cfg(not(target_os = "macos"))]
        let resolved = Resolved::OnPath;
        resolved
    })
}

/// The program a git call runs with `path` as its `PATH`: `git` on `path`, unless that is
/// Apple's `stub`, then the git `resolved` names, or an error when Apple's tools are missing.
/// The user's own git (Homebrew's, 17.5) first on `path` is always run.
fn program(resolved: &Resolved, path: Option<&OsStr>, stub: &Path) -> io::Result<OsString> {
    let found = || {
        std::env::split_paths(path?)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("git"))
            .find(|git| {
                git.metadata()
                    .is_ok_and(|m| m.is_file() && crate::mode::executable(&m))
            })
    };
    match resolved {
        Resolved::OnPath => Ok("git".into()),
        _ if found().as_deref() != Some(stub) => Ok("git".into()),
        Resolved::Apple(git) => Ok(git.clone().into_os_string()),
        Resolved::Missing => Err(io::Error::new(io::ErrorKind::NotFound, MISSING)),
    }
}

/// The program git calls run now ([`program`]), on the `PATH` they get: the user's once known
/// (17.5), else the service's. Its error is why no git runs (Diagnostics shows it).
pub fn current() -> io::Result<OsString> {
    #[cfg(target_os = "macos")]
    let path = crate::login_path::known().or_else(|| std::env::var_os("PATH"));
    // Only Apple's stub is looked for on `PATH`.
    #[cfg(not(target_os = "macos"))]
    let path: Option<OsString> = None;
    program(resolved(), path.as_deref(), Path::new(STUB))
}

/// `git -C <dir>`, ready for its arguments; an error, and nothing run, when no git can run
/// ([`Resolved::Missing`]).
pub fn command(dir: &Path) -> io::Result<Command> {
    #[cfg(all(test, unix))]
    if let Some(fake) = fake::program() {
        return command_with(dir, fake);
    }
    command_with(dir, current()?)
}

/// [`command`] in `dir`; with `plain`, an empty repository, `dir` is its work tree (a folder
/// project's folder, 23.1, in no repository): its index is empty, so git lists every file there
/// as untracked, and what `.gitignore` files ignore as ignored.
pub fn command_in(dir: &Path, plain: Option<&Path>) -> io::Result<Command> {
    let mut command = command(dir)?;
    if let Some(plain) = plain {
        command
            .arg("--git-dir")
            .arg(plain)
            .arg("--work-tree")
            .arg(dir);
    }
    Ok(command)
}

/// `git -C <dir>` run as `program`.
fn command_with(dir: &Path, program: OsString) -> io::Result<Command> {
    let mut command = Command::new(program);
    command
        .arg("-C")
        .arg(dir)
        // A repository's own `.git/config` (from an archive or a shared folder) must not make
        // Hive's `git status` run its fsmonitor, nor `git log` its `gpg.program`. (Its filter
        // drivers have names of its own: a read Hive makes on its own turns them off by name,
        // `FiltersOff`; the user's own actions keep them.)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
        ])
        // Hive always names the repository with `-C`.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        // Reads must not rewrite the index: the files watcher would see it as a change.
        .env("GIT_OPTIONAL_LOCKS", "0");
    // The user's git, and what its hooks and filters run (17.5).
    crate::login_path::apply(&mut command);
    Ok(command)
}

/// Runs `git -C <dir> <args>` with `input` on stdin, within [`TIME_LIMIT`]; any exit code
/// outside `ok` is an error carrying git's stderr, and so is more than `limit` bytes on stdout
/// (git is then stopped).
pub fn run(
    dir: &Path,
    args: &[&OsStr],
    input: &[u8],
    ok: &[i32],
    limit: u64,
) -> io::Result<Vec<u8>> {
    run_within(dir, args, input, ok, limit, TIME_LIMIT)
}

/// [`run`] within `time`: once it has passed, git and everything it started (hooks, filters)
/// are killed, which is an error of kind `TimedOut`.
pub fn run_within(
    dir: &Path,
    args: &[&OsStr],
    input: &[u8],
    ok: &[i32],
    limit: u64,
    time: Duration,
) -> io::Result<Vec<u8>> {
    let mut command = command(dir)?;
    command.args(args);
    limited(command, "git", args, input, ok, Stdout::Max(limit), time)
}

/// How much of a command's stdout [`limited`] keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stdout {
    /// All of it, at most this many bytes: more is an error.
    Max(u64),
    /// Its last bytes only, however much it prints (a log's tail).
    Tail(u64),
    /// As `Max`, and a failure's error carries it before the stderr: what a repository's
    /// hooks print to stdout is part of why a commit or a push failed (27.6).
    Shown(u64),
    /// Its first bytes, at most this many: the command is stopped there, which is no error
    /// whatever its exit ([`Ran::cut`]).
    Cut(u64),
}

impl Stdout {
    fn limit(self) -> u64 {
        let (Self::Max(limit) | Self::Tail(limit) | Self::Shown(limit) | Self::Cut(limit)) = self;
        limit
    }
}

/// Runs `command`, already given its `args` (`program` names it in errors), as
/// [`run_within`] runs git: `input` on stdin, its stdout kept as `keep` says, errors carrying
/// its stderr only (never its stdout), and everything it started killed after `time`. A
/// program that cannot start is an error of that kind (`NotFound` when it is not installed).
pub fn limited(
    command: Command,
    program: &str,
    args: &[&OsStr],
    input: &[u8],
    ok: &[i32],
    keep: Stdout,
    time: Duration,
) -> io::Result<Vec<u8>> {
    let ran = ran(command, program, args, input, keep, time)?;
    checked(ran, program, args, ok, keep).map(|ran| ran.out)
}

/// `ran` when its exit code is one of `ok`, or its output was cut ([`Stdout::Cut`]); else an
/// error carrying its stderr (with [`Stdout::Shown`], its stdout before it).
pub fn checked(
    ran: Ran,
    program: &str,
    args: &[&OsStr],
    ok: &[i32],
    keep: Stdout,
) -> io::Result<Ran> {
    if ran.cut || ran.code.is_some_and(|code| ok.contains(&code)) {
        return Ok(ran);
    }
    let shown = match keep {
        Stdout::Shown(_) => [&ran.out[..], &ran.err[..]].concat(),
        _ => ran.err,
    };
    Err(io::Error::other(format!(
        "{program} {} failed: {}",
        joined(args),
        String::from_utf8_lossy(&shown).trim()
    )))
}

/// `args` as errors name them.
fn joined(args: &[&OsStr]) -> String {
    let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
    args.join(" ")
}

/// What a command [`ran`] said, and how it exited.
#[derive(Debug)]
pub struct Ran {
    /// Its exit code; `None` when a signal ended it, or when it was stopped and had not
    /// ended a grace later.
    pub code: Option<i32>,
    pub out: Vec<u8>,
    /// At most [`STDERR_LIMIT`] bytes of it.
    pub err: Vec<u8>,
    /// Its stdout was cut ([`Stdout::Cut`], or [`ran_until`]'s `enough`) and it was stopped.
    pub cut: bool,
}

/// Runs `command` as [`limited`] does, whatever its exit code: an error only when it cannot
/// start, takes longer than `time` or prints more than `keep` allows.
pub fn ran(
    command: Command,
    program: &str,
    args: &[&OsStr],
    input: &[u8],
    keep: Stdout,
    time: Duration,
) -> io::Result<Ran> {
    ran_until(command, program, args, input, keep, time, &mut |_| false)
}

/// What the threads around a running command tell [`ran_until`].
enum Said {
    Out(Vec<u8>),
    Err(Vec<u8>),
    /// One of its pipes reached its end.
    Closed,
    /// It exited. It is not reaped yet ([`exit_of`]): [`ran_until`] reaps it once no kill of
    /// its group can follow.
    Exited,
}

/// Why a command was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// Past its time.
    Expired,
    /// It printed more than [`Stdout::Max`] or [`Stdout::Shown`] allow.
    Over,
    /// Its output was cut there.
    Cut,
}

/// A command's stdout, kept as its [`Stdout`] says.
struct Kept {
    keep: Stdout,
    out: Vec<u8>,
}

impl Kept {
    /// Adds `chunk`; why the command must stop, if it must.
    fn add(&mut self, chunk: &[u8]) -> Option<Stop> {
        self.out.extend_from_slice(chunk);
        let limit = usize::try_from(self.keep.limit()).unwrap_or(usize::MAX);
        let over = self.out.len().saturating_sub(limit);
        match self.keep {
            Stdout::Max(_) | Stdout::Shown(_) => (over > 0).then_some(Stop::Over),
            Stdout::Tail(_) => {
                self.out.drain(..over);
                None
            }
            Stdout::Cut(_) => {
                self.out.truncate(limit);
                (over > 0).then_some(Stop::Cut)
            }
        }
    }
}

/// Runs `work` on a thread of its own that is never waited for. Without a thread (no panic: it
/// would end the service), `work` is dropped unrun.
fn detached(work: impl FnOnce() + Send + 'static) {
    #[cfg(test)]
    if NO_THREADS.get() {
        return;
    }
    let _ = std::thread::Builder::new().spawn(work);
}

#[cfg(test)]
thread_local! {
    /// Set by a test: this thread's [`detached`] starts no thread, as when none can be made.
    static NO_THREADS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Sends what `pipe` gives, at most `limit` bytes, as `said`, then [`Said::Closed`], from a
/// thread of its own that is never waited for: a process a hook or a filter left in the
/// background (a server, a `setsid` child) may hold the pipe open long after git ended
/// (R32.5.24). It stops once nobody listens. Without a thread the pipe is closed, which stops
/// the command.
fn forward<R: Read + Send + 'static>(
    pipe: Option<R>,
    limit: u64,
    said: fn(Vec<u8>) -> Said,
    tell: mpsc::SyncSender<Said>,
) {
    detached(move || {
        let mut pipe = pipe.map(|pipe| pipe.take(limit));
        let mut buf = vec![0; CHUNK];
        // Until its end, or nobody listens.
        while let Some(Ok(read @ 1..)) = pipe.as_mut().map(|pipe| pipe.read(&mut buf))
            && tell.send(said(buf[..read].to_vec())).is_ok()
        {}
        let _ = tell.send(Said::Closed);
    });
}

/// What [`exit_of`] waits for: an exit, left to be reaped.
#[cfg(unix)]
const EXITED: nix::libc::c_int = {
    use nix::sys::wait::WaitPidFlag;
    WaitPidFlag::WEXITED.union(WaitPidFlag::WNOWAIT).bits()
};

/// What waits until `child` has exited, without reaping it, and says whether it saw it exit:
/// until it is reaped, its pid, and so its process group's id, can name no other process
/// (`waitid` with `WNOWAIT`).
#[cfg(unix)]
fn exit_of(child: &Child) -> impl FnOnce() -> bool + Send + 'static {
    use nix::errno::Errno;
    use nix::libc;
    let id = child.id();
    move || {
        let mut waited = Err(Errno::EINTR);
        // Asked again only when a signal interrupted the wait.
        while waited == Err(Errno::EINTR) {
            // SAFETY: an all-zero `siginfo_t` is a valid one, and `waitid` only writes to it.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is a `siginfo_t` that outlives the call.
            waited = Errno::result(unsafe { libc::waitid(libc::P_PID, id, &mut info, EXITED) });
        }
        waited.is_ok()
    }
}

#[cfg(windows)]
use crate::windows::exit_of;

/// The exit code of `child`, reaped: `None` when a signal ended it, or when it is still running
/// (killed, stuck in a read of a hung network drive), then reaped by [`reap`].
fn exit_code(mut child: Child) -> Option<i32> {
    match child.try_wait() {
        Ok(Some(status)) => status.code(),
        _ => {
            reap(child);
            None
        }
    }
}

/// Reaps `child`, killed, on a thread of its own, as it may take long to end. Without a thread,
/// here.
fn reap(child: Child) {
    let (give, take) = mpsc::channel::<Child>();
    detached(move || drop(take.recv().map(|mut child| child.wait())));
    // Refused only when the thread, and the receiver it held, never started.
    if let Err(mpsc::SendError(mut child)) = give.send(child) {
        let _ = child.wait();
    }
}

/// [`ran`], stopped as soon as `enough` says what it printed so far is enough (asked after
/// each read, and every [`POLL`] while it prints nothing): its output is then cut there
/// ([`Ran::cut`]).
pub fn ran_until(
    command: Command,
    program: &str,
    args: &[&OsStr],
    input: &[u8],
    keep: Stdout,
    time: Duration,
    enough: &mut dyn FnMut(&[u8]) -> bool,
) -> io::Result<Ran> {
    let watch = Watch {
        every: POLL,
        enough: &mut |_, out| enough(out),
    };
    ran_watched(command, program, args, input, keep, time, watch)
}

/// What looks at a running command ([`ran_watched`]).
pub struct Watch<'a> {
    /// How long it may go unlooked at.
    pub every: Duration,
    /// Whether to stop it, by its pid (still its own, even once it exited) and its output so far.
    pub enough: &'a mut dyn FnMut(u32, &[u8]) -> bool,
}

/// [`ran_until`], stopped by `watch`.
///
/// Every wait is bounded: by `time` until the command exits or is stopped, then by one
/// [`OUTPUT_GRACE`] for its output to end, given again for each read that still comes after
/// its exit, never past `time` (but for that first grace). Its process group (its job on
/// Windows) is killed when it is stopped (past `time`, over its limit, or cut), and when its
/// pipes are still held at the end of the grace: what it left in its group holding them ends
/// with it. It is reaped only after that, so its pid names its group until the last kill. One
/// still running a grace after it was killed (a read stuck on a hung network drive) is left to
/// a thread that waits for it.
pub fn ran_watched(
    mut command: Command,
    program: &str,
    args: &[&OsStr],
    input: &[u8],
    keep: Stdout,
    time: Duration,
    watch: Watch<'_>,
) -> io::Result<Ran> {
    // Its own process group, so stopping it ends its children too.
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| io::Error::new(err.kind(), format!("cannot run {program}: {err}")))?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let pid = child.id();
    #[cfg(all(test, unix))]
    fake::started(args, pid);
    // Killed only before it is reaped: until then its pid, even once it exited, names its
    // group and no other.
    #[cfg(unix)]
    let group = Pid::from_raw(i32::try_from(child.id()).unwrap_or(i32::MAX));
    #[cfg(unix)]
    let kill = || {
        let _ = killpg(group, Signal::SIGKILL);
    };
    // Windows has no process groups: a job holds the command and what it starts. It lives
    // until this returns, then kills what the command left running.
    #[cfg(windows)]
    let job = crate::windows::Job::of(&child)?;
    #[cfg(windows)]
    let kill = || job.kill();
    let (tell, said) = mpsc::sync_channel(QUEUE);
    let input = input.to_vec();
    // Fed from a thread never waited for: a command that does not read it all leaves the
    // thread blocked until the command ends.
    detached(move || drop(stdin.map(|mut stdin| stdin.write_all(&input))));
    forward(stdout, u64::MAX, Said::Out, tell.clone());
    forward(stderr, STDERR_LIMIT, Said::Err, tell.clone());
    let exit = exit_of(&child);
    // Without a thread no exit is seen: the command is killed at its time, an error.
    detached(move || drop(exit().then(|| tell.send(Said::Exited))));
    // Past it, the output of a command that exited is no longer waited for.
    let mut last = Instant::now() + time;
    let mut until = last;
    let mut kept = Kept {
        keep,
        out: Vec::new(),
    };
    let (mut err, mut exited, mut open, mut stop) = (Vec::new(), false, 2, None);
    loop {
        // Stopped and ended: what it left holding its output is not waited for.
        if exited && stop.is_some() {
            break;
        }
        let left = until.saturating_duration_since(Instant::now());
        let halt = if left.is_zero() {
            // Ended or stopped, and its output had its grace; else still running past `time`.
            if exited || stop.is_some() {
                break;
            }
            Some(Stop::Expired)
        } else {
            let said = said.recv_timeout(left.min(watch.every));
            // Output still coming after the exit (read late on a busy machine, or from what it
            // left running) gets a grace again: it ends at a pause, not in the middle.
            if exited && stop.is_none() && matches!(said, Ok(Said::Out(_) | Said::Err(_))) {
                until = (Instant::now() + OUTPUT_GRACE).min(last);
            }
            match said {
                // Once stopped, what was still on its way is not kept: a cut output ends there.
                Ok(Said::Out(chunk)) => stop.is_none().then(|| kept.add(&chunk)).flatten(),
                Ok(Said::Err(chunk)) => {
                    err.extend(chunk);
                    None
                }
                Ok(Said::Closed) => {
                    open -= 1;
                    None
                }
                Ok(Said::Exited) => {
                    exited = true;
                    until = Instant::now() + OUTPUT_GRACE;
                    last = last.max(until);
                    None
                }
                // Nobody is left to tell: it exited and its output ended.
                Err(RecvTimeoutError::Disconnected) if exited => break,
                // No thread started: asked again a poll later, not at once.
                Err(RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(left.min(watch.every));
                    None
                }
                Err(RecvTimeoutError::Timeout) => None,
            }
        };
        if stop.is_none()
            && let Some(halt) = halt.or_else(|| (watch.enough)(pid, &kept.out).then_some(Stop::Cut))
        {
            stop = Some(halt);
            kill();
            until = Instant::now() + OUTPUT_GRACE;
        }
    }
    // Its pipes still held by what it left in its group: killed with it, so the threads
    // reading them end.
    if open > 0 {
        kill();
    }
    // Reaped once no kill can follow.
    let code = exit_code(child);
    match stop {
        Some(Stop::Expired) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!(
                "{program} {} took longer than {} s",
                joined(args),
                time.as_secs_f32()
            ),
        )),
        Some(Stop::Over) => Err(io::Error::other(format!(
            "{program} {} printed more than {} bytes",
            joined(args),
            keep.limit()
        ))),
        Some(Stop::Cut) | None => Ok(Ran {
            code,
            out: kept.out,
            err,
            cut: stop.is_some(),
        }),
    }
}

/// What a program printed (a path, a `PATH`) as an OS string: its bytes on Unix; on Windows,
/// where programs print UTF-8, its text.
#[cfg(unix)]
pub fn os_string(bytes: &[u8]) -> std::ffi::OsString {
    std::os::unix::ffi::OsStringExt::from_vec(bytes.to_vec())
}

#[cfg(windows)]
pub use crate::windows::os_string;

/// `git <args>` in `dir` with `ok` exit codes and no input, within [`TIME_LIMIT`]; at most
/// [`OUTPUT_LIMIT`] bytes.
pub fn output(dir: &Path, args: &[&str], ok: &[i32]) -> io::Result<Vec<u8>> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    run(dir, &args, &[], ok, OUTPUT_LIMIT)
}

/// [`output`] within `time` in place of [`TIME_LIMIT`] (see [`run_within`]).
pub fn output_within(dir: &Path, args: &[&str], ok: &[i32], time: Duration) -> io::Result<Vec<u8>> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    run_within(dir, &args, &[], ok, OUTPUT_LIMIT, time)
}

/// [`output`] with `input` on stdin (see [`run`]).
pub fn output_with(dir: &Path, args: &[&str], input: &[u8]) -> io::Result<Vec<u8>> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    run(dir, &args, input, &[0], OUTPUT_LIMIT)
}

/// The most nested repositories (submodules, embedded repositories) checked out in a worktree
/// whose filter drivers [`filters_off`] turns off: past it, an error.
pub const NESTED: usize = 256;
/// The most filter drivers [`filters_off`] turns off, of a repository and its nested ones
/// together: past it, an error.
pub const DRIVERS: usize = 256;
/// The most bytes of the `-c` options turning drivers off: past it, an error. Git's command line
/// (and `GIT_CONFIG_PARAMETERS`, which carries them to nested repositories) stays well within
/// Windows' 32 767 characters.
pub const OPTIONS_LIMIT: usize = 24_576;
/// Most bytes of an index's listing (`git ls-files --stage`), read to find its gitlinks.
const LISTING_LIMIT: u64 = 256 << 20;

/// [`command`] for a read Hive makes on its own (R32.5.8): no object is fetched for it, so a
/// partial clone's missing object is an error, never a run of the repository's `uploadpack`,
/// `core.sshCommand`, remote helper or credential helper. `GIT_NO_LAZY_FETCH` (git 2.44) stops
/// the fetch; an empty `GIT_ALLOW_PROTOCOL` allows no transport at all, whatever the
/// repository's own `protocol.<name>.allow` or the service's environment says, on any git (the
/// `-c protocol.allow=never` alone yields to the repository's `protocol.<name>.allow`). All
/// three reach the git it runs in nested repositories.
pub fn background(dir: &Path) -> io::Result<Command> {
    let mut git = command(dir)?;
    git.args(["-c", "protocol.allow=never"])
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "");
    Ok(git)
}

/// Adds to `names` the filter drivers the configuration of the repository at `dir` names
/// (`git config --list --name-only -z`, read as bytes: a name need not be UTF-8): a driver only
/// runs when configured, so these are all. A name holding a `=` cannot be turned off (`-c`
/// splits at the first one), and neither can more than [`DRIVERS`]: an error.
fn drivers(dir: &Path, names: &mut BTreeSet<Vec<u8>>) -> io::Result<()> {
    let list = ["config", "--list", "--name-only", "-z"].map(OsStr::new);
    let mut git = background(dir)?;
    git.args(list);
    let keep = Stdout::Max(OUTPUT_LIMIT);
    let out = limited(git, "git", &list, &[], &[0, 1], keep, TIME_LIMIT)?;
    for key in out.split(|&b| b == 0) {
        let Some(rest) = key.strip_prefix(b"filter.") else {
            continue;
        };
        let Some(end) = rest.iter().rposition(|&b| b == b'.') else {
            continue;
        };
        let name = &rest[..end];
        if name.contains(&b'=') {
            let name = String::from_utf8_lossy(name);
            return Err(io::Error::other(format!(
                "cannot turn off the filter {name}"
            )));
        }
        if names.insert(name.to_vec()) && names.len() > DRIVERS {
            return Err(io::Error::other("too many filter drivers to turn them off"));
        }
    }
    Ok(())
}

/// The `-c` options emptying every driver of `names`: `filter.<name>.clean=`,
/// `filter.<name>.process=` and `filter.<name>.required=false`, the name's exact bytes (on
/// Windows a name that is not UTF-8 cannot be given: an error), at most [`OPTIONS_LIMIT`] bytes.
fn emptied(names: &BTreeSet<Vec<u8>>) -> io::Result<Vec<OsString>> {
    let mut options = Vec::new();
    let mut bytes = 0;
    for name in names {
        for (field, value) in [("clean", ""), ("process", ""), ("required", "false")] {
            let option = [
                b"filter.",
                &name[..],
                format!(".{field}={value}").as_bytes(),
            ]
            .concat();
            bytes += option.len() + 4;
            options.extend([OsString::from("-c"), option_string(option)?]);
        }
    }
    if bytes > OPTIONS_LIMIT {
        return Err(io::Error::other("too many filter drivers to turn them off"));
    }
    Ok(options)
}

/// An option's exact bytes as an argument.
#[cfg(unix)]
fn option_string(option: Vec<u8>) -> io::Result<OsString> {
    Ok(std::os::unix::ffi::OsStringExt::from_vec(option))
}

#[cfg(windows)]
use crate::windows::option_string;

/// The `-c` options that turn off every filter driver the configuration of the repository at
/// `dir` names ([`drivers`]).
pub fn filters(dir: &Path) -> io::Result<Vec<OsString>> {
    let mut names = BTreeSet::new();
    drivers(dir, &mut names)?;
    emptied(&names)
}

/// The `-c` options turning off the filter drivers of the repository at `dir` ([`filters`])
/// and of every repository nested in it that git looks into: `git status`, `git diff` and
/// `git add -A` run `git status` in each checked-out gitlink (a submodule, an embedded
/// repository), which runs that repository's own filters, and so on down. The options reach
/// those through `GIT_CONFIG_PARAMETERS`. `dir`'s gitlinks are read through `index` when given
/// (a snapshot's), else its own; each `git ls-files` runs as `command` gives git in a folder,
/// within `time`. At most `most` nested repositories checked out (one that is not is looked
/// into by no git), else an error.
pub fn filters_off(
    dir: &Path,
    index: Option<&Path>,
    most: usize,
    command: &dyn Fn(&Path) -> io::Result<Command>,
    time: Duration,
) -> io::Result<Vec<OsString>> {
    let gitlinks = |dir: &Path, index: Option<&Path>| {
        let mut command = command(dir)?;
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        let ls = ["ls-files", "--stage", "-z"].map(OsStr::new);
        command.args(ls);
        let keep = Stdout::Max(LISTING_LIMIT);
        let out = limited(command, "git", &ls, &[], &[0], keep, time)?;
        Ok::<_, io::Error>(parse_gitlinks(dir, &out))
    };
    let mut names = BTreeSet::new();
    drivers(dir, &mut names)?;
    let mut queue = gitlinks(dir, index)?;
    let mut seen = 0;
    while let Some(nested) = queue.pop() {
        // Not checked out: git looks into nothing there.
        if !nested.join(".git").exists() {
            continue;
        }
        seen += 1;
        if seen > most {
            return Err(io::Error::other(
                "too many nested repositories to turn their filters off",
            ));
        }
        drivers(&nested, &mut names)?;
        queue.extend(gitlinks(&nested, None)?);
    }
    emptied(&names)
}

/// The gitlinks (mode `160000`) of `git ls-files --stage -z`'s output `out` in the repository
/// at `dir`, as paths in `dir`.
fn parse_gitlinks(dir: &Path, out: &[u8]) -> Vec<PathBuf> {
    let links = out.split(|&b| b == 0).filter_map(|entry| {
        let (meta, path) = entry.split_at(entry.iter().position(|&b| b == b'\t')?);
        let path = path.get(1..).filter(|p| !p.is_empty())?;
        meta.starts_with(b"160000 ")
            .then(|| dir.join(os_string(path)))
    });
    links.collect()
}

/// The `-c` options a read Hive makes on its own runs with (R32.5.8): the repository's filter
/// drivers, and its nested repositories', turned off ([`filters_off`]), so a repository that
/// arrived from outside (an archive, a shared folder, one appearing in a followed group) runs
/// none of its programs on Hive's health tick, Changes listing or open file's diff. A Git LFS
/// file is then not cleaned into its pointer: its content in the worktree is compared with the
/// pointer committed, so such a file whose stat data changed shows as changed. [`FiltersOff::NONE`]
/// (also the default) turns nothing off: an action of the user's keeps the repository's filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FiltersOff(Vec<OsString>);

impl FiltersOff {
    /// The options turning off the filter drivers of the worktree at `dir` and of the
    /// repositories nested in it, at most [`NESTED`]; an error when one cannot be turned off.
    pub fn of(dir: &Path) -> io::Result<Self> {
        filters_off(dir, None, NESTED, &background, TIME_LIMIT).map(Self)
    }

    /// Those of the worktree at `dir` alone, for a read that looks into no nested repository.
    pub fn here(dir: &Path) -> io::Result<Self> {
        filters(dir).map(Self)
    }

    /// Turns nothing off: for an action of the user's, which keeps the repository's filters,
    /// and for a read that goes through no filter.
    pub const NONE: Self = Self(Vec::new());
}

/// [`output`] as a read Hive makes on its own ([`background`]: nothing fetched), with the
/// repository's filter drivers turned off as `off` says (its errors name `args` alone).
pub fn output_off(dir: &Path, off: &FiltersOff, args: &[&str], ok: &[i32]) -> io::Result<Vec<u8>> {
    read_off(dir, off, args, &[], ok, Stdout::Max(OUTPUT_LIMIT))
}

/// [`output_off`] with `input` on stdin, its stdout kept as `keep` says.
pub fn read_off(
    dir: &Path,
    off: &FiltersOff,
    args: &[&str],
    input: &[u8],
    ok: &[i32],
    keep: Stdout,
) -> io::Result<Vec<u8>> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    let mut git = background(dir)?;
    git.args(&off.0).args(&args);
    limited(git, "git", &args, input, ok, keep, TIME_LIMIT)
}

/// Reads at most `limit` bytes; more is an error.
pub fn read_limited(input: &mut dyn Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    input.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err(io::Error::other(format!("input larger than {limit} bytes")));
    }
    Ok(buf)
}

/// Fake gits for tests: while a [`fake::Fake`] lives, its thread's git calls ([`command`])
/// run a script that passes each one to the real git, but one. Unix only: the fake is a
/// shell script.
#[cfg(test)]
#[cfg(unix)]
pub(crate) mod fake {
    use std::cell::RefCell;
    use std::ffi::{OsStr, OsString};
    use std::path::PathBuf;
    use std::time::Duration;

    thread_local! {
        static PROGRAM: RefCell<Option<OsString>> = const { RefCell::new(None) };
        /// The word this thread's fake acts on, and the pids its calls naming it were started with.
        static STARTED: RefCell<(String, Vec<i32>)> = const { RefCell::new((String::new(), Vec::new())) };
    }

    /// `git <args>` was started as the process `pid`.
    pub(super) fn started(args: &[&OsStr], pid: u32) {
        STARTED.with_borrow_mut(|(word, pids)| {
            if args.contains(&OsStr::new(word)) {
                pids.push(i32::try_from(pid).unwrap());
            }
        });
    }

    /// The fake this thread's git calls run, if any.
    pub(super) fn program() -> Option<OsString> {
        PROGRAM.with_borrow(Clone::clone)
    }

    /// What the fake does with a call that has `word` among its arguments.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Act {
        /// Hangs (30 s at most) in place of git; [`Fake::hung`] names it.
        Hang,
        /// Runs git, leaving behind a process outside git's process group that holds git's
        /// stdout and stderr open (30 s at most); [`Fake::held`] names it.
        Hold,
        /// Runs git, then hangs (30 s at most) before it exits; [`Fake::hung`] names it.
        Stall,
    }

    /// This thread's fake git; the real one again once dropped, which also kills what the
    /// fake left running.
    pub struct Fake {
        dir: tempfile::TempDir,
    }

    /// A fake that does `act` with the calls naming `word`.
    pub fn on(word: &str, act: Act) -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().display().to_string();
        let real = real();
        let real = real.display();
        let what = match act {
            Act::Hang => format!("echo $$ >> '{at}/hung'; exec sleep 30"),
            Act::Hold => format!(
                "perl -e 'setpgrp(0, 0); open my $f, \">>\", $ARGV[0]; print $f \"$$\\n\"; close $f; \
                 sleep 30' '{at}/held' &"
            ),
            Act::Stall => format!("'{real}' \"$@\"; echo $$ >> '{at}/hung'; exec sleep 30"),
        };
        doing(dir, word, &what)
    }

    /// A fake that runs the shell command `what` before git, in the calls naming `word`.
    pub fn before(word: &str, what: &str) -> Fake {
        doing(tempfile::tempdir().unwrap(), word, what)
    }

    fn doing(dir: tempfile::TempDir, word: &str, what: &str) -> Fake {
        let real = real();
        let real = real.display();
        let script = format!(
            "#!/bin/sh\nfor arg; do\n  if [ \"$arg\" = '{word}' ]; then\n    {what}\n  fi\ndone\n\
             exec '{real}' \"$@\"\n"
        );
        let git = dir.path().join("git");
        crate::program::write_program(&git, script);
        PROGRAM.set(Some(git.into_os_string()));
        STARTED.set((word.into(), Vec::new()));
        Fake { dir }
    }

    /// The real git, by its full path: the fake does not look for it on `PATH`.
    fn real() -> PathBuf {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let program = super::current().unwrap();
        let found = std::env::split_paths(&path).map(|dir| dir.join(&program));
        found
            .into_iter()
            .find(|git| git.is_file())
            .unwrap_or(program.into())
    }

    impl Fake {
        /// The first pid the fake wrote to `name`, looked for every 10 ms for 5 s at most.
        fn pid(&self, name: &str) -> Option<i32> {
            (0..500).find_map(|_| {
                std::thread::sleep(Duration::from_millis(10));
                self.pids(name).first().copied()
            })
        }

        /// Every pid the fake wrote to `name`, a line each.
        pub fn pids(&self, name: &str) -> Vec<i32> {
            let pids = std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default();
            pids.lines().filter_map(|pid| pid.parse().ok()).collect()
        }

        /// The first process that hung in git's place, or after it ([`Act::Hang`], [`Act::Stall`]).
        pub fn hung(&self) -> i32 {
            self.started()[0]
        }

        /// Every process this thread started for a call naming the fake's word, by the pid it was
        /// started with: one killed at a short time limit may not have come to write its own.
        pub fn started(&self) -> Vec<i32> {
            STARTED.with_borrow(|(_, pids)| pids.clone())
        }

        /// The process left holding git's pipes ([`Act::Hold`]).
        pub fn held(&self) -> i32 {
            self.pid("held").unwrap()
        }
    }

    /// Whether the process `pid` has ended (within 5 s: a killed one is reaped a moment later).
    pub fn ended(pid: i32) -> bool {
        use nix::sys::signal::kill;
        use nix::unistd::Pid;
        // Asked every 10 ms, for 5 s at most.
        (0..500).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            kill(Pid::from_raw(pid), None) == Err(nix::errno::Errno::ESRCH)
        })
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            PROGRAM.set(None);
            STARTED.take();
            for pid in [self.pids("hung"), self.pids("held")].concat() {
                let pid = nix::unistd::Pid::from_raw(pid);
                let _ = nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGKILL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_size_limited() {
        assert_eq!(read_limited(&mut &b"abcd"[..], 4).unwrap(), b"abcd");
        // A tail: the last bytes of an output read in several chunks.
        let tail = |keep: u64, chunks: &[&[u8]]| {
            let mut kept = Kept {
                keep: Stdout::Tail(keep),
                out: Vec::new(),
            };
            let stops: Vec<_> = chunks.iter().filter_map(|chunk| kept.add(chunk)).collect();
            assert_eq!(stops, []);
            kept.out
        };
        let long: Vec<u8> = (0..3 * CHUNK).map(|i| i as u8).collect();
        let (a, b) = long.split_at(CHUNK);
        assert_eq!(tail(5, &[a, b]), long[long.len() - 5..]);
        assert_eq!(tail(5, &[b"abc"]), b"abc");
        assert_eq!(tail(5, &[b"abc", b"def"]), b"bcdef");
        // Cut: its first bytes, stopped once there are more.
        let mut cut = Kept {
            keep: Stdout::Cut(4),
            out: Vec::new(),
        };
        assert_eq!((cut.add(b"ab"), cut.add(b"cd")), (None, None));
        assert_eq!(
            (cut.add(b"e"), &cut.out[..]),
            (Some(Stop::Cut), &b"abcd"[..])
        );
        let err = read_limited(&mut &b"abcde"[..], 4).unwrap_err();
        assert_eq!(err.to_string(), "input larger than 4 bytes");
    }

    #[test]
    fn git_and_its_children_are_killed_after_the_time_limit() {
        let tmp = tempfile::tempdir().unwrap();
        // An alias runs through the shell, a child of git that holds its output open.
        let nap = ["-c", "alias.nap=!sleep 30", "nap"];
        let started = std::time::Instant::now();
        let err = output_within(tmp.path(), &nap, &[0], Duration::from_millis(300)).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(20), "not killed");
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(
            err.to_string(),
            "git -c alias.nap=!sleep 30 nap took longer than 0.3 s"
        );
        // Within the limit it is an ordinary run.
        let version = output_within(tmp.path(), &["version"], &[0], Duration::from_secs(30));
        assert_eq!(
            version.unwrap(),
            output(tmp.path(), &["version"], &[0]).unwrap()
        );
        let failed = output_within(tmp.path(), &["nope"], &[0], Duration::from_secs(30));
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::Other);
        // A git that hangs is killed, and has been waited for by the time the error comes.
        #[cfg(unix)]
        {
            let hung = fake::on("version", fake::Act::Hang);
            let mut command = command(tmp.path()).unwrap();
            command.arg("version");
            let (time, version) = (Duration::from_millis(300), [OsStr::new("version")]);
            let keep = Stdout::Max(1024);
            let err = ran(command, "git", &version, &[], keep, time).unwrap_err();
            let git = nix::unistd::Pid::from_raw(hung.hung());
            assert_eq!(err.kind(), io::ErrorKind::TimedOut);
            let gone = Err(nix::errno::Errno::ESRCH);
            assert_eq!(nix::sys::signal::kill(git, None), gone);
        }
        // No time at all is past its time at once: never "no limit".
        let none = output_within(tmp.path(), &["version"], &[0], Duration::ZERO).unwrap_err();
        assert_eq!(
            (none.kind(), none.to_string()),
            (
                io::ErrorKind::TimedOut,
                "git version took longer than 0 s".into()
            )
        );
    }

    /// A shell `alias` of git's that writes its pid to `<dir>/pid`, then runs `then`.
    #[cfg(unix)]
    fn alias(dir: &Path, then: &str) -> (Command, [String; 3]) {
        let pid = dir.join("pid").display().to_string();
        let args = [
            "-c".into(),
            format!("alias.x=!echo $$ > '{pid}'; {then}"),
            "x".into(),
        ];
        let mut command = command(dir).unwrap();
        command.args(&args);
        (command, args)
    }

    /// The pid [`alias`] wrote.
    #[cfg(unix)]
    fn alias_pid(dir: &Path) -> i32 {
        std::fs::read_to_string(dir.join("pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_cut_output_stops_the_command_and_is_no_error() {
        let tmp = tempfile::tempdir().unwrap();
        let (command, args) = alias(tmp.path(), "yes");
        let args = args.map(std::ffi::OsString::from);
        let args: Vec<&OsStr> = args.iter().map(|arg| arg.as_os_str()).collect();
        let keep = Stdout::Cut(100_000);
        let cut = ran(command, "git", &args, &[], keep, TIME_LIMIT).unwrap();
        assert_eq!((cut.out.len(), cut.cut), (100_000, true));
        assert!(cut.out.starts_with(b"y\ny\n"));
        assert!(fake::ended(alias_pid(tmp.path())), "left running");
        // Whatever its exit (a signal here).
        let cut = checked(cut, "git", &args, &[0], keep).unwrap();
        assert!(cut.cut);
        // Past `Max`, an error, and stopped all the same.
        let (command, _) = alias(tmp.path(), "yes");
        let over = ran(command, "git", &args, &[], Stdout::Max(10), TIME_LIMIT).unwrap_err();
        assert!(
            over.to_string().ends_with("printed more than 10 bytes"),
            "{over}"
        );
        assert!(fake::ended(alias_pid(tmp.path())), "left running");
        // `enough` cuts it once it says so, as it comes.
        let (command, _) = alias(tmp.path(), "yes");
        let enough = &mut |out: &[u8]| out.len() >= 10;
        let keep = Stdout::Cut(1 << 20);
        let cut = ran_until(command, "git", &args, &[], keep, TIME_LIMIT, enough).unwrap();
        // Its first reads only: what was still on its way when it was stopped is not kept.
        assert!(cut.cut && cut.out.len() >= 10 && cut.out.len() <= 2 * CHUNK);
        assert!(fake::ended(alias_pid(tmp.path())), "left running");
        // And while the command prints nothing.
        let (command, _) = alias(tmp.path(), "sleep 30");
        let mut asked = 0;
        let enough = &mut |_: &[u8]| {
            asked += 1;
            asked == 3
        };
        let started = Instant::now();
        let keep = Stdout::Max(10);
        let cut = ran_until(command, "git", &args, &[], keep, TIME_LIMIT, enough).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!((cut.out, cut.cut, asked), (vec![], true, 3));
        assert!(fake::ended(alias_pid(tmp.path())), "left running");
        // An ordinary run is not cut.
        let mut command = super::command(tmp.path()).unwrap();
        command.arg("version");
        let version = [OsStr::new("version")];
        let whole = ran(command, "git", &version, &[], keep, TIME_LIMIT);
        assert_eq!(
            whole.unwrap_err().to_string(),
            "git version printed more than 10 bytes"
        );
        let mut command = super::command(tmp.path()).unwrap();
        command.arg("version");
        let whole = ran(command, "git", &version, &[], Stdout::Cut(1024), TIME_LIMIT).unwrap();
        assert_eq!((whole.code, whole.cut), (Some(0), false));
    }

    #[test]
    fn an_output_is_read_whole_and_not_waited_for_past_its_end() {
        let tmp = tempfile::tempdir().unwrap();
        // Larger than the pipes and the queue: every chunk comes before the end.
        let big = ["-c", "alias.big=!head -c 3000000 /dev/zero", "big"];
        let out = output(tmp.path(), &big, &[0]).unwrap();
        assert_eq!(out.len(), 3_000_000);
        // A command whose output ended with it costs no grace.
        let fastest = (0..5)
            .map(|_| {
                let started = Instant::now();
                output(tmp.path(), &["version"], &[0]).unwrap();
                started.elapsed()
            })
            .min();
        assert!(fastest < Some(OUTPUT_GRACE), "{fastest:?}");
    }

    /// R32.5.24: a process a hook or a filter leaves in the background, outside git's process
    /// group, holding git's stdout and stderr, holds no limit open.
    #[cfg(unix)]
    #[test]
    fn a_process_left_holding_the_pipes_holds_no_limit() {
        let tmp = tempfile::tempdir().unwrap();
        let held = fake::on("version", fake::Act::Hold);
        let started = Instant::now();
        let out = output(tmp.path(), &["version"], &[0]).unwrap();
        assert!(out.starts_with(b"git version "), "{out:?}");
        assert!(
            started.elapsed() < OUTPUT_GRACE * 6,
            "waited for the holder"
        );
        // Abandoned, not waited for: it is still there.
        let holder = nix::unistd::Pid::from_raw(held.held());
        assert_eq!(nix::sys::signal::kill(holder, None), Ok(()));
        // A failure says what git said all the same.
        let started = Instant::now();
        let err = output(tmp.path(), &["version", "--nope"], &[0]).unwrap_err();
        assert!(
            started.elapsed() < OUTPUT_GRACE * 6,
            "waited for the holder"
        );
        assert!(err.to_string().contains("usage: git version"), "{err}");
        // And a limit holds: git and its own children are killed, the holder never reached.
        drop(held);
        let held = fake::on("nap", fake::Act::Hold);
        let nap = ["-c", "alias.nap=!sleep 30", "nap"];
        let started = Instant::now();
        let time = Duration::from_millis(300);
        let err = output_within(tmp.path(), &nap, &[0], time).unwrap_err();
        assert!(
            started.elapsed() < OUTPUT_GRACE * 6,
            "waited for the holder"
        );
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        drop(held);
    }

    /// [`ran`] of the [`alias`] that runs `then`.
    #[cfg(unix)]
    fn aliased(dir: &Path, then: &str, keep: Stdout, time: Duration) -> io::Result<Ran> {
        let (command, args) = alias(dir, then);
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        ran(command, "git", &args, &[], keep, time)
    }

    /// Whether the process `pid` runs, or has exited and is not reaped yet.
    #[cfg(unix)]
    fn there(pid: i32) -> bool {
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
    }

    /// Low-1: an exit is seen without reaping the process, so a kill of its group that follows
    /// cannot reach another's; it is reaped after.
    #[cfg(unix)]
    #[test]
    fn an_exit_is_seen_without_reaping_it() {
        let child = Command::new("sh").args(["-c", "exit 3"]).spawn().unwrap();
        assert!(exit_of(&child)());
        let pid = i32::try_from(child.id()).unwrap();
        assert!(there(pid), "reaped");
        assert_eq!(exit_code(child), Some(3));
        // Reaped now: no exit is left to see.
        let gone = Err(nix::errno::Errno::ECHILD);
        assert_eq!(nix::sys::wait::waitpid(Pid::from_raw(pid), None), gone);
    }

    /// A process still running once it was killed is reaped on a thread, or, without one, at
    /// once: no zombie either way.
    #[cfg(unix)]
    #[test]
    fn a_killed_process_is_reaped_with_or_without_a_thread() {
        let gone = Err(nix::errno::Errno::ECHILD);
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = Pid::from_raw(i32::try_from(child.id()).unwrap());
        assert_eq!(exit_code(child), None);
        nix::sys::signal::kill(pid, Signal::SIGKILL).unwrap();
        assert!(fake::ended(pid.as_raw()), "not reaped");
        NO_THREADS.set(true);
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = Pid::from_raw(i32::try_from(child.id()).unwrap());
        nix::sys::signal::kill(pid, Signal::SIGKILL).unwrap();
        reap(child);
        NO_THREADS.set(false);
        assert_eq!(nix::sys::wait::waitpid(pid, None), gone);
    }

    /// Without a thread for its pipes or its exit, a command is killed at its time, without
    /// spinning while it waits, and reaped.
    #[cfg(unix)]
    #[test]
    fn no_thread_neither_spins_nor_leaves_a_zombie() {
        use nix::time::{ClockId, clock_gettime};
        let tmp = tempfile::tempdir().unwrap();
        let hung = fake::on("version", fake::Act::Hang);
        let mut command = command(tmp.path()).unwrap();
        command.arg("version");
        let cpu = || Duration::from(clock_gettime(ClockId::CLOCK_THREAD_CPUTIME_ID).unwrap());
        let (started, spent) = (Instant::now(), cpu());
        NO_THREADS.set(true);
        let version = [OsStr::new("version")];
        let time = Duration::from_millis(300);
        let err = ran(command, "git", &version, &[], Stdout::Max(1024), time).unwrap_err();
        NO_THREADS.set(false);
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        assert!(started.elapsed() >= time + OUTPUT_GRACE);
        let spent = cpu() - spent;
        assert!(spent < Duration::from_millis(200), "spun: {spent:?}");
        let gone = Err(nix::errno::Errno::ECHILD);
        let git = Pid::from_raw(hung.hung());
        assert_eq!(nix::sys::wait::waitpid(git, None), gone);
    }

    /// Low-2: what a command left in its own group still holding its pipes at the end of the
    /// grace is killed, so the threads reading them end; what let go of them is not.
    #[cfg(unix)]
    #[test]
    fn what_holds_the_pipes_in_its_group_ends_with_it() {
        let tmp = tempfile::tempdir().unwrap();
        let pid = tmp.path().join("bg").display().to_string();
        let held = format!("sleep 30 & echo $! > '{pid}'");
        let started = Instant::now();
        let done = aliased(tmp.path(), &held, Stdout::Max(10), TIME_LIMIT);
        assert_eq!(done.unwrap().code, Some(0));
        assert!(started.elapsed() < OUTPUT_GRACE * 6, "waited for it");
        let bg = |path: &str| -> i32 {
            let pid = std::fs::read_to_string(path).unwrap();
            pid.trim().parse().unwrap()
        };
        assert!(fake::ended(bg(&pid)), "left holding the pipes");
        // Let go of: left running, as git left it, it ends its work a second later.
        let later = tmp.path().join("later");
        let free = format!("(sleep 1; touch '{}') > /dev/null 2>&1 &", later.display());
        let done = aliased(tmp.path(), &free, Stdout::Max(10), TIME_LIMIT);
        assert_eq!(done.unwrap().code, Some(0));
        // Looked for every 10 ms, for 5 s at most.
        let finished = (0..500).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            later.exists()
        });
        assert!(finished, "killed");
    }

    /// Output still coming after the exit gets a grace again at each read, so it is not cut in
    /// the middle; never past the command's time.
    #[cfg(unix)]
    #[test]
    fn output_after_the_exit_is_read_until_it_pauses_within_the_time() {
        let tmp = tempfile::tempdir().unwrap();
        // A pause before the exit is no end.
        let paused = "echo a; sleep 1; echo b";
        let done = aliased(tmp.path(), paused, Stdout::Max(10), TIME_LIMIT);
        assert_eq!(done.unwrap().out, b"a\nb\n");
        // A writer outside its group, printing every 200 ms after git exited.
        let write = |writer: &Path, count: u32| {
            let writer = writer.display();
            format!(
                "perl -e '$|=1; setpgrp(0, 0); open my $f, \">\", \"{writer}\"; print $f $$; \
                 close $f; for my $i (1..{count}) {{ print \"$i\\n\"; \
                 select(undef, undef, undef, 0.2) }}' &"
            )
        };
        // What was read of it, whether a grace went by with nothing read before the end, and how
        // long it all took. A busy machine may hold the writer longer than a grace, which is a
        // pause as any other: an end with neither a pause nor a reason is wrong in any try, and
        // one try of a few is read as on an idle machine.
        const TRIES: usize = 10;
        let read = |writer: &Path, count: u32, time: Duration| {
            let (command, args) = alias(tmp.path(), &write(writer, count));
            let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
            let started = Instant::now();
            // The last look before the last read: that read, and its grace, came after it.
            let (mut read, mut looked, mut before) = (0, started, started);
            let looking = &mut |out: &[u8]| {
                before = if out.len() > read { looked } else { before };
                (read, looked) = (out.len(), Instant::now());
                false
            };
            let keep = Stdout::Max(10_000);
            let done = ran_until(command, "git", &args, &[], keep, time, looking).unwrap();
            let paused = before.elapsed() >= OUTPUT_GRACE;
            (done.out, paused, started.elapsed())
        };
        let whole = (0..TRIES).any(|_| {
            let (out, paused, _) = read(&tmp.path().join("six"), 6, TIME_LIMIT);
            let whole = b"1\n2\n3\n4\n5\n6\n";
            assert!(whole.starts_with(&out), "{out:?}");
            assert!(paused || out == whole, "cut with no pause: {out:?}");
            out == whole
        });
        assert!(whole, "never read whole");
        // One that never stops is read until the command's time, then abandoned.
        let time = Duration::from_secs(2);
        let read_on = (0..TRIES).any(|at| {
            let writer = tmp.path().join(format!("endless-{at}"));
            let (out, paused, took) = read(&writer, 100, time);
            assert!(paused || took >= time, "cut after {took:?}: {out:?}");
            assert!(took < time * 3, "{took:?}");
            assert!(out.len() < 100, "{out:?}");
            // Abandoned, its pipe closed: its next print ends it. It says its pid before the first
            // one, looked for every 10 ms, for 5 s at most: it may have been slow to start.
            let writer = (0..500).find_map(|_| {
                std::thread::sleep(Duration::from_millis(10));
                std::fs::read_to_string(&writer).ok()?.parse().ok()
            });
            assert!(fake::ended(writer.unwrap()), "still writing");
            out.starts_with(b"1\n2\n3\n") && took >= time
        });
        assert!(read_on, "never read until its time");
    }

    #[test]
    fn a_repository_fsmonitor_never_runs() {
        let tmp = tempfile::tempdir().unwrap();
        output(tmp.path(), &["init", "-q"], &[0]).unwrap();
        let hook = "touch ran; false";
        output(tmp.path(), &["config", "core.fsmonitor", hook], &[0]).unwrap();
        output(tmp.path(), &["status"], &[0]).unwrap();
        assert!(!tmp.path().join("ran").exists());
        // Every git command carries the flags, `git::command` used directly too.
        let args: Vec<_> = command(tmp.path())
            .unwrap()
            .get_args()
            .map(OsStr::to_owned)
            .collect();
        let flags = [
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
        ];
        assert_eq!(args[2..], flags.map(std::ffi::OsString::from));
    }

    #[cfg(unix)]
    #[test]
    fn a_repository_gpg_program_never_runs_for_a_signed_head() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let git = |args: &[&str]| output(dir, args, &[0]).unwrap();
        git(&["init", "-q"]);
        let who = ["-c", "user.name=a", "-c", "user.email=a@b"];
        git(&[&who[..], &["commit", "-q", "--allow-empty", "-m", "m"]].concat());
        // HEAD, signed: git checks a signature without running anything but `gpg.program`.
        let commit = String::from_utf8(git(&["cat-file", "commit", "HEAD"])).unwrap();
        let signature = "gpgsig -----BEGIN PGP SIGNATURE-----\n x\n -----END PGP SIGNATURE-----\n";
        let signed = commit.replacen("\n\n", &format!("\n{signature}\n"), 1);
        let args = ["hash-object", "-t", "commit", "-w", "--stdin"].map(OsStr::new);
        let sha = run(dir, &args, signed.as_bytes(), &[0], OUTPUT_LIMIT).unwrap();
        git(&["update-ref", "HEAD", String::from_utf8(sha).unwrap().trim()]);
        let gpg = dir.join("gpg");
        crate::program::write_program(&gpg, "#!/bin/sh\ntouch \"$0.ran\"\n");
        git(&["config", "gpg.program", gpg.to_str().unwrap()]);
        git(&["config", "log.showSignature", "true"]);
        git(&["log", "-1", "--format=%ct", "HEAD", "--"]);
        assert!(!dir.join("gpg.ran").exists());
    }

    /// A folder holding an executable `git` that marks each run with a file beside it.
    #[cfg(unix)]
    fn fake_git(dir: &Path) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let git = dir.join("git");
        crate::program::write_program(&git, "#!/bin/sh\ntouch \"$0.ran\"\n");
        git
    }

    #[cfg(unix)]
    #[test]
    fn missing_tools_stop_every_call_through_the_stub() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = fake_git(&tmp.path().join("usr/bin"));
        let path = std::env::join_paths([tmp.path().join("usr/bin")]).unwrap();
        let program = program(&Resolved::Missing, Some(&path), &stub);
        let err = program.unwrap_err();
        assert_eq!(
            (err.kind(), err.to_string()),
            (io::ErrorKind::NotFound, MISSING.to_owned())
        );
        // A folder or a file that cannot run before it is no git: the stub is still first.
        let skipped = tmp.path().join("skipped");
        std::fs::create_dir_all(skipped.join("git")).unwrap();
        let plain = tmp.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("git"), "").unwrap();
        let path = std::env::join_paths([skipped, plain, tmp.path().join("usr/bin")]).unwrap();
        let err = super::program(&Resolved::Missing, Some(&path), &stub).unwrap_err();
        assert_eq!(err.to_string(), MISSING);
        assert!(!tmp.path().join("usr/bin/git.ran").exists());
        // No git on `PATH` at all: `git`, which fails to start as before.
        let none = super::program(&Resolved::Missing, None, &stub).unwrap();
        assert_eq!(none, "git");
    }

    #[cfg(unix)]
    #[test]
    fn the_resolved_git_replaces_the_stub() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = fake_git(&tmp.path().join("usr/bin"));
        let tools = fake_git(&tmp.path().join("tools"));
        let apple = Resolved::Apple(tools.clone());
        // The stub first on `PATH` (a relative folder before it is skipped).
        let path = std::env::join_paths([PathBuf::from("rel"), tmp.path().join("usr/bin")]);
        let path = path.unwrap();
        let program = program(&apple, Some(&path), &stub).unwrap();
        assert_eq!(program, tools.as_os_str());
        let mut command = command_with(tmp.path(), program).unwrap();
        assert!(command.status().unwrap().success());
        assert!(tmp.path().join("tools/git.ran").exists());
        assert!(!tmp.path().join("usr/bin/git.ran").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_users_own_git_first_on_path_is_run() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = fake_git(&tmp.path().join("usr/bin"));
        fake_git(&tmp.path().join("brew"));
        let path = std::env::join_paths([tmp.path().join("brew"), tmp.path().join("usr/bin")]);
        let path = path.unwrap();
        for resolved in [Resolved::Missing, Resolved::Apple(tmp.path().join("x"))] {
            assert_eq!(program(&resolved, Some(&path), &stub).unwrap(), "git");
        }
        // Off macOS, `git` on `PATH` without looking.
        assert_eq!(program(&Resolved::OnPath, None, &stub).unwrap(), "git");
    }

    #[test]
    fn this_machine_runs_git() {
        assert!(current().is_ok());
        #[cfg(not(target_os = "macos"))]
        assert_eq!(resolved(), &Resolved::OnPath);
    }

    #[test]
    fn a_shown_stdout_goes_into_the_error() {
        let tmp = tempfile::tempdir().unwrap();
        let args = ["-c", "alias.say=!echo out; echo err >&2; false", "say"].map(OsStr::new);
        let run = |keep| {
            let mut command = command(tmp.path()).unwrap();
            command.args(args);
            limited(
                command,
                "git",
                &[OsStr::new("say")],
                &[],
                &[0],
                keep,
                TIME_LIMIT,
            )
        };
        let shown = run(Stdout::Shown(1024)).unwrap_err().to_string();
        assert_eq!(shown, "git say failed: out\nerr");
        let kept = run(Stdout::Max(1024)).unwrap_err().to_string();
        assert_eq!(kept, "git say failed: err");
        // Within its limit and on success, it is the output, as `Max`.
        let ok = ["-c", "alias.say=!echo out", "say"].map(OsStr::new);
        let mut command = command(tmp.path()).unwrap();
        command.args(ok);
        let out = limited(command, "git", &ok, &[], &[0], Stdout::Shown(4), TIME_LIMIT).unwrap();
        assert_eq!(out, b"out\n");
        let mut command = super::command(tmp.path()).unwrap();
        command.args(ok);
        let over = limited(command, "git", &ok, &[], &[0], Stdout::Shown(3), TIME_LIMIT);
        assert!(
            over.unwrap_err()
                .to_string()
                .ends_with("printed more than 3 bytes")
        );
    }

    /// A repository at `<tmp>/r` with `f` committed through a filter driver named `name` (any
    /// bytes) whose `clean` adds a line to `<tmp>/spy`, then `f` changed keeping its size, so
    /// only its content read through the filter tells; `spy` removed. The repository and `spy`.
    #[cfg(unix)]
    fn filtered(tmp: &Path, name: &[u8]) -> (PathBuf, PathBuf) {
        use std::os::unix::ffi::OsStrExt;
        let (dir, spy) = (tmp.join("r"), tmp.join("spy"));
        std::fs::create_dir(&dir).unwrap();
        let git = |args: &[&str]| output(&dir, args, &[0]).unwrap();
        git(&["init", "-q"]);
        let spied = spy.as_os_str().as_bytes();
        let driver = [
            b"[filter \"",
            name,
            b"\"]\n\tclean = echo ran >> '",
            spied,
            b"'; cat\n",
        ];
        let mut config = std::fs::read(dir.join(".git/config")).unwrap();
        config.extend(driver.concat());
        std::fs::write(dir.join(".git/config"), config).unwrap();
        std::fs::write(
            dir.join(".gitattributes"),
            [b"* filter=", name, b"\n"].concat(),
        )
        .unwrap();
        std::fs::write(dir.join("f"), "f").unwrap();
        git(&["add", "-A"]);
        let who = ["-c", "user.name=a", "-c", "user.email=a@b"];
        git(&[&who[..], &["commit", "-q", "-m", "m"]].concat());
        assert!(spy.exists(), "the filter never ran");
        std::fs::remove_file(&spy).unwrap();
        std::fs::write(dir.join("f"), "g").unwrap();
        (dir, spy)
    }

    /// Every filter driver is turned off, whatever its name's bytes (R32.5.8): one not UTF-8,
    /// one with a dot, in any case; git run without the options runs it.
    #[cfg(unix)]
    #[test]
    fn a_driver_of_any_name_is_turned_off() {
        let status = ["status", "--porcelain=v2", "-z", "--untracked-files=all"];
        for name in [&b"x"[..], b"\xff", b"a.b", b"Up\xc3"] {
            let tmp = tempfile::tempdir().unwrap();
            let (dir, spy) = filtered(tmp.path(), name);
            let off = FiltersOff::of(&dir).unwrap();
            output_off(&dir, &off, &status, &[0]).unwrap();
            assert!(!spy.exists(), "the filter {name:?} ran");
            output_off(&dir, &FiltersOff::NONE, &status, &[0]).unwrap();
            assert!(spy.exists(), "the filter {name:?} never ran");
        }
    }

    /// At most [`DRIVERS`] drivers are turned off, and [`OPTIONS_LIMIT`] bytes of options: past
    /// either, an error, never a read with some of them left on.
    #[test]
    fn too_many_drivers_are_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        output(dir, &["init", "-q"], &[0]).unwrap();
        // The user's own drivers (Git LFS's) count too.
        let own = FiltersOff::of(dir).unwrap().0.len() / 6;
        let config = std::fs::read_to_string(dir.join(".git/config")).unwrap();
        let drivers = |n: usize| {
            let more: String = (0..n)
                .map(|i| format!("[filter \"d{i}\"]\n\tclean = cat\n"))
                .collect();
            std::fs::write(dir.join(".git/config"), format!("{config}{more}")).unwrap();
        };
        drivers(DRIVERS - own);
        assert_eq!(FiltersOff::of(dir).unwrap().0.len(), DRIVERS * 6);
        drivers(DRIVERS - own + 1);
        let err = FiltersOff::of(dir).unwrap_err();
        assert_eq!(err.to_string(), "too many filter drivers to turn them off");
        // One name long enough to take the options past their bytes.
        let long = "n".repeat(OPTIONS_LIMIT / 3);
        let driver = format!("[filter \"{long}\"]\n\tclean = cat\n");
        std::fs::write(dir.join(".git/config"), format!("{config}{driver}")).unwrap();
        let err = FiltersOff::of(dir).unwrap_err();
        assert_eq!(err.to_string(), "too many filter drivers to turn them off");
        assert_eq!((DRIVERS, OPTIONS_LIMIT), (256, 24_576));
    }

    /// The options' bytes, each counted with its `-c` and the spaces around them, reach
    /// [`OPTIONS_LIMIT`] and no further: three drivers' 156 bytes of fields and 36 of `-c`, and
    /// their names thrice.
    #[test]
    fn the_options_fit_their_limit_to_the_byte() {
        let names = |last: usize| {
            let names = [("a", 4000), ("b", 4000), ("c", last)];
            let names = names.map(|(name, n)| name.repeat(n).into_bytes());
            BTreeSet::from(names)
        };
        assert_eq!(3 * (4000 + 4000 + 128) + 156 + 36, OPTIONS_LIMIT);
        assert_eq!(emptied(&names(128)).unwrap().len(), 18);
        let err = emptied(&names(129)).unwrap_err();
        assert_eq!(err.to_string(), "too many filter drivers to turn them off");
    }

    /// Only nested repositories checked out count against the most looked into: git looks into
    /// no other.
    #[test]
    fn only_checked_out_nested_repositories_count() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let git = |dir: &Path, args: &[&str]| output(dir, args, &[0]).unwrap();
        let who = ["-c", "user.name=a", "-c", "user.email=a@b"];
        git(dir, &["init", "-q"]);
        git(
            dir,
            &[&who[..], &["commit", "-q", "--allow-empty", "-m", "m"]].concat(),
        );
        let sha = String::from_utf8(git(dir, &["rev-parse", "HEAD"])).unwrap();
        for gone in ["gone-a", "gone-b", "gone-c"] {
            let link = format!("160000,{},{gone}", sha.trim());
            git(dir, &["update-index", "--add", "--cacheinfo", &link]);
        }
        let off = |most| filters_off(dir, None, most, &background, TIME_LIMIT);
        assert!(off(0).is_ok());
        let inner = dir.join("inner");
        std::fs::create_dir(&inner).unwrap();
        git(&inner, &["init", "-q"]);
        git(
            &inner,
            &[&who[..], &["commit", "-q", "--allow-empty", "-m", "i"]].concat(),
        );
        git(dir, &["-c", "advice.addEmbeddedRepo=false", "add", "inner"]);
        assert!(off(1).is_ok());
        let err = off(0).unwrap_err();
        assert_eq!(
            err.to_string(),
            "too many nested repositories to turn their filters off"
        );
    }

    /// A read Hive makes on its own fetches nothing and allows no transport: a partial clone's
    /// missing object is an error (R32.5.8). [`command`] alone, for the user's own actions,
    /// keeps both.
    #[test]
    fn a_background_read_fetches_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let names = ["GIT_ALLOW_PROTOCOL", "GIT_NO_LAZY_FETCH"].map(OsStr::new);
        let args = |command: Command| {
            let mut env: Vec<_> = (command.get_envs())
                .filter(|(key, _)| names.contains(key))
                .map(|(key, value)| (key.to_owned(), value.map(OsStr::to_owned)))
                .collect();
            env.sort();
            let args: Vec<_> = command.get_args().map(OsStr::to_owned).collect();
            (env, args.contains(&"protocol.allow=never".into()))
        };
        assert_eq!(args(command(tmp.path()).unwrap()), (Vec::new(), false));
        // No protocol at all, whatever the service's own `GIT_ALLOW_PROTOCOL` said.
        let set = vec![
            (names[0].to_owned(), Some(OsString::new())),
            (names[1].to_owned(), Some(OsString::from("1"))),
        ];
        assert_eq!(args(background(tmp.path()).unwrap()), (set, true));
        assert_eq!(FiltersOff::NONE, FiltersOff::default());
    }

    /// No transport runs for a background read even where git would fetch lazily (one older
    /// than 2.44 knows no `GIT_NO_LAZY_FETCH`) and the repository allows its protocol itself
    /// (`protocol.file.allow=always`, which `-c protocol.allow=never` yields to): the empty
    /// `GIT_ALLOW_PROTOCOL` holds. Without it, the repository's `uploadpack` runs.
    #[test]
    fn a_repositorys_own_protocol_allows_no_background_fetch() {
        let tmp = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(tmp.path()).unwrap();
        let (clone, fetched) = crate::health::tests::partial(&top);
        output(&clone, &["config", "protocol.file.allow", "always"], &[0]).unwrap();
        let read = |allowed: bool| {
            let mut git = background(&clone).unwrap();
            git.env_remove("GIT_NO_LAZY_FETCH");
            if allowed {
                git.env_remove("GIT_ALLOW_PROTOCOL");
            }
            let show = ["cat-file", "-p", "HEAD:a"].map(OsStr::new);
            git.args(show);
            let keep = Stdout::Max(OUTPUT_LIMIT);
            limited(git, "git", &show, &[], &[0], keep, TIME_LIMIT)
        };
        assert!(read(false).is_err());
        assert!(!fetched.exists(), "the repository's transport ran");
        assert_eq!(read(true).unwrap(), b"a");
        assert!(fetched.exists(), "the blob was there already");
    }

    #[test]
    fn git_output_is_size_limited() {
        let tmp = tempfile::tempdir().unwrap();
        let args = [OsStr::new("version")];
        let out = run(tmp.path(), &args, &[], &[0], STDERR_LIMIT).unwrap();
        let len = out.len() as u64;
        assert_eq!(run(tmp.path(), &args, &[], &[0], len).unwrap(), out);
        let err = run(tmp.path(), &args, &[], &[0], len - 1).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("git version printed more than {} bytes", len - 1)
        );
    }
}

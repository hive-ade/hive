//! Git always runs as the `git` executable with separate arguments, output size-limited.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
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
    #[cfg(test)]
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
        // drivers still run: their names are arbitrary, so no `-c` turns them off.)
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
    /// It exited, with this code.
    Exited(Option<i32>),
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

/// Sends what `pipe` gives, at most `limit` bytes, as `said`, then [`Said::Closed`], from a
/// thread of its own that is never waited for: a process a hook or a filter left in the
/// background (a server, a `setsid` child) may hold the pipe open long after git ended
/// (R32.5.24). It stops once nobody listens. Without a thread (not a panic: it would end the
/// service) the pipe is closed, which stops the command.
fn forward<R: Read + Send + 'static>(
    pipe: Option<R>,
    limit: u64,
    said: fn(Vec<u8>) -> Said,
    tell: mpsc::SyncSender<Said>,
) {
    let _ = std::thread::Builder::new().spawn(move || {
        let mut pipe = pipe.map(|pipe| pipe.take(limit));
        let mut buf = vec![0; CHUNK];
        // Until its end, or nobody listens.
        while let Some(Ok(read @ 1..)) = pipe.as_mut().map(|pipe| pipe.read(&mut buf))
            && tell.send(said(buf[..read].to_vec())).is_ok()
        {}
        let _ = tell.send(Said::Closed);
    });
}

/// [`ran`], stopped as soon as `enough` says what it printed so far is enough (asked after
/// each read, and every [`POLL`] while it prints nothing): its output is then cut there
/// ([`Ran::cut`]).
///
/// Every wait is bounded: by `time` until the command exits or is stopped, then by one
/// [`OUTPUT_GRACE`] for its output to end. Its process group (its job on Windows) is killed
/// when it is stopped: past `time`, over its limit, or cut. One still running a grace after
/// that (a read stuck on a hung network drive) is left to the thread that waits for it.
pub fn ran_until(
    mut command: Command,
    program: &str,
    args: &[&OsStr],
    input: &[u8],
    keep: Stdout,
    time: Duration,
    enough: &mut dyn FnMut(&[u8]) -> bool,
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
    // Killed only before it was seen to exit, while its pid still names its group.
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
    let _ = std::thread::Builder::new().spawn(move || stdin.map(|mut s| s.write_all(&input)));
    forward(stdout, u64::MAX, Said::Out, tell.clone());
    forward(stderr, STDERR_LIMIT, Said::Err, tell.clone());
    let waiter = move || {
        let code = child.wait().ok().and_then(|status| status.code());
        let _ = tell.send(Said::Exited(code));
    };
    // Without a thread (not a panic: it would end the service) no exit is seen: the command
    // is killed at its time, an error.
    let _ = std::thread::Builder::new().spawn(waiter);
    let mut until = Instant::now() + time;
    let mut kept = Kept {
        keep,
        out: Vec::new(),
    };
    let (mut err, mut code, mut exited, mut open, mut stop) = (Vec::new(), None, false, 2, None);
    loop {
        if exited && (open == 0 || stop.is_some()) {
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
            match said.recv_timeout(left.min(POLL)) {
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
                Ok(Said::Exited(status)) => {
                    (code, exited) = (status, true);
                    until = Instant::now() + OUTPUT_GRACE;
                    None
                }
                Err(_) => None,
            }
        };
        if stop.is_none()
            && let Some(halt) = halt.or_else(|| enough(&kept.out).then_some(Stop::Cut))
        {
            stop = Some(halt);
            // Not once it exited: its pid may name another group by now.
            let _ = (!exited).then(kill);
            until = Instant::now() + OUTPUT_GRACE;
        }
    }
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
/// run a script that passes each one to the real git, but one.
#[cfg(test)]
pub(crate) mod fake {
    use std::cell::RefCell;
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::time::Duration;

    thread_local! {
        static PROGRAM: RefCell<Option<OsString>> = const { RefCell::new(None) };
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
    }

    /// This thread's fake git; the real one again once dropped, which also kills what the
    /// fake left running.
    pub struct Fake {
        dir: tempfile::TempDir,
    }

    /// A fake that does `act` with the calls naming `word`.
    #[cfg(unix)]
    pub fn on(word: &str, act: Act) -> Fake {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().display();
        let real = real();
        let real = real.display();
        let what = match act {
            Act::Hang => format!("echo $$ >> '{at}/hung'; exec sleep 30"),
            Act::Hold => format!(
                "perl -e 'setpgrp(0, 0); open my $f, \">>\", $ARGV[0]; print $f \"$$\\n\"; close $f; \
                 sleep 30' '{at}/held' &"
            ),
        };
        let script = format!(
            "#!/bin/sh\nfor arg; do\n  if [ \"$arg\" = '{word}' ]; then\n    {what}\n  fi\ndone\n\
             exec '{real}' \"$@\"\n"
        );
        let git = dir.path().join("git");
        std::fs::write(&git, script).unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        PROGRAM.set(Some(git.into_os_string()));
        Fake { dir }
    }

    /// The real git, by its full path: the fake does not look for it on `PATH`.
    #[cfg(unix)]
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

        /// The process that hung in git's place ([`Act::Hang`]).
        pub fn hung(&self) -> i32 {
            self.pid("hung").unwrap()
        }

        /// The process left holding git's pipes ([`Act::Hold`]).
        pub fn held(&self) -> i32 {
            self.pid("held").unwrap()
        }
    }

    /// Whether the process `pid` has ended (within 5 s: a killed one is reaped a moment later).
    #[cfg(unix)]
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
            #[cfg(unix)]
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
            // Run on another thread, so its pid is known before the run ends.
            let (err, git) = std::thread::scope(|scope| {
                let keep = Stdout::Max(1024);
                let run = scope.spawn(move || ran(command, "git", &version, &[], keep, time));
                let git = hung.hung();
                (run.join().unwrap().unwrap_err(), git)
            });
            assert_eq!(err.kind(), io::ErrorKind::TimedOut);
            let gone = Err(nix::errno::Errno::ESRCH);
            let git = nix::unistd::Pid::from_raw(git);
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
        std::fs::write(&gpg, "#!/bin/sh\ntouch \"$0.ran\"\n").unwrap();
        std::fs::set_permissions(&gpg, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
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
        std::fs::write(&git, "#!/bin/sh\ntouch \"$0.ran\"\n").unwrap();
        std::fs::set_permissions(&git, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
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

//! Minimal process listing: enough to find a terminal's processes and the Claude session each
//! `claude` runs. On Linux it reads `/proc`; on macOS it asks the kernel through `libproc`; on
//! native Windows `sysinfo` (`hive::windows`).

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
use hive_protocol::TERMINAL_KEY;

/// Most bytes read of a process's command line or of a Claude session record.
const READ_LIMIT: u64 = 64 * 1024;
/// Most bytes read of a process's environment: far above what a shell's holds.
#[cfg(unix)]
const ENV_LIMIT: u64 = 1024 * 1024;
/// Most open files looked at per process.
const FD_LIMIT: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    pub pid: i32,
    pub pgrp: i32,
    pub session: i32,
    pub comm: String,
}

/// Where processes are read from.
#[derive(Debug, Clone, Copy)]
pub enum Source<'a> {
    /// This machine's processes.
    System,
    /// A `/proc`-shaped directory: `<pid>/stat` and a `<pid>/cwd` link (tests).
    Dir(&'a Path),
}

impl Source<'_> {
    fn list(self) -> Vec<Proc> {
        match self {
            Source::Dir(root) => read_dir(root),
            #[cfg(target_os = "linux")]
            Source::System => read_dir(Path::new("/proc")),
            #[cfg(target_os = "macos")]
            Source::System => crate::macos::list(),
            #[cfg(windows)]
            Source::System => crate::windows::list(),
        }
    }

    fn cwd(self, pid: i32) -> Option<PathBuf> {
        match self {
            Source::Dir(root) => std::fs::read_link(root.join(pid.to_string()).join("cwd")).ok(),
            #[cfg(target_os = "linux")]
            Source::System => Source::Dir(Path::new("/proc")).cwd(pid),
            #[cfg(target_os = "macos")]
            Source::System => crate::macos::cwd(pid),
            // Never asked: [`inside`] has Windows read every process's folder at once.
            #[cfg(windows)]
            Source::System => None,
        }
    }

    /// The process's arguments, `argv[0]` first; `None` when unreadable or too long.
    fn args(self, pid: i32) -> Option<Vec<String>> {
        match self {
            Source::Dir(root) => {
                let file = File::open(root.join(pid.to_string()).join("cmdline")).ok()?;
                let bytes = crate::git::read_limited(&mut &file, READ_LIMIT).ok()?;
                let words = bytes.split(|&b| b == 0).filter(|w| !w.is_empty());
                Some(
                    words
                        .map(|w| String::from_utf8_lossy(w).into_owned())
                        .collect(),
                )
            }
            #[cfg(target_os = "linux")]
            Source::System => Source::Dir(Path::new("/proc")).args(pid),
            #[cfg(target_os = "macos")]
            Source::System => crate::macos::args(pid),
            #[cfg(windows)]
            Source::System => None,
        }
    }

    /// What the process's open files point at, the first [`FD_LIMIT`] of them.
    fn open_files(self, pid: i32) -> Vec<PathBuf> {
        match self {
            Source::Dir(root) => std::fs::read_dir(root.join(pid.to_string()).join("fd"))
                .into_iter()
                .flatten()
                .take(FD_LIMIT)
                .filter_map(|fd| std::fs::read_link(fd.ok()?.path()).ok())
                .collect(),
            #[cfg(target_os = "linux")]
            Source::System => Source::Dir(Path::new("/proc")).open_files(pid),
            #[cfg(target_os = "macos")]
            Source::System => crate::macos::open_files(pid, FD_LIMIT),
            #[cfg(windows)]
            Source::System => Vec::new(),
        }
    }
}

/// A process as the resources view reads it (37.7). Its arguments are never kept: they may hold
/// secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub pid: i32,
    pub ppid: i32,
    pub session: i32,
    /// Whether it has a controlling terminal: someone may be at work in it. What a terminal left
    /// behind has none: it left its session, or the session lost its terminal as it ended. On macOS
    /// also one above a process that has one and that the system hides (`login`, `sudo`).
    pub terminal: bool,
    /// When it started, in the system's own unit: with the pid, it names one process.
    pub started: u64,
    /// The CPU time it has used so far.
    pub cpu: Duration,
    /// Its memory in bytes: on macOS its physical footprint, as Activity Monitor shows it; on
    /// Linux its resident memory (`VmRSS`).
    pub memory: u64,
    /// Its program ([`program`]).
    pub name: String,
    /// Whether it is this user's.
    pub mine: bool,
    /// Its [`TERMINAL_KEY`], from the environment it started with; `None` when it has none or
    /// that cannot be read (macOS hides the environment of the system's own programs).
    pub key: Option<String>,
}

/// The machine's processes, for the resources view (a fake in its tests). There is none on native
/// Windows (D17.0).
pub trait Table: Send + Sync {
    fn read(&self) -> Vec<Sample>;
    /// When the process that is `pid` now started ([`Sample::started`]); nothing else of it is
    /// read, and `None` when there is none.
    fn started(&self, pid: i32) -> Option<u64>;
    /// The process that started `pid`, or that took it over; `None` when there is no `pid`.
    fn parent(&self, pid: i32) -> Option<i32>;
    /// Asks the process `pid` to end, or kills it: it alone, never a group. The caller has
    /// checked, right before, which process it is.
    fn end(&self, pid: i32, how: End) -> std::io::Result<()>;
}

/// How a process is ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// SIGTERM.
    Ask,
    /// SIGKILL.
    Kill,
}

/// The most processes looked at above one, whatever the parents say.
const ABOVE: usize = 1024;

/// Whether `pid` is the process `top`, or runs under it: started by it, or by one that was.
pub fn under(table: &dyn Table, pid: i32, top: i32) -> bool {
    let mut line = std::iter::successors(Some(pid), |pid| table.parent(*pid)).take(ABOVE);
    // 0 and 1 are the system's: never a terminal's.
    top > 1 && line.any(|pid| pid == top)
}

/// This machine's processes.
#[cfg(unix)]
#[derive(Debug, Default)]
pub struct SystemTable;

#[cfg(unix)]
impl Table for SystemTable {
    fn read(&self) -> Vec<Sample> {
        #[cfg(target_os = "macos")]
        let read = crate::macos::samples();
        #[cfg(not(target_os = "macos"))]
        let read = samples(Path::new("/proc"));
        read
    }

    fn started(&self, pid: i32) -> Option<u64> {
        #[cfg(target_os = "macos")]
        let started = crate::macos::started(pid);
        #[cfg(not(target_os = "macos"))]
        let started = started(&Path::new("/proc").join(pid.to_string()));
        started
    }

    fn parent(&self, pid: i32) -> Option<i32> {
        #[cfg(target_os = "macos")]
        let parent = crate::macos::parent(pid);
        #[cfg(not(target_os = "macos"))]
        let parent = parent(&Path::new("/proc").join(pid.to_string()));
        parent
    }

    fn end(&self, pid: i32, how: End) -> std::io::Result<()> {
        use nix::sys::signal::{Signal, kill};
        let pid = match pid {
            // To `kill`, 0 and below are groups or every process, and 1 is the system's.
            ..=1 => return Err(std::io::ErrorKind::InvalidInput.into()),
            one => nix::unistd::Pid::from_raw(one),
        };
        let signal = match how {
            End::Ask => Signal::SIGTERM,
            End::Kill => Signal::SIGKILL,
        };
        Ok(kill(pid, signal)?)
    }
}

/// Every process of the `/proc`-shaped folder `root`, as the resources view reads it.
#[cfg(unix)]
pub fn samples(root: &Path) -> Vec<Sample> {
    (std::fs::read_dir(root).into_iter().flatten().flatten())
        .filter_map(|entry| sample(&entry.path()))
        .collect()
}

/// When the process of a `/proc/<pid>` folder started.
#[cfg(unix)]
pub fn started(dir: &Path) -> Option<u64> {
    let stat = text(&dir.join("stat"))?;
    let (_, _, fields) = stat_fields(&stat)?;
    fields.get(STARTED)?.parse().ok()
}

/// The parent of the process of a `/proc/<pid>` folder.
#[cfg(unix)]
pub fn parent(dir: &Path) -> Option<i32> {
    let stat = text(&dir.join("stat"))?;
    let (_, _, fields) = stat_fields(&stat)?;
    fields.get(1)?.parse().ok()
}

/// The pid namespace of this process, by the `/proc` folder `root`: a container sharing this
/// user's home counts its pids apart. Empty where there is none (macOS).
pub fn pid_namespace(root: &Path) -> String {
    let link = std::fs::read_link(root.join("self/ns/pid"));
    link.map(|to| to.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The place of the start time among [`stat_fields`]' fields.
#[cfg(unix)]
const STARTED: usize = 19;

/// How long one tick of `USER_HZ` is, the unit of the times in `/proc/<pid>/stat`: 100 a second
/// on every Linux Hive runs on.
#[cfg(unix)]
const TICK_MS: u64 = 10;

/// The process of a `/proc/<pid>` folder.
#[cfg(unix)]
fn sample(dir: &Path) -> Option<Sample> {
    use std::os::unix::fs::MetadataExt as _;
    let stat = text(&dir.join("stat"))?;
    let (pid, comm, fields) = stat_fields(&stat)?;
    let number = |at: usize| fields.get(at)?.parse::<u64>().ok();
    let id = |at: usize| fields.get(at)?.parse::<i32>().ok();
    let ticks = number(11)?.saturating_add(number(12)?);
    let words = |name: &str, limit: u64| {
        let file = File::open(dir.join(name)).ok()?;
        let bytes = crate::git::read_limited(&mut &file, limit).ok()?;
        let words = bytes.split(|&b| b == 0).filter(|w| !w.is_empty());
        let words = words.map(|w| String::from_utf8_lossy(w).into_owned());
        Some(words.collect::<Vec<String>>())
    };
    let exe = std::fs::read_link(dir.join("exe")).ok();
    let args = words("cmdline", READ_LIMIT).unwrap_or_default();
    let owner = std::fs::metadata(dir).ok()?.uid();
    Some(Sample {
        pid,
        ppid: id(1)?,
        session: id(3)?,
        terminal: id(4)? != 0,
        started: number(STARTED)?,
        cpu: Duration::from_millis(ticks.saturating_mul(TICK_MS)),
        memory: resident(&dir.join("status")).unwrap_or(0),
        name: program(comm, exe.as_deref(), &args),
        mine: owner == nix::unistd::geteuid().as_raw(),
        key: words("environ", ENV_LIMIT).and_then(|vars| terminal_key(&vars)),
    })
}

/// The [`TERMINAL_KEY`] among `vars` (`NAME=value`).
#[cfg(unix)]
pub(crate) fn terminal_key(vars: &[String]) -> Option<String> {
    let value = |var: &String| {
        let value = var.strip_prefix(TERMINAL_KEY)?.strip_prefix('=')?;
        Some(value.to_owned())
    };
    vars.iter().find_map(value)
}

/// Most characters of a process's name in the resources view.
#[cfg(unix)]
const NAME_LIMIT: usize = 64;

/// What the resources view calls a process: `claude`, or its program's file name (`exe`; the
/// first word of the kernel's `comm` when that is unreadable), and, for an interpreter running a
/// script, the script's name too ("node vite"). Never another argument, nor a title the program
/// gave itself (npm's holds its whole command line): either may hold a secret.
#[cfg(unix)]
pub(crate) fn program(comm: &str, exe: Option<&Path>, args: &[String]) -> String {
    let named = if comm == "claude" {
        comm.to_owned()
    } else {
        let exe = exe.and_then(Path::file_name).map(|n| n.to_string_lossy());
        // Linux says so of a program replaced while it runs (an update).
        let exe = exe.map(|n| n.strip_suffix(" (deleted)").unwrap_or(&n).to_owned());
        let exe = exe.or_else(|| comm.split_whitespace().next().map(str::to_owned));
        let exe = exe.unwrap_or_default();
        match args.get(1).and_then(|arg| script(&exe, arg)) {
            Some(script) => format!("{exe} {script}"),
            None => exe,
        }
    };
    let name = crate::adapter::clip(&named, NAME_LIMIT);
    if name.is_empty() {
        return "?".to_owned();
    }
    name
}

/// The name of the script `arg` that the interpreter `exe` runs: its file's, without a `.js`;
/// inside `node_modules`, its package's (`cli.js` and `index.js` say nothing). `None` when `exe`
/// is no interpreter, or `arg` no script's path.
#[cfg(unix)]
fn script(exe: &str, arg: &str) -> Option<String> {
    const INTERPRETERS: [&str; 10] = [
        "node", "bun", "deno", "python", "ruby", "perl", "bash", "sh", "zsh", "php",
    ];
    const EXTENSIONS: [&str; 8] = [".js", ".mjs", ".cjs", ".ts", ".py", ".rb", ".sh", ".php"];
    // `python3.13`, and macOS's framework `Python`.
    let exe = exe.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let interprets = INTERPRETERS.iter().any(|i| exe.eq_ignore_ascii_case(i));
    let path = arg.contains('/') || EXTENSIONS.iter().any(|e| arg.ends_with(e));
    let odd = arg.starts_with('-') || arg.contains(char::is_whitespace);
    if !interprets || !path || odd {
        return None;
    }
    if let Some((_, inside)) = arg.rsplit_once("node_modules/") {
        // `.bin/<program>`, `@<scope>/<package>/…` or `<package>/…`.
        let named = |part: &&str| *part != ".bin" && !part.starts_with('@');
        return inside.split('/').find(named).map(str::to_owned);
    }
    let file = arg.rsplit('/').next().filter(|f| !f.is_empty())?;
    Some(file.strip_suffix(".js").unwrap_or(file).to_owned())
}

/// The resident memory of the processes of the group `pgrp`, in bytes (30.2a: a language
/// server and its children); 0 when none is found. On macOS each one's footprint, as Activity
/// Monitor shows it; on Linux and in a `/proc`-shaped folder, each one's `VmRSS`.
pub fn group_memory(source: Source, pgrp: i32) -> u64 {
    match source {
        #[cfg(target_os = "macos")]
        Source::System => crate::macos::group_memory(pgrp),
        // Never stopped for its memory there (D17.0: no Windows-only work).
        #[cfg(windows)]
        Source::System => 0,
        #[cfg(target_os = "linux")]
        Source::System => group_memory(Source::Dir(Path::new("/proc")), pgrp),
        Source::Dir(root) => (read_dir(root).into_iter())
            .filter(|proc| proc.pgrp == pgrp)
            .filter_map(|proc| resident(&root.join(proc.pid.to_string()).join("status")))
            .fold(0, u64::saturating_add),
    }
}

/// The memory of the process `pid` alone, in bytes: as [`group_memory`]'s on macOS, on Linux its
/// own (`RssAnon`), without the files it has mapped, which `VmRSS` counts (a [`Sample`]'s, what the
/// process takes of the machine): git maps its packs. `None` when it cannot be told (always on
/// native Windows).
pub fn memory(source: Source, pid: u32) -> Option<u64> {
    match source {
        #[cfg(target_os = "macos")]
        Source::System => crate::macos::footprint(pid),
        #[cfg(windows)]
        Source::System => None,
        #[cfg(target_os = "linux")]
        Source::System => memory(Source::Dir(Path::new("/proc")), pid),
        Source::Dir(root) => size(&root.join(pid.to_string()).join("status"), "RssAnon:"),
    }
}

/// The text of a `/proc` file that names its process: a name the kernel cut at 15 bytes may end
/// inside a character.
fn text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The `VmRSS` of a `/proc/<pid>/status` file, in bytes.
fn resident(status: &Path) -> Option<u64> {
    size(status, "VmRSS:")
}

/// The size `field` gives in a `/proc/<pid>/status` file, in bytes.
fn size(status: &Path, field: &str) -> Option<u64> {
    let text = text(status)?;
    let line = text.lines().find_map(|line| line.strip_prefix(field))?;
    let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kib.saturating_mul(1024))
}

/// The process `pid`'s arguments, `argv[0]` first; `None` when unreadable or too long.
pub fn args(source: Source, pid: i32) -> Option<Vec<String>> {
    source.args(pid)
}

/// The process `pid`'s working directory; `None` when unreadable (always on native Windows).
pub fn cwd(source: Source, pid: i32) -> Option<PathBuf> {
    source.cwd(pid)
}

/// Live processes. Zombies and unreadable entries are skipped.
pub fn list(source: Source) -> Vec<Proc> {
    source.list()
}

/// What the terminals' 1 s check reads processes from (a fake in the tick's tests).
pub trait Scan: Send {
    /// The live processes in `sessions`; no other process has its arguments read.
    fn in_sessions(&mut self, sessions: &HashSet<i32>) -> Vec<Proc>;
}

/// This machine's processes; on macOS read with one arguments buffer kept across scans.
#[derive(Debug, Default)]
pub struct SystemScan {
    #[cfg(target_os = "macos")]
    buf: Vec<u8>,
}

impl Scan for SystemScan {
    // One function for every platform: a mutant of a `cfg`'d-out one could never be caught.
    fn in_sessions(&mut self, sessions: &HashSet<i32>) -> Vec<Proc> {
        #[cfg(target_os = "macos")]
        let found = crate::macos::in_sessions(sessions, &mut self.buf);
        // `/proc/<pid>/stat` holds the session and name; Windows reads only the terminals'
        // command lines.
        #[cfg(not(target_os = "macos"))]
        let found = (list(Source::System).into_iter())
            .filter(|p| sessions.contains(&p.session))
            .collect();
        found
    }
}

/// Live processes whose working directory is `dir` or inside it.
pub fn inside(source: Source, dir: &Path) -> Vec<Proc> {
    // One process at a time would read the whole table each time.
    #[cfg(windows)]
    if let Source::System = source {
        return crate::windows::inside(dir);
    }
    list(source)
        .into_iter()
        .filter(|p| source.cwd(p.pid).is_some_and(|cwd| cwd.starts_with(dir)))
        .collect()
}

/// The Claude session each `claude` process is known to run. A process tells it through, in
/// this order: Claude's own record `<records>/<pid>.json` (`sessionId`; one folder per Claude
/// account, 12.2, the first holding it), its arguments
/// (`--session-id <id>`, or `--resume <id>` unless it forks), or an open `<id>.jsonl` log. A
/// process none of these name (a bare `claude`, `--continue`) marks nothing.
pub fn claude_sessions(source: Source, records: &[PathBuf]) -> HashSet<String> {
    list(source)
        .into_iter()
        .filter(|p| p.comm == "claude")
        .filter_map(|p| {
            (records.iter())
                .find_map(|dir| recorded(dir, p.pid))
                .or_else(|| source.args(p.pid).and_then(|args| named(&args)))
                .or_else(|| source.open_files(p.pid).iter().find_map(|f| logged(f)))
        })
        .collect()
}

/// The session in Claude's record of process `pid`, when the record is that process's.
fn recorded(dir: &Path, pid: i32) -> Option<String> {
    let path = dir.join(format!("{pid}.json"));
    // Checked before opening: opening a FIFO would block the service until a writer came.
    // A swap between the check and the open needs write access to Claude's folder (the
    // same user).
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let bytes = crate::git::read_limited(&mut &file, READ_LIMIT).ok()?;
    let record: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    if record["pid"].as_i64() != Some(pid.into()) {
        return None;
    }
    let id = record["sessionId"].as_str()?;
    is_session(id).then(|| id.to_owned())
}

/// The session `claude`'s arguments name: `--session-id`'s, else `--resume`'s (`-r`) unless
/// `--fork-session` starts a new one from it.
fn named(args: &[String]) -> Option<String> {
    let (mut id, mut resumed, mut fork) = (None, None, false);
    let mut words = args.iter().skip(1);
    while let Some(word) = words.next() {
        let (flag, value) = match word.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (word.as_str(), None),
        };
        let mut value = || value.or_else(|| words.next().map(String::as_str));
        match flag {
            "--session-id" => id = value(),
            "--resume" | "-r" => resumed = value(),
            "--fork-session" => fork = true,
            "--" => break,
            _ => {}
        }
    }
    let id = id.or(resumed.filter(|_| !fork))?;
    is_session(id).then(|| id.to_owned())
}

/// The session whose log `file` is (`<id>.jsonl`).
fn logged(file: &Path) -> Option<String> {
    let id = file.file_name()?.to_str()?.strip_suffix(".jsonl")?;
    is_session(id).then(|| id.to_owned())
}

/// A Claude session id: a UUID.
fn is_session(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// The processes of a `/proc`-shaped directory.
fn read_dir(root: &Path) -> Vec<Proc> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| text(&entry.path().join("stat")))
        .filter_map(|stat| parse_stat(&stat))
        .collect()
}

/// Parses `/proc/<pid>/stat`: `pid (comm) state ppid pgrp session ...`.
/// `comm` may contain spaces and parentheses, so it ends at the last `)`.
fn parse_stat(stat: &str) -> Option<Proc> {
    let (pid, comm, fields) = stat_fields(stat)?;
    let number = |at: usize| fields.get(at)?.parse().ok();
    Some(Proc {
        pid,
        pgrp: number(2)?,
        session: number(3)?,
        comm: comm.to_owned(),
    })
}

/// The pid, the `comm` and the fields after it (`state` first) of a `/proc/<pid>/stat`; `None`
/// for a zombie.
fn stat_fields(stat: &str) -> Option<(i32, &str, Vec<&str>)> {
    let (head, rest) = stat.rsplit_once(')')?;
    let (pid, comm) = head.split_once(" (")?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    (*fields.first()? != "Z").then_some((pid.parse().ok()?, comm, fields))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uuids_are_sessions() {
        assert!(is_session("9f1c2b7e-5d3a-4c1e-8b2f-0a6d4e8c1f00"));
        assert!(is_session("9F1C2B7E-5D3A-4C1E-8B2F-0A6D4E8C1F00"));
        for bad in [
            "",
            "9f1c2b7e-5d3a-4c1e-8b2f-0a6d4e8c1f0",
            "9f1c2b7e-5d3a-4c1e-8b2f-0a6d4e8c1f000",
            "9f1c2b7e05d3a-4c1e-8b2f-0a6d4e8c1f00",
            "9f1c2b7e-5d3a04c1e-8b2f-0a6d4e8c1f00",
            "9f1c2b7e-5d3a-4c1e08b2f-0a6d4e8c1f00",
            "9f1c2b7e-5d3a-4c1e-8b2f00a6d4e8c1f00",
            "9f1c2b7e-5d3a-4c1e-8b2f-0a6d4e8c1f0g",
            "--resume-5d3a-4c1e-8b2f-0a6d4e8c1f00",
        ] {
            assert!(!is_session(bad), "{bad}");
        }
    }

    fn fake_proc(entries: &[(&str, &str)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (name, stat) in entries {
            std::fs::create_dir(root.path().join(name)).unwrap();
            std::fs::write(root.path().join(name).join("stat"), stat).unwrap();
        }
        root
    }

    #[cfg(unix)]
    #[test]
    fn a_process_is_sampled_with_its_times_memory_and_terminal_key() {
        let after = "1 10 7 0 -1 0 0 0 0 0 150 50 9 9 20 0 1 0 4242 1 1";
        let whole = format!("10 (node) S {after}");
        let root = fake_proc(&[
            ("10", whole.as_str()),
            ("11", "11 (short) S 1 11 11 0"),
            (
                "12",
                "12 (dead) Z 1 12 12 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 5 1 1",
            ),
        ]);
        let write = |name: &str, text: &str| {
            std::fs::write(root.path().join("10").join(name), text).unwrap()
        };
        let read = || {
            let found = samples(root.path());
            assert_eq!(found.len(), 1, "{found:?}");
            found[0].clone()
        };
        let bare = Sample {
            pid: 10,
            ppid: 1,
            session: 7,
            terminal: false,
            started: 4242,
            cpu: Duration::from_secs(2),
            memory: 0,
            name: "node".into(),
            mine: true,
            key: None,
        };
        // Nothing else readable.
        assert_eq!(read(), bare);
        let of = |pid: &str| started(&root.path().join(pid));
        assert_eq!(
            [of("10"), of("11"), of("12"), of("13")],
            [Some(4242), None, None, None]
        );
        assert_eq!(pid_namespace(root.path()), "");
        std::fs::create_dir_all(root.path().join("self/ns")).unwrap();
        std::os::unix::fs::symlink("pid:[40]", root.path().join("self/ns/pid")).unwrap();
        assert_eq!(pid_namespace(root.path()), "pid:[40]");
        write("status", "VmRSS:\t 2 kB\n");
        write("cmdline", "node\0/r/server.js\0--token=secret\0");
        write(
            "environ",
            "A=1\0HIVE_TERMINAL_KEYS=no\0HIVE_TERMINAL_KEY=k:1\0B=2\0",
        );
        let whole = Sample {
            memory: 2048,
            name: "node server".into(),
            key: Some("k:1".into()),
            ..bare
        };
        assert_eq!(read(), whole);
        // An environment too long to read proves nothing.
        let long = "x".repeat(ENV_LIMIT as usize);
        write("environ", &format!("HIVE_TERMINAL_KEY=k:1\0{long}"));
        assert_eq!(read().key, None);
        std::os::unix::fs::symlink("/b/bun (deleted)", root.path().join("10/exe")).unwrap();
        assert_eq!(read().name, "bun server");
        // A terminal's number may be negative: it is one's all the same.
        for (number, terminal) in [("34816", true), ("-2147483000", true), ("0", false)] {
            let after = after.replacen("7 0", &format!("7 {number}"), 1);
            write("stat", &format!("10 (node) S {after}"));
            assert_eq!(read().terminal, terminal, "{number}");
        }
        // A name cut inside a character takes nothing away with it.
        let write = |name: &str, text: &[u8]| {
            std::fs::write(root.path().join("10").join(name), text).unwrap()
        };
        let stat = [
            b"10 (caf\xc3) S ",
            after.replacen("7 0", "7 34816", 1).as_bytes(),
        ]
        .concat();
        write("stat", &stat);
        write("status", b"Name:\tcaf\xc3\nVmRSS:\t 2 kB\n");
        let cut = read();
        assert_eq!((cut.pid, cut.terminal, cut.memory), (10, true, 2048));
        assert_eq!(of("10"), Some(4242));
        let listed = list(Source::Dir(root.path()));
        let listed = listed.iter().find(|p| p.pid == 10).unwrap();
        assert_eq!(listed.comm, "caf\u{fffd}");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_named_without_its_arguments() {
        let name = |comm: &str, exe: Option<&str>, args: &[&str]| {
            let args: Vec<String> = args.iter().map(|&a| a.to_owned()).collect();
            program(comm, exe.map(Path::new), &args)
        };
        for (exe, args, expected) in [
            // A native install's file is its version's.
            ("/v/2.1.0", vec!["claude", "--resume", "secret"], "2.1.0"),
            ("/b/postgres", vec!["postgres", "/data"], "postgres"),
            ("/b/node", vec!["node"], "node"),
            ("/b/node", vec!["node", "-e", "secret()"], "node"),
            ("/b/node", vec!["node", "-/x.js"], "node"),
            ("/b/node", vec!["node", "secret"], "node"),
            ("/b/node", vec!["node", "/r/a secret.js"], "node"),
            // A title set over the arguments.
            ("/b/node", vec!["run x --key=secret/s"], "node"),
            ("/b/node", vec!["node", "/r/"], "node"),
            ("/b/node", vec!["node", "dev.mjs", "secret"], "node dev.mjs"),
            ("/b/node", vec!["node", "/r/bin/serve"], "node serve"),
            (
                "/b/node",
                vec!["node", "/r/node_modules/.bin/vite"],
                "node vite",
            ),
            (
                "/b/node",
                vec![
                    "node",
                    "/a/node_modules/x/node_modules/@mcp/files/dist/index.js",
                ],
                "node files",
            ),
            (
                "/b/node",
                vec!["node", "/r/node_modules/next/cli.js"],
                "node next",
            ),
            ("/b/node", vec!["node", "/r/node_modules/@x"], "node"),
            (
                "/b/python3.13",
                vec!["python3", "manage.py"],
                "python3.13 manage.py",
            ),
            ("/b/Python", vec!["Python", "/r/app.py"], "Python app.py"),
            ("/b/bash", vec!["bash", "-c", "x --key secret"], "bash"),
            ("/b/\u{202E}\u{1}", vec![], "?"),
        ] {
            assert_eq!(name("x", Some(exe), &args), expected, "{exe} {args:?}");
        }
        assert_eq!(
            name("claude", Some("/v/2.1.0"), &["claude", "secret"]),
            "claude"
        );
        // The file unreadable: the kernel's name, only its first word (it may be a title).
        assert_eq!(name("run secret", None, &[]), "run");
        assert_eq!(name("", None, &[]), "?");
        let long = name(&"n".repeat(65), None, &[]);
        assert_eq!(long.chars().count(), NAME_LIMIT);
    }

    #[cfg(unix)]
    #[test]
    fn this_process_is_in_the_systems_table() {
        let me = std::process::id() as i32;
        let found = SystemTable.read();
        let mine = found.iter().find(|p| p.pid == me).unwrap();
        assert_eq!(mine.ppid, nix::unistd::getppid().as_raw());
        assert_eq!(mine.session, nix::unistd::getsid(None).unwrap().as_raw());
        assert!(mine.mine && mine.memory > 0 && mine.started > 0, "{mine:?}");
        assert_eq!(SystemTable.started(me), Some(mine.started));
        assert_eq!(SystemTable.started(-1), None);
        assert_eq!(SystemTable.parent(me), Some(mine.ppid));
        assert_eq!(SystemTable.parent(-1), None);
        assert!(under(&SystemTable, me, me));
        assert!(under(&SystemTable, me, mine.ppid));
        assert!(!under(&SystemTable, mine.ppid, me));
        // Everything runs under the system's first process: no terminal is it.
        assert!(!under(&SystemTable, me, 1));
    }

    #[cfg(unix)]
    #[test]
    fn a_process_s_parent_is_read_from_its_stat() {
        let root = fake_proc(&[
            ("10", "10 (a b) c) S 7 10 10 0"),
            ("11", "11 (gone) Z 7 1 1 0"),
        ]);
        assert_eq!(parent(&root.path().join("10")), Some(7));
        assert_eq!(parent(&root.path().join("11")), None);
        assert_eq!(parent(&root.path().join("12")), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_process_is_asked_to_end_or_killed_and_never_a_group() {
        use std::os::unix::process::ExitStatusExt as _;
        for (how, signal) in [(End::Ask, 15), (End::Kill, 9)] {
            let mut child = std::process::Command::new("sleep")
                .arg("30")
                .spawn()
                .unwrap();
            SystemTable.end(child.id() as i32, how).unwrap();
            assert_eq!(child.wait().unwrap().signal(), Some(signal));
        }
        // Never -1 here: signalled by mistake, it would be every process of the user's.
        for pid in [0, 1] {
            let refused = SystemTable.end(pid, End::Ask).unwrap_err();
            assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn a_groups_memory_is_the_sum_of_its_processes_resident_memory() {
        let root = fake_proc(&[
            ("10", "10 (server) S 1 10 10 0"),
            ("11", "11 (child) S 10 10 10 0"),
            ("12", "12 (other) S 1 12 12 0"),
            ("13", "13 (gone) S 10 10 10 0"),
            ("14", "14 (odd) S 10 10 10 0"),
        ]);
        let status = |pid: &str, text: &str| {
            std::fs::write(root.path().join(pid).join("status"), text).unwrap()
        };
        status("10", "Name:\tserver\nVmRSS:\t    2048 kB\nThreads: 1\n");
        status(
            "11",
            "VmRSS:\t1 kB\nRssAnon:\t       3 kB\nRssFile:\t1 kB\n",
        );
        status("12", "VmRSS:\t999 kB\n");
        status("14", "VmRSS:\tlots kB\n");
        assert_eq!(group_memory(Source::Dir(root.path()), 10), 2049 * 1024);
        assert_eq!(group_memory(Source::Dir(root.path()), 99), 0);
        assert_eq!(memory(Source::Dir(root.path()), 11), Some(3 * 1024));
        assert_eq!(memory(Source::Dir(root.path()), 99), None);
        assert_eq!(resident(&root.path().join("12/stat")), None);
        status("12", "VmRSS:\t999 MB\n");
        assert_eq!(group_memory(Source::Dir(root.path()), 12), 0);
    }

    #[cfg(unix)]
    #[test]
    fn this_machines_groups_have_their_memory_read() {
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let pgrp = i32::try_from(child.id()).unwrap();
        let (group, own) = (
            group_memory(Source::System, pgrp),
            memory(Source::System, child.id()),
        );
        let _ = child.kill();
        let _ = child.wait();
        assert!(group > 0 && own.unwrap() > 0, "{group} {own:?}");
        #[cfg(target_os = "macos")]
        assert_eq!(crate::macos::group_memory(-1), 0);
    }

    #[test]
    fn parses_stat_fields_and_odd_command_names() {
        let root = fake_proc(&[
            ("10", "10 (fish) S 1 10 10 34816 0 0"),
            ("11", "11 (my (weird) cmd) R 10 11 10 34816"),
            ("12", "12 (dead) Z 10 12 10 0"),
            ("self", "garbage"),
            ("13", "13 (short) S 10"),
        ]);
        let mut procs = list(Source::Dir(root.path()));
        procs.sort_by_key(|p| p.pid);
        assert_eq!(
            procs,
            vec![
                Proc {
                    pid: 10,
                    pgrp: 10,
                    session: 10,
                    comm: "fish".into()
                },
                Proc {
                    pid: 11,
                    pgrp: 11,
                    session: 10,
                    comm: "my (weird) cmd".into()
                },
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn processes_are_found_by_working_directory() {
        let root = fake_proc(&[
            ("10", "10 (fish) S 1 10 10 34816 0 0"),
            ("11", "11 (claude) S 10 11 10 34816 0 0"),
            ("12", "12 (vim) S 10 12 10 34816 0 0"),
            ("13", "13 (bash) S 10 13 10 34816 0 0"),
        ]);
        let link = |pid: &str, cwd: &str| {
            std::os::unix::fs::symlink(cwd, root.path().join(pid).join("cwd")).unwrap()
        };
        link("10", "/r/.claude/worktrees/a");
        link("11", "/r/.claude/worktrees/a/src");
        link("12", "/r/.claude/worktrees/ab");
        // 13 has no readable cwd.
        let mut found: Vec<i32> = inside(
            Source::Dir(root.path()),
            Path::new("/r/.claude/worktrees/a"),
        )
        .into_iter()
        .map(|p| p.pid)
        .collect();
        found.sort();
        assert_eq!(found, vec![10, 11]);
        // One process's (36.19).
        let of = |pid| cwd(Source::Dir(root.path()), pid);
        assert_eq!(of(11), Some("/r/.claude/worktrees/a/src".into()));
        assert_eq!(of(13), None);
    }

    /// A session id ending in `n`.
    #[cfg(unix)]
    fn id(n: u32) -> String {
        format!("00000000-0000-0000-0000-{n:012x}")
    }

    #[cfg(unix)]
    #[test]
    fn claude_processes_tell_their_session_or_mark_nothing() {
        let pids = 20..=33;
        let stats: Vec<(String, String)> = pids
            .clone()
            .map(|pid| {
                let comm = if pid == 30 { "fish" } else { "claude" };
                (pid.to_string(), format!("{pid} ({comm}) S 1 {pid} {pid} 0"))
            })
            .collect();
        let stats: Vec<(&str, &str)> = stats.iter().map(|(p, s)| (&**p, &**s)).collect();
        let root = fake_proc(&stats);
        let records = tempfile::tempdir().unwrap();
        let record = |pid: u32, body: String| {
            std::fs::write(records.path().join(format!("{pid}.json")), body).unwrap()
        };
        let args = |pid: u32, words: &[&str]| {
            let line: String = words.iter().map(|w| format!("{w}\0")).collect();
            std::fs::write(root.path().join(pid.to_string()).join("cmdline"), line).unwrap()
        };
        let long = " ".repeat(READ_LIMIT as usize);
        // Claude's own record of the process wins over its arguments (a few KiB are fine).
        let padding = " ".repeat(4096);
        record(
            20,
            format!(r#"{{"pid": 20, "sessionId": "{}"}}{padding}"#, id(1)),
        );
        args(20, &["claude", "--resume", &id(99)]);
        // A record of another process, one without a session id and an unreadable one are
        // passed over.
        record(21, format!(r#"{{"pid": 7, "sessionId": "{}"}}"#, id(2)));
        args(21, &["claude", "--resume", &id(2)]);
        record(22, r#"{"pid": 22, "sessionId": "not-a-session"}"#.into());
        args(22, &["claude", "-r", &id(3)]);
        record(
            23,
            format!(r#"{{"pid": 23, "sessionId": "{}"}}{long}"#, id(98)),
        );
        args(
            23,
            &[
                "claude",
                &format!("--session-id={}", id(4)),
                "--resume",
                &id(97),
            ],
        );
        // Forking starts a new session: the resumed one is not running.
        args(24, &["claude", "--resume", &id(96), "--fork-session"]);
        // A record that is no regular file is passed over (a FIFO would block), a link too.
        let elsewhere = root.path().join("elsewhere.json");
        let linked = format!(r#"{{"pid": 25, "sessionId": "{}"}}"#, id(91));
        std::fs::write(&elsewhere, linked).unwrap();
        std::os::unix::fs::symlink(&elsewhere, records.path().join("25.json")).unwrap();
        // A named session is kept even when forking.
        args(
            25,
            &[
                "claude",
                "--fork-session",
                "--resume",
                &id(95),
                "--session-id",
                &id(5),
            ],
        );
        // `--continue` and a bare `claude` do not tell.
        args(26, &["claude", "--continue"]);
        args(27, &["claude"]);
        // Nor does a resume that is not an id, or anything after `--`.
        args(28, &["claude", "--resume", "search words"]);
        args(29, &["claude", "--", "--resume", &id(94)]);
        // Not a `claude`.
        args(30, &["fish", "--resume", &id(93)]);
        // A command line too long to read.
        args(31, &["claude", "--resume", &id(92), &long]);
        // An open log tells, when its name is a session id.
        let fds = |pid: u32, targets: &[&str]| {
            let dir = root.path().join(pid.to_string()).join("fd");
            std::fs::create_dir(&dir).unwrap();
            for (fd, target) in targets.iter().enumerate() {
                std::os::unix::fs::symlink(target, dir.join(fd.to_string())).unwrap();
            }
        };
        args(32, &["claude", "--continue"]);
        let log = format!("/h/.claude/projects/-r/{}.jsonl", id(6));
        fds(32, &["/dev/pts/1", "/h/.claude/history.jsonl", &log]);
        fds(33, &["/r/notes.jsonl", "/"]);

        // The first records folder without the process's record: the next one tells.
        let folders = [root.path().join("gone"), records.path().to_owned()];
        let found = claude_sessions(Source::Dir(root.path()), &folders);
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort();
        assert_eq!(found, [id(1), id(2), id(3), id(4), id(5), id(6)]);

        // Without records, the arguments tell.
        let found = claude_sessions(Source::Dir(root.path()), &[]);
        assert!(
            found.contains(&id(99)) && !found.contains(&id(1)),
            "{found:?}"
        );
    }

    #[test]
    fn missing_root_lists_nothing() {
        assert_eq!(
            list(Source::Dir(Path::new("/nonexistent/proc"))),
            Vec::new()
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_system_lists_this_process_and_its_folder() {
        let me = std::process::id() as i32;
        let found = list(Source::System)
            .into_iter()
            .find(|p| p.pid == me)
            .unwrap();
        assert_eq!(found.pgrp, nix::unistd::getpgrp().as_raw());
        assert_eq!(found.session, nix::unistd::getsid(None).unwrap().as_raw());
        let here = std::env::current_dir().unwrap();
        let found = inside(Source::System, &here);
        assert!(found.iter().any(|p| p.pid == me), "{found:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_scan_lists_only_the_sessions_asked_for() {
        let me = std::process::id() as i32;
        let mine = nix::unistd::getsid(None).unwrap().as_raw();
        let mut scan = SystemScan::default();
        for _ in 0..2 {
            let found = scan.in_sessions(&HashSet::from([mine]));
            assert!(found.iter().any(|p| p.pid == me), "{found:?}");
            assert!(found.iter().all(|p| p.session == mine), "{found:?}");
        }
        assert_eq!(scan.in_sessions(&HashSet::new()), Vec::new());
    }

    #[cfg(unix)]
    #[test]
    fn the_system_tells_this_process_arguments_and_open_files() {
        let me = std::process::id() as i32;
        let log = tempfile::NamedTempFile::new().unwrap();
        let (args, files) = (Source::System.args(me), Source::System.open_files(me));
        assert_eq!(args, Some(std::env::args().collect()));
        // macOS names the temporary folder through its `/private` link.
        let log = log.path().canonicalize().unwrap();
        assert!(files.contains(&log), "{files:?}");
    }
}

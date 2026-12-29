//! The app's links to remote hosts over ssh (26.17; `docs/spike/ssh.md` §6.1–6.2): one link per
//! host of the local service's `remote.hosts`, each a `hive bridge --remote` on that host reached
//! through the user's `ssh` and `~/.ssh/config`.
//!
//! - **The command** is `ssh` with fixed options, `--`, the validated alias and a constant remote
//!   command: nothing from input is spliced into it. sshd joins that command into a string for
//!   the user's login shell (bash, zsh, fish, csh), so it is one line, single-quoted, with no `'`,
//!   `\` or `!`.
//! - **Check and install:** the remote command runs `~/.hive/bin/hive bridge --remote` when its
//!   `--version` is this app's, else prints `hive-needs <uname -s> <uname -m>` on stderr. A Linux
//!   x86_64 or aarch64 host then gets this app's static build (26.13) on the upload command's
//!   stdin, whose byte count and SHA-256 are checked on the host before the file runs at all,
//!   then its `--version`, before the rename. Any other OS or CPU is refused (Q5).
//! - **Failures** are told from `ssh`'s stderr: a host key not known or changed (Q6), a login
//!   that needs a password or passphrase, the platform, a remote service of another version
//!   (Q8), a remote past its link's caps (26.19, `limits`), an `ssh` that cannot run (32.7's
//!   Q3); none of them is retried. Anything else, a remote with no `welcome` within
//!   [`WELCOME_WAIT`] too (Q2), retries after 1, 2, 5, 10 and 30 s, then every 30 s while the
//!   host keeps terminals; waking from sleep retries at once (Q7), and Reconnect cuts short a
//!   wait or a try still waiting for its `welcome`.
//! - **What a remote says** (its `ssh`'s stderr, its version) is shown cut and cleaned: without
//!   control or invisible characters, at most [`JOIN_LIMIT`] characters (R32.5.23).

use std::collections::hash_map::RandomState;
use std::ffi::OsString;
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hive_protocol::{
    check_host, check_login, Control, RemoteSettings, Role, DISPLAY_LIMIT, PROTOCOL_VERSION,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::pin::Pin;
use tauri::ipc::Channel;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::futures::Notified;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::{dropped, lock, pipe, speak, start, End, Link, STDERR_LIMIT, VERSION};

/// The `ssh` the app runs: the system's.
pub const SSH: &str = "/usr/bin/ssh";

/// `ssh`'s options, each its own argument (spike §6.1). Given on the command line, they win over
/// the user's `~/.ssh/config`; everything else (`HostName`, `User`, `ProxyJump`, the agent's
/// keys, `ControlMaster`, Q12) comes from there. The agent and X11 are never forwarded
/// (`ClearAllForwardings` leaves both): a `ForwardAgent yes` there would let the remote host use
/// the user's keys while the link is up, a `ForwardX11 yes` reach this Mac's display.
const OPTIONS: [&str; 19] = [
    "-T",
    "-o",
    "BatchMode=yes",
    "-o",
    "StrictHostKeyChecking=yes",
    "-o",
    "ClearAllForwardings=yes",
    "-o",
    "ForwardAgent=no",
    "-o",
    "ForwardX11=no",
    "-o",
    "ForwardX11Trusted=no",
    "-o",
    "ServerAliveInterval=10",
    "-o",
    "ServerAliveCountMax=3",
    "-o",
    "ConnectTimeout=15",
];

/// The start of each remote script: `$1` is this app's version, `d` Hive's bin folder there
/// (`$HIVE_HOME/bin` when that is absolute, else `~/.hive/bin`, as the local bridge's).
macro_rules! bin {
    () => {
        r#"v=$1; case "$HIVE_HOME" in /*) d=$HIVE_HOME/bin ;; *) d=$HOME/.hive/bin ;; esac; "#
    };
}

/// Runs the remote `hive bridge --remote` with the arguments after the version (`--replace`, or
/// `--join <owner>`) when its version is this app's; else names the host's OS and CPU on stderr
/// and exits 3.
const RUN: &str = concat!(
    bin!(),
    r#"shift; h=$d/hive; if [ -x "$h" ] && [ "$("$h" --version 2>/dev/null)" = "hive $v" ]; then exec "$h" bridge --remote "$@"; fi; echo "hive-needs $(uname -s) $(uname -m)" >&2; exit 3"#
);

/// Installs the `hive` on stdin, after a first line `<byte count> <sha256>`: written private as
/// `hive.new` in a private folder, checked by byte count and checksum before it ever runs, then
/// by its `--version`, and only then renamed over `hive` (a running service keeps its file).
const UPLOAD: &str = concat!(
    bin!(),
    r#"umask 077; mkdir -p "$d" && chmod 700 "$d" || exit 1; read -r n s || exit 1; f=$d/hive.new; rm -f "$f"; cat > "$f" || exit 1; [ $(wc -c < "$f") = "$n" ] || { rm -f "$f"; echo "hive-upload: the uploaded size does not match" >&2; exit 4; }; set -- $(sha256sum "$f"); [ "$1" = "$s" ] || { rm -f "$f"; echo "hive-upload: the uploaded checksum does not match" >&2; exit 4; }; chmod 755 "$f" && [ "$("$f" --version)" = "hive $v" ] || { rm -f "$f"; echo "hive-upload: the uploaded hive does not run" >&2; exit 4; }; mv -f "$f" "$d/hive""#
);

/// What a remote command does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Script {
    /// Check the remote `hive` and run its bridge.
    Run,
    /// The same, ending the running service first (`hive bridge --replace`, Q8).
    Replace,
    /// The same, joining the Hive of the owner there instead (`hive bridge --join`, 29.12).
    Join(Owner),
    /// Install the `hive` given on stdin.
    Upload,
}

/// The login name of a Hive's owner ([`check_login`]: only `a-z`, `0-9`, `_` and `-`), the one
/// argument of a remote command that is not compile-time text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner(String);

impl Owner {
    pub fn new(owner: String) -> Result<Self, String> {
        check_login(&owner)?;
        Ok(Self(owner))
    }
}

/// The remote command of `script`: compile-time text only, but for a joined Hive's validated
/// owner, given as a separate argument of `sh -c`, single-quoted, never spliced into the script.
pub fn command(script: Script) -> String {
    let (text, extra) = match script {
        Script::Run => (RUN, String::new()),
        Script::Replace => (RUN, " --replace".to_owned()),
        Script::Join(owner) => (RUN, format!(" --join '{}'", owner.0)),
        Script::Upload => (UPLOAD, String::new()),
    };
    format!("exec /bin/sh -c '{text}' hive {VERSION}{extra}")
}

/// A host alias `ssh` may be given ([`check_host`]: no leading `-`, only ASCII letters, digits
/// and `. _ @ : % [ ] -`, at most 255 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alias(String);

impl Alias {
    pub fn new(alias: String) -> Result<Self, String> {
        check_host(&alias)?;
        Ok(Self(alias))
    }
}

/// `ssh`'s arguments for `script` on the host `alias`: the alias is the only one that varies.
pub fn ssh_args(alias: &Alias, script: Script) -> Vec<OsString> {
    let mut args: Vec<OsString> = OPTIONS.iter().map(OsString::from).collect();
    args.extend(["--", &alias.0].map(OsString::from));
    args.push(command(script).into());
    args
}

/// A CPU Hive has a Linux build for (Q4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

impl Arch {
    fn cpu(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
        }
    }

    /// Its build's file name in the app's resources (26.13).
    pub fn build(self) -> String {
        format!("hive-linux-{}", self.cpu())
    }
}

/// The most characters of a host's `uname` text shown.
const UNAME_LIMIT: usize = 64;
/// The most characters of why a link failed shown, as the remote said it (why joining a Hive
/// was refused, why an install failed, `ssh`'s first line, R32.5.23).
const JOIN_LIMIT: usize = 300;

/// How long a link waits from its `hello` for the remote service's `welcome` (Q2): a login
/// shell or a service that hangs fails then, and is tried again, instead of connecting for good.
pub const WELCOME_WAIT: Duration = Duration::from_secs(45);

/// Why a link failed or ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The host key is not known or has changed (Q6).
    HostKey,
    /// The login needed a password or passphrase (`BatchMode`).
    Auth,
    /// The host needs this app's `hive`, for this CPU.
    Needs(Arch),
    /// A host Hive does not run on (Q5): its `uname -s` and `-m`, cut and printable.
    Platform(String),
    /// The upload failed, or did not take.
    Install(String),
    /// A service of another version runs there (Q8), with its terminals, if it says.
    Version(String, Option<u64>),
    /// The remote went past one of its link's caps, or broke the protocol (26.19): what it did.
    Limit(String),
    /// The joined Hive is not running there, or not shared (29.12).
    Down,
    /// Joining a Hive there was refused before its service was reached (29.12): why, as the
    /// bridge said it.
    Join(String),
    /// The service refused the link before its welcome (29.12: a teammate not on its Sharing
    /// list): what it said.
    Denied(String),
    /// A shared service had no seat for this app now (29.12): what it said. Tried again.
    Busy(String),
    /// A shared service dropped this app past one of its caps (29.13, D29.10): what it did.
    /// Tried again: the app reconnects and gets everything afresh.
    Dropped(String),
    /// Anything else: the network, or a link that dropped, with what `ssh` said.
    Network(String),
    /// `ssh` itself cannot run (Q3): why. Not tried again until the user asks.
    Ssh(String),
}

impl Failure {
    /// The `kind` the UI gets.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::HostKey => "host_key",
            Self::Auth => "auth",
            Self::Needs(_) | Self::Install(_) => "install",
            Self::Platform(_) => "platform",
            Self::Version(..) => "version",
            Self::Limit(_) | Self::Dropped(_) => "limit",
            Self::Network(_) | Self::Down | Self::Busy(_) => "network",
            Self::Ssh(_) => "ssh",
            Self::Join(_) | Self::Denied(_) => "denied",
        }
    }

    /// Whether trying again may help: a network failure, a joined Hive not running yet or with
    /// no seat now, or a shared service that dropped this app past its caps (it resyncs); not a
    /// host key, a login, a platform, an install, a version, a remote past this app's caps, a
    /// refusal or an `ssh` that cannot run.
    pub fn retries(&self) -> bool {
        matches!(
            self,
            Self::Network(_) | Self::Down | Self::Busy(_) | Self::Dropped(_)
        )
    }

    /// What the UI shows for `owner`'s Hive on host `alias` (29.12): its own words for a
    /// joined Hive's failures; the others name the host as [`Failure::message`] does. A version
    /// is the owner's to update (Q5): nothing restarts it from here.
    pub fn joined_message(&self, owner: &str, alias: &str) -> String {
        match self {
            Self::Down => format!("{owner}'s Hive is not running on {alias}."),
            Self::Version(version, _) => {
                format!("{owner}'s Hive is {version}, yours is {VERSION}; ask {owner} to update.")
            }
            Self::Join(why) => format!("Cannot join {owner}'s Hive on {alias}: {why}"),
            Self::Denied(why) => format!("{owner}'s Hive on {alias} refused you: {why}"),
            Self::Busy(why) => format!("{owner}'s Hive on {alias} has no room for you now: {why}"),
            Self::Dropped(why) => format!("{owner}'s Hive on {alias} dropped this app: it {why}."),
            other => other.message(alias),
        }
    }

    /// What the UI shows for host `alias`.
    pub fn message(&self, alias: &str) -> String {
        match self {
            Self::HostKey => format!(
                "{alias}'s host key is not known (or has changed). Run `ssh {alias}` once in a terminal to check and accept its key."
            ),
            Self::Auth => format!(
                "{alias} asked for a password or passphrase; add the key to your ssh agent (`ssh-add --apple-use-keychain`)."
            ),
            Self::Needs(arch) => format!(
                "Installing Hive on {alias} did not take: it still needs Hive {VERSION} for {}.",
                arch.cpu()
            ),
            Self::Platform(uname) if uname.starts_with("Darwin") => {
                format!("{alias} runs macOS; Hive connects only to Linux hosts.")
            }
            Self::Platform(uname) => format!(
                "{alias} runs {uname}; Hive connects only to Linux x86_64 and aarch64 hosts."
            ),
            Self::Install(why) => format!("Installing Hive on {alias} failed: {why}"),
            Self::Version(version, terminals) => {
                let terminals = terminals.map_or("its".to_owned(), |n| n.to_string());
                format!(
                    "{alias} runs Hive {version} with {terminals} terminals; this app is Hive {VERSION}."
                )
            }
            Self::Limit(why) => format!("Hive dropped the link to {alias}: it {why}."),
            Self::Down => format!("The Hive joined on {alias} is not running."),
            Self::Join(why) => format!("Cannot join a Hive on {alias}: {why}"),
            Self::Denied(why) => format!("{alias}'s Hive refused the link: {why}"),
            Self::Busy(why) => format!("{alias}'s Hive has no room now: {why}"),
            Self::Dropped(why) => format!("{alias}'s Hive dropped this app: it {why}."),
            Self::Network(why) => format!("Cannot reach {alias}: {why}"),
            Self::Ssh(why) => format!("Cannot reach {alias}: cannot run ssh: {why}"),
        }
    }
}

/// Text a remote host sent, as shown (R32.5.23): each control character a space, the other
/// invisible ones ([`invisible`]: zero-width, bidi, ...) left out, at most `limit` characters.
pub(crate) fn shown_text(text: &str, limit: usize) -> String {
    let printable = |c: char| match c {
        c if c.is_control() => Some(' '),
        c if invisible(c) => None,
        c => Some(c),
    };
    text.chars().filter_map(printable).take(limit).collect()
}

/// What `ssh`'s stderr `text` says went wrong, its words as shown ([`shown_text`]).
pub fn classify(text: &str) -> Failure {
    let line = |prefix: &str| {
        let found = text
            .lines()
            .find_map(|line| line.trim().strip_prefix(prefix));
        found.map(|found| shown_text(found, JOIN_LIMIT))
    };
    if let Some(uname) = line("hive-needs ") {
        let shown: String = uname.chars().take(UNAME_LIMIT).collect();
        return match shown.split_once(' ') {
            Some(("Linux", "x86_64")) => Failure::Needs(Arch::X86_64),
            Some(("Linux", "aarch64")) => Failure::Needs(Arch::Aarch64),
            _ => Failure::Platform(shown),
        };
    }
    if let Some(why) = line("hive-upload: ") {
        return Failure::Install(why);
    }
    if line("hive-join-down").is_some() {
        return Failure::Down;
    }
    if let Some(why) = line("hive-join: ") {
        return Failure::Join(why);
    }
    if text.contains("Host key verification failed")
        || text.contains("REMOTE HOST IDENTIFICATION HAS CHANGED")
    {
        return Failure::HostKey;
    }
    if text.contains("Permission denied") {
        return Failure::Auth;
    }
    let first = text.lines().map(str::trim).find(|line| !line.is_empty());
    Failure::Network(shown_text(first.unwrap_or("the link closed"), JOIN_LIMIT))
}

/// The waits before each reconnect (Q7, ledger 26.1 (1)), then every 30 s while the host keeps
/// terminals.
const LADDER: [u64; 5] = [1, 2, 5, 10, 30];

/// The wait before reconnect try `attempt` (0 first), or none: the ladder ran out and the host
/// keeps no terminals (`kept`).
pub fn backoff(attempt: usize, kept: bool) -> Option<Duration> {
    match LADDER.get(attempt) {
        Some(secs) => Some(Duration::from_secs(*secs)),
        None => kept.then_some(Duration::from_secs(30)),
    }
}

/// The first line of the upload command's stdin for the build `bytes`: its byte count and
/// SHA-256. The bytes follow it.
pub fn upload_header(bytes: &[u8]) -> String {
    let sum = Sha256::digest(bytes);
    let hex: String = sum.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{} {hex}\n", bytes.len())
}

/// The upload command's whole stdin for the build `bytes` (the tests' remote input).
#[cfg(test)]
pub fn upload_input(bytes: &[u8]) -> Vec<u8> {
    [upload_header(bytes).as_bytes(), bytes].concat()
}

/// A random id for this app launch (26.15): a new link of the same app takes over a stale one.
/// Not a secret (spike §8.9).
pub fn app_id() -> String {
    let half = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", half(), half())
}

/// How long an upload may take.
const UPLOAD_WAIT: Duration = Duration::from_secs(600);

/// A clock to wait on (the reconnect ladder, a `welcome`): Tokio's, a fake one in tests.
type Sleep = dyn Fn(Duration) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>
    + Send
    + Sync;

/// One remote host's link, and what drives it.
struct Remote {
    name: String,
    alias: Alias,
    /// The owner of the Hive joined there (29.12); `None` for the user's own.
    owner: Option<Owner>,
    link: Arc<Mutex<Link>>,
    /// A reconnect asked for (Reconnect, wake): ends a wait, or a try still waiting for its
    /// `welcome` (Q2); does nothing while the link is up.
    retry: Notify,
    /// The next try runs `hive bridge --replace` (Q8's "Restart the remote service").
    replace: AtomicBool,
    /// The link stopped on a failure that is not retried; only Reconnect tries again.
    stopped: AtomicBool,
    task: Mutex<Option<JoinHandle<()>>>,
}

/// The remote links (26.17), which the local service's `remote` settings start and end.
pub struct Remotes {
    ssh: OsString,
    /// The folder holding the Linux builds (`hive-linux-<cpu>`, the app's resources).
    builds: PathBuf,
    app_id: String,
    /// The terminal ids every link shares ([`Link::open`]).
    ids: Arc<AtomicU32>,
    /// `remote.keep_minutes`, in seconds, for the next `hello`.
    keep_secs: AtomicU64,
    hosts: Mutex<Vec<Arc<Remote>>>,
    sleep: Box<Sleep>,
    /// [`UPLOAD_WAIT`]; shorter in tests.
    upload_wait: Duration,
    /// The clock a try waits for its `welcome` on, [`WELCOME_WAIT`] long: Tokio's, one the test
    /// drives in tests.
    welcome_clock: Box<Sleep>,
}

impl Remotes {
    pub fn new(ssh: OsString, builds: PathBuf, ids: Arc<AtomicU32>) -> Self {
        Self {
            ssh,
            builds,
            app_id: app_id(),
            ids,
            keep_secs: AtomicU64::new(u64::from(RemoteSettings::default().keep_minutes) * 60),
            hosts: Mutex::default(),
            sleep: Box::new(|wait| Box::pin(tokio::time::sleep(wait))),
            upload_wait: UPLOAD_WAIT,
            welcome_clock: Box::new(|wait| Box::pin(tokio::time::sleep(wait))),
        }
    }

    fn hosts(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Remote>>> {
        self.hosts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn find(&self, host: &str) -> Option<Arc<Remote>> {
        self.hosts()
            .iter()
            .find(|remote| remote.name == host)
            .cloned()
    }

    /// Links to the hosts of `settings`, in order: a new host's link starts (with the UI `ui`),
    /// a host no longer there ends its link. Must run inside the Tokio runtime.
    pub fn sync(self: &Arc<Self>, settings: RemoteSettings, ui: Option<&Channel<Value>>) {
        let keep = u64::from(settings.keep_minutes) * 60;
        self.keep_secs.store(keep, SeqCst);
        let mut hosts = self.hosts();
        // The user's own Hives, then the ones joined (29.12). The service checks each alias and
        // owner; one that is not valid is never linked to.
        let own = settings.hosts.into_iter().filter_map(|name| {
            let alias = Alias::new(name.clone()).ok()?;
            Some((name, alias, None))
        });
        let joined = settings.joined.into_iter().filter_map(|joined| {
            let alias = Alias::new(joined.alias.clone()).ok()?;
            let owner = Owner::new(joined.owner.clone()).ok()?;
            Some((joined.name(), alias, Some(owner)))
        });
        let wanted: Vec<_> = own.chain(joined).collect();
        let (kept, gone) = std::mem::take(&mut *hosts)
            .into_iter()
            .partition::<Vec<_>, _>(|remote| wanted.iter().any(|(name, ..)| *name == remote.name));
        for remote in gone {
            remote.end();
        }
        for (name, alias, owner) in wanted {
            let known = kept.iter().find(|remote| remote.name == name);
            let remote = known
                .cloned()
                .unwrap_or_else(|| self.start(name, alias, owner, ui));
            hosts.push(remote);
        }
    }

    /// A new link to `name` (`alias`, or `owner`'s Hive there), connecting.
    fn start(
        self: &Arc<Self>,
        name: String,
        alias: Alias,
        owner: Option<Owner>,
        ui: Option<&Channel<Value>>,
    ) -> Arc<Remote> {
        let link = Link {
            ui: ui.cloned(),
            ids: Arc::clone(&self.ids),
            host: Some(name.clone()),
            owner: owner.as_ref().map(|owner| owner.0.clone()),
            ..Link::default()
        };
        let remote = Arc::new(Remote {
            name,
            alias,
            owner,
            link: Arc::new(Mutex::new(link)),
            retry: Notify::new(),
            replace: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            task: Mutex::default(),
        });
        let task = tokio::spawn(supervise(Arc::clone(self), Arc::clone(&remote)));
        *remote
            .task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(task);
        remote
    }

    /// The link to `host`.
    pub(crate) fn link(&self, host: &str) -> Option<Arc<Mutex<Link>>> {
        self.find(host).map(|remote| Arc::clone(&remote.link))
    }

    /// The link holding the terminal the UI knows as `ui`, and its frame channel there.
    pub(crate) fn terminal(&self, ui: u32) -> Option<(Arc<Mutex<Link>>, u32)> {
        self.hosts().iter().find_map(|remote| {
            let channel = lock(&remote.link).channel(ui)?;
            Some((Arc::clone(&remote.link), channel))
        })
    }

    /// A UI (re)connected: every link sends it there, after its state and its kept terminals
    /// (`Link::replay_terminals`); its old terminals close unless the UI reloaded after a crash.
    pub fn connect(&self, ui: &Option<Channel<Value>>, crashed: bool) {
        for remote in self.hosts().iter() {
            let mut link = lock(&remote.link);
            link.ui = ui.clone();
            if !crashed {
                for (channel, term) in std::mem::take(&mut link.terminals) {
                    let _ = link.send(channel, &term.ending());
                }
            }
            if let Some(status) = link.status.clone() {
                link.to_ui(status);
            }
            link.forget_resources();
            link.replay_terminals();
            // The UI applies a remote's data to its host (26.18): a linked service's is asked
            // for again, as the local one's is.
            if link.welcome.is_some() {
                let _ = link.send(0, &hive_protocol::Control::ListProjects);
                let _ = link.send(0, &hive_protocol::Control::Resync);
            }
        }
    }

    /// Tries `host` again now, whatever stopped it.
    pub fn reconnect(&self, host: &str) -> Result<(), String> {
        let remote = self
            .find(host)
            .ok_or_else(|| format!("no link to the host {host}"))?;
        remote.retry.notify_waiters();
        Ok(())
    }

    /// Restarts `host`'s service of another version (Q8): the next try ends it first. Only the
    /// user's own: a joined Hive is its owner's to update (29.12, Q5).
    pub fn restart(&self, host: &str) -> Result<(), String> {
        let remote = self
            .find(host)
            .ok_or_else(|| format!("no link to the host {host}"))?;
        if let Some(owner) = &remote.owner {
            return Err(format!("Only {} can restart their Hive", owner.0));
        }
        remote.replace.store(true, SeqCst);
        self.reconnect(host)
    }

    /// How many agents of every remote link would make quitting ask (26.18): a dropped link
    /// has none.
    pub fn at_risk(&self) -> usize {
        let hosts = self.hosts();
        hosts.iter().map(|remote| remote.link().at_risk.len()).sum()
    }

    /// The computer woke (Q7): each link waiting to reconnect tries at once.
    pub fn wake(&self) {
        for remote in self.hosts().iter() {
            if !remote.stopped.load(SeqCst) {
                remote.retry.notify_waiters();
            }
        }
    }

    /// The app exits: every link ends, so no `ssh` outlives it. Its service keeps the terminals
    /// for the keep time, as for a dropped link.
    pub fn end(&self) {
        for remote in std::mem::take(&mut *self.hosts()) {
            remote.end();
        }
    }

    /// One try at `remote`'s link with `script`: why it failed or, once welcomed, why it ended,
    /// and whether it was welcomed; `None` when a reconnect asked for (`retry`) cut it short
    /// before its `welcome`. A remote with no `welcome` within [`WELCOME_WAIT`] fails (Q2).
    /// Its terminals stay for a reconnect.
    async fn connect_once(
        &self,
        remote: &Remote,
        script: Script,
        retry: Pin<&mut Notified<'_>>,
    ) -> Option<(Failure, bool)> {
        let args = ssh_args(&remote.alias, script);
        let (stdout, stdin, exit) = match start(&self.ssh, &args) {
            Ok(started) => started,
            Err(error) => return Some((Failure::Ssh(error.to_string()), false)),
        };
        let hello = Control::Hello {
            protocol: PROTOCOL_VERSION,
            version: VERSION.to_owned(),
            role: Role::App,
            keep_secs: Some(self.keep_secs.load(SeqCst)),
            app_id: Some(self.app_id.clone()),
        };
        let ended = speak(&remote.link, stdout, stdin, &hello);
        tokio::pin!(ended);
        // Until its `welcome`, the try ends when it takes too long or a reconnect is asked for;
        // once welcomed, only when the link ends.
        let early = tokio::select! {
            ended = &mut ended => Ok(ended),
            () = (self.welcome_clock)(WELCOME_WAIT) => Err(true),
            () = retry => Err(false),
        };
        let ended = match early {
            Ok(ended) => ended,
            Err(_) if lock(&remote.link).welcome.is_some() => ended.await,
            Err(hung) => {
                dropped(&mut lock(&remote.link));
                let alias = &remote.alias.0;
                let failure = Failure::Network(format!("no answer from hive on {alias}"));
                return hung.then_some((failure, false));
            }
        };
        let failure = match ended {
            End::Refused => {
                let refused = lock(&remote.link).refused.take().unwrap_or_default();
                let version = refused["version"].as_str().unwrap_or_default();
                let version = shown_text(version, UNAME_LIMIT);
                Failure::Version(version, refused["terminals"].as_u64())
            }
            End::Closed => classify(&exit.await),
            End::Broken(error) => Failure::Network(error),
            End::Limit(why) => Failure::Limit(why),
            End::Denied(why) => Failure::Denied(why),
            End::Busy(why) => Failure::Busy(why),
            End::Dropped(why) => Failure::Dropped(why),
        };
        let mut link = lock(&remote.link);
        let welcomed = link.welcome.is_some();
        dropped(&mut link);
        Some((failure, welcomed))
    }

    /// Installs this app's build for `arch` on `host` ([`Script::Upload`]).
    async fn upload(&self, host: &Alias, arch: Arch) -> Result<(), Failure> {
        let file = self.builds.join(arch.build());
        let bytes = tokio::fs::read(&file).await.map_err(|error| {
            Failure::Install(format!("this app has no {}: {error}", arch.build()))
        })?;
        let args = ssh_args(host, Script::Upload);
        let mut command = tokio::process::Command::new(&self.ssh);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let started = command.spawn().and_then(|mut child| {
            let stdin = pipe(child.stdin.take())?;
            let stderr = pipe(child.stderr.take())?;
            Ok((child, stdin, stderr))
        });
        let (mut child, mut stdin, stderr) =
            started.map_err(|error| Failure::Ssh(error.to_string()))?;
        let header = upload_header(&bytes);
        let run = async {
            let mut text = Vec::new();
            let write = async move {
                // A failed write shows in the remote's checks. The header, then the build as
                // read, never copied behind it (R32.3.7).
                let _ = stdin.write_all(header.as_bytes()).await;
                let _ = stdin.write_all(&bytes).await;
            };
            let mut stderr = stderr.take(STDERR_LIMIT);
            let read = stderr.read_to_end(&mut text);
            let _ = tokio::join!(write, read);
            (child.wait().await, text)
        };
        let Ok((status, text)) = tokio::time::timeout(self.upload_wait, run).await else {
            return Err(Failure::Install("the upload took too long".to_owned()));
        };
        if status.is_ok_and(|status| status.success()) {
            return Ok(());
        }
        match classify(&String::from_utf8_lossy(&text)) {
            Failure::Network(why) => Err(Failure::Install(why)),
            failure => Err(failure),
        }
    }
}

impl Remote {
    fn link(&self) -> std::sync::MutexGuard<'_, Link> {
        lock(&self.link)
    }

    /// Ends the link: its `ssh` is killed, and the UI is told its terminals ended and the link
    /// is gone.
    fn end(&self) {
        let task = self
            .task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        task.iter().for_each(JoinHandle::abort);
        let mut link = self.link();
        dropped(&mut link);
        link.end_terminals();
        status(&mut link, json!({"state": "removed"}));
    }
}

/// Tells the UI the state of `link`'s host, `fields` with `type` and `host` added, and keeps it
/// for a reloaded UI.
fn status(link: &mut Link, mut fields: Value) {
    fields["type"] = "host_link".into();
    // A joined Hive's (29.12): the UI offers no restart for it.
    if let Some(owner) = &link.owner {
        fields["owner"] = owner.as_str().into();
    }
    let message = link.tagged(fields);
    link.status = Some(message.clone());
    link.to_ui(message);
}

/// The remote's service welcomed the link: it is connected. Its terminals kept across the drop
/// reattach after the service's `terminals_kept` (26.16, `Link::kept`). The UI also gets
/// whether that service is shared and, on a joined Hive, who it takes this user for (29.13c:
/// `you`, read as its type, only on a joined link and with a valid login name; its display name
/// without control or invisible characters, clipped again: spike §8, app side, point 2).
pub(crate) fn welcomed(link: &mut Link) {
    let mut state = json!({"state": "connected"});
    let welcome = link.welcome.clone().map(serde_json::from_value::<Control>);
    if let Some(Ok(Control::Welcome { you, shared, .. })) = welcome {
        state["shared"] = shared.into();
        let joined = link.owner.is_some();
        if let Some(you) = you.filter(|you| joined && check_login(&you.name).is_ok()) {
            let display = shown_name(&you.display);
            state["you"] = json!({"name": you.name, "display": display, "role": you.role});
        }
    }
    status(link, state);
}

/// A display name a shared service sent, as the UI shows it: without control or invisible
/// characters, clipped again at [`DISPLAY_LIMIT`] (spike §8, app side, point 2).
pub(crate) fn shown_name(display: &str) -> String {
    let shown = display.chars().filter(|&c| !invisible(c));
    shown.take(DISPLAY_LIMIT).collect()
}

/// Control characters, and the format characters that would make shown text invisible or
/// reorder it (zero-width, bidi embeddings, overrides and isolates, separators, BOM, soft hyphen,
/// variation selectors, tags): as `hive::adapter::invisible`, which this crate does not use.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// Drives `remote`'s link until it is ended: connects, installs this app's `hive` when the host
/// needs it, and after a drop or a failure that may pass, waits on the ladder ([`backoff`]) or a
/// reconnect asked for; a failure that will not pass waits for Reconnect only.
async fn supervise(remotes: Arc<Remotes>, remote: Arc<Remote>) {
    let mut attempt = 0;
    let mut installed = false;
    loop {
        let script = match (&remote.owner, remote.replace.swap(false, SeqCst)) {
            (Some(owner), _) => Script::Join(owner.clone()),
            (None, true) => Script::Replace,
            (None, false) => Script::Run,
        };
        // Waiting before the UI learns it connects, so a reconnect it asks for is never missed.
        let retry = remote.retry.notified();
        tokio::pin!(retry);
        retry.as_mut().enable();
        status(&mut remote.link(), json!({"state": "connecting"}));
        let tried = remotes.connect_once(&remote, script, retry.as_mut()).await;
        // A reconnect asked for cut the try short (Q2): tried again at once. Only once that
        // reconnect is in (`retry` is then done, so this does not wait): no try follows another
        // without one.
        let Some((mut failure, welcomed)) = tried else {
            retry.await;
            continue;
        };
        if welcomed {
            (attempt, installed) = (0, false);
        }
        if let Failure::Needs(arch) = failure {
            if !installed {
                installed = true;
                let cpu = arch.cpu();
                status(
                    &mut remote.link(),
                    json!({"state": "installing", "cpu": cpu}),
                );
                match remotes.upload(&remote.alias, arch).await {
                    Ok(()) => continue,
                    Err(error) => failure = error,
                }
            }
        }
        let kept = !remote.link().terminals.is_empty();
        let wait = if failure.retries() {
            backoff(attempt, kept)
        } else {
            None
        };
        let reason = match &remote.owner {
            Some(owner) => failure.joined_message(&owner.0, &remote.alias.0),
            None => failure.message(&remote.name),
        };
        // Waiting before the UI learns it, so a reconnect it asks for is never missed.
        let retry = remote.retry.notified();
        tokio::pin!(retry);
        retry.as_mut().enable();
        match wait {
            Some(wait) => {
                let secs = wait.as_secs();
                // Its `kind` too (29.13c): a shared service's drop past one of its caps
                // (`limit`) is shown as one, not as the network.
                let kind = failure.kind();
                let state = json!({"state": "reconnecting", "reason": reason, "retry_secs": secs, "kind": kind});
                status(&mut remote.link(), state);
                attempt += 1;
                tokio::select! {
                    () = (remotes.sleep)(wait) => {}
                    () = retry => {}
                }
            }
            None => {
                let mut state =
                    json!({"state": "disconnected", "reason": reason, "kind": failure.kind()});
                if let Failure::Version(version, terminals) = &failure {
                    state["version"] = version.as_str().into();
                    state["app_version"] = VERSION.into();
                    state["terminals"] = (*terminals).into();
                }
                remote.stopped.store(!failure.retries(), SeqCst);
                {
                    let mut link = remote.link();
                    link.end_terminals();
                    status(&mut link, state);
                }
                retry.await;
                (attempt, installed) = (0, false);
            }
        }
    }
}

// The fake `ssh` and the scripts need a Unix (macOS or Linux; Windows is frozen, D17.0).
#[cfg(test)]
#[cfg(unix)]
mod tests;

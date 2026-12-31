//! The list Hive uses, and when it is read (39.12f, `docs/spike/plugins-languages.md` §5).
//!
//! The one in use is the newest of the last good copy, `~/.hive/plugin-list.json` (the file as it
//! was signed, checked again each time it is opened), and the one that came with this Hive. A list
//! read from the network takes its place only when it is signed by Hive and no older.
//!
//! The service does no network: a one-shot child, `hive-plugins list`, reads the one address
//! there is and prints what it got; everything about it is checked here. It is read when the
//! Plugins window opens (at most every [`HOUR`]), on "Try again", once a [`DAY`] when the app asks,
//! and, whatever was read before, by every install ([`Lists::anew`]).
//!
//! A remote service reads none: what is withdrawn is told to it ([`Lists::told`], §8).

use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hive_protocol::plugin::list::{
    ListRead, WITHDRAWALS, WITHDRAWN_VERSION, WITHDRAWN_VERSIONS, Withdrawal,
};
use hive_protocol::servers::{ServerFailure, ServerFailureKind as Kind};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::mpsc;

use super::{Check, Entry, LIMIT, List, Refused, Versions, keys};
use crate::servers::{Pin, failure};
use crate::wrapper::write_atomic;

/// How often the Plugins window may read it, and the app's own check, in seconds.
pub const HOUR: u64 = 3600;
pub const DAY: u64 = 86_400;
/// The longest a read may take: the child's own 15 s, and its start.
const TIME: Duration = Duration::from_secs(20);
/// The most bytes read of why it failed.
const WHY: u64 = 4096;
/// The most characters of that shown.
const MESSAGE: usize = 400;

/// `~/.hive/plugin-list.json`, beside the settings file `settings`.
pub fn file(settings: &Path) -> PathBuf {
    settings.with_file_name("plugin-list.json")
}

/// Now, in seconds since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// What changed of the list, for who tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changed {
    /// Only how reading it goes.
    Reading,
    /// The list itself, or what is withdrawn.
    List,
}

/// The list Hive uses. Cheap to clone.
#[derive(Clone)]
pub struct Lists {
    inner: Arc<Inner>,
}

struct Inner {
    file: PathBuf,
    /// `hive-plugins`, run as `<program> <args…> list`.
    program: PathBuf,
    args: Vec<String>,
    time: Duration,
    /// Hive's own keys, but in a test.
    check: Check,
    /// The servers of the plugins that come with Hive, as this Hive has them.
    own: Vec<Pin>,
    kept: Mutex<Kept>,
    /// Held while the list is read: the last read, for those who asked before it began.
    round: tokio::sync::Mutex<Round>,
    /// How many reads have begun.
    begun: AtomicU64,
    changed: mpsc::UnboundedSender<Changed>,
}

struct Kept {
    list: Arc<List>,
    /// The file it is of; `None` for the one that came with Hive.
    signed: Option<Vec<u8>>,
    /// When a read last ended well, and when one was last tried, in seconds since 1970.
    read: Option<u64>,
    tried: Option<u64>,
    problem: Option<ServerFailure>,
    reading: bool,
    /// What a remote service was told is withdrawn, and the serial of the list that says so.
    told: Vec<Withdrawal>,
    told_serial: u64,
    /// Hive is being uninstalled: nothing is written any more.
    closed: bool,
}

#[derive(Default)]
struct Round {
    begun: u64,
    ended: Option<Result<(), ServerFailure>>,
}

/// How reading the list goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub reading: bool,
    pub problem: Option<ServerFailure>,
}

impl Lists {
    /// The list of `file`, or the one that came with Hive; read again by the child `program`.
    pub fn new(file: PathBuf, program: PathBuf) -> (Self, mpsc::UnboundedReceiver<Changed>) {
        let own = crate::servers::pins();
        Self::with(
            (file, program, Vec::new()),
            (List::carried(), own),
            keys::signed,
        )
    }

    fn with(
        (file, program, args): (PathBuf, PathBuf, Vec<String>),
        (carried, own): (List, Vec<Pin>),
        check: Check,
    ) -> (Self, mpsc::UnboundedReceiver<Changed>) {
        let copy = crate::plugins::read(&file, LIMIT as u64).ok();
        let kept = copy.and_then(|copy| Some((List::read(&copy, check).ok()?, copy)));
        let read = std::fs::metadata(&file).and_then(|meta| meta.modified());
        let read = read.ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        let read = read.map(|at| at.as_secs());
        // A newer Hive may have come with a newer one.
        let (list, signed, read) = match kept.filter(|(list, _)| list.serial >= carried.serial) {
            Some((list, copy)) => (list, Some(copy), read),
            None => (carried, None, None),
        };
        let (changed, told) = mpsc::unbounded_channel();
        let kept = Kept {
            list: Arc::new(list),
            signed,
            read,
            tried: read,
            problem: None,
            reading: false,
            told: Vec::new(),
            told_serial: 0,
            closed: false,
        };
        let inner = Inner {
            file,
            program,
            args,
            time: TIME,
            check,
            own,
            kept: Mutex::new(kept),
            round: tokio::sync::Mutex::default(),
            begun: AtomicU64::new(0),
            changed,
        };
        let inner = Arc::new(inner);
        (Self { inner }, told)
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        let kept = self.inner.kept.lock();
        kept.unwrap_or_else(PoisonError::into_inner)
    }

    /// The list in use.
    pub fn list(&self) -> Arc<List> {
        self.kept().list.clone()
    }

    pub fn reading(&self) -> Reading {
        let kept = self.kept();
        Reading {
            reading: kept.reading,
            problem: kept.problem.clone(),
        }
    }

    /// The server Hive downloads for `plugin`, and whether the signed list says so: the list's when
    /// it is meant for this Hive, else, for a plugin that comes with Hive, Hive's own.
    pub fn pin(&self, plugin: &str) -> Option<(Pin, bool)> {
        let kept = self.kept();
        let listed = kept.list.find(plugin).filter(|entry| !entry.carried);
        let listed = listed.and_then(|entry| entry.pin.clone());
        let listed = listed.map(|pin| (pin, kept.signed.is_some()));
        listed.or_else(|| Some((self.own(plugin)?.clone(), false)))
    }

    /// Hive's own server for `plugin`.
    pub fn own(&self, plugin: &str) -> Option<&Pin> {
        self.inner.own.iter().find(|pin| pin.plugin == plugin)
    }

    /// The name `plugin` is shown by: the list's, or its own manifest's.
    pub fn name(&self, plugin: &str) -> String {
        let listed = |entry: &Entry| Some(entry.manifest.as_ref().ok()?.name.clone());
        let listed = self.kept().list.find(plugin).and_then(listed);
        let own = || crate::plugins::shipped::manifests().find(|own| own.id == plugin);
        let name = listed.or_else(|| Some(own()?.name));
        name.unwrap_or_else(|| crate::plugins::clip(plugin))
    }

    /// The plugins Hive has a server of its own for.
    pub fn owned(&self) -> impl Iterator<Item = &str> {
        self.inner.own.iter().map(|pin| pin.plugin.as_str())
    }

    /// Why version `version` of `plugin`'s server was withdrawn.
    pub fn withdrawn_server(&self, plugin: &str, version: &str) -> Option<String> {
        let kept = self.kept();
        if let Some(withdrawn) = kept.list.withdrawn_server(plugin, version) {
            return Some(withdrawn.says());
        }
        let covers = |told: &&Withdrawal| {
            let these = told.versions.as_ref();
            told.id == plugin && these.is_none_or(|these| these.iter().any(|v| v == version))
        };
        kept.told.iter().find(covers).map(|told| told.why.clone())
    }

    /// The list's serial and everything withdrawn, as a remote host is told it.
    pub fn withdrawals(&self) -> (u64, Vec<Withdrawal>) {
        let list = self.list();
        let withdrawn = |entry: &Entry| {
            let withdrawn = entry.withdrawn.as_ref()?;
            Some(Withdrawal {
                id: entry.id.clone(),
                versions: match &withdrawn.versions {
                    Versions::All => None,
                    Versions::These(versions) => Some(versions.clone()),
                },
                why: withdrawn.says(),
            })
        };
        let withdrawals = list.entries().iter().filter_map(withdrawn).collect();
        (list.serial, withdrawals)
    }

    /// Takes what the app says the list `serial` withdrew, on a remote service: the whole of it, as
    /// untrusted as any message, so only what an entry of a list could say is kept. One lower than
    /// what is held here is left aside: two apps may have read the list at different times.
    pub fn told(&self, serial: u64, withdrawals: Vec<Withdrawal>) {
        let right = |told: &Withdrawal| crate::plugins::is_id(&told.id);
        let version = |version: &String| (1..=WITHDRAWN_VERSION).contains(&version.len());
        let versions = |versions: Vec<String>| -> Vec<String> {
            let named = versions.into_iter().take(WITHDRAWN_VERSIONS);
            named.filter(version).collect()
        };
        let clean = |told: Withdrawal| Withdrawal {
            id: told.id,
            versions: told.versions.map(versions),
            why: crate::adapter::clip(&told.why, MESSAGE),
        };
        let told = withdrawals.into_iter().filter(right).take(WITHDRAWALS);
        let told: Vec<_> = told.map(clean).collect();
        let changed = {
            let mut kept = self.kept();
            if serial < kept.told_serial.max(kept.list.serial) {
                return;
            }
            let changed = kept.told != told;
            kept.told = told;
            kept.told_serial = serial;
            changed
        };
        if changed {
            self.tell(Changed::List);
        }
    }

    /// Whether the list is to be read from the network for `why`, at `now` (seconds since 1970).
    /// A clock set back does not stop it.
    pub fn due(&self, why: ListRead, now: u64) -> bool {
        let kept = self.kept();
        let past = |at: Option<u64>, every: u64| {
            at.is_none_or(|at| now < at || now.saturating_sub(at) >= every)
        };
        match why {
            ListRead::Again => true,
            ListRead::Opened => past(kept.tried, HOUR),
            // A read that failed is tried again, but not at each of the app's checks.
            ListRead::Daily => past(kept.read, DAY) && past(kept.tried, HOUR),
        }
    }

    /// Reads the list from the network, now: `Ok` only when it was read after this was called, and is
    /// signed, right, and no older than the one in use. Who asks while it is being read waits for
    /// the next one, which serves all of them.
    pub async fn anew(&self) -> Result<(), ServerFailure> {
        let asked = self.inner.begun.load(Ordering::SeqCst);
        let mut round = self.inner.round.lock().await;
        if let Some(ended) = round.ended.as_ref().filter(|_| round.begun > asked) {
            return ended.clone();
        }
        round.begun = self.inner.begun.fetch_add(1, Ordering::SeqCst) + 1;
        round.ended = None;
        self.kept().reading = true;
        self.tell(Changed::Reading);
        // Also when this is dropped half way.
        let _done = Done(self);
        let got = self.fetched().await;
        let taken = got.and_then(|file| tokio::task::block_in_place(|| self.take(file)));
        let ended = taken.map(|new| {
            if new {
                self.tell(Changed::List);
            }
        });
        let mut kept = self.kept();
        kept.tried = Some(now());
        kept.problem = ended.clone().err();
        if ended.is_ok() {
            kept.read = kept.tried;
        }
        drop(kept);
        round.ended = Some(ended.clone());
        ended
    }

    /// Nothing is written any more: Hive is being uninstalled.
    pub fn leave(&self) {
        self.kept().closed = true;
    }

    fn tell(&self, changed: Changed) {
        // Nobody listens once the service ends.
        let _ = self.inner.changed.send(changed);
    }

    /// Takes `file` as the list, and keeps it on disk; whether it is another one.
    fn take(&self, file: Vec<u8>) -> Result<bool, ServerFailure> {
        let refused = |why: Refused| failure(Kind::Mismatch, format!("{why}."));
        let new = List::read(&file, self.inner.check).map_err(refused)?;
        let mut kept = self.kept();
        let (has, got) = (kept.list.serial, new.serial);
        if got < has {
            return Err(refused(Refused::Older { has, got }));
        }
        // Signed again, it may be the same list under another signature.
        let body = |file: &[u8]| -> Option<Vec<u8>> {
            let end = file.iter().position(|b| *b == b'\n')?;
            Some(file[end..].to_vec())
        };
        let same = kept
            .signed
            .as_deref()
            .is_some_and(|old| body(old) == body(&file));
        if got == has && kept.signed.is_some() && !same {
            return Err(refused(Refused::Changed(got)));
        }
        if !kept.closed {
            // Written again when it is the same: when it was last read is its file's time.
            let made = write_atomic(&self.inner.file, &file, 0o600);
            made.unwrap_or_else(|e| eprintln!("hive: warning: plugin-list.json: {e}"));
        }
        kept.list = Arc::new(new);
        kept.signed = Some(file);
        Ok(!same)
    }

    /// The bytes the child read, not checked yet.
    async fn fetched(&self) -> Result<Vec<u8>, ServerFailure> {
        let inner = &self.inner;
        let mut command = Command::new(&inner.program);
        command
            .args(&inner.args)
            .arg("list")
            .env_clear()
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        let program = inner.program.display();
        let mut child = (command.spawn())
            .map_err(|e| failure(Kind::Other, format!("Hive cannot read it: {program}: {e}")))?;
        let (out, err) = (child.stdout.take(), child.stderr.take());
        // One byte more is already too many.
        let both = async { tokio::join!(all(out, LIMIT as u64 + 1), all(err, WHY)) };
        let read = tokio::time::timeout(inner.time, async {
            let read = both.await;
            (read, child.wait().await)
        });
        // Ended, unless it took too long; one that says too much is ended by its closed output.
        let read = read.await;
        let _ = child.kill().await;
        let ((out, err), status) =
            read.map_err(|_| failure(Kind::Network, "It took more than 15 seconds to read it."))?;
        if status.is_ok_and(|status| status.success()) || out.len() > LIMIT {
            return Ok(out);
        }
        let said = serde_json::from_slice::<ServerFailure>(&err);
        let lost = |_| failure(Kind::Other, "Reading it ended before it was done.");
        let why = said.unwrap_or_else(lost);
        let message = crate::adapter::clip(&why.message, MESSAGE);
        Err(failure(why.kind, message))
    }
}

/// The end of a read, however it ends.
struct Done<'a>(&'a Lists);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.kept().reading = false;
        self.0.tell(Changed::Reading);
    }
}

/// The first `most` bytes of `from`.
async fn all(from: Option<impl AsyncRead + Unpin>, most: u64) -> Vec<u8> {
    let mut read = Vec::new();
    if let Some(from) = from {
        let done: io::Result<usize> = from.take(most).read_to_end(&mut read).await;
        // What was read until then says enough.
        drop(done);
    }
    read
}

#[cfg(test)]
mod tests;

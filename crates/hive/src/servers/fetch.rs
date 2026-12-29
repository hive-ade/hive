//! The installs on their way (38.21a, spike §6.1): each is a one-shot child, `hive-plugins
//! fetch`, which downloads, checks and unpacks into a hidden folder of the [`Store`] and says how
//! far it is, one [`Said`] a line. The service then checks the program's publisher and puts the
//! folder in place.
//!
//! One install for each plugin: a second click joins the first. At most [`AT_ONCE`] download at
//! a time, the others wait. A cancelled one ends its child, then deletes what arrived. Each
//! change is told as the whole [`StoredServer`] of its plugin.
//!
//! Nothing here starts by itself: only [`Servers::install`] does, called for a user's click.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::servers::{
    ServerDownload, ServerFailure, ServerFailureKind as Kind, ServerVersion, StoredServer,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Semaphore, mpsc, watch};

use super::publisher::{Codesign, Publisher, Unsigned};
use super::store::{Installed, Lease, Missing, Store};
use super::{Download, FILES, Pin, Platform, Said, archive, failure};

/// The most downloads at a time.
pub const AT_ONCE: usize = 2;
/// The longest a child may take: its own ten minutes to download, then to unpack.
const TIME: Duration = Duration::from_secs(12 * 60);
/// The most bytes a child may say.
const OUTPUT: u64 = 1 << 20;
/// The longest an uninstall waits for the installs to end.
const LEAVE: Duration = Duration::from_secs(5);
/// The most characters of a failure shown.
const MESSAGE: usize = 400;

/// How the installs are made.
pub struct Config {
    /// `hive-plugins`, run as `<program> <args…> fetch <folder> <download…>`.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// This computer's platform, when Hive knows it.
    pub platform: Option<Platform>,
    pub publisher: Arc<dyn Publisher>,
    /// The longest a child may take.
    pub time: Duration,
    /// The longest an uninstall waits for the installs to end.
    pub leave: Duration,
}

impl Config {
    /// `program` on this computer, with the spike's limits.
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            args: Vec::new(),
            platform: Platform::here(),
            publisher: Arc::new(Codesign::default()),
            time: TIME,
            leave: LEAVE,
        }
    }
}

/// The servers Hive can download, and what is installed of them. Cheap to clone.
#[derive(Clone)]
pub struct Servers {
    inner: Arc<Inner>,
}

struct Inner {
    store: Store,
    pins: Vec<Pin>,
    config: Config,
    turns: Semaphore,
    jobs: Mutex<Jobs>,
    changed: mpsc::UnboundedSender<StoredServer>,
}

#[derive(Default)]
struct Jobs {
    running: BTreeMap<String, Job>,
    /// The plugins whose server is being removed.
    removing: BTreeSet<String>,
    /// Why each plugin's last install failed.
    failed: BTreeMap<String, ServerFailure>,
}

/// An install on its way.
struct Job {
    received: u64,
    size: u64,
    /// Set to cancel it; closed once it has ended.
    cancel: watch::Sender<bool>,
}

/// A removal on its way: its plugin's installs are refused until this is dropped, however it
/// ends.
struct Removing {
    servers: Servers,
    plugin: String,
}

impl Drop for Removing {
    fn drop(&mut self) {
        self.servers.jobs().removing.remove(&self.plugin);
    }
}

/// How an install ended without a server.
enum Ended {
    Cancelled,
    Failed(ServerFailure),
}

impl From<ServerFailure> for Ended {
    fn from(failure: ServerFailure) -> Self {
        Self::Failed(failure)
    }
}

impl Servers {
    /// The servers of `pins` (Hive's own [`super::pins`]; the signed list's with 39.12), kept in
    /// `store`; each change is told on the receiver.
    pub fn new(
        store: Store,
        pins: Vec<Pin>,
        config: Config,
    ) -> (Self, mpsc::UnboundedReceiver<StoredServer>) {
        let (changed, told) = mpsc::unbounded_channel();
        let inner = Inner {
            store,
            pins,
            config,
            turns: Semaphore::new(AT_ONCE),
            jobs: Mutex::default(),
            changed,
        };
        let servers = Self {
            inner: Arc::new(inner),
        };
        (servers, told)
    }

    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.inner
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn pin(&self, plugin: &str) -> Option<&Pin> {
        self.inner.pins.iter().find(|pin| pin.plugin == plugin)
    }

    /// `pin`'s build for this computer; none where Hive has no `hive-plugins` to download it
    /// with (a service on Linux or in WSL).
    fn build<'a>(&self, pin: &'a Pin) -> Option<(Platform, &'a Download)> {
        let platform = self.inner.config.platform?;
        let found = pin.get.get(&platform)?;
        (self.inner.config.program.is_file()).then_some((platform, found))
    }

    /// Deletes what a service that ended left ([`Store::sweep`]). Blocks on the disk.
    pub fn sweep(&self) {
        self.inner.store.sweep();
    }

    /// Every server, by plugin: those Hive can download, and one installed whose plugin it no
    /// longer lists, which can only be removed. Blocks on the disk.
    pub fn all(&self) -> Vec<StoredServer> {
        let mut installed = self.inner.store.all();
        let pins = self.inner.pins.iter();
        let mut all: Vec<_> = pins
            .map(|pin| self.stored((&pin.plugin, &pin.name), installed.remove(&pin.plugin)))
            .collect();
        for (plugin, server) in installed {
            let name = server.name.clone();
            all.push(self.stored((&plugin, &name), Some(server)));
        }
        all.sort_by(|a, b| a.plugin.cmp(&b.plugin));
        all
    }

    /// `plugin`'s server, named `name`, as it is now.
    fn stored(&self, (plugin, name): (&str, &str), installed: Option<Installed>) -> StoredServer {
        let pin = self.pin(plugin);
        let build = pin.and_then(|pin| Some((pin, self.build(pin)?)));
        let named = build.map(|(_, (platform, download))| download.folder(platform));
        let left = self.inner.store.left(plugin);
        let jobs = self.jobs();
        let job = jobs.running.get(plugin);
        StoredServer {
            plugin: plugin.to_owned(),
            name: name.to_owned(),
            offered: build.map(|(pin, (_, download))| ServerVersion {
                version: pin.version.clone(),
                bytes: download.size,
            }),
            update: (installed.as_ref().zip(named)).is_some_and(|(is, named)| is.folder != named),
            installed: installed.map(|installed| ServerVersion {
                version: installed.version,
                bytes: installed.bytes,
            }),
            download: job.map(|job| ServerDownload {
                received: job.received,
                size: job.size,
            }),
            failed: jobs.failed.get(plugin).cloned(),
            left,
        }
    }

    /// Tells `plugin`'s server as it is now. Blocks on the disk.
    fn tell(&self, (plugin, name): (&str, &str)) {
        let installed = self.inner.store.installed(plugin);
        // Nobody listens once the service ends.
        let _ = (self.inner.changed).send(self.stored((plugin, name), installed));
    }

    /// `plugin`'s server, to start it: its files stay while the lease is held. Blocks on the
    /// disk.
    pub fn lease(&self, plugin: &str) -> Result<Lease, Missing> {
        self.inner.store.lease(plugin)
    }

    /// Installs or updates `plugin`'s server in the background, for a user's click; one on its
    /// way already is joined. Why not, when there is nothing to install.
    pub fn install(&self, plugin: &str) -> Result<(), String> {
        let Some(pin) = self.pin(plugin).cloned() else {
            let shown = crate::plugins::clip(plugin);
            return Err(format!("No plugin {shown:?} has a server to download"));
        };
        let Some((platform, download)) = self.build(&pin) else {
            return Err(format!("{} has no build for this computer", pin.name));
        };
        let download = download.clone();
        let cancelled = {
            let mut jobs = self.jobs();
            if jobs.removing.contains(plugin) {
                return Err(format!("{} is still being removed", pin.name));
            }
            if let Some(job) = jobs.running.get(plugin) {
                return match *job.cancel.borrow() {
                    true => Err(format!("{} is still being cancelled", pin.name)),
                    false => Ok(()),
                };
            }
            jobs.failed.remove(plugin);
            let (cancel, cancelled) = watch::channel(false);
            let job = Job {
                received: 0,
                size: download.size,
                cancel,
            };
            jobs.running.insert(plugin.to_owned(), job);
            cancelled
        };
        self.tell((&pin.plugin, &pin.name));
        let servers = self.clone();
        tokio::spawn(async move {
            let ended = servers.run((&pin, platform, &download), cancelled).await;
            // Its version and how it ended; never its address, nor what the child said.
            let how = match &ended {
                Ok(()) => "installed".to_owned(),
                Err(Ended::Cancelled) => "cancelled".to_owned(),
                Err(Ended::Failed(why)) => format!("failed ({:?})", why.kind),
            };
            eprintln!("hive: server {} {}: {how}", pin.plugin, pin.version);
            let job = {
                let mut jobs = servers.jobs();
                if let Err(Ended::Failed(why)) = ended {
                    jobs.failed.insert(pin.plugin.clone(), why);
                }
                jobs.running.remove(&pin.plugin)
            };
            tokio::task::block_in_place(|| servers.tell((&pin.plugin, &pin.name)));
            // Closed last: who waits for its end finds everything done, and told.
            drop(job);
        });
        Ok(())
    }

    /// Stops `plugin`'s install, if one is on its way: it is told once what arrived is deleted.
    /// One that was just put in place stays installed.
    pub fn cancel(&self, plugin: &str) {
        self.stop(plugin);
    }

    /// [`Servers::cancel`], with what is closed once the install has ended.
    fn stop(&self, plugin: &str) -> Option<watch::Receiver<bool>> {
        let jobs = self.jobs();
        let job = jobs.running.get(plugin)?;
        job.cancel.send_replace(true);
        Some(job.cancel.subscribe())
    }

    /// Removes `plugin`'s server, its install stopped first. A server still running from it
    /// keeps its files until it ends. It has begun when this returns, so what is asked next
    /// comes after it: an install is refused until it is done.
    pub fn remove(&self, plugin: &str) -> impl Future<Output = Result<(), String>> + Send + use<> {
        let plugin = plugin.to_owned();
        let begun = self.jobs().removing.insert(plugin.clone());
        let removing = begun.then(|| Removing {
            servers: self.clone(),
            plugin: plugin.clone(),
        });
        let stopped = removing.as_ref().and_then(|_| self.stop(&plugin));
        let servers = self.clone();
        async move {
            // One on its way already does it, and tells it.
            let Some(removing) = removing else {
                return Ok(());
            };
            let was = stopped.is_some();
            if let Some(mut ended) = stopped {
                // Until its sender is dropped.
                while ended.changed().await.is_ok() {}
            }
            tokio::task::block_in_place(|| servers.removed(removing, was))
        }
    }

    /// The end of the removal `removing`, its install (`was` there one) over.
    fn removed(&self, removing: Removing, was: bool) -> Result<(), String> {
        let plugin = removing.plugin.clone();
        let store = &self.inner.store;
        let pinned = self.pin(&plugin).map(|pin| pin.name.clone());
        let name = pinned.or_else(|| Some(store.installed(&plugin)?.name));
        let name = name.unwrap_or_else(|| crate::plugins::clip(&plugin));
        let removed = store.remove(&plugin);
        // Told once it can be installed again.
        drop(removing);
        let there = removed.map_err(|e| format!("{name} was not removed: {e}"))?;
        if !there && !was {
            return Err(format!("{name} is not installed"));
        }
        self.jobs().failed.remove(&plugin);
        self.tell((&plugin, &name));
        Ok(())
    }

    /// Stops every install, lets nothing be written any more, and waits (at most [`Config::leave`]) for
    /// the children that write to end: Hive is being uninstalled. Blocks.
    pub fn leave(&self) {
        self.inner.store.close();
        for job in self.jobs().running.values() {
            job.cancel.send_replace(true);
        }
        let deadline = Instant::now() + self.inner.config.leave;
        while !self.jobs().running.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// One install, from its turn to its place. Its hidden folder is gone when this ends.
    async fn run(
        &self,
        what: (&Pin, Platform, &Download),
        mut cancelled: watch::Receiver<bool>,
    ) -> Result<(), Ended> {
        let _turn = tokio::select! {
            turn = self.inner.turns.acquire() => turn,
            () = asked(&mut cancelled) => return Err(Ended::Cancelled),
        };
        let store = &self.inner.store;
        let staging = tokio::task::block_in_place(|| store.staging());
        let staging = staging.map_err(|e| archive::unwritten(what.2, &e))?;
        let done = self.fetched(what, &staging, &mut cancelled).await;
        let done = match done {
            Ok(bytes) => tokio::task::block_in_place(|| {
                self.put(what, &staging.join(FILES), bytes, &cancelled)
            }),
            Err(ended) => Err(ended),
        };
        // Its child has ended: nothing writes there any more. What cannot go now goes at the
        // next start.
        let _ = tokio::task::block_in_place(|| std::fs::remove_dir_all(&staging));
        done
    }

    /// Runs the child that downloads into `staging` and unpacks there: the bytes of its files.
    /// It has ended when this returns.
    async fn fetched(
        &self,
        (pin, _, download): (&Pin, Platform, &Download),
        staging: &Path,
        cancelled: &mut watch::Receiver<bool>,
    ) -> Result<u64, Ended> {
        let config = &self.inner.config;
        let mut child = spawn(config, staging, download).map_err(|e| {
            let program = config.program.display();
            let message = format!("{} cannot be installed: {program}: {e}", pin.name);
            failure(Kind::Other, message)
        })?;
        let said = tokio::select! {
            said = self.listen(&mut child, (pin, download)) => said.map_err(Ended::Failed),
            () = asked(cancelled) => Err(Ended::Cancelled),
            () = tokio::time::sleep(config.time) => {
                let message = "The download took too long.";
                Err(failure(Kind::Network, message).into())
            }
        };
        // Ended already, unless it was cancelled, took too long or said nonsense.
        let _ = child.kill().await;
        said
    }

    /// What the child says, until how it ended.
    async fn listen(
        &self,
        child: &mut Child,
        (pin, download): (&Pin, &Download),
    ) -> Result<u64, ServerFailure> {
        let lost = || failure(Kind::Other, "The download ended before it was done.");
        let output = child.stdout.take().ok_or_else(lost)?;
        let mut lines = BufReader::new(output.take(OUTPUT)).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            match serde_json::from_str(&line).map_err(|_| lost())? {
                Said::Received(bytes) => {
                    let received = bytes.min(download.size);
                    let mut jobs = self.jobs();
                    let job = jobs.running.entry(pin.plugin.clone());
                    job.and_modify(|job| job.received = received);
                    drop(jobs);
                    tokio::task::block_in_place(|| self.tell((&pin.plugin, &pin.name)));
                }
                Said::Unpacked(bytes) => return Ok(bytes),
                Said::Failed(why) => {
                    let message = crate::adapter::clip(&why.message, MESSAGE);
                    return Err(failure(why.kind, message));
                }
            }
        }
        Err(lost())
    }

    /// Checks who signed the program in `files`, on a Mac, then puts it in place, unless it was
    /// cancelled meanwhile. Blocks on both.
    fn put(
        &self,
        (pin, platform, download): (&Pin, Platform, &Download),
        files: &Path,
        bytes: u64,
        cancelled: &watch::Receiver<bool>,
    ) -> Result<(), Ended> {
        let team = download.team.as_deref().filter(|_| platform.mac());
        if let Some(team) = team {
            let program = files.join(&download.program);
            let signed = self.inner.config.publisher.check(&program, team);
            signed.map_err(|why| match why {
                Unsigned::Refused(why) => {
                    let why = crate::adapter::clip(&why, MESSAGE);
                    let message = format!("The program is not signed by its publisher: {why}");
                    failure(Kind::Publisher, message)
                }
                Unsigned::Unchecked(why) => {
                    let why = crate::adapter::clip(&why, MESSAGE);
                    let message = format!("Hive could not check who signed the program: {why}");
                    failure(Kind::Other, message)
                }
            })?;
        }
        if *cancelled.borrow() {
            return Err(Ended::Cancelled);
        }
        let what = (pin, platform, download);
        let placed = self.inner.store.place(what, files, bytes);
        placed.map_err(|e| archive::unwritten(download, &e).into())
    }
}

/// Returns once `cancelled` was asked. Its sender lives until the install ends.
async fn asked(cancelled: &mut watch::Receiver<bool>) {
    let _ = cancelled.wait_for(|asked| *asked).await;
}

/// `hive-plugins fetch` of `download` into `staging`: separate arguments, nothing of the
/// service's environment or folder, a process group of its own.
fn spawn(config: &Config, staging: &Path, download: &Download) -> std::io::Result<Child> {
    let mut command = Command::new(&config.program);
    command
        .args(&config.args)
        .arg("fetch")
        .arg(staging)
        .args(download.args())
        .env_clear()
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    command.spawn()
}

#[cfg(test)]
mod tests;

//! The servers on disk (38.21a, spike §6.2, §6.3): `~/.hive/servers/<plugin>/<platform>-<the
//! first 12 of the archive's SHA-256>/`, each folder what its archive holds, and
//! `installed.json`, which says which folder is each plugin's: the only one that is used.
//!
//! A download is made in a hidden folder beside them ([`Store::staging`]) and renamed into place
//! when it is whole ([`Store::place`]), so nothing half made ever has a server's name; the
//! record is written last, and undone with the rename when it cannot be. What a service that
//! ended left behind, and every folder the record does not name, go at the next start
//! ([`Store::sweep`]).
//!
//! A server that runs holds a [`Lease`] on its folder: an update installs the new version beside
//! it, and the old folder goes with the last lease on it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::{Download, Pin, Platform, archive};
use crate::json_store::JsonStore;
use crate::plugins::is_id;

/// The record of what is installed, in the store's folder.
const RECORD: &str = "installed.json";
/// The most bytes of it.
const RECORD_LIMIT: u64 = 256 << 10;
/// The hidden folders of the store: a download on its way, and one being deleted.
const STAGING: &str = ".get-";
const LEAVING: &str = ".old-";

/// `~/.hive/servers`, beside the settings file `settings`.
pub fn dir(settings: &Path) -> PathBuf {
    settings.with_file_name("servers")
}

/// What is installed for a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    /// Its folder's name, in the plugin's.
    pub folder: String,
    /// The program's path in that folder.
    pub program: String,
    /// The bytes of its files.
    pub bytes: u64,
}

/// `installed.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    servers: BTreeMap<String, Installed>,
}

/// Why there is no server to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    NotInstalled,
    /// Installed, but its program is not there: install it again.
    Damaged,
}

/// The store. Cheap to clone; each call may block on the disk.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    dir: PathBuf,
    record: JsonStore<Record>,
    held: Mutex<Held>,
}

/// What this service knows of the folders.
#[derive(Default)]
struct Held {
    /// How many servers run from each folder.
    leases: BTreeMap<PathBuf, usize>,
    /// The folders to delete once nothing runs from them.
    outdated: BTreeSet<PathBuf>,
    /// The bytes a removal could not delete, by plugin.
    left: BTreeMap<String, u64>,
    /// Hive is being uninstalled: nothing is written any more.
    closed: bool,
}

/// A server in use: its folder stays while this is held.
pub struct Lease {
    store: Store,
    folder: PathBuf,
    program: PathBuf,
}

impl Lease {
    /// Its folder: all that it may read of the store.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The program to start.
    pub fn program(&self) -> &Path {
        &self.program
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut held = self.store.held();
        let left = held.leases.get(&self.folder).map_or(0, |n| n - 1);
        held.leases.insert(self.folder.clone(), left);
        if left == 0 {
            held.leases.remove(&self.folder);
            if held.outdated.remove(&self.folder) {
                // What cannot go now goes at the next start.
                self.store.discard(&self.folder);
            }
        }
    }
}

impl Store {
    /// The store in `dir` (`~/.hive/servers`), made when something is installed.
    pub fn new(dir: PathBuf) -> Self {
        let record = JsonStore::new(dir.join(RECORD), RECORD_LIMIT).pretty();
        let held = Mutex::default();
        Self {
            inner: Arc::new(Inner { dir, record, held }),
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.inner
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The record, its entries that could name another folder left out.
    fn record(&self) -> Record {
        let mut record = self.inner.record.read().unwrap_or_default();
        record.servers.retain(|plugin, installed| {
            let folder = archive::path(installed.folder.as_bytes());
            is_id(plugin)
                && folder.is_ok_and(|folder| !folder.contains('/'))
                && archive::path(installed.program.as_bytes()).is_ok()
        });
        record
    }

    /// What is installed for `plugin`.
    pub fn installed(&self, plugin: &str) -> Option<Installed> {
        let _held = self.held();
        self.record().servers.remove(plugin)
    }

    /// The bytes of `plugin`'s server a removal could not delete.
    pub fn left(&self, plugin: &str) -> u64 {
        self.held().left.get(plugin).copied().unwrap_or_default()
    }

    /// `plugin`'s server, to start it: its folder stays while the lease is held.
    pub fn lease(&self, plugin: &str) -> Result<Lease, Missing> {
        let mut held = self.held();
        let installed = self.record().servers.remove(plugin);
        let installed = installed.ok_or(Missing::NotInstalled)?;
        let folder = self.inner.dir.join(plugin).join(&installed.folder);
        let program = folder.join(&installed.program);
        if !is_program(&program) {
            return Err(Missing::Damaged);
        }
        *held.leases.entry(folder.clone()).or_default() += 1;
        Ok(Lease {
            store: self.clone(),
            folder,
            program,
        })
    }

    /// A new hidden folder (0700) for a download.
    pub fn staging(&self) -> io::Result<PathBuf> {
        let held = self.held();
        self.open(&held)?;
        let folder = self.hidden(STAGING);
        private(&folder)?;
        Ok(folder)
    }

    /// Why nothing is written any more, when it is so.
    fn open(&self, held: &Held) -> io::Result<()> {
        match held.closed {
            true => Err(io::Error::other("Hive is being uninstalled")),
            false => Ok(()),
        }
    }

    fn hidden(&self, prefix: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{prefix}{}-{n}", std::process::id());
        self.inner.dir.join(name)
    }

    /// Makes `files` (an archive unpacked in a hidden folder, `bytes` of files) `pin`'s server
    /// on `platform`: renamed into place, then recorded. The version it replaces goes once
    /// nothing runs from it. After an error everything is as it was.
    pub fn place(
        &self,
        (pin, platform, download): (&Pin, Platform, &Download),
        files: &Path,
        bytes: u64,
    ) -> io::Result<()> {
        let mut held = self.held();
        self.open(&held)?;
        if !is_program(&files.join(&download.program)) {
            return Err(io::Error::other("its program is not there"));
        }
        let plugin = self.inner.dir.join(&pin.plugin);
        private(&plugin)?;
        let folder = download.folder(platform);
        let target = plugin.join(&folder);
        // The same build again (a damaged one): moved aside, back again if this fails.
        let aside = self.hidden(LEAVING);
        let moved = match fs::rename(&target, &aside) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e),
        };
        let mut record = self.record();
        let installed = Installed {
            version: pin.version.clone(),
            folder,
            program: download.program.clone(),
            bytes,
        };
        let before = record.servers.insert(pin.plugin.clone(), installed);
        let placed = fs::rename(files, &target).and_then(|()| self.inner.record.write(&record));
        if let Err(e) = placed {
            self.discard(&target);
            if moved {
                let _ = fs::rename(&aside, &target);
            }
            return Err(e);
        }
        if moved {
            let _ = fs::remove_dir_all(&aside);
        }
        // Back to a version that was waiting to go.
        held.outdated.remove(&target);
        held.left.remove(&pin.plugin);
        let before = before.map(|before| plugin.join(before.folder));
        if let Some(before) = before.filter(|before| *before != target) {
            self.retire(&mut held, before);
        }
        Ok(())
    }

    /// Deletes `folder` now, or with the last lease on it: the bytes that could not go.
    fn retire(&self, held: &mut Held, folder: PathBuf) -> u64 {
        if held.leases.contains_key(&folder) {
            held.outdated.insert(folder);
            return 0;
        }
        self.discard(&folder)
    }

    /// Deletes the store's folder `folder`: renamed to a hidden one first, so what is not whole
    /// never has a server's name. The bytes that could not go.
    fn discard(&self, folder: &Path) -> u64 {
        let aside = self.hidden(LEAVING);
        // One that is not there has none.
        if fs::rename(folder, &aside).is_err() {
            return size(folder);
        }
        let _ = fs::remove_dir_all(&aside);
        size(&aside)
    }

    /// Removes `plugin`'s server: no longer recorded, then its folders deleted (one still in use
    /// with its last lease). `false` when it had none. What cannot be deleted is told by
    /// [`Store::left`] and tried again by [`Store::sweep`].
    pub fn remove(&self, plugin: &str) -> io::Result<bool> {
        let mut held = self.held();
        self.open(&held)?;
        let mut record = self.record();
        if record.servers.remove(plugin).is_none() {
            return Ok(false);
        }
        self.inner.record.write(&record)?;
        let own = self.inner.dir.join(plugin);
        let mut left = 0;
        for folder in folders(&own) {
            left += self.retire(&mut held, folder);
        }
        // Only when it is empty.
        let _ = fs::remove_dir(&own);
        held.left.remove(plugin);
        if left > 0 {
            held.left.insert(plugin.to_owned(), left);
        }
        Ok(true)
    }

    /// Deletes what a service that ended left: each hidden folder, and each folder the record
    /// does not name. Only at start, before anything is installed or run. Without a record that
    /// can be read, only the hidden ones.
    pub fn sweep(&self) {
        let _held = self.held();
        let record = self.record();
        // A corrupt one was just moved aside, and reads as none; one that cannot be read, not.
        let readable = self.inner.record.told().is_some();
        for entry in folders(&self.inner.dir) {
            let name = entry.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with(STAGING) || name.starts_with(LEAVING) {
                let _ = fs::remove_dir_all(&entry);
                continue;
            }
            if !readable {
                continue;
            }
            let used = record.servers.get(name.as_ref());
            let used = used.map(|installed| entry.join(&installed.folder));
            for folder in folders(&entry) {
                if Some(&folder) != used.as_ref() {
                    self.discard(&folder);
                }
            }
            // Only when it is empty.
            let _ = fs::remove_dir(&entry);
        }
    }

    /// Nothing is written from now on: Hive is being uninstalled.
    pub fn close(&self) {
        self.held().closed = true;
    }
}

/// Makes `folder` (0700) with those above it.
fn private(folder: &Path) -> io::Result<()> {
    crate::mode::folder(DirBuilder::new().recursive(true), 0o700).create(folder)
}

/// Whether `path` is a regular file (a link is not) that may be run.
fn is_program(path: &Path) -> bool {
    let meta = fs::symlink_metadata(path);
    meta.is_ok_and(|meta| meta.is_file() && (cfg!(windows) || crate::mode::executable(&meta)))
}

/// What is in `dir`, with its kind and size (a link's own); nothing when it cannot be read.
fn entries(dir: &Path) -> impl Iterator<Item = (PathBuf, fs::Metadata)> {
    let read = fs::read_dir(dir).into_iter().flatten().flatten();
    read.filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
}

/// The folders in `dir`.
fn folders(dir: &Path) -> impl Iterator<Item = PathBuf> {
    entries(dir).filter_map(|(path, meta)| meta.is_dir().then_some(path))
}

/// The bytes of the files in `folder`, which the store made; no link is followed.
fn size(folder: &Path) -> u64 {
    let mut bytes = 0;
    let mut pending = vec![folder.to_owned()];
    while let Some(at) = pending.pop() {
        for (path, meta) in entries(&at) {
            if meta.is_dir() {
                pending.push(path);
            } else {
                bytes += meta.len();
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests;

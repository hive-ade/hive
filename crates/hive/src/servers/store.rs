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
//!
//! The store, a plugin's folder and what is in it are real folders, made here: where one is a
//! link (or a file), nothing is read, written or deleted through it ([`Store::own`]). Only
//! `~/.hive` itself, and what is above it, may be a link.
//!
//! Folders are renamed under the store's lock and deleted after it is released, since a large
//! one takes long and the app's requests wait for the lock.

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
/// The most characters shown of a server's name and of its version, read from it.
const SHOWN: usize = 64;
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
    /// The server's name, for one whose plugin Hive no longer lists.
    pub name: String,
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
    /// The plugins whose server the user removed: never installed again but by a click (38.21c).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    removed: BTreeSet<String>,
}

/// Why there is no server to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    NotInstalled,
    /// Installed, but its program or some of its files' bytes are not there (a full disk, a power
    /// cut): install it again.
    Damaged,
    /// Its folder is not Hive's own (a link): why, for people.
    Refused(String),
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
    name: String,
    version: String,
    folder: PathBuf,
    program: PathBuf,
}

impl Lease {
    /// The server's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its version.
    pub fn version(&self) -> &str {
        &self.version
    }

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
        let mut aside = None;
        let mut held = self.store.held();
        let left = held.leases.get(&self.folder).map_or(0, |n| n - 1);
        held.leases.insert(self.folder.clone(), left);
        if left == 0 {
            held.leases.remove(&self.folder);
            if held.outdated.remove(&self.folder) {
                // What cannot go now goes at the next start.
                aside = self.store.aside(&self.folder).ok();
            }
        }
        drop(held);
        delete(aside);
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

    /// Why the folder `inside` the store (empty: the store itself) is not Hive's own: it, or one
    /// above it up to the store, is a link or a file. One that is not there yet is.
    fn own(&self, inside: &Path) -> io::Result<()> {
        let mut at = self.inner.dir.clone();
        let mut parts = inside.components();
        loop {
            match fs::symlink_metadata(&at) {
                Ok(meta) if !meta.is_dir() => {
                    let at = at.display();
                    let why = format!("{at} is not a folder Hive made, so it is left alone");
                    return Err(io::Error::other(why));
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let Some(part) = parts.next() else {
                return Ok(());
            };
            at.push(part);
        }
    }

    /// The record, its entries that could name another folder left out; none when the store is
    /// not Hive's own.
    fn record(&self) -> Record {
        let own = self.own(Path::new("")).is_ok();
        let read = own.then(|| self.inner.record.read()).flatten();
        let mut record = read.unwrap_or_default();
        record.servers.retain(|plugin, installed| {
            let folder = archive::path(installed.folder.as_bytes());
            is_id(plugin)
                && folder.is_ok_and(|folder| !folder.contains('/'))
                && archive::path(installed.program.as_bytes()).is_ok()
        });
        record.removed.retain(|plugin| is_id(plugin));
        // Shown, for one whose plugin Hive no longer lists (38.21d).
        for installed in record.servers.values_mut() {
            installed.name = crate::adapter::clip(&installed.name, SHOWN);
            installed.version = crate::adapter::clip(&installed.version, SHOWN);
        }
        record
    }

    /// Everything installed, by plugin.
    pub fn all(&self) -> BTreeMap<String, Installed> {
        let _held = self.held();
        self.record().servers
    }

    /// What is installed for `plugin`.
    pub fn installed(&self, plugin: &str) -> Option<Installed> {
        let _held = self.held();
        self.record().servers.remove(plugin)
    }

    /// Whether the user removed `plugin`'s server, and installed none since.
    pub fn removed(&self, plugin: &str) -> bool {
        let _held = self.held();
        self.record().removed.contains(plugin)
    }

    /// The bytes of `plugin`'s server a removal could not delete.
    pub fn left(&self, plugin: &str) -> u64 {
        self.held().left.get(plugin).copied().unwrap_or_default()
    }

    /// `plugin`'s server, to start it: its folder stays while the lease is held.
    pub fn lease(&self, plugin: &str) -> Result<Lease, Missing> {
        let mut held = self.held();
        let refused = |e: io::Error| Missing::Refused(e.to_string());
        self.own(Path::new("")).map_err(refused)?;
        let installed = self.record().servers.remove(plugin);
        let installed = installed.ok_or(Missing::NotInstalled)?;
        let inside = Path::new(plugin).join(&installed.folder);
        let program = inside.join(&installed.program);
        self.own(program.parent().unwrap_or(&inside))
            .map_err(refused)?;
        let folder = self.inner.dir.join(inside);
        let program = self.inner.dir.join(program);
        // More bytes than it had are not its own (Finder's `.DS_Store`).
        if !is_program(&program) || size(&folder) < installed.bytes {
            return Err(Missing::Damaged);
        }
        *held.leases.entry(folder.clone()).or_default() += 1;
        Ok(Lease {
            store: self.clone(),
            name: installed.name,
            version: installed.version,
            folder,
            program,
        })
    }

    /// A new hidden folder (0700) for a download.
    pub fn staging(&self) -> io::Result<PathBuf> {
        let held = self.held();
        self.open(&held)?;
        crate::mode::folder(DirBuilder::new().recursive(true), 0o700).create(&self.inner.dir)?;
        let folder = self.hidden(STAGING);
        // Never one that is there already.
        new_folder(&folder)?;
        Ok(folder)
    }

    /// Why nothing is written in the store: it is not Hive's own, or Hive is being uninstalled.
    fn open(&self, held: &Held) -> io::Result<()> {
        if held.closed {
            return Err(io::Error::other("Hive is being uninstalled"));
        }
        self.own(Path::new(""))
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
        self.own(Path::new(&pin.plugin))?;
        if !is_program(&files.join(&download.program)) {
            return Err(io::Error::other("its program is not there"));
        }
        let plugin = self.inner.dir.join(&pin.plugin);
        if !plugin.exists() {
            new_folder(&plugin)?;
        }
        let folder = download.folder(platform);
        let target = plugin.join(&folder);
        // The same build again (a damaged one): moved aside, back again if this fails.
        let mut again = None;
        if fs::symlink_metadata(&target).is_ok() {
            let aside = self.hidden(LEAVING);
            fs::rename(&target, &aside)?;
            again = Some(aside);
        }
        let mut record = self.record();
        let installed = Installed {
            name: pin.name.clone(),
            version: pin.version.clone(),
            folder,
            program: download.program.clone(),
            bytes,
        };
        let before = record.servers.insert(pin.plugin.clone(), installed);
        record.removed.remove(&pin.plugin);
        let placed = fs::rename(files, &target).and_then(|()| self.inner.record.write(&record));
        if let Err(e) = placed {
            let undone = self.aside(&target).ok();
            if let Some(again) = again {
                let _ = fs::rename(again, &target);
            }
            drop(held);
            delete(undone);
            return Err(e);
        }
        // Back to a version that was waiting to go.
        held.outdated.remove(&target);
        held.left.remove(&pin.plugin);
        let before = before.map(|before| plugin.join(before.folder));
        let before = before.filter(|before| *before != target);
        let old = before.and_then(|before| self.retire(&mut held, before).ok()?);
        drop(held);
        delete(again.into_iter().chain(old));
        Ok(())
    }

    /// Moves `folder` aside, to delete, or keeps it until the last lease on it ends (`None`);
    /// the bytes that stay when it cannot be moved.
    fn retire(&self, held: &mut Held, folder: PathBuf) -> Result<Option<PathBuf>, u64> {
        if held.leases.contains_key(&folder) {
            held.outdated.insert(folder);
            return Ok(None);
        }
        self.aside(&folder).map(Some)
    }

    /// Renames the store's folder `folder` to a hidden one, to delete once the lock is released:
    /// what is not whole never has a server's name. The bytes that stay when it cannot be.
    fn aside(&self, folder: &Path) -> Result<PathBuf, u64> {
        let inside = folder.strip_prefix(&self.inner.dir).unwrap_or(folder);
        // Not Hive's own: nothing of it is counted either.
        self.own(inside).map_err(|_| 0_u64)?;
        let aside = self.hidden(LEAVING);
        let moved = fs::rename(folder, &aside);
        moved.map(|()| aside).map_err(|_| size(folder))
    }

    /// Removes `plugin`'s server: no longer recorded, then its folders deleted (one still in use
    /// with its last lease). `false` when it had none; that it was removed is recorded then too
    /// when its first install was `stopped` for it. What cannot be deleted is told by
    /// [`Store::left`] and tried again by [`Store::sweep`].
    pub fn remove(&self, plugin: &str, stopped: bool) -> io::Result<bool> {
        let mut held = self.held();
        self.open(&held)?;
        let mut record = self.record();
        let was = record.servers.remove(plugin).is_some();
        if was || stopped {
            record.removed.insert(plugin.to_owned());
        }
        if !was {
            if stopped {
                crate::mode::folder(DirBuilder::new().recursive(true), 0o700)
                    .create(&self.inner.dir)?;
                self.inner.record.write(&record)?;
            }
            return Ok(false);
        }
        // A recorded one is an id: a folder of the store.
        self.own(Path::new(plugin))?;
        self.inner.record.write(&record)?;
        let own = self.inner.dir.join(plugin);
        let (mut aside, mut left) = (Vec::new(), 0);
        for folder in folders(&own) {
            match self.retire(&mut held, folder) {
                Ok(moved) => aside.extend(moved),
                Err(bytes) => left += bytes,
            }
        }
        // Only when it is empty.
        let _ = fs::remove_dir(&own);
        drop(held);
        left += delete(aside);
        let mut held = self.held();
        held.left.remove(plugin);
        if left > 0 {
            held.left.insert(plugin.to_owned(), left);
        }
        Ok(true)
    }

    /// Deletes what a service that ended left: each hidden folder, and each folder the record
    /// does not name. Only at start, before anything is installed or run. Without a record that
    /// can be read, only the hidden ones; nothing when the store is not Hive's own.
    pub fn sweep(&self) {
        let _held = self.held();
        if let Err(why) = self.own(Path::new("")) {
            eprintln!("hive: warning: the language servers' folder is not cleaned: {why}");
            return;
        }
        let record = self.record();
        // A corrupt one was just moved aside, and reads as none; one that cannot be read, not.
        let readable = self.inner.record.told().is_some();
        for entry in folders(&self.inner.dir) {
            let name = entry.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with(STAGING) || name.starts_with(LEAVING) {
                delete([entry]);
                continue;
            }
            if !readable {
                continue;
            }
            let used = record.servers.get(name.as_ref());
            let used = used.map(|installed| entry.join(&installed.folder));
            let unused = folders(&entry).filter(|folder| Some(folder) != used.as_ref());
            delete(unused.filter_map(|folder| self.aside(&folder).ok()));
            // Only when it is empty.
            let _ = fs::remove_dir(&entry);
        }
    }

    /// Nothing is written from now on: Hive is being uninstalled.
    pub fn close(&self) {
        self.held().closed = true;
    }
}

/// Makes the new folder `folder` (0700), in one that is there.
fn new_folder(folder: &Path) -> io::Result<()> {
    crate::mode::folder(&mut DirBuilder::new(), 0o700).create(folder)
}

/// Deletes the hidden `folders`, no link followed: the bytes that could not go.
fn delete(folders: impl IntoIterator<Item = PathBuf>) -> u64 {
    let mut left = 0;
    for folder in folders {
        let _ = fs::remove_dir_all(&folder);
        left += size(&folder);
    }
    left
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

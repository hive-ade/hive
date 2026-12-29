//! What the servers in the sandbox keep: `~/.hive/cache/servers/<project>/<plugin>/<language>`,
//! one folder for each project and server, so one repository cannot poison another's. A project's
//! folder is named by a hash of its id, and its file `project` holds the id itself, so two
//! projects never share one. Each is at most [`LIMIT`] bytes: past it, it is deleted. They go with
//! their project and their plugin ([`Caches::keep`]).

use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::anchor::{FNV_OFFSET, fnv};
use crate::paths::canonical;

/// The most bytes of one cache (256 MiB).
pub const LIMIT: u64 = 256 << 20;
/// What a file or folder counts at least, so many empty ones reach the limit too.
const LEAST: u64 = 4096;
/// The file that holds a project folder's id.
const PROJECT: &str = "project";
/// The most bytes of it read: more than any path.
const PROJECT_LIMIT: u64 = 65_536;
/// The start of a cache's name while it is being deleted.
const LEAVING: &str = ".old-";

/// The caches in one folder. Each call may block on the disk.
pub struct Caches {
    dir: PathBuf,
    limit: u64,
    /// One makes or deletes at a time.
    turn: Mutex<()>,
    leaving: Arc<Mutex<Leaving>>,
}

/// What was taken away and is being deleted, one folder after the other, by one thread that ends
/// when there is none left.
#[derive(Default)]
struct Leaving {
    folders: VecDeque<PathBuf>,
    /// Whether the thread runs.
    runs: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Caches {
    pub fn new(dir: PathBuf) -> Self {
        Self::with(dir, LIMIT)
    }

    /// Caches of at most `limit` bytes.
    fn with(dir: PathBuf, limit: u64) -> Self {
        Self {
            dir,
            limit,
            turn: Mutex::default(),
            leaving: Arc::default(),
        }
    }

    /// The cache of `language`'s server of `plugin` in `project`, made (0700) when it is not
    /// there, and made anew when it is past the limit. A server may write to its cache, so it may
    /// have put a link in its place: that is no cache, and the path given is the folder's own,
    /// whatever takes its place later (the folders above it no server may write to).
    pub fn open(&self, project: &str, plugin: &str, language: &str) -> io::Result<PathBuf> {
        let _turn = lock(&self.turn);
        let own = self.dir.join(folder(project));
        let above = own.join(plugin);
        let cache = above.join(language);
        if self.over(&cache) {
            self.discard(&cache)?;
        }
        crate::mode::folder(fs::DirBuilder::new().recursive(true), 0o700).create(&cache)?;
        let named = own.join(PROJECT);
        if !named.exists() {
            crate::wrapper::write_atomic(&named, project.as_bytes(), 0o600)?;
        }
        let whose = crate::git::read_limited(&mut fs::File::open(&named)?, PROJECT_LIMIT)?;
        if whose != project.as_bytes() {
            return Err(io::Error::other(format!(
                "{} is another project's",
                own.display()
            )));
        }
        Ok(canonical(&above)?.join(language))
    }

    /// Whether `cache` is past the limit, counted no further than that, or is not a folder that can
    /// be counted: the server may write to it, so it may have put a link in its place, or have
    /// taken away what lets it be read.
    pub fn over(&self, cache: &Path) -> bool {
        !self.within(cache).unwrap_or_default()
    }

    /// Whether `cache` is within the limit; what is gone when it is looked at counts nothing.
    fn within(&self, cache: &Path) -> io::Result<bool> {
        if there(cache.symlink_metadata())?.is_some_and(|meta| !meta.is_dir()) {
            return Ok(false);
        }
        let mut left = self.limit;
        let mut pending = vec![cache.to_owned()];
        while let Some(folder) = pending.pop() {
            for entry in there(fs::read_dir(&folder))?.into_iter().flatten() {
                let entry = entry?;
                let meta = there(entry.metadata())?;
                let size = meta.as_ref().map_or(0, |meta| meta.len().max(LEAST));
                let Some(rest) = left.checked_sub(size) else {
                    return Ok(false);
                };
                left = rest;
                pending.extend(meta.filter(fs::Metadata::is_dir).map(|_| entry.path()));
            }
        }
        Ok(true)
    }

    /// Deletes `cache`.
    pub fn clear(&self, cache: &Path) {
        let _turn = lock(&self.turn);
        // Said in the log; its server is stopped, and cannot start before it goes.
        let _ = self.discard(cache);
    }

    /// Deletes the caches of every project not in `projects` and of every plugin not in
    /// `plugins`, and what an earlier service left half deleted.
    pub fn keep(&self, projects: &BTreeSet<String>, plugins: &BTreeSet<String>) {
        let _turn = lock(&self.turn);
        let projects: BTreeSet<String> = projects.iter().map(|id| folder(id)).collect();
        for own in folders(&self.dir) {
            let name = name(&own);
            if name.starts_with(LEAVING) {
                self.delete(own);
            } else if !projects.contains(&name) {
                let _ = self.discard(&own);
            } else {
                let plugins = folders(&own).filter(|plugin| !plugins.contains(&self::name(plugin)));
                plugins.for_each(|plugin| drop(self.discard(&plugin)));
            }
        }
    }

    /// Takes `folder` away at once, renamed, then deletes it in the background: a server that
    /// ends meanwhile may still write to it, and what is left goes at the next [`Caches::keep`].
    fn discard(&self, folder: &Path) -> io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let aside = (self.dir).join(format!("{LEAVING}{}-{n}", std::process::id()));
        let away = fs::rename(folder, &aside).or_else(|_| {
            // Kept in its place by what its server set on it.
            crate::delete::loosen(folder);
            fs::rename(folder, &aside)
        });
        match there(away) {
            Ok(gone) => gone.into_iter().for_each(|()| self.delete(aside.clone())),
            Err(err) => {
                said(folder, &err);
                return Err(err);
            }
        }
        Ok(())
    }

    /// Deletes `folder` in the background.
    fn delete(&self, folder: PathBuf) {
        let mut leaving = lock(&self.leaving);
        leaving.folders.push_back(folder);
        if !leaving.runs {
            let queue = self.leaving.clone();
            let thread = std::thread::Builder::new().name("hive-caches".to_owned());
            // Without a thread it waits for the next one deleted, or the next service.
            leaving.runs = thread.spawn(move || work(&queue)).is_ok();
        }
    }
}

/// Deletes what is in `leaving` until nothing is.
fn work(leaving: &Mutex<Leaving>) {
    let next = || {
        let mut leaving = lock(leaving);
        let next = leaving.folders.pop_front();
        leaving.runs = next.is_some();
        next
    };
    while let Some(folder) = next() {
        let done = crate::delete::folder(&folder);
        // Asked for twice, it is gone.
        let failed = done
            .err()
            .filter(|err| err.kind() != io::ErrorKind::NotFound);
        failed.iter().for_each(|err| said(&folder, err));
    }
}

/// What was `got`, or that it is not there.
fn there<T>(got: io::Result<T>) -> io::Result<Option<T>> {
    match got {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        got => got.map(Some),
    }
}

/// Says that `folder` could not be deleted, for `err`.
fn said(folder: &Path, err: &io::Error) {
    eprintln!("hive: cannot delete the cache {}: {err}", folder.display());
}

/// The name of `project`'s folder.
fn folder(project: &str) -> String {
    format!("{:016x}", fnv(FNV_OFFSET, project.as_bytes()))
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The folders in `folder`, one of Hive's own (a link is none).
fn folders(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let read = fs::read_dir(folder).into_iter().flatten().flatten();
    let folders = read.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    folders.map(|entry| entry.path())
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

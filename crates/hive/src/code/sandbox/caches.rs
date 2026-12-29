//! What the servers in the sandbox keep: `~/.hive/cache/servers/<project>/<plugin>/<language>`,
//! one folder for each project and server, so one repository cannot poison another's. A project's
//! folder is named by a hash of its id, and its file `project` holds the id itself, so two
//! projects never share one. Each is at most [`LIMIT`] bytes: past it, it is deleted. They go with
//! their project and their plugin ([`Caches::keep`]).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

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
        }
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The cache of `language`'s server of `plugin` in `project`, made (0700) when it is not
    /// there, and made anew when it is past the limit. A server may write to its cache, so it may
    /// have put a link in its place: that is no cache, and the path given is the folder's own,
    /// whatever takes its place later (the folders above it no server may write to).
    pub fn open(&self, project: &str, plugin: &str, language: &str) -> io::Result<PathBuf> {
        let _turn = self.turn();
        let own = self.dir.join(folder(project));
        let above = own.join(plugin);
        let cache = above.join(language);
        let folder = cache.symlink_metadata().is_ok_and(|meta| meta.is_dir());
        if !folder || self.over(&cache) {
            self.discard(&cache);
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

    /// Whether `cache` is past the limit; counted no further than that.
    pub fn over(&self, cache: &Path) -> bool {
        let mut left = self.limit;
        let mut pending = vec![cache.to_owned()];
        while let Some(folder) = pending.pop() {
            for (path, meta) in entries(&folder) {
                let Some(rest) = left.checked_sub(meta.len().max(LEAST)) else {
                    return true;
                };
                left = rest;
                if meta.is_dir() {
                    pending.push(path);
                }
            }
        }
        false
    }

    /// Deletes `cache`.
    pub fn clear(&self, cache: &Path) {
        let _turn = self.turn();
        self.discard(cache);
    }

    /// Deletes the caches of every project not in `projects` and of every plugin not in
    /// `plugins`, and what an earlier service left half deleted.
    pub fn keep(&self, projects: &BTreeSet<String>, plugins: &BTreeSet<String>) {
        let _turn = self.turn();
        let projects: BTreeSet<String> = projects.iter().map(|id| folder(id)).collect();
        for own in folders(&self.dir) {
            let name = name(&own);
            if name.starts_with(LEAVING) {
                delete(own);
            } else if !projects.contains(&name) {
                self.discard(&own);
            } else {
                let plugins = folders(&own).filter(|plugin| !plugins.contains(&self::name(plugin)));
                plugins.for_each(|plugin| self.discard(&plugin));
            }
        }
    }

    /// Takes `folder` away at once, renamed, then deletes it in the background: a server that
    /// ends meanwhile may still write to it, and what is left goes at the next [`Caches::keep`].
    fn discard(&self, folder: &Path) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let aside = (self.dir).join(format!("{LEAVING}{}-{n}", std::process::id()));
        if fs::rename(folder, &aside).is_ok() {
            delete(aside);
        }
    }
}

/// Deletes `folder` in the background.
fn delete(folder: PathBuf) {
    std::thread::spawn(move || fs::remove_dir_all(folder));
}

/// The name of `project`'s folder.
fn folder(project: &str) -> String {
    format!("{:016x}", fnv(FNV_OFFSET, project.as_bytes()))
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// What `folder` holds (a link itself, never what it names); nothing when it cannot be read.
fn entries(folder: &Path) -> impl Iterator<Item = (PathBuf, fs::Metadata)> {
    let read = fs::read_dir(folder).into_iter().flatten().flatten();
    read.filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
}

/// The folders in `folder`.
fn folders(folder: &Path) -> impl Iterator<Item = PathBuf> {
    entries(folder).filter_map(|(path, meta)| meta.is_dir().then_some(path))
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

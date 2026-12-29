//! Changes on disk told to the language servers (38.21b2, `docs/spike/plugins-languages.md`
//! §6.4): Hive says it can watch files, a server registers the ones it wants
//! (`client/registerCapability`, [`Watches`]), and `workspace/didChangeWatchedFiles` tells it of
//! them, from the files panel's own watcher ([`disk::Disk`]). A server in the sandbox cannot use
//! macOS's file events; with this none has to. One that registers nothing is told nothing, as LSP
//! says.
//!
//! A worktree is watched only while a server that runs in it registered files. What git ignores
//! (`node_modules`, `target`) is not watched, as in the files panel.

pub mod disk;
mod glob;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use self::disk::{Change, Disk};
use self::glob::Glob;
use super::server::Running;
use super::{Key, Manager, State, lsp};

/// The method a server registers its files for, and is told of them by.
const METHOD: &str = "workspace/didChangeWatchedFiles";
/// The most patterns one server may have registered, the most bytes of one, and the most all of
/// them keep in memory ([`Glob::size`]).
const PATTERNS: usize = 2048;
const PATTERN_TEXT: usize = 4096;
const PATTERNS_SIZE: usize = 65_536;
/// The most characters of a registration's id.
const ID_TEXT: usize = 256;
/// The most files one message tells of; more follow in the next.
const CHANGES: usize = 1000;
/// How far behind the clock the time a disk gives a file may be (FAT's steps are 2 s): a file told
/// of that did not change costs nothing, one missed stays wrong.
const DISK_CLOCK: Duration = Duration::from_secs(2);
/// LSP's `WatchKind` when a server gives none: created, changed and deleted.
const EVERY_KIND: u64 = 7;

/// Some files a server registered.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pattern {
    /// The folder `glob` is read from; `None`: the worktree.
    base: Option<PathBuf>,
    glob: Glob,
    /// The kinds of changes wanted (LSP's `WatchKind`, a bit each).
    kinds: u64,
}

/// The files a server registered, by its registrations' ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Watches(BTreeMap<String, Vec<Pattern>>);

impl Watches {
    /// Whether nothing is registered.
    pub fn is_empty(&self) -> bool {
        self.0.values().all(Vec::is_empty)
    }

    /// Takes a `client/registerCapability`'s `params`; whether it registered files. Refused whole
    /// past the limits, so the server knows it is not told of them.
    pub fn register(&mut self, params: &Value) -> Result<bool, &'static str> {
        let mut new = self.clone();
        let mut any = false;
        for registration in params["registrations"].as_array().into_iter().flatten() {
            if registration["method"] != METHOD {
                continue;
            }
            let id = registration["id"].as_str().unwrap_or_default();
            if id.len() > ID_TEXT {
                return Err("the registration's id is too long");
            }
            let watchers = registration["registerOptions"]["watchers"].as_array();
            let mut patterns = Vec::new();
            for watcher in watchers.into_iter().flatten().take(PATTERNS + 1) {
                patterns.extend(pattern(watcher)?);
            }
            new.0.insert(id.to_owned(), patterns);
            any = true;
        }
        let all = || new.0.values().flatten();
        let size = all().map(|pattern| pattern.glob.size()).sum::<usize>();
        // An id kept with no pattern counts as one.
        if all().count().max(new.0.len()) > PATTERNS || size > PATTERNS_SIZE {
            return Err("too many files to watch");
        }
        *self = new;
        Ok(any)
    }

    /// Takes a `client/unregisterCapability`'s `params`; whether files were registered by it.
    pub fn unregister(&mut self, params: &Value) -> bool {
        // LSP's own spelling.
        let gone = params["unregisterations"].as_array().into_iter().flatten();
        let gone = gone.filter_map(|gone| self.0.remove(gone["id"].as_str()?));
        gone.count() > 0
    }

    /// Those of `changes`, in the worktree `root` (`real` once resolved), registered here.
    fn wanted<'c>(&self, (root, real): (&Path, &Path), changes: &'c [Change]) -> Vec<&'c Change> {
        // Each pattern with where the worktree is from its folder, by either of its names; one
        // of a folder that is not above the worktree nor in it takes nothing.
        let roots = std::iter::once(root).chain((real != root).then_some(real));
        let patterns: Vec<(&Pattern, Place)> = (self.0.values().flatten())
            .flat_map(|pattern| {
                let places: Vec<Place> = match &pattern.base {
                    None => vec![Place::Above(Vec::new())],
                    Some(base) => {
                        let places = roots.clone().filter_map(|root| Place::of(base, root));
                        places.collect()
                    }
                };
                places.into_iter().map(move |place| (pattern, place))
            })
            .collect();
        let wants = |(name, kind): &&Change| {
            let path = names(Path::new(name));
            patterns.iter().any(|(pattern, place)| {
                // Created 1, changed 2, deleted 3: bits 1, 2 and 4.
                let bit = 1 << (*kind as u64 - 1);
                pattern.kinds & bit != 0 && place.takes(&pattern.glob, &path)
            })
        };
        changes.iter().filter(wants).collect()
    }
}

/// Where a pattern's folder is from the worktree.
enum Place {
    /// Above it (or it): the names from the folder down to the worktree.
    Above(Vec<Vec<char>>),
    /// In it: the names from the worktree down to the folder.
    In(Vec<Vec<char>>),
}

impl Place {
    fn of(base: &Path, root: &Path) -> Option<Self> {
        let above = root.strip_prefix(base).ok().map(names).map(Self::Above);
        above.or_else(|| base.strip_prefix(root).ok().map(names).map(Self::In))
    }

    /// Whether `glob`, read from here, takes the file `path` of the worktree.
    fn takes(&self, glob: &Glob, path: &[Vec<char>]) -> bool {
        match self {
            Self::Above(down) if down.is_empty() => glob.takes(path),
            Self::Above(down) => glob.takes(&[down, path].concat()),
            Self::In(down) => path
                .strip_prefix(down.as_slice())
                .is_some_and(|path| glob.takes(path)),
        }
    }
}

/// The names of `path`, a relative one.
fn names(path: &Path) -> Vec<Vec<char>> {
    let names = path.iter().map(|name| name.to_string_lossy());
    names.map(|name| name.chars().collect()).collect()
}

/// A `FileSystemWatcher`: its `globPattern`, a text (from the worktree, or a whole path) or
/// `{baseUri, pattern}`, and its `kind`. `None` when it is of no file on this disk (another URI);
/// refused past the limits.
fn pattern(watcher: &Value) -> Result<Option<Pattern>, &'static str> {
    let glob = &watcher["globPattern"];
    let base = &glob["baseUri"];
    // A folder's URI, or a workspace folder with it.
    let base = base.as_str().or_else(|| base["uri"].as_str());
    let Some(text) = glob.as_str().or_else(|| glob["pattern"].as_str()) else {
        return Ok(None);
    };
    let base = match base.map(lsp::path) {
        Some(None) => return Ok(None),
        Some(folder) => folder,
        None => text.starts_with('/').then(|| PathBuf::from("/")),
    };
    let glob = (text.len() <= PATTERN_TEXT).then(|| Glob::read(text));
    let glob = glob.flatten().ok_or("a pattern of files is too long")?;
    let kinds = watcher["kind"].as_u64().unwrap_or(EVERY_KIND);
    Ok(Some(Pattern { base, glob, kinds }))
}

/// A worktree being watched; no longer once this is dropped.
pub(super) struct Watching(JoinHandle<()>);

impl Drop for Watching {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Manager {
    /// `key`'s server registered the files `watches` (all of them, each time).
    pub(super) fn registered(&self, state: &mut State, key: &Key, watches: Arc<Watches>) {
        if let Some(server) = state.servers.get_mut(key) {
            server.watches = watches;
        }
        self.follow(state, &key.0);
    }

    /// Watches `worktree` while a server that runs in it registered files, and only then.
    pub(super) fn follow(&self, state: &mut State, worktree: &str) {
        let watched = (state.servers.iter())
            .any(|((w, _), s)| w == worktree && s.running.is_some() && !s.watches.is_empty());
        if !watched {
            state.watching.remove(worktree);
        } else if !state.watching.contains_key(worktree) {
            let task = tokio::spawn(self.clone().watch(worktree.to_owned()));
            state.watching.insert(worktree.to_owned(), Watching(task));
        }
    }

    /// Tells `worktree`'s servers of its changes until it is dropped, or can no longer be
    /// watched (it is gone, git fails at the start).
    async fn watch(self, worktree: String) {
        let since = SystemTime::now() - DISK_CLOCK;
        let started = tokio::task::block_in_place(|| {
            let (root, plain) = (self.host().tree)(&worktree)?;
            Disk::new(&root, plain.as_deref(), since)
        });
        let Ok((mut disk, late)) = started else {
            return;
        };
        self.tell(&worktree, disk.root(), &late);
        while disk.changed().await.is_ok() {
            let changes = tokio::task::block_in_place(|| disk.changes());
            self.tell(&worktree, disk.root(), &changes);
            // As the files panel's: stays stoppable even if a wait returned at once every time.
            tokio::task::yield_now().await;
        }
    }

    /// Tells each of `worktree`'s servers of those of `changes` it registered, and asks those
    /// that serve diagnostics for the open files' again: a file changed on disk may have changed
    /// them. (`real`: the worktree, resolved.)
    fn tell(&self, worktree: &str, real: &Path, changes: &[Change]) {
        let root = Path::new(worktree);
        // Matched outside the lock: a branch switched changes thousands.
        let servers: Vec<(Key, Arc<Running>, Arc<Watches>)> = (self.state().servers.iter())
            .filter(|((w, _), _)| w == worktree)
            .filter_map(|(key, s)| Some((key.clone(), s.running.clone()?, s.watches.clone())))
            .collect();
        let mut told = BTreeSet::new();
        for (key, running, watches) in servers {
            for some in watches.wanted((root, real), changes).chunks(CHANGES) {
                let some: Vec<Value> = (some.iter())
                    .map(|(name, kind)| {
                        let uri = lsp::uri(&root.join(name).to_string_lossy());
                        json!({"uri": uri, "type": *kind as u64})
                    })
                    .collect();
                running.notify(METHOD, json!({ "changes": some }));
                told.insert(key.clone());
            }
        }
        let mut state = self.state();
        for key in told {
            self.repull(&mut state, &key);
        }
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests;

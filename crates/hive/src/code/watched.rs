//! Changes on disk told to the language servers in the sandbox (38.21b2,
//! `docs/spike/plugins-languages.md` §6.4), which cannot use macOS's file events: Hive tells such a
//! server it can watch files, it registers the ones it wants (`client/registerCapability`,
//! [`Watches`]), and `workspace/didChangeWatchedFiles` tells it of them, from the files panel's own
//! watcher ([`disk::Disk`]). One that registers nothing is told nothing, as LSP says. A server that
//! runs outside the sandbox is offered none of it, and watches for itself as it always did: some
//! stop once they are offered this, and see files Hive does not list.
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
use self::glob::{Glob, Room, Steps, spend};
use super::server::Running;
use super::{Key, Manager, State, lsp};

/// The method a server registers its files for, and is told of them by.
const METHOD: &str = "workspace/didChangeWatchedFiles";
/// The most patterns one server may have registered, and registrations in one request; the most
/// bytes of one, and of its folder; the most all of them keep in memory ([`Watches::size`]); and the
/// most text written to read one request's (their braces' choices).
const PATTERNS: usize = 2048;
const PATTERN_TEXT: usize = 4096;
const PATTERNS_SIZE: usize = 65_536;
const READ_TEXT: usize = 1 << 20;
/// The most steps of matching one burst of changes may take, for all of a worktree's servers: a
/// fraction of a second. A server whose share is spent is told of every change left.
const MATCHING: u64 = 50_000_000;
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

    /// What `registration` and its patterns keep in memory.
    fn weight(registration: (&String, &Vec<Pattern>)) -> usize {
        let (id, patterns) = registration;
        id.len() + 1 + patterns.iter().map(Pattern::size).sum::<usize>()
    }

    /// Takes a `client/registerCapability`'s `params`; whether it registered files. Refused whole
    /// past the limits, so the server knows it is not told of them, and as soon as it is past one.
    pub fn register(&mut self, params: &Value) -> Result<bool, &'static str> {
        const MANY: &str = "too many files to watch";
        let asked = params["registrations"].as_array();
        let asked = asked.map_or(&[][..], Vec::as_slice);
        if asked.len() > PATTERNS {
            return Err(MANY);
        }
        let mut new = self.clone();
        let mut room = Room {
            kept: PATTERNS_SIZE - self.0.iter().map(Self::weight).sum::<usize>(),
            text: READ_TEXT,
        };
        let mut any = false;
        for registration in asked.iter().filter(|r| r["method"] == METHOD) {
            let id = registration["id"].as_str().unwrap_or_default();
            if id.len() > ID_TEXT {
                return Err("the registration's id is too long");
            }
            // The same id again takes the place, and the room, of the one before.
            let before = new.0.remove_entry(id);
            room.kept += before.map_or(0, |(id, patterns)| Self::weight((&id, &patterns)));
            spend(&mut room.kept, id.len() + 1).ok_or(MANY)?;
            let watchers = registration["registerOptions"]["watchers"].as_array();
            let watchers = watchers.map_or(&[][..], Vec::as_slice);
            if watchers.len() > PATTERNS {
                return Err(MANY);
            }
            let mut patterns = Vec::new();
            for watcher in watchers {
                let read = pattern(watcher, &mut room);
                // Nothing is left of what was spent past its end.
                let spent = room.kept == 0 || room.text == 0;
                patterns.extend(read.map_err(|why| if spent { MANY } else { why })?);
            }
            new.0.insert(id.to_owned(), patterns);
            any = true;
        }
        // An id kept with no pattern counts as one.
        if new.0.values().flatten().count().max(new.0.len()) > PATTERNS {
            return Err(MANY);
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

    /// Those of `changes`, in the worktree `root` (`real` once resolved), registered here; every
    /// one left once `steps` has none.
    fn wanted<'c>(
        &self,
        (root, real): (&Path, &Path),
        changes: &'c [Change],
        steps: &Steps,
    ) -> Vec<&'c Change> {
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
            let path: Vec<&[char]> = path.iter().map(Vec::as_slice).collect();
            let wants = |(pattern, place): &(&Pattern, Place)| {
                steps.take(1);
                // Created 1, changed 2, deleted 3: bits 1, 2 and 4.
                let bit = 1 << (*kind as u64 - 1);
                pattern.kinds & bit != 0 && place.takes(&pattern.glob, &path, steps)
            };
            steps.none() || patterns.iter().any(wants)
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
    fn takes(&self, glob: &Glob, path: &[&[char]], steps: &Steps) -> bool {
        let (Self::Above(down) | Self::In(down)) = self;
        steps.take(down.len());
        let down = down.iter().map(Vec::as_slice);
        match self {
            Self::Above(_) => {
                let path: Vec<&[char]> = down.chain(path.iter().copied()).collect();
                glob.takes(&path, steps)
            }
            Self::In(_) => {
                let (above, path) = path.split_at(path.len().min(down.len()));
                down.eq(above.iter().copied()) && glob.takes(path, steps)
            }
        }
    }
}

/// The names of `path`, a relative one.
fn names(path: &Path) -> Vec<Vec<char>> {
    let names = path.iter().map(|name| name.to_string_lossy());
    names.map(|name| name.chars().collect()).collect()
}

impl Pattern {
    /// What it keeps in memory.
    fn size(&self) -> usize {
        let base = self.base.as_ref().map(|base| base.as_os_str().len());
        base.unwrap_or_default() + self.glob.size()
    }
}

/// A `FileSystemWatcher`: its `globPattern`, a text (from the worktree, or a whole path) or
/// `{baseUri, pattern}`, and its `kind`. `None` when it is of no file on this disk (another URI);
/// refused past the limits, or past what `room` has.
fn pattern(watcher: &Value, room: &mut Room) -> Result<Option<Pattern>, &'static str> {
    const LONG: &str = "a pattern of files is too long";
    let glob = &watcher["globPattern"];
    let base = &glob["baseUri"];
    // A folder's URI, or a workspace folder with it.
    let base = base.as_str().or_else(|| base["uri"].as_str());
    let Some(text) = glob.as_str().or_else(|| glob["pattern"].as_str()) else {
        return Ok(None);
    };
    if text.len().max(base.map_or(0, str::len)) > PATTERN_TEXT {
        return Err(LONG);
    }
    let base = match base.map(lsp::path) {
        Some(None) => return Ok(None),
        Some(folder) => folder,
        None => text.starts_with('/').then(|| PathBuf::from("/")),
    };
    let glob = Glob::read(text, room).ok_or(LONG)?;
    let kept = base.as_ref().map_or(0, |base| base.as_os_str().len());
    spend(&mut room.kept, kept).ok_or(LONG)?;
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

    /// Tells `worktree`'s servers of its changes until it is dropped. While it cannot be watched
    /// (git fails, macOS gives no events) it is tried again every [`super::Config::watch_again`],
    /// and the files written since the first try are told of then.
    async fn watch(self, worktree: String) {
        let since = SystemTime::now() - DISK_CLOCK;
        let mut logged = false;
        loop {
            let started = tokio::task::block_in_place(|| {
                let (root, plain) = (self.host().tree)(&worktree)?;
                Disk::new(&root, plain.as_deref(), since)
            });
            match started {
                Ok((mut disk, late)) => {
                    self.tell(&worktree, disk.root(), &late, MATCHING);
                    while disk.changed().await.is_ok() {
                        let changes = tokio::task::block_in_place(|| disk.changes());
                        self.tell(&worktree, disk.root(), &changes, MATCHING);
                        // As the files panel's: stays stoppable even if a wait returned at once
                        // every time.
                        tokio::task::yield_now().await;
                    }
                }
                Err(err) => {
                    if !std::mem::replace(&mut logged, true) {
                        eprintln!("hive: cannot watch {worktree} for its language servers: {err}");
                    }
                }
            }
            tokio::time::sleep(self.inner.config.watch_again).await;
        }
    }

    /// Tells each of `worktree`'s servers of those of `changes` it registered, matched in at most
    /// `steps` steps for all of them, and asks those that serve diagnostics for the open files'
    /// again: a file changed on disk may have changed them. (`real`: the worktree, resolved.)
    fn tell(&self, worktree: &str, real: &Path, changes: &[Change], steps: u64) {
        let root = Path::new(worktree);
        // Matched outside the lock, and off the runtime's workers: a branch switched changes
        // thousands, and the patterns are the servers'.
        let servers: Vec<(Key, Arc<Running>, Arc<Watches>)> = (self.state().servers.iter())
            .filter(|((w, _), s)| w == worktree && !s.watches.is_empty())
            .filter_map(|(key, s)| Some((key.clone(), s.running.clone()?, s.watches.clone())))
            .collect();
        // One server's patterns take nothing of another's share.
        let share = steps / servers.len().max(1) as u64;
        let mut told = BTreeSet::new();
        tokio::task::block_in_place(|| {
            for (key, running, watches) in servers {
                let steps = Steps::new(share);
                for some in (watches.wanted((root, real), changes, &steps)).chunks(CHANGES) {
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
        });
        let mut state = self.state();
        for key in told {
            self.repull(&mut state, &key);
        }
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests;

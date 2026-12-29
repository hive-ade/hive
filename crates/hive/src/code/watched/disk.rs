//! What changed on disk in a worktree, file by file, from the files panel's own watcher
//! ([`files::Watcher`]): what git ignores is left out as it is there, a burst is one answer, and
//! each file is told of once, by what it is now against what it was at the last answer. Every file
//! git lists is followed, not only those the app is sent ([`Watcher::whole`]); past 500,000 files,
//! or 32 MiB of names, the list is cut, and what is not in it is then followed only once it was seen there:
//! it is never taken for gone, nor what comes into the list for new.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::files::{FOLDED, Listing, Touched, Watcher, key};
use crate::paths::canonical;

/// How a file changed, as LSP numbers it (`FileChangeType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Created = 1,
    Changed = 2,
    Deleted = 3,
}

/// A file (relative to the worktree, `/`-separated) and how it changed.
pub type Change = (String, Kind);

/// A file as it was last seen: another one means its contents may have changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    bytes: u64,
    modified: Option<SystemTime>,
    /// Its inode and when it last changed in any way (Unix).
    node: (u64, i64, i64),
}

impl Stamp {
    /// The file or link at `path` (a link's own, never its target's); `None` when none is there.
    fn of(path: &Path) -> Option<Self> {
        let meta = path.symlink_metadata().ok().filter(|m| !m.is_dir())?;
        #[cfg(unix)]
        let node = {
            use std::os::unix::fs::MetadataExt;
            (meta.ino(), meta.ctime(), meta.ctime_nsec())
        };
        #[cfg(windows)]
        let node = (0, 0, 0);
        Some(Self {
            bytes: meta.len(),
            modified: meta.modified().ok(),
            node,
        })
    }
}

/// A worktree's files as last seen, and what tells of their changes.
pub struct Disk {
    root: PathBuf,
    watcher: Watcher,
    /// The files there, by the name each is compared by ([`key`]): as it is called, and as it was.
    known: BTreeMap<String, (String, Stamp)>,
    /// Two names that differ in case alone are one file's.
    folded: bool,
    /// The last listing failed: the next answer looks at everything.
    again: bool,
    /// Nothing was answered yet: what is named and is not there went while this started.
    starting: bool,
}

impl Disk {
    /// Watches the worktree at `root` (`plain` as [`Watcher::plain`] takes it), and the files
    /// written at `since` or later, which it may have missed while it started. Blocks on git; must
    /// run inside the runtime.
    pub fn new(
        root: &Path,
        plain: Option<&Path>,
        since: SystemTime,
    ) -> io::Result<(Self, Vec<Change>)> {
        let mut watcher = match plain {
            Some(plain) => Watcher::plain(root, plain)?,
            None => Watcher::new(root)?,
        };
        watcher.whole();
        // Kept from now on.
        watcher.touched();
        let listing = list(&mut watcher)?;
        let mut disk = Self {
            root: watcher.root().to_owned(),
            watcher,
            known: BTreeMap::new(),
            folded: FOLDED,
            again: false,
            starting: false,
        };
        disk.look(&Touched::default(), Some(listing));
        disk.starting = true;
        let late = |stamp: &Stamp| stamp.modified.is_some_and(|at| at >= since);
        let late = disk.known.values().filter(|(_, stamp)| late(stamp));
        // One made since is told of as both: it may have taken another's place, and a server may
        // have registered for either alone.
        let made = |name: &String| {
            let meta = disk.root.join(name).symlink_metadata();
            meta.is_ok_and(|meta| meta.created().is_ok_and(|at| at >= since))
        };
        let kinds = |name: &String| match made(name) {
            true => vec![Kind::Created, Kind::Changed],
            false => vec![Kind::Changed],
        };
        let late = late.flat_map(|(name, _)| kinds(name).into_iter().map(|k| (name.clone(), k)));
        let late = late.collect();
        Ok((disk, late))
    }

    /// The worktree, resolved.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Waits until something changed and the burst is over ([`Watcher::changed`]).
    pub async fn changed(&mut self) -> io::Result<()> {
        self.watcher.changed().await
    }

    /// What changed since the last answer, by name. Blocks on the disk, and on git when what is
    /// listed may have changed.
    pub fn changes(&mut self) -> Vec<Change> {
        let mut touched = self.watcher.touched();
        touched.any |= std::mem::take(&mut self.again);
        // A write to a file that is there and stays changes nothing git lists, but for the files
        // that say what it ignores.
        let written = |path: &String| {
            let there = self.known.contains_key(&key(path, self.folded));
            let ignores = path.rsplit('/').next() == Some(".gitignore");
            there && !ignores && Stamp::of(&self.root.join(path)).is_some()
        };
        let same = !touched.any && !touched.git && touched.paths.iter().all(written);
        let listing = match same {
            true => None,
            false => match list(&mut self.watcher) {
                Ok(listing) => Some(listing),
                // The worktree is gone, or git cannot tell now.
                Err(_) => {
                    self.again = true;
                    return Vec::new();
                }
            },
        };
        self.look(&touched, listing)
    }

    /// Looks at the files that may have changed: `touched`'s, those in its folders, and those
    /// that came to or left `listing` (`None`: what is listed is what it was).
    fn look(&mut self, touched: &Touched, listing: Option<Listing>) -> Vec<Change> {
        let starting = std::mem::take(&mut self.starting);
        let named: BTreeMap<String, &String> = (touched.paths.iter())
            .map(|path| (key(path, self.folded), path))
            .collect();
        let mut keys: BTreeSet<String> = BTreeSet::new();
        for key in named.keys() {
            keys.extend((starting || self.known.contains_key(key)).then(|| key.clone()));
            let folder = format!("{key}/");
            let inside = self.known.range(folder.clone()..);
            let inside = inside.take_while(|(key, _)| key.starts_with(&folder));
            keys.extend(inside.map(|(key, _)| key.clone()));
        }
        // Cut, a list says nothing of what is not in it.
        let cut = listing.as_ref().is_some_and(|listing| listing.truncated);
        let listed: Option<BTreeMap<String, String>> = listing.map(|listing| {
            let files = listing.files.into_iter();
            files.map(|name| (key(&name, self.folded), name)).collect()
        });
        if let Some(listed) = &listed {
            let known = self.known.keys();
            let left = known.filter(|key| touched.any || !listed.contains_key(*key));
            keys.extend(left.cloned());
            // One touched and not known came, as did one that is called otherwise now.
            let as_known = |key: &str, name: &String| {
                let known = self.known.get(key);
                known.is_some_and(|(known, _)| known == name)
            };
            let came = listed.iter();
            let came = came.filter(|(key, name)| touched.any || !as_known(key, name));
            keys.extend(came.map(|(key, _)| key.clone()));
        }
        let mut changes = Vec::new();
        for key in keys {
            let before = self.known.remove(&key);
            let lists = listed.as_ref().is_none_or(|l| l.contains_key(&key));
            let lists = lists || (cut && before.is_some());
            let names = [
                before.as_ref().map(|(name, _)| name),
                listed.as_ref().and_then(|listed| listed.get(&key)),
                named.get(&key).copied(),
            ];
            let name = self.called(names.into_iter().flatten());
            let now = Stamp::of(&self.root.join(&name));
            let is = |kind: Kind| vec![(name.clone(), kind)];
            changes.extend(match (before, now) {
                (Some((old, _)), None) => vec![(old, Kind::Deleted)],
                // Named, and nothing there: a folder is.
                (None, None) if starting && named.contains_key(&key) && self.gone(&name) => {
                    is(Kind::Deleted)
                }
                (None, None) => Vec::new(),
                // Ignored from now on: still there, and no longer told of.
                (_, Some(_)) if !lists => Vec::new(),
                // It may have been there all along, past the end of the list.
                (None, Some(_)) if cut && !touched.any && !within(&named, &key) => Vec::new(),
                (None, Some(_)) => is(Kind::Created),
                (Some((old, _)), Some(_)) if old != name => {
                    vec![(old, Kind::Deleted), (name.clone(), Kind::Created)]
                }
                (Some((_, before)), Some(now)) if before != now => is(Kind::Changed),
                (Some(_), Some(_)) => Vec::new(),
            });
            if let Some(now) = now.filter(|_| lists) {
                self.known.insert(key, (name, now));
            }
        }
        changes
    }

    /// Whether nothing is at `name`.
    fn gone(&self, name: &str) -> bool {
        self.root.join(name).symlink_metadata().is_err()
    }

    /// Which of `names`, one file's that may differ in case, the disk calls it by; the first when
    /// there is one alone, or none is it (the file is gone, or the disk writes its accents
    /// otherwise).
    fn called<'n>(&self, names: impl Iterator<Item = &'n String>) -> String {
        let names: Vec<&String> = names.collect();
        let same = names.windows(2).all(|two| two[0] == two[1]);
        let is = |name: &&&String| {
            let path = self.root.join(name);
            !same && canonical(&path).is_ok_and(|real| real == path)
        };
        let own = names.iter().find(is).or(names.first());
        own.map(|name| (*name).clone()).unwrap_or_default()
    }
}

/// `watcher`'s list, made again (twice at most) while the last one began to watch a folder.
fn list(watcher: &mut Watcher) -> io::Result<Listing> {
    let mut lists = 0;
    loop {
        let listing = watcher.list()?;
        lists += 1;
        if lists == 3 || !watcher.began() {
            return Ok(listing);
        }
    }
}

/// Whether `named` names the file `key`, or a folder it is in.
fn within(named: &BTreeMap<String, &String>, key: &str) -> bool {
    let above = key.match_indices('/').map(|(end, _)| &key[..end]);
    above.chain([key]).any(|path| named.contains_key(path))
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests;

//! What changed on disk in a worktree, file by file, from the files panel's own watcher
//! ([`files::Watcher`]): what git ignores is left out as it is there, a burst is one answer, and
//! each file is told of once, by what it is now against what it was at the last answer.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::files::{Listing, Touched, Watcher, compared};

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
    /// The files there, by [`compared`] name: as git names each, and as it was.
    known: BTreeMap<String, (String, Stamp)>,
    /// The last listing failed: the next answer looks at everything.
    again: bool,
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
        // Kept from now on.
        watcher.touched();
        let listing = watcher.list()?;
        let mut disk = Self {
            root: watcher.root().to_owned(),
            watcher,
            known: BTreeMap::new(),
            again: false,
        };
        disk.look(&Touched::default(), Some(listing));
        let late = |stamp: &Stamp| stamp.modified.is_some_and(|at| at >= since);
        let late = disk.known.values().filter(|(_, stamp)| late(stamp));
        let late = late.map(|(name, _)| (name.clone(), Kind::Changed));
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
            let there = self.known.contains_key(&compared(path));
            let ignores = path.rsplit('/').next() == Some(".gitignore");
            there && !ignores && Stamp::of(&self.root.join(path)).is_some()
        };
        let same = !touched.any && !touched.git && touched.paths.iter().all(written);
        let listing = match same {
            true => None,
            false => match self.watcher.list() {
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
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for path in &touched.paths {
            let key = compared(path);
            if let Some((name, _)) = self.known.get(&key) {
                names.insert(key.clone(), name.clone());
            }
            let folder = format!("{key}/");
            let inside = self.known.range(folder.clone()..);
            let inside = inside.take_while(|(key, _)| key.starts_with(&folder));
            names.extend(inside.map(|(key, (name, _))| (key.clone(), name.clone())));
        }
        let listed: Option<BTreeMap<String, String>> = listing.map(|listing| {
            let files = listing.files.into_iter();
            files.map(|name| (compared(&name), name)).collect()
        });
        if let Some(listed) = &listed {
            let known = self.known.iter().map(|(key, (name, _))| (key, name));
            let all = touched.any;
            names.extend(
                (known.filter(|(key, _)| all || !listed.contains_key(*key)))
                    .chain(listed.iter().filter(|(key, _)| {
                        // One touched and not known came.
                        all || !self.known.contains_key(*key)
                    }))
                    .map(|(key, name)| (key.clone(), name.clone())),
            );
        }
        let mut changes = Vec::new();
        for (key, name) in names {
            let now = Stamp::of(&self.root.join(&name));
            let lists = listed.as_ref().is_none_or(|l| l.contains_key(&key));
            let before = self.known.remove(&key);
            let kind = match (&before, now) {
                (Some(_), None) => Some(Kind::Deleted),
                (None, None) => None,
                // Ignored from now on: still there, and no longer told of.
                (_, Some(_)) if !lists => None,
                (None, Some(_)) => Some(Kind::Created),
                (Some((_, before)), Some(now)) => (*before != now).then_some(Kind::Changed),
            };
            if let Some(now) = now.filter(|_| lists) {
                self.known.insert(key, (name.clone(), now));
            }
            changes.extend(kind.map(|kind| (name, kind)));
        }
        changes
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests;

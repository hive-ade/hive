//! What a side changed, and what of it may conflict with another's ([`super`]).

use std::hash::{DefaultHasher, Hasher as _};

use super::{NAME, Since};

/// The files that differ between two commits.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Diff {
    /// Sorted by path.
    pub(super) changes: Vec<Change>,
    // Sorted hashes ([`hashed`]): of the paths, of the folders they are in, of the folders a file
    // was added in, and, when files were added too, of those a file was deleted from.
    pub(super) paths: Vec<u64>,
    pub(super) folders: Vec<u64>,
    pub(super) added: Vec<u64>,
    pub(super) emptied: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) path: Vec<u8>,
    /// Its size before and after, when it was there.
    pub(super) was: Option<u64>,
    pub(super) now: Option<u64>,
    /// Added or deleted, and the same content was not deleted or added elsewhere: git reads it to
    /// tell whether it was renamed.
    pub(super) read: bool,
}

/// A path's hash, or a commit's.
pub(super) fn hashed(name: &[u8]) -> u64 {
    prefixes(name).1
}

/// The hashes of every folder `path` is in, the worktree's own (`""`) first, and `path`'s own:
/// each byte is read once, however deep.
pub(super) fn prefixes(path: &[u8]) -> (Vec<u64>, u64) {
    let mut hasher = DefaultHasher::new();
    let mut folders = vec![hasher.finish()];
    for (i, part) in path.split(|&b| b == b'/').enumerate() {
        if i > 0 {
            folders.push(hasher.finish());
            hasher.write(b"/");
        }
        hasher.write(part);
    }
    (folders, hasher.finish())
}

pub(super) fn sorted(mut hashes: Vec<u64>) -> Vec<u64> {
    hashes.sort_unstable();
    hashes.dedup();
    hashes
}

/// Whether two sorted lists have an item in common.
pub(super) fn meet(one: &[u64], other: &[u64]) -> bool {
    one.iter().any(|item| other.binary_search(item).is_ok())
}

impl Diff {
    pub(super) fn new(mut changes: Vec<Change>) -> Self {
        changes.sort_by(|one, other| one.path.cmp(&other.path));
        let mut diff = Self::default();
        // A renamed folder is files deleted in one place and added in another.
        let any_added = changes.iter().any(|c| c.was.is_none());
        for change in &changes {
            let (folders, path) = prefixes(&change.path);
            diff.paths.push(path);
            diff.folders.extend(&folders[1..]);
            if change.was.is_none() {
                diff.added.extend(&folders);
            }
            if change.now.is_none() && any_added {
                diff.emptied.extend(&folders);
            }
        }
        Self {
            changes,
            paths: sorted(diff.paths),
            folders: sorted(diff.folders),
            added: sorted(diff.added),
            emptied: sorted(diff.emptied),
        }
    }

    pub(super) fn change(&self, path: &[u8]) -> Option<&Change> {
        let at = self.changes.binary_search_by(|c| c.path[..].cmp(path));
        at.ok().map(|at| &self.changes[at])
    }

    /// Whether merging `self` and `other` may conflict: a file both changed, a file of one that
    /// is a folder of the other's, or a file added in a folder the other may have renamed. A
    /// renamed file is its old name deleted, so an edit of that is a file both changed.
    pub(super) fn may_conflict(&self, other: &Self) -> bool {
        meet(&self.paths, &other.paths)
            || meet(&self.paths, &other.folders)
            || meet(&self.folders, &other.paths)
            || self.moved(other)
    }

    /// Whether one added a file in a folder the other may have renamed.
    pub(super) fn moved(&self, other: &Self) -> bool {
        meet(&self.added, &other.emptied) || meet(&self.emptied, &other.added)
    }

    /// Whether a file both changed is gone from one: its other name may be any of those that one
    /// added.
    pub(super) fn renamed(&self, other: &Self) -> bool {
        self.changes.iter().any(|ours| {
            let theirs = other.change(&ours.path);
            theirs.is_some_and(|theirs| ours.now.is_none() || theirs.now.is_none())
        })
    }

    /// Whether `main`, what the main branch changed since `self` left it, may have renamed
    /// something `self` changed, or a folder it added a file in.
    pub(super) fn strayed(&self, main: &Self) -> bool {
        let mut gone = main.changes.iter().filter(|c| c.now.is_none());
        gone.any(|c| self.change(&c.path).is_some()) || meet(&self.added, &main.emptied)
    }

    /// The bytes git would read to merge `self` and `other`, both from one commit: the largest
    /// file to merge (one both changed), and all of them with those only added or deleted, which
    /// are compared with each other to find the renamed ones.
    pub(super) fn weight(&self, other: &Self) -> (u64, u64) {
        let mut merged: Vec<u64> = Vec::new();
        for ours in &self.changes {
            if let Some(theirs) = other.change(&ours.path) {
                merged.extend([ours.was, ours.now, theirs.now].into_iter().flatten());
            }
        }
        let mut compared: Vec<u64> = Vec::new();
        for diff in [self, other] {
            let read = diff.changes.iter().filter(|c| c.read);
            let (added, gone): (Vec<_>, Vec<_>) = read.partition(|c| c.was.is_none());
            if !added.is_empty() && !gone.is_empty() {
                compared.extend(added.iter().chain(&gone).filter_map(|c| c.was.or(c.now)));
            }
        }
        let largest = merged.iter().copied().max().unwrap_or(0);
        let all = merged.iter().chain(&compared);
        (largest, all.fold(0, |all, &size| all.saturating_add(size)))
    }

    /// What it costs to keep, in bytes ([`Limits::names`]).
    pub(super) fn held(&self) -> usize {
        self.changes.iter().map(|c| c.path.len() + NAME).sum()
    }
}

impl Since {
    /// Whether merging the side with `other` may conflict, but for what the main branch brought
    /// one of them. False only when neither has a commit of the other's.
    pub(super) fn suspects(&self, other: &Self) -> bool {
        let apart = self.base != other.base;
        meet(&self.own, &other.own)
            || self.diff.may_conflict(&other.diff)
            || (apart && (self.strayed || other.strayed))
    }

    /// [`Answer::apart`].
    pub(super) fn apart(&self, other: &Self) -> bool {
        self.base != other.base
            && !self.strayed
            && !other.strayed
            && !meet(&self.own, &other.own)
            && !self.diff.moved(&other.diff)
            && !self.diff.renamed(&other.diff)
    }
}

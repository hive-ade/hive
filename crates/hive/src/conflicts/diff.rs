//! What a side changed, and what of it may conflict with another's ([`super`]).

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hasher as _};

use super::{HASH, NAME, Since};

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
    /// Added or deleted, and no file of the same content deleted or added is left to pair it with:
    /// git reads it to tell whether it was renamed.
    pub(super) read: bool,
}

/// What is too large of a merge that may be tried ([`Diff::weighed`]).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Weighed<'a> {
    /// The files both changed with a version over the limit, and the names they may have been
    /// renamed to: git is told not to merge their contents.
    pub(super) large: Vec<&'a [u8]>,
    /// One side added a file over the limit: in a folder the other renamed, git would merge it
    /// under a name nobody can tell beforehand.
    pub(super) large_added: bool,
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
    pub(super) fn of(mut changes: Vec<Change>) -> Self {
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

    /// The folders the other side may have renamed with everything in them, by what it deleted,
    /// and that `self` added a file in. Never the worktree's own: git moves nothing out of it.
    pub(super) fn added_in<'a>(&'a self, other: &Self) -> HashSet<&'a [u8]> {
        let added = self.changes.iter().filter(|c| c.was.is_none());
        let folders = added.flat_map(|c| {
            let ends = c.path.iter().enumerate().filter(|(_, b)| **b == b'/');
            let hashes = prefixes(&c.path).0.into_iter().skip(1);
            ends.map(|(end, _)| &c.path[..end]).zip(hashes)
        });
        let emptied = |hash: &u64| other.emptied.binary_search(hash).is_ok();
        let folders = folders.filter(|(_, hash)| emptied(hash));
        folders.map(|(folder, _)| folder).collect()
    }

    /// The files `self` changed that `main`, what the main branch changed since `self` left it,
    /// deleted or renamed ([`hashed`], sorted).
    pub(super) fn gone(&self, main: &Self) -> Vec<u64> {
        let gone = main.changes.iter().filter(|c| c.now.is_none());
        let gone = gone.filter(|c| self.change(&c.path).is_some());
        sorted(gone.map(|c| hashed(&c.path)).collect())
    }

    /// The bytes git would read to merge `self` and `other`, both from one commit: the files both
    /// changed, and those only added or deleted, which are compared with each other to find the
    /// renamed ones.
    pub(super) fn weight(&self, other: &Self) -> u64 {
        let mut sizes: Vec<u64> = Vec::new();
        for ours in &self.changes {
            if let Some(theirs) = other.change(&ours.path) {
                sizes.extend([ours.was, ours.now, theirs.now].iter().flatten());
            }
        }
        for diff in [self, other] {
            let read = diff.changes.iter().filter(|c| c.read);
            let (added, gone): (Vec<_>, Vec<_>) = read.partition(|c| c.was.is_none());
            if !added.is_empty() && !gone.is_empty() {
                sizes.extend(added.iter().chain(&gone).filter_map(|c| c.was.or(c.now)));
            }
        }
        sizes.into_iter().fold(0, u64::saturating_add)
    }

    /// What of merging `self` and `other` is larger than `most`, the largest file whose contents
    /// are to be merged; `None` when it is more than `all` bytes ([`Diff::weight`]).
    pub(super) fn weighed<'a>(
        &'a self,
        other: &'a Self,
        most: u64,
        all: u64,
    ) -> Option<Weighed<'a>> {
        if self.weight(other) > all {
            return None;
        }
        let over = |ours: &&Change| {
            let theirs = other.change(&ours.path);
            let versions = |theirs: &Change| ours.was.max(ours.now).max(theirs.now);
            theirs.is_some_and(|theirs| versions(theirs) > Some(most))
        };
        let both = self.changes.iter().filter(over).map(|c| &c.path[..]);
        let names = self.renamed(other, most).into_iter();
        let names = names.chain(other.renamed(self, most));
        let mut large: Vec<_> = both.chain(names).collect();
        large.sort_unstable();
        large.dedup();
        let mut added = self.added().chain(other.added());
        Some(Weighed {
            large_added: added.any(|c| c.now > Some(most)),
            large,
        })
    }

    fn added(&self) -> impl Iterator<Item = &Change> {
        self.changes.iter().filter(|c| c.was.is_none())
    }

    /// The files `self` added that may be another name of one both changed and it deleted,
    /// when a version of either is over `most`. Git takes a file for a renamed one when half of
    /// the larger is the same: it is at least half as large, and at most twice.
    fn renamed<'a>(&'a self, other: &Self, most: u64) -> Vec<&'a [u8]> {
        let gone = self.changes.iter().filter(|c| c.now.is_none());
        // The size of the file it deleted, and the other's.
        let gone = gone.filter_map(|c| Some((c.was?, other.change(&c.path)?.now.unwrap_or(0))));
        let gone: Vec<(u64, u64)> = gone.collect();
        let over = |&&(was, theirs): &&(u64, u64)| was.max(theirs) > most;
        // Few, as what a merge reads has a bound.
        let large: Vec<(u64, u64)> = gone.iter().filter(over).copied().collect();
        let may = |size: u64| {
            let from = if size > most { &gone } else { &large };
            let mut from = from.iter().map(|&(was, _)| was);
            from.any(|was| size.min(was) >= size.max(was) / 2)
        };
        let added = self.added().filter(|c| c.now.is_some_and(may));
        added.map(|c| &c.path[..]).collect()
    }

    /// What it costs to keep, in bytes ([`super::Limits::names`]).
    pub(super) fn held(&self) -> usize {
        let names: usize = self.changes.iter().map(|c| c.path.len() + NAME).sum();
        let hashes = [&self.paths, &self.folders, &self.added, &self.emptied];
        names + hashes.map(|hashes| hashes.len()).iter().sum::<usize>() * HASH
    }
}

impl Since {
    /// What it costs to keep, in bytes ([`super::Limits::names`]).
    pub(super) fn held(&self) -> usize {
        let large = self.main.as_ref().ok().and_then(Option::as_ref);
        let hashes = (self.own.len() + self.gone.len()) * HASH;
        self.diff.held() + hashes + large.map_or(0, |large| super::held(large))
    }

    /// Whether merging the side with `other` may conflict, but for what the main branch brought
    /// one of them. False only when neither has a commit of the other's.
    pub(super) fn suspects(&self, other: &Self) -> bool {
        let apart = self.base != other.base;
        meet(&self.own, &other.own)
            || self.diff.may_conflict(&other.diff)
            || (apart && (self.strayed || other.strayed))
    }

    /// Whether the side only edited `file` where it is, and the main branch has it there still.
    fn edited(&self, file: &[u8]) -> bool {
        let in_place = |c: &Change| c.was.is_some() && c.now.is_some();
        self.diff.change(file).is_some_and(in_place)
            && self.gone.binary_search(&hashed(file)).is_err()
    }

    /// Whether, in a merge of the two, a conflict on `file` can only be between what this side did
    /// to it and what the main branch brought the other. Decided file by file: only this one
    /// changed it, where it is, and nothing the other changed has another name now. In doubt,
    /// false. The two left the main branch at different commits and share none of their own
    /// ([`Since::apart`]).
    pub(super) fn alone(&self, other: &Self, file: &[u8]) -> bool {
        self.edited(file) && other.diff.change(file).is_none() && other.gone.is_empty()
    }

    /// Whether the main branch may have brought one of them what the other has not.
    pub(super) fn apart(&self, other: &Self) -> bool {
        self.base != other.base && !meet(&self.own, &other.own)
    }
}

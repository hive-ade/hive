//! What restores replaced (37.13): for each restore, a folder with every file it changed, byte
//! for byte, as it was before and as the restore left it, so an Undo gives the first back and can
//! tell that nobody changed the second. Apart from the turns: git is not involved (a tree does
//! not hold a file's own bytes), nothing of the repository's can prune them, and they never count
//! among the turns kept.
//!
//! `<store>/saves/<worktree's key>/<id>/`: `<i>.before` and `<i>.after` (a link's is where it
//! points), and `files.json`, written last, all of it on the disk before the first file is
//! changed: a folder without it is a restore that never began. `done`, there and empty by then,
//! tells how far it went: a [`STEP`] for each file changed, in order, and an [`END`] once it is
//! over, whole or stopped. Without that end Hive was stopped meanwhile, and without `done` one of
//! these could not be noted: the files themselves tell the rest ([`Save::changed`]).
//!
//! These may be the only copy of the user's bytes, so they go by their age, by the caps or with
//! the worktree removed in Hive: never because a folder is missing or something cannot be read.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hive_protocol::{SavedFiles, TurnFiles};
use serde::{Deserialize, Serialize};

use super::disk::Disk;
use super::{AGE_MS, NAME_CHARS, TURN_FILES};
use crate::git::read_limited;

/// The restores kept per worktree.
pub(super) const KEEP: usize = 20;
/// The most bytes kept of the restores of one worktree, but always its last one.
pub(super) const SIZE_CAP: u64 = 1 << 30;
/// Most bytes of a `files.json`.
const LIST_LIMIT: u64 = 64 << 20;
const LIST: &str = "files.json";
const DONE: &str = "done";
const STEP: u8 = b'.';
const END: u8 = b'!';
/// The worktree a folder of saves is of, in it.
const WORKTREE: &str = "worktree";

/// A file as a restore found or left it; its bytes are beside the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    /// Its permission bits (0 for a link).
    pub perm: u32,
    /// A symbolic link.
    pub link: bool,
}

/// A file a restore changed; `None`: it was not there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Saved {
    pub path: String,
    pub before: Option<Kept>,
    pub after: Option<Kept>,
}

/// One restore's list, and how far it went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Save {
    pub made_ms: u64,
    /// It was the undo of another.
    pub undo: bool,
    pub files: Vec<Saved>,
    /// How many of them, from the first, were changed; `None`: that could not be noted.
    #[serde(skip)]
    pub done: Option<usize>,
    /// It ended or stopped by itself, so `done` is all.
    #[serde(skip)]
    pub ended: bool,
}

/// What a file is now, against what a restore's save tells of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Now {
    /// As it was before the restore.
    Before,
    /// As the restore left it.
    After,
    /// Neither: changed since.
    Other,
}

impl Save {
    /// Whether the restore changed its file `i`, which is `now`, or may have: past those noted,
    /// one that is as the restore leaves it, and one that is neither that nor as it was, where
    /// the restore may have been. That is the next one when Hive was stopped in the middle, any
    /// when a change could not be noted.
    pub fn changed(&self, i: usize, now: Now) -> bool {
        match self.done {
            Some(done) if i < done => true,
            Some(_) if self.ended => false,
            Some(done) if i > done => now == Now::After,
            _ => now != Now::Before,
        }
    }
}

/// The saved bytes of file `i` of the restore kept in `dir`, before it or after it.
pub(super) fn before(dir: &Path, i: usize) -> PathBuf {
    dir.join(format!("{i}.before"))
}

pub(super) fn after(dir: &Path, i: usize) -> PathBuf {
    dir.join(format!("{i}.after"))
}

/// A new folder of `saves` (the worktree `id`'s) for a restore made at `now_ms`: its id, never
/// one given before, and its path.
pub(super) fn create(saves: &Path, id: &str, now_ms: u64) -> io::Result<(u64, PathBuf)> {
    folder(saves)?;
    crate::wrapper::write_atomic(&saves.join(WORKTREE), id.as_bytes(), 0o600)?;
    let last = ids(saves)?.into_iter().max().unwrap_or(0);
    let id = now_ms.max(last.saturating_add(1));
    let dir = saves.join(id.to_string());
    folder(&dir)?;
    Ok((id, dir))
}

/// The ids of the restores in `saves`, whole or not; none without the folder.
pub(super) fn ids(saves: &Path) -> io::Result<Vec<u64>> {
    let entries = match std::fs::read_dir(saves) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?.collect::<io::Result<Vec<_>>>()?,
    };
    let id = |e: std::fs::DirEntry| e.file_name().to_str()?.parse().ok();
    Ok(entries.into_iter().filter_map(id).collect())
}

/// Writes the list of the restore kept in `dir`, once it is on the disk with all it names: from
/// now on it can be undone, whatever happens.
pub(super) fn write(dir: &Path, save: &Save) -> io::Result<()> {
    crate::mode::create(File::options().write(true).create_new(true), 0o600)
        .open(dir.join(DONE))?;
    for entry in std::fs::read_dir(dir)? {
        // Enough for each: the last one here has the disk write all it was given before.
        nix::unistd::fsync(File::open(entry?.path())?)?;
    }
    // Not there under its name until it is whole.
    let new = dir.join("files.tmp");
    let mut options = File::options();
    let mut file = crate::mode::create(options.write(true).create_new(true), 0o600).open(&new)?;
    file.write_all(&serde_json::to_vec(save)?)?;
    file.sync_all()?;
    std::fs::rename(new, dir.join(LIST))?;
    // The names too, down from the store's folder.
    let folders = dir.ancestors().take(4);
    for folder in folders {
        File::open(folder)?.sync_all()?;
    }
    Ok(())
}

/// How far the restore kept in `dir` went, noted as it goes.
pub(super) struct Journal<'a> {
    dir: &'a Path,
    lost: bool,
}

impl<'a> Journal<'a> {
    pub fn new(dir: &'a Path) -> Self {
        Self { dir, lost: false }
    }

    /// One more file is changed.
    pub fn step(&mut self) {
        self.note(STEP);
    }

    /// The restore is over: it changes nothing more.
    pub fn end(mut self) {
        self.note(END);
    }

    /// A failure stops nothing, but a note missing would tell of too few files changed: none is
    /// kept then, and the files themselves tell all.
    fn note(&mut self, what: u8) {
        if self.lost {
            return;
        }
        let done = self.dir.join(DONE);
        let file = File::options().append(true).open(&done);
        self.lost = file.and_then(|mut file| file.write_all(&[what])).is_err();
        if self.lost {
            let _ = std::fs::remove_file(done);
        }
    }
}

/// The restore `id` kept in `saves`.
pub(super) fn read(saves: &Path, id: u64) -> io::Result<(PathBuf, Save)> {
    let dir = saves.join(id.to_string());
    let read = File::open(dir.join(LIST))
        .and_then(|file| read_limited(&mut &file, LIST_LIMIT))
        .and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
    let mut save: Save =
        read.map_err(|_| io::Error::other("What this restore replaced is no longer kept"))?;
    if let Ok(done) = std::fs::read(dir.join(DONE)) {
        save.done = Some(done.iter().filter(|&&b| b == STEP).count());
        save.ended = done.last() == Some(&END);
    }
    Ok((dir, save))
}

/// The restores kept in `saves`, the latest first.
pub(super) fn list(saves: &Path) -> Vec<SavedFiles> {
    let mut ids = ids(saves).unwrap_or_default();
    ids.sort_by_key(|&id| Reverse(id));
    let saved = |id| {
        let (_, save) = read(saves, id).ok()?;
        // Of one Hive was stopped in the middle of, the next may be changed too.
        let all = save.files.len();
        let changed = (save.done).map_or(all, |done| done + usize::from(!save.ended));
        let changed = &save.files[..changed.min(all)];
        let names = changed.iter().take(TURN_FILES);
        Some(SavedFiles {
            id,
            made_ms: save.made_ms,
            undo: save.undo,
            files: TurnFiles {
                total: changed.len() as u64,
                paths: names
                    .map(|f| crate::adapter::clip(&f.path, NAME_CHARS))
                    .collect(),
            },
        })
    };
    ids.into_iter().filter_map(saved).collect()
}

/// Drops from `saves` what is over the caps at `now_ms`, the latest kept whatever its size, and
/// the restores that never began; the folder goes once it has none. One whose list is there but
/// cannot be read is kept as the others: its id tells its age.
pub(super) fn trim(saves: &Path, now_ms: u64, size_cap: u64) {
    if let Err(err) = trimmed(saves, now_ms, size_cap) {
        eprintln!("hive: warning: cannot drop what old restores replaced: {err}");
    }
}

fn trimmed(saves: &Path, now_ms: u64, size_cap: u64) -> io::Result<()> {
    let mut ids = ids(saves)?;
    ids.sort_by_key(|&id| Reverse(id));
    let (mut kept, mut size) = (0, 0);
    for id in ids {
        let dir = saves.join(id.to_string());
        let list = dir.join(LIST).symlink_metadata();
        let began = !list.is_err_and(|err| err.kind() == io::ErrorKind::NotFound);
        size += bytes(&dir);
        let young = now_ms.saturating_sub(id) <= AGE_MS;
        if began && young && kept < KEEP && (kept == 0 || size <= size_cap) {
            kept += 1;
        } else {
            drop_dir(&dir);
        }
    }
    if kept == 0 {
        return drop_folder(saves);
    }
    Ok(())
}

/// Removes the folder of a worktree that holds no save.
fn drop_folder(saves: &Path) -> io::Result<()> {
    let _ = std::fs::remove_file(saves.join(WORKTREE));
    std::fs::remove_dir(saves)
}

/// The folders of `all`, a store's saves: each a worktree's.
fn worktrees(all: &Path) -> impl Iterator<Item = PathBuf> {
    let dirs = std::fs::read_dir(all).into_iter().flatten().flatten();
    dirs.map(|dir| dir.path())
}

/// [`trim`] for every worktree of `all`, whether it is there or not.
pub(super) fn sweep(all: &Path, now_ms: u64) {
    for saves in worktrees(all) {
        trim(&saves, now_ms, SIZE_CAP);
    }
    // Only when it is empty.
    let _ = std::fs::remove_dir(all);
}

/// Removes the file that a restore Hive was stopped in the middle of was writing beside the one it
/// was to replace, in every worktree of `all` that is there, and says how many others are left by
/// such a name: what Hive has nowhere else is not its to delete.
pub(super) fn tidy(all: &Path) {
    for (id, left) in tidied(all) {
        eprintln!(
            "hive: warning: a restore could not put back what changed meanwhile: it is in a \
             worktree as .hive-restore-{id}.tmp (files: {left})"
        );
    }
}

/// [`tidy`]: how many files each restore left, by its id.
pub(super) fn tidied(all: &Path) -> Vec<(u64, usize)> {
    let mut found = Vec::new();
    for saves in worktrees(all) {
        let Ok(worktree) = std::fs::read(saves.join(WORKTREE)) else {
            continue;
        };
        let Ok(disk) = Disk::open(Path::new(&crate::git::os_string(&worktree))) else {
            continue;
        };
        for id in ids(&saves).unwrap_or_default() {
            let Ok((dir, save)) = read(&saves, id) else {
                continue;
            };
            // The one it was at; any, when that could not be noted.
            let (at, most) = save.done.map_or((0, save.files.len()), |done| (done, 1));
            let most = if save.ended { 0 } else { most };
            for (i, file) in save.files.iter().enumerate().skip(at).take(most) {
                let _ = disk.clear(&file.path, id, &before(&dir, i), &after(&dir, i));
            }
            // One in each folder at most.
            let folder = |file: &Saved| file.path.rsplit_once('/').map(|(over, _)| over.to_owned());
            let folders: BTreeMap<_, _> = save.files.iter().map(|f| (folder(f), f)).collect();
            let left = folders.values().filter(|f| disk.beside(&f.path, id));
            match left.count() {
                0 => {}
                left => found.push((id, left)),
            }
        }
    }
    found
}

/// The saves in `from` are now the worktree `id`'s, in `to`, beside those that an earlier
/// worktree of that name left.
pub(super) fn rename(from: &Path, to: &Path, id: &str) -> io::Result<()> {
    let mut moving = ids(from)?;
    if moving.is_empty() {
        return Ok(());
    }
    moving.sort_unstable();
    folder(to)?;
    crate::wrapper::write_atomic(&to.join(WORKTREE), id.as_bytes(), 0o600)?;
    let mut there = ids(to)?;
    for id in moving {
        // One of these is free.
        let mut free = id..=id.saturating_add(there.len() as u64);
        let free = free.find(|id| !there.contains(id)).unwrap_or(id);
        std::fs::rename(from.join(id.to_string()), to.join(free.to_string()))?;
        there.push(free);
    }
    drop_folder(from)
}

fn folder(dir: &Path) -> io::Result<()> {
    crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(dir)
}

/// The bytes of the files in `dir`.
fn bytes(dir: &Path) -> u64 {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter_map(|f| f.metadata().ok())
        .map(|m| m.len())
        .sum()
}

pub(super) fn drop_dir(dir: &Path) {
    if let Err(err) = std::fs::remove_dir_all(dir) {
        eprintln!("hive: warning: cannot drop what a restore replaced: {err}");
    }
}

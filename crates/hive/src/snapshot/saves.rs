//! What restores replaced (37.13): for each restore, a folder with every file it changed, byte
//! for byte, as it was before and as the restore left it, so an Undo gives the first back and can
//! tell that nobody changed the second. Apart from the turns: git is not involved (a tree does
//! not hold a file's own bytes), nothing of the repository's can prune them, and they never count
//! among the turns kept.
//!
//! `<store>/saves/<worktree's key>/<id>/`: `<i>.before` and `<i>.after` (a link's is where it
//! points), and `files.json`, written last: a folder without it is a restore that never began.

use std::cmp::Reverse;
use std::io;
use std::path::{Path, PathBuf};

use hive_protocol::{SavedFiles, TurnFiles};
use serde::{Deserialize, Serialize};

use super::{AGE_MS, NAME_CHARS, TURN_FILES};
use crate::git::read_limited;

/// The restores kept per worktree.
pub(super) const KEEP: usize = 20;
/// The most bytes kept of the restores of one worktree, but always its last one.
pub(super) const SIZE_CAP: u64 = 1 << 30;
/// Most bytes of a `files.json`.
const LIST_LIMIT: u64 = 64 << 20;
const LIST: &str = "files.json";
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

/// One restore's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Save {
    pub made_ms: u64,
    pub files: Vec<Saved>,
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
    let folder = |dir: &Path| {
        crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(dir)
    };
    folder(saves)?;
    crate::wrapper::write_atomic(&saves.join(WORKTREE), id.as_bytes(), 0o600)?;
    let last = ids(saves).into_iter().max().unwrap_or(0);
    let id = now_ms.max(last.saturating_add(1));
    let dir = saves.join(id.to_string());
    folder(&dir)?;
    Ok((id, dir))
}

/// The ids of the restores in `saves`, whole or not.
fn ids(saves: &Path) -> Vec<u64> {
    let entries = std::fs::read_dir(saves).into_iter().flatten().flatten();
    entries
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect()
}

/// Writes the list of the restore kept in `dir`: from now on it can be undone.
pub(super) fn write(dir: &Path, save: &Save) -> io::Result<()> {
    crate::wrapper::write_atomic(&dir.join(LIST), &serde_json::to_vec(save)?, 0o600)
}

/// The restore `id` kept in `saves`.
pub(super) fn read(saves: &Path, id: u64) -> io::Result<(PathBuf, Save)> {
    let dir = saves.join(id.to_string());
    let read = std::fs::File::open(dir.join(LIST))
        .and_then(|file| read_limited(&mut &file, LIST_LIMIT))
        .and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
    let save =
        read.map_err(|_| io::Error::other("What this restore replaced is no longer kept"))?;
    Ok((dir, save))
}

/// The restores kept in `saves`, the latest first.
pub(super) fn list(saves: &Path) -> Vec<SavedFiles> {
    let mut ids = ids(saves);
    ids.sort_by_key(|&id| Reverse(id));
    let saved = |id| {
        let (_, save) = read(saves, id).ok()?;
        let names = save.files.iter().take(TURN_FILES);
        Some(SavedFiles {
            id,
            made_ms: save.made_ms,
            files: TurnFiles {
                total: save.files.len() as u64,
                paths: names
                    .map(|f| crate::adapter::clip(&f.path, NAME_CHARS))
                    .collect(),
            },
        })
    };
    ids.into_iter().filter_map(saved).collect()
}

/// Drops from `saves` what is over the caps at `now_ms`, the latest kept whatever its size, and
/// the restores that never began; a folder left with none goes.
pub(super) fn trim(saves: &Path, now_ms: u64, size_cap: u64) {
    let mut ids = ids(saves);
    ids.sort_by_key(|&id| Reverse(id));
    let (mut kept, mut size) = (0, 0);
    for id in ids {
        let dir = saves.join(id.to_string());
        let made = read(saves, id).ok().map(|(_, save)| save.made_ms);
        size += bytes(&dir);
        let young = made.is_some_and(|made| now_ms.saturating_sub(made) <= AGE_MS);
        if young && kept < KEEP && (kept == 0 || size <= size_cap) {
            kept += 1;
        } else {
            drop_dir(&dir);
        }
    }
    if kept == 0 {
        drop_dir(saves);
    }
}

/// [`trim`] for every worktree of `all`, a store's saves; one's that is gone go with it.
pub(super) fn sweep(all: &Path, now_ms: u64) {
    let dirs = std::fs::read_dir(all).into_iter().flatten().flatten();
    for saves in dirs.map(|dir| dir.path()) {
        let worktree = std::fs::read_to_string(saves.join(WORKTREE));
        if worktree.is_ok_and(|id| Path::new(&id).exists()) {
            trim(&saves, now_ms, SIZE_CAP);
        } else {
            drop_dir(&saves);
        }
    }
    // Only when it is empty.
    let _ = std::fs::remove_dir(all);
}

/// The saves in `from` are now the worktree `id`'s, in `to`.
pub(super) fn rename(from: &Path, to: &Path, id: &str) -> io::Result<()> {
    if !from.exists() {
        return Ok(());
    }
    std::fs::rename(from, to)?;
    crate::wrapper::write_atomic(&to.join(WORKTREE), id.as_bytes(), 0o600)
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

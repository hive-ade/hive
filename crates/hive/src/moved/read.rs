//! What [`super::find`] looks in, for the app's `get_moved` (37.16): the texts of the files a
//! worktree's changes list, read as the list and the diff read them. Generated files are left
//! out, and so is what the diff shows no text of (binary, over its size limit, a link).

use std::collections::HashSet;
use std::io::{self, Read};
use std::path::Path;
use std::time::SystemTime;

use hive_protocol::{Control, DiffBase, FileClass, FileStatus, LineSide, MovedBlock, MovedEnd};

use super::{Block, FILES, Place, TOO_MANY_FILES, Texts, find};
use crate::changes::{self, Against, BINARY_PROBE};
use crate::class::{self, Was};
use crate::file::{self, PlainFiles, TEXT_LIMIT};
use crate::projects::Projects;
use crate::snapshot::Snapshots;
use crate::{git, paths};

/// What an answer may take.
struct Most {
    /// The most bytes of the files read, both sides together: they are held at once.
    bytes: u64,
    /// The most bytes of JSON its blocks take.
    answer: usize,
}
const MOST: Most = Most {
    bytes: 16 << 20,
    answer: 1 << 20,
};
/// Why nothing was computed, past those.
const TOO_MUCH_TEXT: &str = "too much text in the changed files";
const TOO_MANY_BLOCKS: &str = "too many blocks moved";

/// The `get_moved` answer for `path` of `worktree` against `base`.
pub fn answer(
    projects: &Projects,
    snapshots: &Snapshots,
    (worktree, path): (String, String),
    base: &DiffBase,
) -> Control {
    let read = changes::against(&projects.list(), snapshots, &worktree, base)
        .and_then(|against| moved(&against, &path, &MOST, &|| {}));
    let (ends, error) = match read {
        Ok(ends) => (ends, None),
        Err(err) => (Ends::default(), Some(err.to_string())),
    };
    Control::Moved {
        worktree,
        path,
        base: base.clone(),
        version: ends.version,
        base_version: ends.base_version,
        blocks: ends.blocks,
        too_large: ends.too_large,
        error,
    }
}

/// The blocks of one file's diff that moved, and the texts they are in ([`file::version`]).
#[derive(Debug, Default, PartialEq, Eq)]
struct Ends {
    version: Option<String>,
    base_version: Option<String>,
    blocks: Vec<MovedBlock>,
    /// The changed files left out for their size.
    too_large: u32,
}

/// A changed file being read: its path, its old one when that is another, its blob there.
struct Changed {
    path: String,
    old_path: Option<String>,
    blob: Option<String>,
    old: Vec<u8>,
    new: Vec<u8>,
    /// Its old text is over [`TEXT_LIMIT`]: neither is read.
    large: bool,
    /// The file on disk as it was read; none when it is gone.
    stamp: Option<Stamp>,
}

/// What tells that a file on disk was not written since: its size and when it was.
type Stamp = (u64, Option<SystemTime>);

fn stamp(meta: &std::fs::Metadata) -> Stamp {
    (meta.len(), meta.modified().ok())
}

/// What moved from or to `path`, in the changes against `against`, taking at most `most`.
/// `between` runs after the files are read, so a test can write one then.
fn moved(against: &Against, path: &str, most: &Most, between: &dyn Fn()) -> io::Result<Ends> {
    let dir = &against.dir;
    let mut files = changes::with_base(against, |base, entries, was| {
        let mut taken = HashSet::new();
        // Deleted in the index and there again, a file is listed twice.
        let entries = entries.iter().filter(|entry| taken.insert(&entry.0));
        let listed = entries.map(|(path, status, _)| (path, status, was.get(path)));
        let listed: Vec<_> = listed.collect();
        let paths: Vec<_> = listed
            .iter()
            .map(|(p, _, was)| (p.as_slice(), *was))
            .collect();
        let classes = class::classes(base, &paths);
        let kept = listed.into_iter().zip(classes);
        let kept = kept.filter(|(_, class)| *class != FileClass::Generated);
        let files: Vec<Changed> = kept
            .filter_map(|((path, status, was), _)| changed(path, *status, was))
            .collect();
        // Before anything of them is read.
        if files.len() > FILES {
            return Err(io::Error::other(TOO_MANY_FILES));
        }
        with_old(base, files, most.bytes)
    })?;
    let left: u64 = files.iter().map(|file| file.old.len() as u64).sum();
    let too_large = with_new(dir, &mut files, most.bytes - left)?;
    between();
    let Some(asked) = files.iter().position(|file| file.path == path) else {
        return Ok(Ends::default());
    };
    let texts: Vec<Texts> = files
        .iter()
        .map(|file| Texts {
            path: &file.path,
            old: &file.old,
            new: &file.new,
        })
        .collect();
    let found = find(&texts).map_err(io::Error::other)?;
    // The other end may have been written meanwhile: its lines are then others.
    let still = |file: &Changed| {
        let meta = dir.join(&file.path).symlink_metadata().ok();
        meta.as_ref().map(stamp) == file.stamp
    };
    let current: Vec<bool> = files.iter().map(still).collect();
    let mut blocks: Vec<MovedBlock> = found
        .iter()
        .flat_map(|block| ends(&files, block, asked))
        .filter(|(other, _)| *other == asked || current[*other])
        .map(|(_, block)| block)
        .collect();
    blocks.sort_by_key(|block| (block.line, block.side == LineSide::Base));
    if serde_json::to_vec(&blocks).map_or(usize::MAX, |json| json.len()) > most.answer {
        return Err(io::Error::other(TOO_MANY_BLOCKS));
    }
    let file = &files[asked];
    Ok(Ends {
        version: file.stamp.is_some().then(|| file::version(&file.new)),
        base_version: file.blob.is_some().then(|| file::version(&file.old)),
        blocks,
        too_large,
    })
}

/// `block` as the file `asked` has it, with the file of its other end: on the side it left, on
/// the one it came to, or both.
fn ends(files: &[Changed], block: &Block, asked: usize) -> Vec<(usize, MovedBlock)> {
    let (from, to) = (block.from, block.to);
    // Lines are within `super::LINES`.
    let number = |line: usize| u32::try_from(line).unwrap_or(u32::MAX);
    let end = |here: Place, there: Place, side| {
        // The old path, when that is where the lines were.
        let old = (side == LineSide::Worktree).then(|| files[there.file].old_path.clone());
        let block = MovedBlock {
            side,
            line: number(here.line + 1),
            lines: number(block.lines),
            other: MovedEnd {
                path: files[there.file].path.clone(),
                old_path: old.flatten(),
                line: number(there.line + 1),
            },
            changed: block.changed,
        };
        (here.file == asked).then_some((there.file, block))
    };
    let left = end(from, to, LineSide::Base);
    left.into_iter()
        .chain(end(to, from, LineSide::Worktree))
        .collect()
}

/// A file of the list to look in: none when its name is not text, its old side is not one (a
/// link, a submodule, a conflict, a copy), or nothing in it changed.
fn changed(path: &[u8], status: FileStatus, was: Option<&Was>) -> Option<Changed> {
    let name = |path: &[u8]| std::str::from_utf8(path).ok().map(str::to_owned);
    let path = name(path)?;
    let (from, blob) = match was {
        Some(was) if was.moved => return None,
        Some(was) => (name(&was.path)?, Some(was.blob.clone()?)),
        None if matches!(status, FileStatus::Added | FileStatus::Untracked) => (path.clone(), None),
        None => return None,
    };
    Some(Changed {
        old_path: (from != path).then_some(from),
        path,
        blob,
        old: Vec::new(),
        new: Vec::new(),
        large: false,
        stamp: None,
    })
}

/// `files` with their text on the side `base`, without those that have another thing there; one
/// over [`TEXT_LIMIT`] there is `large`.
fn with_old(base: &class::Base, files: Vec<Changed>, most: u64) -> io::Result<Vec<Changed>> {
    let blobs = files.iter().enumerate();
    let blobs: Vec<_> = blobs
        .filter_map(|(i, file)| Some((i, file.blob.as_deref()?)))
        .collect();
    let mut sized = class::sizes(base, &blobs)?;
    let mut large = vec![false; files.len()];
    sized.retain(|(size, i, _)| {
        large[*i] = *size as u64 > TEXT_LIMIT;
        !large[*i]
    });
    if sized.iter().map(|(size, ..)| *size as u64).sum::<u64>() > most {
        return Err(io::Error::other(TOO_MUCH_TEXT));
    }
    let read = class::contents(base, &sized, usize::MAX)?;
    let mut texts: Vec<Option<Vec<u8>>> = files
        .iter()
        .zip(&large)
        .map(|(file, large)| (*large || file.blob.is_none()).then(Vec::new))
        .collect();
    for (i, text) in read {
        texts[i] = Some(text).filter(|text| is_text(text));
    }
    let files = files.into_iter().zip(texts).zip(large);
    let files = files.filter_map(|((file, old), large)| {
        let old = old?;
        Some(Changed { old, large, ..file })
    });
    Ok(files.collect())
}

/// Reads the text of `files` in the worktree at `dir`, at most `left` bytes of it, dropping those
/// that have another thing there and those too large on either side; how many of these there
/// were, but the ones that are seen to be no text.
fn with_new(dir: &Path, files: &mut Vec<Changed>, mut left: u64) -> io::Result<u32> {
    let mut open = PlainFiles::new(&paths::canonical(dir)?)?;
    let (mut over, mut too_large) = (false, 0);
    files.retain_mut(|file| {
        // No link is followed, as git follows none.
        let read = open.open(Path::new(&file.path)).and_then(|mut opened| {
            let meta = opened.metadata()?;
            if file.large || meta.len() > TEXT_LIMIT {
                let mut start = Vec::new();
                opened.take(BINARY_PROBE as u64).read_to_end(&mut start)?;
                too_large += u32::from(!start.contains(&0));
                return Ok(None);
            }
            let text = git::read_limited(&mut opened, TEXT_LIMIT)?;
            Ok(Some((text, stamp(&meta))))
        });
        match read {
            Ok(Some((text, stamp))) if is_text(&text) && !over => {
                match left.checked_sub(text.len() as u64) {
                    Some(rest) => left = rest,
                    None => over = true,
                }
                (file.new, file.stamp) = (text, Some(stamp));
                true
            }
            // Gone: nothing says whether a large one was text.
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                too_large += u32::from(file.large);
                !file.large
            }
            _ => false,
        }
    });
    if over {
        return Err(io::Error::other(TOO_MUCH_TEXT));
    }
    Ok(too_large)
}

/// Whether the diff shows `bytes` as text, its lines counted as the app counts them: not one
/// where a lone `\r` ends a line.
fn is_text(bytes: &[u8]) -> bool {
    let probe = &bytes[..bytes.len().min(BINARY_PROBE)];
    let lone = |pair: &[u8]| pair[0] == b'\r' && pair[1] != b'\n';
    !probe.contains(&0)
        && std::str::from_utf8(bytes).is_ok()
        && !bytes.windows(2).any(lone)
        && bytes.last() != Some(&b'\r')
}

#[cfg(test)]
mod tests;

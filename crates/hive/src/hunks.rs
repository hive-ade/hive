//! Staging one change of a file at a time (37.15, D27.3): the file's hunks, staged (between
//! `HEAD` and the index) and unstaged (between the index and what `git add` would store of the
//! disk), putting one in the index or taking it out, and taking one off the disk. A click of the
//! user's, never the agent's (#52).
//!
//! The index gets a blob Hive builds from whole lines of the two sides, so every other line keeps
//! its exact bytes: never a patch git could place elsewhere or change on the way. The lines are
//! those of the file as `git add` would store it, which git names (`git diff-files`) and Hive
//! proves by its id; whatever Hive cannot rebuild exactly is refused, with why, and stays to be
//! staged whole. The new blob replaces the old one in one step that git refuses when the index
//! moved ([`put`]).
//!
//! A discard writes the file on disk, so it is a restore of that one file (37.13): the same copy
//! first, the same refusals and the same Undo ([`Snapshots::rewrite`]). Only whole lines of the
//! index go in, ended as the file's own are, and only when git would store the result as they are.
//!
//! Reading runs none of the repository's programs (its filter drivers are off and a file with
//! one is refused) and writes nothing. Staging runs only what git runs whenever it writes the
//! index, as for `git add`: the `post-index-change` hook, and the filter of another file whose
//! time is the index's own.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use hive_protocol::{Control, Hunk, HunkAction, HunkAsk};

use crate::file::{self, Side, TEXT_LIMIT};
use crate::git::{self, FiltersOff, Stdout};
use crate::projects::Projects;
use crate::snapshot::Snapshots;
use crate::snapshot::restore::{Failed, Place};
use crate::{anchor, commit};

/// Most bytes read of what git prints about one file: its header, two paths of at most 4096
/// bytes, each byte quoted as four, twice.
const HEADER: Stdout = Stdout::Cut(65_536);
/// Most bytes of a listing of the staged files.
const LISTING: Stdout = Stdout::Max(16 << 20);

/// The file, the index or `HEAD` is not the one the hunks were made from.
pub const MOVED: &str = "The file or the index changed since this was shown. Look at the change \
                         again, then choose.";
/// Git's option to take each object as it is, whatever `refs/replace` says of it.
const EXACT: &str = "--no-replace-objects";
const CONFLICT: &str = "This file has conflicts: resolve them, then stage the whole file.";
const SKIPPED: &str = "Git is told to skip this file's changes: they cannot be staged one by one.";
const KIND: &str = "Only a regular file can be staged by change. Stage the whole file instead.";
const FILTER: &str = "Git passes this file through a filter (as Git LFS does), so it cannot be \
                      staged by change. Stage the whole file instead.";
const ENCODING: &str = "Git stores this file in another encoding, so it cannot be staged by \
                        change. Stage the whole file instead.";
const FORM: &str = "Git would store this file in another form than on disk, so it cannot be \
                    staged by change. Stage the whole file instead.";
const LARGE: &str = "This file is too large to stage by change. Stage the whole file instead.";
const BINARY: &str = "This file is not text, so it cannot be staged by change. Stage the whole \
                      file instead.";
const RETURNS: &str = "This file has carriage returns inside its lines, so it cannot be staged by \
                       change. Stage the whole file instead.";
const ENDINGS: &str = "The lines of this file and the ones it had do not all end the same way, so \
                       Hive cannot tell how the old ones ended: the change cannot be discarded on \
                       its own.";
const COARSE: &str = "Over 1000 lines changed, too many to tell the changes apart: they are staged \
                      as one, and not discarded.";
const WHOLE: &str = "Only a change inside a file can be discarded, not a new or a deleted file.";
const MODE: &str = "The file's mode changed: only staging the whole file takes that.";

/// A change between two texts: the lines `old` of the one replaced by the lines `new` of the
/// other (0-based, half-open; one of them may be empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The lines of `text`, each with its terminator: a last line without one is another line than
/// the same text with one, so putting lines together never joins two.
pub fn lines(text: &[u8]) -> Vec<&[u8]> {
    text.split_inclusive(|&b| b == b'\n').collect()
}

/// The changes from `old` to `new`, in order, each apart from the next by at least a line both
/// have. Lines are compared whole, by their bytes. Past [`anchor::MAX_EDITS`] edits, what lies
/// between the common start and end is one change.
pub fn spans(old: &[u8], new: &[u8]) -> Vec<Span> {
    // Each distinct line by a number of its own: no two lines share one, as hashes might.
    let mut names: HashMap<&[u8], u64> = HashMap::new();
    let mut named = |text| -> Vec<u64> {
        let named = lines(text).into_iter().map(|line| {
            let next = names.len() as u64;
            *names.entry(line).or_insert(next)
        });
        named.collect()
    };
    let (a, b) = (named(old), named(new));
    let map = anchor::diff(&a, &b);
    let kept = (0..a.len()).filter_map(|line| Some((line, map.line(line)?)));
    let mut spans = Vec::new();
    let mut at = (0, 0);
    for (o, n) in kept.chain([(a.len(), b.len())]) {
        if (o, n) != at {
            spans.push(Span {
                old: at.0..o,
                new: at.1..n,
            });
        }
        at = (o + 1, n + 1);
    }
    spans
}

/// Whether `span` is one that [`spans`] gave up in: any other is within the edits it looks for.
fn coarse(span: &Span) -> bool {
    span.old.len() + span.new.len() > anchor::MAX_EDITS
}

/// `text` with its lines `at` replaced by the lines `with` of `other`.
pub fn replaced(text: &[u8], at: &Range<usize>, other: &[u8], with: &Range<usize>) -> Vec<u8> {
    let (text, other) = (lines(text), lines(other));
    [&text[..at.start], &other[with.clone()], &text[at.end..]]
        .concat()
        .concat()
}

/// Where line `line` of the old text is in the new one, through the changes `spans` between
/// them; in a changed place, where that change starts.
pub fn place(spans: &[Span], line: usize) -> usize {
    let mut at = line;
    for span in spans.iter().take_while(|span| span.old.start <= line) {
        at = match line < span.old.end {
            true => span.new.start,
            false => span.new.end + (line - span.old.end),
        };
    }
    at
}

/// What was done: a discard's save. Else why not, with the save when a discard's file changed all
/// the same.
type Doing = Result<Option<u64>, (String, Option<u64>)>;

/// `list_hunks`, or `apply_hunk` with its `ask` (a discard is [`discard`]'s): the hunks of `path`
/// of `worktree` (of a followed git project) as they are now, once what was asked is done or
/// refused.
pub fn answer(
    projects: &Projects,
    worktree: String,
    path: String,
    ask: Option<HunkAsk>,
) -> Control {
    let mut done = |dir: &Path| {
        let done = ask.as_ref().map_or(Ok(()), |ask| apply(dir, &path, ask));
        done.map(|()| None).map_err(|why| (why, None))
    };
    let (done, read) = with(projects, &worktree, &path, &mut done);
    told((worktree, path), done, read)
}

/// `apply_hunk` for a discard, made at `now_ms`; `may` says why nothing may be written there now,
/// and is asked last, right before the write.
pub fn discard(
    (projects, snapshots): (&Projects, &Snapshots),
    (worktree, path): (String, String),
    ask: &HunkAsk,
    now_ms: u64,
    may: &dyn Fn() -> io::Result<()>,
) -> Control {
    let mut done = |dir: &Path| {
        // Before the work too: the reason said is this one.
        may().map_err(|err| (text(err), None))?;
        let at = Place { dir, id: &worktree };
        let without = || without(dir, &path, ask).map_err(io::Error::other);
        let done = snapshots.rewrite(at, &path, without, now_ms, may);
        done.map(|done| Some(done.save)).map_err(stopped)
    };
    let (done, read) = with(projects, &worktree, &path, &mut done);
    told((worktree, path), done, read)
}

/// Why a discard did not end, with its save when the file changed all the same.
fn stopped(err: Failed) -> (String, Option<u64>) {
    (err.message, err.save)
}

/// What `work` did in the folder of `worktree`, then the hunks of `path` there.
fn with(
    projects: &Projects,
    worktree: &str,
    path: &str,
    work: &mut dyn FnMut(&Path) -> Doing,
) -> (Doing, Result<Read, String>) {
    match projects.holding(worktree) {
        Ok((_, held)) => {
            let dir = PathBuf::from(held.path);
            (work(&dir), read(&dir, path))
        }
        Err(err) => (Ok(None), Err(err.to_string())),
    }
}

/// The `file_hunks` of what was `done` and `read`.
fn told((worktree, path): (String, String), done: Doing, read: Result<Read, String>) -> Control {
    let read = read.unwrap_or_else(|why| Read {
        note: Some(why),
        ..Read::default()
    });
    let (save, failed) = match done {
        Ok(save) => (save, None),
        Err((why, save)) => (save, Some(why)),
    };
    Control::FileHunks {
        worktree,
        path,
        version: read.version,
        index: read.stamp,
        hunks: read.hunks.into_iter().map(|(hunk, _)| hunk).collect(),
        note: read.note,
        failed,
        save,
    }
}

/// The hunk `ask` is about, among those of `path` of the worktree at `dir`, and what they were
/// read from; an error when they are no longer those it was told.
fn asked(dir: &Path, path: &str, ask: &HunkAsk) -> Result<(Read, Option<Span>), String> {
    let mut now = read(dir, path)?;
    let staged = ask.action == HunkAction::Unstage;
    let same = (&ask.version, &ask.index) == (&now.version, &now.stamp);
    let mut hunks = std::mem::take(&mut now.hunks).into_iter();
    let asked = hunks.find(|(hunk, _)| same && hunk.id == ask.id && hunk.staged == staged);
    let (_, span) = asked.ok_or(MOVED)?;
    Ok((now, span))
}

/// Stages or unstages the hunk `ask` of `path` of the worktree at `dir`, when the hunks are still
/// the ones it was told; else nothing, and why.
fn apply(dir: &Path, path: &str, ask: &HunkAsk) -> Result<(), String> {
    if ask.action == HunkAction::Discard {
        // [`discard`]'s, which keeps a copy: never a change of the index.
        return Err(MOVED.to_owned());
    }
    let (now, span) = asked(dir, path, ask)?;
    let staged = ask.action == HunkAction::Unstage;
    let Some(span) = span else {
        // The whole file, as the Changes list stages it.
        return commit::stage(dir, &[path.to_owned()], !staged).map(drop);
    };
    let text = match staged {
        true => replaced(&now.index, &span.new, &now.head, &span.old),
        false => replaced(&now.index, &span.old, &now.disk, &span.new),
    };
    put(&Repo::of(dir, path)?, &now.oid, &text)
}

/// The bytes of `path` of the worktree at `dir` without the hunk `ask`.
fn without(dir: &Path, path: &str, ask: &HunkAsk) -> Result<Vec<u8>, String> {
    let (now, span) = asked(dir, path, ask)?;
    let span = span.ok_or(WHOLE)?;
    if coarse(&span) {
        return Err(COARSE.to_owned());
    }
    undone(&now.raw, &now.disk, &now.index, &span).ok_or_else(|| ENDINGS.to_owned())
}

/// The file `raw`, which git would store as `clean`, with the lines of `index` back at `span`;
/// `None` when it cannot be told how they ended, so that git would store the rest as it does now
/// and these as they are in the index.
fn undone(raw: &[u8], clean: &[u8], index: &[u8], span: &Span) -> Option<Vec<u8>> {
    if raw == clean {
        // Git takes the file's `\r\n` as they are, when it has some; else nothing tells whether
        // it would take the index's.
        let has = |text: &[&[u8]]| text.iter().any(|line| line.ends_with(b"\r\n"));
        let known = has(&lines(raw)) || !has(&lines(index)[span.old.clone()]);
        return known.then(|| replaced(raw, &span.new, index, &span.old));
    }
    let ended = |line: &&[u8]| line.ends_with(b"\r\n") || !line.ends_with(b"\n");
    if !lines(raw).iter().all(ended) {
        return None;
    }
    let dos = lines(index).into_iter().map(|line| {
        let bare = line.strip_suffix(b"\n").filter(|l| !l.ends_with(b"\r"));
        bare.map_or(line.to_vec(), |line| [line, b"\r\n"].concat())
    });
    let text = replaced(raw, &span.new, &dos.collect::<Vec<_>>().concat(), &span.old);
    (unix(&text) == replaced(clean, &span.new, index, &span.old)).then_some(text)
}

/// `text` with its lines ended by `\n` alone.
fn unix(text: &[u8]) -> Vec<u8> {
    let unix = lines(text).into_iter().map(|line| {
        let ended = line.strip_suffix(b"\r\n");
        ended.map_or(line.to_vec(), |line| [line, b"\n"].concat())
    });
    unix.collect::<Vec<_>>().concat()
}

/// The hunks of a file, and what they were made from.
#[derive(Debug, Default)]
struct Read {
    version: Option<String>,
    stamp: String,
    /// Each with its lines, none for the whole file.
    hunks: Vec<(Hunk, Option<Span>)>,
    note: Option<String>,
    /// The index's blob, its text, `HEAD`'s, and the disk's as `git add` would store it; empty
    /// where there is no file.
    oid: String,
    index: Vec<u8>,
    head: Vec<u8>,
    disk: Vec<u8>,
    /// The disk's own bytes.
    raw: Vec<u8>,
}

/// Reads the hunks of `path` of the worktree at `dir`, or why it has none to give.
fn read(dir: &Path, path: &str) -> Result<Read, String> {
    let repo = Repo::of(dir, path)?;
    let disk = on_disk(dir, path)?;
    let version = disk.as_deref().map(file::version);
    let entry = repo.entry()?;
    repo.plain()?;
    let work = match &entry {
        Some(_) => repo.work()?,
        None => Work::default(),
    };
    // Only announced (`git add -N`): git holds no text of it.
    let entry = entry.filter(|_| !work.announced);
    let index = entry.as_ref().map(|at| repo.blob(&at.oid)).transpose()?;
    let staged = repo.staged()?;
    let head = match &staged {
        None => index.clone(),
        Some(at) => at.as_ref().map(|at| repo.blob(&at.oid)).transpose()?,
    };
    let texts = [&disk, &index, &head].into_iter().flatten();
    if texts
        .map(|text| Side::Bytes(text.clone()))
        .any(|side| file::text(&side).is_err())
    {
        return Err(BINARY.to_owned());
    }
    // The app's editor would end a line there, git does not: the lines would not be the same.
    if disk.as_deref().is_some_and(returns) {
        return Err(RETURNS.to_owned());
    }
    let raw = disk.clone().unwrap_or_default();
    let clean = match (&index, disk, &work.oid) {
        (Some(_), Some(disk), Some(oid)) => Some(repo.cleaned(disk, oid)?),
        (Some(index), Some(_), None) => Some(index.clone()),
        (_, disk, _) => disk,
    };
    let modes = |a: &At, b: &At| a.mode != b.mode;
    let mode = work.mode
        || matches!((&staged, &entry), (Some(Some(head)), Some(index)) if modes(head, index));
    let hunks = hunks(head.as_deref(), index.as_deref(), clean.as_deref());
    let one = hunks.iter().any(|(hunk, _)| hunk.coarse && !hunk.staged);
    let notes = [mode.then_some(MODE), one.then_some(COARSE)];
    let notes: Vec<&str> = notes.into_iter().flatten().collect();
    let stamp = [
        entry.as_ref().map(|at| format!("{} {}", at.mode, at.oid)),
        staged.map(|at| at.map_or(String::new(), |at| at.oid)),
        work.oid,
    ];
    Ok(Read {
        version,
        stamp: stamp.map(|part| part.unwrap_or("-".to_owned())).join(":"),
        hunks,
        note: (!notes.is_empty()).then(|| notes.join(" ")),
        oid: entry.map(|at| at.oid).unwrap_or_default(),
        index: index.unwrap_or_default(),
        head: head.unwrap_or_default(),
        disk: clean.unwrap_or_default(),
        raw,
    })
}

/// The hunks of a file from its three texts (`None`: no file there), in the order of their lines
/// on disk, a staged one first.
fn hunks(
    head: Option<&[u8]>,
    index: Option<&[u8]>,
    disk: Option<&[u8]>,
) -> Vec<(Hunk, Option<Span>)> {
    let unstaged = changed(index, disk);
    // Where the index's lines are on disk.
    let moved: Vec<Span> = unstaged.iter().filter_map(|(_, _, s)| s.clone()).collect();
    let mut hunks = Vec::new();
    for (added, removed, span) in changed(head, index) {
        let line = span.as_ref().map_or(0, |s| place(&moved, s.new.start));
        hunks.push((line, true, added, removed, span));
    }
    for (added, removed, span) in unstaged {
        let line = span.as_ref().map_or(0, |s| s.new.start);
        hunks.push((line, false, added, removed, span));
    }
    hunks.sort_by_key(|&(line, staged, ..)| (line, !staged));
    let named = (0..).zip(hunks);
    let named = named.map(|(id, (line, staged, added, removed, span))| {
        let hunk = Hunk {
            id,
            line: line as u32 + 1,
            added: added as u32,
            removed: removed as u32,
            staged,
            whole: span.is_none(),
            coarse: span.as_ref().is_some_and(coarse),
        };
        (hunk, span)
    });
    named.collect()
}

/// The changes from `old` to `new`, each with its lines added and removed; one of the whole file
/// (no span) when it is on one side only.
fn changed(old: Option<&[u8]>, new: Option<&[u8]>) -> Vec<(usize, usize, Option<Span>)> {
    let count = |text: Option<&[u8]>| text.map_or(0, |text| lines(text).len());
    match (old, new) {
        (None, None) => Vec::new(),
        (Some(old), Some(new)) => {
            let spans = spans(old, new).into_iter();
            spans.map(|s| (s.new.len(), s.old.len(), Some(s))).collect()
        }
        _ => vec![(count(new), count(old), None)],
    }
}

/// Whether `text` has a carriage return that does not end a line with its `\n`.
fn returns(text: &[u8]) -> bool {
    let mut after = text.iter().skip(1).chain([&0]);
    text.iter().any(|&b| {
        after
            .next()
            .is_some_and(|&next| b == b'\r' && next != b'\n')
    })
}

/// The file on disk, `None` when it is gone: a regular one, reached without a link (git stores
/// a link as itself, never the file it leads to), at most [`TEXT_LIMIT`] bytes.
fn on_disk(dir: &Path, path: &str) -> Result<Option<Vec<u8>>, String> {
    let root = crate::paths::canonical(dir).map_err(text)?;
    let opened = match file::open_plain(&root, Path::new(path)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        // A link, a folder, a FIFO, or one the user may not read.
        opened => opened.and_then(|mut opened| file::limited(&mut opened)),
    };
    match opened {
        Ok(Side::Bytes(bytes)) => Ok(Some(bytes)),
        Ok(_) => Err(LARGE.to_owned()),
        Err(_) => Err(KIND.to_owned()),
    }
}

/// An error as shown.
fn text(err: io::Error) -> String {
    err.to_string()
}

/// A file in the index or in `HEAD`: its mode and its blob.
#[derive(Debug, Clone, PartialEq, Eq)]
struct At {
    mode: String,
    oid: String,
}

/// What git says of the file on disk against the index (`git diff-files`).
#[derive(Debug, Default, PartialEq, Eq)]
struct Work {
    /// The id its text would have in the index; `None` when that is the index's own.
    oid: Option<String>,
    /// Its mode is another.
    mode: bool,
    /// The index only announces it (`git add -N`).
    announced: bool,
}

/// Git on one file of a worktree, as a read Hive makes on its own: nothing fetched, nothing
/// written, and each object read as it is, not as `git replace` would have it. The path is taken
/// byte for byte, as git listed it, and never as a pattern.
struct Repo<'a> {
    dir: &'a Path,
    path: &'a str,
}

impl<'a> Repo<'a> {
    /// `path` checked as `open_file` checks it, and never in `.git`.
    fn of(dir: &'a Path, path: &'a str) -> Result<Self, String> {
        let rel = file::relative(path).map_err(text)?;
        if file::in_git(rel) {
            return Err(file::InGit.to_string());
        }
        Ok(Self { dir, path })
    }

    fn git(
        &self,
        off: &FiltersOff,
        args: &[&str],
        input: &[u8],
        keep: Stdout,
    ) -> Result<Vec<u8>, String> {
        let exact = [
            EXACT,
            "-c",
            "core.precomposeUnicode=false",
            "--literal-pathspecs",
        ];
        let args = [&exact[..], args].concat();
        git::read_off(self.dir, off, &args, input, &[0], keep).map_err(text)
    }

    fn ask(&self, args: &[&str], keep: Stdout) -> Result<Vec<u8>, String> {
        self.git(&FiltersOff::NONE, args, &[], keep)
    }

    /// The file in the index, `None` when it is not there; refused when it is no regular file,
    /// has conflicts, or git does not look at its changes.
    fn entry(&self) -> Result<Option<At>, String> {
        let args = ["ls-files", "-v", "--stage", "-z", "--", self.path];
        // `<tag> <mode> <id> <stage>\t<path>`.
        let out = self.ask(&args, LISTING)?;
        let of = |entry: &[u8]| {
            let (meta, path) = entry.split_at(entry.iter().position(|&b| b == b'\t')?);
            // A folder's name lists the files in it.
            (&path[1..] == self.path.as_bytes()).then(|| String::from_utf8_lossy(meta).into_owned())
        };
        let Some(meta) = out.split(|&b| b == 0).find_map(of) else {
            return Ok(None);
        };
        let fields: Vec<&str> = meta.split(' ').collect();
        match fields[..] {
            [_, _, _, "1" | "2" | "3"] => Err(CONFLICT.to_owned()),
            // `S`: skip-worktree; in lower case: assume-unchanged.
            [tag, ..] if tag != "H" => Err(SKIPPED.to_owned()),
            [_, mode, oid, _] if mode.starts_with("100") => Ok(Some(At {
                mode: mode.to_owned(),
                oid: oid.to_owned(),
            })),
            _ => Err(KIND.to_owned()),
        }
    }

    /// Refuses a file git changes on its way to the index in a way Hive does not follow: by a
    /// program (never run here), or into another encoding.
    fn plain(&self) -> Result<(), String> {
        let names = ["filter", "working-tree-encoding"];
        let args = [&["check-attr", "-z"][..], &names, &["--", self.path]].concat();
        let out = self.ask(&args, HEADER)?;
        // `<path> <name> <value>`, each ended by a NUL.
        let fields: Vec<&[u8]> = out.split(|&b| b == 0).collect();
        let named = |at: usize| {
            let value = fields.get(at).copied().unwrap_or_default();
            !matches!(value, b"unspecified" | b"unset")
        };
        match (named(2), named(5)) {
            (true, _) => Err(FILTER.to_owned()),
            (_, true) => Err(ENCODING.to_owned()),
            _ => Ok(()),
        }
    }

    /// The file on disk against the index, by `git diff-files`: it knows the index, so it cleans
    /// line endings as `git add` does (`git hash-object --path` does not: it takes the `\r` out
    /// of a file whose blob has them, `text=auto`).
    fn work(&self) -> Result<Work, String> {
        // `plain` refused a file with a driver; one that came since is still not run.
        let off = FiltersOff::here(self.dir).map_err(text)?;
        let args = [
            "diff-files",
            "-p",
            "-U0",
            "--full-index",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--",
            self.path,
        ];
        Ok(parse_work(&self.git(&off, &args, &[], HEADER)?))
    }

    /// The file in `HEAD` when the index has another there: `Some(None)` when `HEAD` has none; a
    /// staged rename's under its old path. `None`: it is the index's.
    fn staged(&self) -> Result<Option<Option<At>>, String> {
        let head = ["rev-parse", "--verify", "--quiet", "HEAD"];
        if git::output(self.dir, &head, &[0, 1])
            .map_err(text)?
            .is_empty()
        {
            return Ok(Some(None));
        }
        let args = ["diff-index", "--cached", "--raw", "-z", "HEAD"];
        let one = [&args[..], &["--no-renames", "--", self.path]].concat();
        let Some(at) = parse_staged(&self.ask(&one, LISTING)?, self.path) else {
            return Ok(None);
        };
        let at = match at {
            Some(at) => Some(at),
            // New there, or renamed to there: only the whole list tells.
            None => {
                let all = [&args[..], &["-M"]].concat();
                parse_staged(&self.ask(&all, LISTING)?, self.path).flatten()
            }
        };
        match at {
            Some(at) if !at.mode.starts_with("100") => Err(KIND.to_owned()),
            at => Ok(Some(at)),
        }
    }

    /// The text of the blob `oid`, at most [`TEXT_LIMIT`] bytes.
    fn blob(&self, oid: &str) -> Result<Vec<u8>, String> {
        let bytes = self.ask(&["cat-file", "blob", oid], Stdout::Cut(TEXT_LIMIT + 1))?;
        match bytes.len() as u64 > TEXT_LIMIT {
            true => Err(LARGE.to_owned()),
            false => Ok(bytes),
        }
    }

    /// `disk` as git stores it under the id `oid`: as it is, or its lines ended by `\n` alone,
    /// each still the line it is on disk. Any other form is refused.
    fn cleaned(&self, disk: Vec<u8>, oid: &str) -> Result<Vec<u8>, String> {
        let unix = unix(&disk);
        for text in [disk, unix] {
            if self.hash(&["--stdin"], &text)? == oid {
                return Ok(text);
            }
        }
        Err(FORM.to_owned())
    }

    /// The id of the blob holding exactly `text`; with `-w` in `args`, written.
    fn hash(&self, args: &[&str], text: &[u8]) -> Result<String, String> {
        let args = [&["hash-object", "--no-filters"][..], args].concat();
        let out = self.git(&FiltersOff::NONE, &args, text, HEADER)?;
        Ok(String::from_utf8_lossy(out.trim_ascii()).into_owned())
    }
}

/// Parses the header of `git diff-files -p --full-index` for one file.
fn parse_work(out: &[u8]) -> Work {
    let mut work = Work::default();
    // The header ends where the text's own lines start.
    let header = out
        .split(|&b| b == b'\n')
        .take_while(|l| !l.starts_with(b"@@"));
    for line in header {
        let line = String::from_utf8_lossy(line);
        work.mode |= line.starts_with("new mode ");
        work.announced |= line.starts_with("new file mode ");
        // `index <old>..<new>[ <mode>]`.
        let ids = line.strip_prefix("index ").and_then(|l| l.split_once(".."));
        let new = ids.and_then(|(_, new)| new.split(' ').next());
        work.oid = new.map(str::to_owned).or(work.oid);
    }
    work
}

/// The `HEAD` side of `path` in `git diff-index --raw -z`: `Some(None)` when it is new there.
fn parse_staged(out: &[u8], path: &str) -> Option<Option<At>> {
    let mut records = out.split(|&b| b == 0);
    // `:<mode> <mode> <id> <id> <status>`, the path, and for a rename the new one.
    while let Some(meta) = records.next().and_then(|r| r.strip_prefix(b":")) {
        let meta = String::from_utf8_lossy(meta).into_owned();
        let fields: Vec<&str> = meta.split(' ').collect();
        let mut at = records.next();
        if meta.contains(" R") {
            at = records.next();
        }
        if at == Some(path.as_bytes()) {
            let (mode, oid) = (fields.first()?.to_string(), fields.get(2)?.to_string());
            return Some((mode != "000000").then_some(At { mode, oid }));
        }
    }
    None
}

/// Puts `text` in the index in place of the blob `old` of the file, its mode kept, in one step:
/// `git apply --cached` takes the index's lock, then refuses a file whose blob is not `old`, and
/// with the ids alone (a binary patch without its data) stores the new blob as it is, no line
/// looked at.
fn put(repo: &Repo, old: &str, text: &[u8]) -> Result<(), String> {
    let new = repo.hash(&["-w", "--stdin"], text)?;
    let name = quoted(repo.path);
    let patch = format!(
        "diff --git \"a/{name}\" \"b/{name}\"\nindex {old}..{new}\nBinary files a and b differ\n"
    );
    let args = [EXACT, "apply", "--cached", "-"].map(OsStr::new);
    let done = commit::run(
        repo.dir,
        ("apply", &args),
        patch.as_bytes(),
        &[],
        commit::COMMIT_TIME,
    );
    match done {
        Ok(_) => Ok(()),
        Err(_) if repo.entry()?.is_none_or(|at| at.oid != old) => Err(MOVED.to_owned()),
        Err(why) => Err(why),
    }
}

/// `path` as git quotes it in a patch, whatever its bytes.
fn quoted(path: &str) -> String {
    let byte = |b: u8| match b {
        b'"' | b'\\' => format!("\\{}", b as char),
        b' '..=b'~' => (b as char).to_string(),
        _ => format!("\\{b:03o}"),
    };
    path.bytes().map(byte).collect()
}

#[cfg(test)]
mod tests;

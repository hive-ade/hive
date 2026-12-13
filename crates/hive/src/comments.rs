//! Review comments that stay on their code (27.3). A worktree's comments are kept by the service
//! with the lines they are on, the text of those lines and a few lines around them, their author,
//! time and state (open or resolved). When the file changes, each one moves with its code
//! ([`crate::anchor`]): the file's lines are diffed against the line hashes kept when the
//! comments were last placed, and a comment whose lines did not all stay together is looked for
//! by its text and context, nearest to where it was. One whose code is gone is outdated, and
//! stays listed at its last place; it comes back if its text does. Comments live in
//! `<data>/comments.json` ([`WorktreeStore`]), never inside `.git` (#56), and go with the
//! worktree.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use hive_protocol::{Control, ReviewComment};
use serde::{Deserialize, Serialize};

use crate::anchor::{self, Anchor, Mapped};
use crate::projects::Projects;
use crate::worktree_store::WorktreeStore;

/// Largest comments file.
pub const FILE_LIMIT: u64 = 4 << 20; // 4 MiB
/// Most comments in one worktree.
pub const MOST: usize = 500;
/// Most characters of a comment's text.
pub const BODY_MOST: usize = 4000;
/// Most lines one comment is on.
pub const LINES_MOST: usize = 1000;
/// Largest file a comment is placed on and followed in.
pub const READ_LIMIT: u64 = 2 << 20; // 2 MiB
/// Most lines of a file a comment is placed on and followed in.
pub const FILE_LINES: usize = 50_000;
/// Most lines of a file whose hashes are kept to diff it at its next change; a longer file's
/// comments are only looked for by their text.
const SNAPSHOT_LINES: usize = 10_000;
/// Most bytes of commented files one request reads; the files past it keep their comments where
/// they were until the next one.
const READ_BUDGET: u64 = 64 << 20; // 64 MiB
/// Largest JSON of a worktree's comments sent to the app, under a frame's 4 MiB.
const LIST_LIMIT: usize = 3 << 20; // 3 MiB
/// Lines of context kept on each side of a comment's lines.
const CONTEXT: usize = 3;
/// Most lines of a comment's own text kept to show.
const QUOTE_LINES: usize = 20;
/// Most characters kept of each line shown.
const QUOTE_CHARS: usize = 200;
/// Most characters of an author's name: a display name's (spike §8.2).
const AUTHOR_CHARS: usize = hive_protocol::DISPLAY_LIMIT;

/// A worktree's comments.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    /// The last id given.
    next: u64,
    comments: Vec<Stored>,
    /// By file: its line hashes ([`anchor::pack`]) when its comments were last placed, kept
    /// while it has a comment that is not outdated and at most [`SNAPSHOT_LINES`] lines.
    files: BTreeMap<String, String>,
    /// By commented file: the [`anchor::digest`] of its line hashes when its comments were last
    /// placed, so an unchanged file costs no search.
    #[serde(default)]
    digests: BTreeMap<String, u64>,
}

/// A comment as kept: what the app gets, and its anchor's line hashes (packed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    comment: ReviewComment,
    /// Its lines' hashes, and those of the context above and below.
    hashes: String,
    above: String,
    below: String,
}

/// A file as read now: its lines (without `\n`) and their hashes.
#[derive(Default)]
struct Lines<'a> {
    lines: Vec<&'a [u8]>,
    hashes: Vec<u64>,
}

impl<'a> Lines<'a> {
    /// `text`'s lines (a final `\n` ends the last line), or `None` past [`FILE_LINES`].
    fn of(text: &'a [u8]) -> Option<Self> {
        let mut lines = Vec::new();
        if !text.is_empty() {
            let body = text.strip_suffix(b"\n").unwrap_or(text);
            for line in body.split(|&b| b == b'\n') {
                if lines.len() == FILE_LINES {
                    return None;
                }
                lines.push(line);
            }
        }
        let hashes = lines.iter().map(|line| anchor::line_hash(line)).collect();
        Some(Self { lines, hashes })
    }

    /// The text of `range`'s lines, the first [`QUOTE_LINES`], each cut at [`QUOTE_CHARS`].
    fn quote(&self, range: Range<usize>) -> Vec<String> {
        let lines = self.lines[range].iter().take(QUOTE_LINES);
        lines.map(|line| shown(line)).collect()
    }
}

/// A line to show: lossy UTF-8, without a trailing `\r` or control characters (a tab aside), cut
/// at [`QUOTE_CHARS`] characters.
fn shown(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    String::from_utf8_lossy(line)
        .chars()
        .filter(|&c| c == '\t' || !c.is_control())
        .take(QUOTE_CHARS)
        .collect()
}

/// Reads a worktree's file: its bytes, `None` when it does not exist.
pub type Read<'a> = &'a dyn Fn(&str) -> io::Result<Option<Vec<u8>>>;

/// What the app asks of a worktree's comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List,
    Add {
        file: String,
        lines: (u32, u32),
        body: String,
        author: Author,
        ms: u64,
    },
    /// Anyone's that `by` sees ([`Asking::sees`]).
    Resolve {
        id: u64,
        resolved: bool,
        by: Asking,
    },
    /// Its author's, or anyone's for the owner (29.17).
    Delete {
        id: u64,
        by: Asking,
    },
    /// Its author's only (29.17), at `ms`.
    Edit {
        id: u64,
        body: String,
        by: Asking,
        ms: u64,
    },
}

/// Which comment a request's change to its text is of, for its mentions (29.17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Texted {
    /// The one added: the newest.
    Newest,
    /// The one edited or deleted.
    Id(u64),
}

impl Request {
    /// The comment whose text (who it mentions) `self` changes, if any.
    pub fn texted(&self) -> Option<Texted> {
        match self {
            Self::Add { .. } => Some(Texted::Newest),
            Self::Edit { id, .. } | Self::Delete { id, .. } => Some(Texted::Id(*id)),
            Self::List | Self::Resolve { .. } => None,
        }
    }
}

/// Who asks to change a comment (29.17): their login as an author ([`Author::login`]), and
/// whether they are the owner, who may delete anyone's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asking {
    pub login: String,
    pub owner: bool,
    /// Another login they wrote as: the owner's comments of before 29.17 are the service's
    /// user's (`USER`, [`author`]), which may not be the owner's login looked up now.
    pub also: Option<String>,
}

impl Asking {
    /// Whether they see `comment`: the owner every one, a teammate none on a file in `.git`
    /// (R32.5.3: its lines are of a file they may not read). One they do not see is to them as
    /// one that does not exist.
    pub fn sees(&self, comment: &ReviewComment) -> bool {
        self.owner || !crate::file::in_git(Path::new(&comment.file))
    }

    /// Whether they may edit `comment`: theirs.
    pub fn may_edit(&self, comment: &ReviewComment) -> bool {
        comment.author == self.login || self.also.as_ref() == Some(&comment.author)
    }

    /// Whether they may delete `comment`: theirs, or anyone's for the owner.
    pub fn may_delete(&self, comment: &ReviewComment) -> bool {
        self.owner || self.may_edit(comment)
    }

    /// `comments` as sent to them: each with what they may do to it.
    pub fn rights(&self, comments: &mut [ReviewComment]) {
        for comment in comments {
            comment.can_edit = self.may_edit(comment);
            comment.can_delete = self.may_delete(comment);
        }
    }
}

/// The review comments of every worktree.
pub struct Comments {
    store: WorktreeStore<Kept>,
    /// Held from reading a worktree's comments to saving them.
    lock: Mutex<()>,
    /// Most comments in one worktree: [`MOST`].
    most: usize,
    /// Most bytes of files one request reads: [`READ_BUDGET`].
    budget: u64,
    /// Largest JSON of the comments answered: [`LIST_LIMIT`].
    list_limit: usize,
}

impl Comments {
    pub fn new(file: PathBuf) -> Self {
        Self::with_limits(file, FILE_LIMIT, MOST)
    }

    /// Comments in a `file` of at most `limit` bytes, at most `most` in a worktree.
    pub fn with_limits(file: PathBuf, limit: u64, most: usize) -> Self {
        Self {
            store: WorktreeStore::new(file, limit),
            lock: Mutex::new(()),
            most,
            budget: READ_BUDGET,
            list_limit: LIST_LIMIT,
        }
    }

    /// Drops the comments of `worktrees` (removed ones).
    pub fn forget(&self, worktrees: &[String]) -> io::Result<()> {
        let _lock = self.lock();
        self.store.forget(worktrees)
    }

    /// Whether `worktree` has comments.
    pub fn has(&self, worktree: &str) -> bool {
        let _lock = self.lock();
        !self.store.get(worktree).comments.is_empty()
    }

    /// Does `request` on `worktree`'s comments, each first moved to where its code is in the
    /// files `read` gives, and saves them; their list. A list is answered even when the moves
    /// cannot be saved (the next one finds them again).
    pub fn handle(
        &self,
        worktree: &str,
        read: Read<'_>,
        request: Request,
    ) -> io::Result<Vec<ReviewComment>> {
        self.handle_changed(worktree, read, request)
            .map(|(comments, _)| comments)
    }

    /// [`Comments::handle`], and whether anything of them changed (moved, or changed by
    /// `request`).
    pub fn handle_changed(
        &self,
        worktree: &str,
        read: Read<'_>,
        request: Request,
    ) -> io::Result<(Vec<ReviewComment>, bool)> {
        self.handle_then(worktree, read, request, &mut |_| {})
    }

    /// [`Comments::handle_changed`], `then` given the comments once a change to them is saved,
    /// still holding their lock: what follows from it (who they mention, 29.17) is kept in the
    /// same order as the changes.
    pub fn handle_then(
        &self,
        worktree: &str,
        read: Read<'_>,
        request: Request,
        then: &mut dyn FnMut(&[ReviewComment]),
    ) -> io::Result<(Vec<ReviewComment>, bool)> {
        let _lock = self.lock();
        let before = self.store.get(worktree);
        let mut kept = before.clone();
        let files: BTreeSet<String> = kept
            .comments
            .iter()
            .map(|c| c.comment.file.clone())
            .collect();
        let mut spent = 0u64;
        for file in &files {
            if spent >= self.budget {
                break;
            }
            // A file that cannot be read now (too large, not a regular file) keeps its comments
            // where they were: whether its code is gone cannot be told. One that resolves into
            // `.git` now (a link there, R32.5.3) keeps none of its lines.
            match read(file) {
                Ok(Some(bytes)) => {
                    spent += bytes.len() as u64;
                    if let Some(now) = Lines::of(&bytes) {
                        follow(&mut kept, file, &now);
                    }
                }
                Ok(None) => follow(&mut kept, file, &Lines::default()),
                Err(err) if crate::file::refused_in_git(&err) => in_git(&mut kept, file),
                Err(_) => {}
            }
        }
        let list = matches!(request, Request::List);
        apply(&mut kept, read, request, self.most)?;
        if kept.comments.is_empty() {
            // The last id stays: a late request about a deleted comment never hits a new one.
            kept = Kept {
                next: kept.next,
                ..Kept::default()
            };
        }
        let changed = kept != before;
        if changed {
            let saved = self.store.update(worktree, |data| *data = kept.clone());
            if !list {
                saved?;
            } else if let Err(err) = saved {
                eprintln!("hive: warning: cannot save where the review comments moved: {err}");
            }
        }
        let comments: Vec<ReviewComment> = kept.comments.into_iter().map(|c| c.comment).collect();
        if changed {
            then(&comments);
        }
        let size = serde_json::to_vec(&comments).map_or(0, |json| json.len());
        if size > self.list_limit {
            return Err(io::Error::other(
                "the comments are too long to list: delete some",
            ));
        }
        Ok((comments, changed))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Does `request` on `kept`, whose comments are already where their code is.
fn apply(kept: &mut Kept, read: Read<'_>, request: Request, most: usize) -> io::Result<()> {
    match request {
        Request::List => {}
        Request::Add {
            file,
            lines,
            body,
            author,
            ms,
        } => add(kept, read, (file, lines), body, (author, ms, most))?,
        Request::Resolve { id, resolved, by } => {
            let found = kept.comments.iter_mut().find(|c| seen(c, id, &by));
            if let Some(stored) = found {
                stored.comment.resolved = resolved;
            }
        }
        Request::Delete { id, by } => {
            let Some(stored) = kept.comments.iter().find(|c| seen(c, id, &by)) else {
                return Ok(());
            };
            if !by.may_delete(&stored.comment) {
                return Err(io::Error::other(
                    "only its author or the owner may delete it",
                ));
            }
            kept.comments.retain(|c| c.comment.id != id);
            let comments = &kept.comments;
            let commented = |file: &String| comments.iter().any(|c| &c.comment.file == file);
            kept.files.retain(|file, _| commented(file));
            kept.digests.retain(|file, _| commented(file));
        }
        Request::Edit { id, body, by, ms } => {
            let body = checked(&body)?;
            let found = kept.comments.iter_mut().find(|c| seen(c, id, &by));
            let stored = found.ok_or_else(|| io::Error::other("it was deleted"))?;
            if !by.may_edit(&stored.comment) {
                return Err(io::Error::other("only its author may edit it"));
            }
            if stored.comment.body != body {
                stored.comment.body = body.to_owned();
                stored.comment.edited = Some(ms);
            }
        }
    }
    Ok(())
}

/// Whether `stored` is the comment `id` and `by` sees it.
fn seen(stored: &Stored, id: u64, by: &Asking) -> bool {
    stored.comment.id == id && by.sees(&stored.comment)
}

/// The comments on `file`, which resolves into `.git` now (a link there, R32.5.3): outdated,
/// without the lines they quoted, which were read before. Its hashes are dropped, so the file
/// is read whole again once it is out of `.git`, and the comments found by their text.
fn in_git(kept: &mut Kept, file: &str) {
    for stored in kept.comments.iter_mut().filter(|c| c.comment.file == file) {
        let comment = &mut stored.comment;
        comment.outdated = true;
        comment.code.clear();
        comment.before.clear();
        comment.after.clear();
    }
    kept.files.remove(file);
    kept.digests.remove(file);
}

/// A comment's text, trimmed: some, and at most [`BODY_MOST`] characters.
fn checked(body: &str) -> io::Result<&str> {
    let body = body.trim();
    if body.is_empty() {
        return Err(io::Error::other("a comment needs some text"));
    }
    if body.chars().count() > BODY_MOST {
        return Err(io::Error::other(format!(
            "a comment is at most {BODY_MOST} characters"
        )));
    }
    Ok(body)
}

/// Adds a comment `body` on the lines `from` to `to` (1-based) of `file` as it is now.
fn add(
    kept: &mut Kept,
    read: Read<'_>,
    (file, (from, to)): (String, (u32, u32)),
    body: String,
    (author, ms, most): (Author, u64, usize),
) -> io::Result<()> {
    let body = checked(&body)?;
    if kept.comments.len() >= most {
        return Err(io::Error::other(format!(
            "a worktree has at most {most} comments: delete some first"
        )));
    }
    let (start, end) = (from as usize, to as usize);
    if start == 0 || end < start || end - start >= LINES_MOST {
        return Err(io::Error::other(format!(
            "a comment is on 1 to {LINES_MOST} lines"
        )));
    }
    let bytes = read(&file)?.ok_or_else(|| io::Error::other(format!("{file} does not exist")))?;
    let now = Lines::of(&bytes)
        .ok_or_else(|| io::Error::other(format!("{file} has more than {FILE_LINES} lines")))?;
    if end > now.hashes.len() {
        return Err(io::Error::other(format!(
            "{file} has no line {end} (it has {})",
            now.hashes.len()
        )));
    }
    // Read again: the file may have changed since its comments were placed.
    follow(kept, &file, &now);
    kept.next += 1;
    let comment = ReviewComment {
        id: kept.next,
        file: file.clone(),
        from,
        to,
        body: body.to_owned(),
        code: Vec::new(),
        before: Vec::new(),
        after: Vec::new(),
        author: author.login,
        author_name: author.name,
        ms,
        resolved: false,
        outdated: false,
        edited: None,
        can_edit: false,
        can_delete: false,
    };
    let mut stored = Stored {
        comment,
        hashes: String::new(),
        above: String::new(),
        below: String::new(),
    };
    place(&mut stored, &now, start - 1..end);
    kept.comments.push(stored);
    snapshot(kept, &file, &now);
    Ok(())
}

/// Moves the comments on `file` to where their code is in `now`, or marks them outdated.
fn follow(kept: &mut Kept, file: &str, now: &Lines) {
    if kept.digests.get(file) == Some(&anchor::digest(&now.hashes)) {
        return;
    }
    let old = kept
        .files
        .get(file)
        .and_then(|packed| anchor::unpack(packed));
    let map = old.map(|old| anchor::diff(&old, &now.hashes));
    for stored in kept.comments.iter_mut().filter(|c| c.comment.file == file) {
        match found(stored, map.as_ref(), &now.hashes) {
            Some(range) => place(stored, now, range),
            None => stored.comment.outdated = true,
        }
    }
    snapshot(kept, file, now);
}

/// Where `stored`'s code is in the file whose line hashes are `now`, `map` taking its last place
/// there when the file's previous hashes were kept; `None` when it is gone.
fn found(stored: &Stored, map: Option<&anchor::LineMap>, now: &[u64]) -> Option<Range<usize>> {
    let unpack = |packed: &str| anchor::unpack(packed).unwrap_or_default();
    let anchor = Anchor {
        start: stored.comment.from.saturating_sub(1) as usize,
        lines: unpack(&stored.hashes),
        before: unpack(&stored.above),
        after: unpack(&stored.below),
    };
    let range = anchor.start..anchor.start + anchor.lines.len();
    let at = match map {
        // An outdated comment was not placed in the kept hashes: only its text finds it.
        Some(map) if !stored.comment.outdated => match map.range(range) {
            Mapped::Kept(range) => return Some(range),
            Mapped::Partly(range) => range.start,
            Mapped::Gone => anchor.start,
        },
        _ if now.get(range.clone()) == Some(&anchor.lines[..]) && !anchor.lines.is_empty() => {
            return Some(range);
        }
        _ => anchor.start,
    };
    anchor::relocate(&anchor, now, at)
}

/// Sets `stored` on the lines `range` of `now`: its place, text, context and their hashes.
fn place(stored: &mut Stored, now: &Lines, range: Range<usize>) {
    let anchor = Anchor::at(&now.hashes, range.clone(), CONTEXT);
    stored.hashes = anchor::pack(&anchor.lines);
    stored.above = anchor::pack(&anchor.before);
    stored.below = anchor::pack(&anchor.after);
    let comment = &mut stored.comment;
    comment.from = range.start as u32 + 1;
    comment.to = range.end as u32;
    comment.outdated = false;
    comment.code = now.quote(range.clone());
    comment.before = now.quote(range.start - anchor.before.len()..range.start);
    comment.after = now.quote(range.end..range.end + anchor.after.len());
}

/// Keeps `now`'s digest for `file`, and its hashes while a comment there is placed on them and
/// the file is short enough (dropped otherwise).
fn snapshot(kept: &mut Kept, file: &str, now: &Lines) {
    let digest = anchor::digest(&now.hashes);
    kept.digests.insert(file.to_owned(), digest);
    let placed = kept
        .comments
        .iter()
        .any(|c| c.comment.file == file && !c.comment.outdated);
    if placed && now.hashes.len() <= SNAPSHOT_LINES {
        kept.files
            .insert(file.to_owned(), anchor::pack(&now.hashes));
    } else {
        kept.files.remove(file);
    }
}

/// Who writes a comment (29.17): set by the service, never by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    /// Their login ([`ReviewComment::author`]).
    pub login: String,
    /// Their display name; `None` shows the login.
    pub name: Option<String>,
}

impl Author {
    /// A person by their `login` and `display` name (the owner's from `Share.owner`, a
    /// teammate's from the Sharing list), each cleaned as [`author_from`] cleans a name; a
    /// display name with nothing left is none.
    pub fn person(login: &str, display: &str) -> Self {
        let name = Some(cleaned(display)).filter(|name| !name.is_empty());
        Self {
            login: author_from(Some(login.to_owned())),
            name,
        }
    }
}

/// Who writes comments here until sharing is wired: the service's user (`USER`, `USERNAME` on
/// Windows), "you" without one, with no display name. Comments already kept keep their author.
pub fn author() -> Author {
    let user = std::env::var("USER").or(std::env::var("USERNAME"));
    Author {
        login: author_from(user.ok()),
        name: None,
    }
}

/// `name` as an author: without control characters, at most [`AUTHOR_CHARS`] characters;
/// "you" when nothing is left.
fn author_from(name: Option<String>) -> String {
    match cleaned(&name.unwrap_or_default()) {
        name if name.is_empty() => "you".to_owned(),
        name => name,
    }
}

/// `name` without control characters, at most [`AUTHOR_CHARS`] characters, trimmed.
fn cleaned(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(AUTHOR_CHARS)
        .collect();
    name.trim().to_owned()
}

/// The file `file` of the worktree at `dir`, checked as `open_file` checks it (relative, inside
/// the worktree through links, a regular file), at most [`READ_LIMIT`] bytes; never one in the
/// repository's `.git`, by its name or a link (R32.5.3): its lines go to every teammate.
fn read_file(dir: &Path, file: &str) -> io::Result<Option<Vec<u8>>> {
    let opened = crate::file::open_outside_git(dir, file)?;
    opened
        .map(|mut f| crate::git::read_limited(&mut f, READ_LIMIT))
        .transpose()
}

/// The answer to `request` on the comments of the worktree `path` of `projects`: `Comments`, or
/// `Error` saying why not; and whether they changed.
pub fn answer(
    projects: &Projects,
    comments: &Comments,
    path: String,
    request: Request,
) -> (Control, bool) {
    answer_then(projects, comments, path, request, &mut |_| {})
}

/// [`answer`], `then` given the comments under their lock once a change to them is saved
/// ([`Comments::handle_then`]).
pub fn answer_then(
    projects: &Projects,
    comments: &Comments,
    path: String,
    request: Request,
    then: &mut dyn FnMut(&[ReviewComment]),
) -> (Control, bool) {
    let what = match request {
        Request::List => "list the review comments",
        Request::Add { .. } => "add the comment",
        Request::Resolve { .. } => "change the comment",
        Request::Delete { .. } => "delete the comment",
        Request::Edit { .. } => "edit the comment",
    };
    let result = projects.worktree(&path).and_then(|dir| {
        let read = |file: &str| read_file(&dir, file);
        comments.handle_then(&path, &read, request, then)
    });
    match result {
        Ok((comments, changed)) => (Control::Comments { path, comments }, changed),
        Err(err) => {
            let message = format!("Cannot {what}: {err}");
            (Control::Error { message }, false)
        }
    }
}

#[cfg(test)]
mod tests;

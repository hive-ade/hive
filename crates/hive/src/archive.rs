//! Archived worktrees (38.13): a worktree's folder is removed and what was in it kept, until the
//! user deletes it. It can lose work, so:
//!
//! - **Saved, then read back, then removed.** [`Archives::archive`] writes everything
//!   ([`save`]), reads it back into another repository, and only then runs the archive script and
//!   removes the folder; the worktree is compared with what was saved right before. What fails
//!   leaves the worktree as it was, and its archive goes too, unless the worktree no longer has
//!   all of it.
//! - **Kept, or named.** Every file of the worktree is saved byte for byte, or git's own copy of it
//!   comes back, or [`Look::not_kept`] names it before the user confirms: the archive is of what
//!   that list said, or not made.
//! - **On its own.** An archive is one git bundle in Hive's folder (`archives/<id>/work.bundle`):
//!   the commits of the worktree that the repository's main branch does not have, what was staged
//!   and the files. So neither `git gc` nor the branch being deleted or moved touches it, and
//!   `git fetch <bundle>` reads it without Hive. The commits of the main branch it builds on stay
//!   in the repository, held by refs of Hive's own (`refs/hive/archives/<id>/`), which go with it.
//! - **Never over anything.** [`Archives::restore`] makes a new folder, on the archived branch only
//!   while that is where it was and in no other worktree, else on a new one. The archive stays.

use std::collections::HashSet;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, RwLock, RwLockReadGuard};
use std::time::Duration;

use hive_protocol::{Archive, KeptFile};
use serde::{Deserialize, Serialize};

use crate::git::read_limited;
use crate::projects::{risk, risky};
use crate::snapshot::object_id;
use crate::worktree::{self, Fill, Head};

mod left_out;
mod save;
use save::{Saved, Scratch};

/// The most archives kept: past it none is made until the user deletes some.
pub const MOST: usize = 500;
/// The longest one git call through the worktree's files may take.
const TIME: Duration = worktree::CHECKOUT_TIME;
/// The most bytes of an archive's `archive.json`.
const RECORD_LIMIT: u64 = 64 << 10;
/// The names tried for a folder or a branch when the archived one is taken.
const NAMES: usize = 100;

const RECORD: &str = "archive.json";
const BUNDLE: &str = "work.bundle";
/// What is being made, and what is being deleted: removed at start.
const NEW: &str = ".new-";
const GONE: &str = ".gone-";

const CHANGED: &str = "What is not kept changed since the list was made: look at the new one";
const MEANWHILE: &str = "Files changed while the worktree was archived";
const REPLAN: &str = "What it would come back as changed: look again";

/// An archive's `archive.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    project: String,
    path: String,
    branch: Option<String>,
    /// The commit it was on, and the ones holding its files and what was staged (in the bundle).
    head: String,
    files: String,
    staged: String,
    session: Option<Session>,
    changed: u64,
    archived_ms: u64,
    #[serde(default)]
    restored_ms: Option<u64>,
}

/// The last Claude session of an archived worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
}

/// What archiving a worktree would keep.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub changed: u64,
    pub branch: Option<String>,
    pub not_kept: Vec<KeptFile>,
    /// How many more there are.
    pub more: u64,
    pub notes: Vec<String>,
    /// The same only while all that is not kept is.
    pub token: String,
}

/// A worktree to archive, as the user confirmed it.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    /// The project's main worktree.
    pub root: &'a Path,
    pub path: &'a Path,
    pub token: &'a str,
    pub session: Option<&'a Session>,
    pub now_ms: u64,
}

/// How an archive would come back now.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Back {
    pub path: String,
    pub branch: Option<String>,
    /// Its Claude session's id, when it can go on there: Claude Code finds it by its folder.
    pub resume: Option<String>,
    pub notes: Vec<String>,
}

/// The archives in Hive's folder.
pub struct Archives {
    root: PathBuf,
    /// Hive is being uninstalled: true once nothing is under way ([`Archives::leave`]).
    left: RwLock<bool>,
    /// One is archived, or restored, at a time.
    one: Mutex<()>,
    /// The scratches made so far.
    made: AtomicU64,
}

impl Archives {
    /// The archives kept in `root` (Hive's `archives` folder).
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            left: RwLock::default(),
            one: Mutex::default(),
            made: AtomicU64::default(),
        }
    }

    /// Held by all that reads or writes the folder; refused once Hive is being uninstalled.
    fn entered(&self) -> io::Result<RwLockReadGuard<'_, bool>> {
        let left = self.left.read().unwrap_or_else(PoisonError::into_inner);
        if *left {
            return Err(io::Error::other("Hive is being uninstalled"));
        }
        Ok(left)
    }

    /// Hive is being uninstalled: waits for what is under way, and nothing makes the folder again.
    pub fn leave(&self) {
        *self.left.write().unwrap_or_else(PoisonError::into_inner) = true;
    }

    /// Removes what a stopped service left half made or half deleted (at start), before or after
    /// anything else is under way.
    pub fn sweep(&self) {
        let _alone = self.left.write().unwrap_or_else(PoisonError::into_inner);
        let entries = std::fs::read_dir(&self.root).into_iter().flatten();
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(NEW) || name.starts_with(GONE) {
                let _ = Self::drop_dir(&entry.path(), name.strip_prefix(GONE));
            }
        }
    }

    fn dir(&self, id: u64) -> PathBuf {
        self.root.join(id.to_string())
    }

    /// The ids of the archives, the latest first.
    fn ids(&self) -> io::Result<Vec<u64>> {
        let entries = match std::fs::read_dir(&self.root) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let id = |entry: std::fs::DirEntry| entry.file_name().to_str()?.parse().ok();
        let mut ids: Vec<u64> = entries.filter_map(Result::ok).filter_map(id).collect();
        ids.sort_by(|a, b| b.cmp(a));
        Ok(ids)
    }

    fn read(&self, id: u64) -> io::Result<Record> {
        Self::record(&self.dir(id))
    }

    /// What `archive.json` in `dir` says.
    fn record(dir: &Path) -> io::Result<Record> {
        let file = std::fs::File::open(dir.join(RECORD));
        if (file.as_ref()).is_err_and(|err| err.kind() == io::ErrorKind::NotFound) {
            return Err(io::Error::other("This archive is no longer there"));
        }
        let mut file = file?;
        let record: Record = serde_json::from_slice(&read_limited(&mut file, RECORD_LIMIT)?)?;
        // As Hive wrote it: these go on git's command line.
        let commits = [&record.head, &record.files, &record.staged];
        if !commits.iter().all(|id| object_id(id)) {
            return Err(io::Error::other("its record names no commit"));
        }
        Ok(record)
    }

    fn write(dir: &Path, record: &Record) -> io::Result<()> {
        let json = serde_json::to_vec(record)?;
        crate::wrapper::write_atomic(&dir.join(RECORD), &json, 0o600)
    }

    /// Every archive, the latest first, and why some cannot be read, if any.
    pub fn list(&self) -> (Vec<Archive>, Option<String>) {
        let ids = match self.ids() {
            Ok(ids) => ids,
            Err(err) => return (Vec::new(), Some(err.to_string())),
        };
        let mut unread = Vec::new();
        let mut archives = Vec::new();
        for id in ids {
            match self.read(id) {
                Ok(record) => archives.push(self.shown(id, record)),
                Err(err) => unread.push(format!("{}: {err}", self.dir(id).display())),
            }
        }
        let error = (!unread.is_empty()).then(|| unread.join("\n"));
        (archives, error)
    }

    fn shown(&self, id: u64, record: Record) -> Archive {
        let size = |name| std::fs::metadata(self.dir(id).join(name)).map_or(0, |m| m.len());
        let name = Path::new(&record.path).file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        Archive {
            id,
            name,
            project: record.project,
            path: record.path,
            branch: record.branch,
            session: record.session.map(|last| last.title),
            changed: record.changed,
            archived_ms: record.archived_ms,
            restored_ms: record.restored_ms,
            bytes: size(BUNDLE) + size(RECORD),
        }
    }

    /// Room to work in for the repository of `at`, gone once dropped.
    fn scratch(&self, at: &Path) -> io::Result<Scratch> {
        let n = self.made.fetch_add(1, Ordering::Relaxed);
        Scratch::new(self.root.join(format!("{NEW}{n}")), at)
    }

    /// An id no archive has, `now_ms` or the first free after it.
    fn free(&self, now_ms: u64) -> u64 {
        // Bounded: there are fewer archives than that.
        let mut ids = (now_ms..).take(MOST + 1);
        ids.find(|id| !self.dir(*id).exists()).unwrap_or(now_ms)
    }

    /// What archiving the worktree at `path`, of the project at `root`, would keep now.
    pub fn look(&self, root: &Path, path: &Path) -> io::Result<Look> {
        let _entered = self.entered()?;
        let scratch = self.scratch(path)?;
        Ok(scratch.look(root, path)?.0)
    }

    /// Archives the worktree `ask`: `script` runs once it is saved, `remove` removes its folder.
    pub fn archive(
        &self,
        ask: Ask,
        script: &dyn Fn() -> io::Result<()>,
        remove: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        let _entered = self.entered()?;
        let _one = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        if self.ids()?.len() >= MOST {
            return Err(io::Error::other(format!(
                "Hive keeps at most {MOST} archived worktrees: delete some first"
            )));
        }
        let id = self.free(ask.now_ms);
        let scratch = self.scratch(ask.path)?;
        let (look, saved, lost) = scratch.look(ask.root, ask.path)?;
        if look.token != ask.token {
            return Err(io::Error::other(CHANGED));
        }
        self.keep(id, &scratch, &saved, ask).inspect_err(|_| {
            let _ = self.discard(id);
        })?;
        let still = || scratch.save(ask.path);
        let told: HashSet<_> = lost.into_iter().collect();
        // Whether all that is there now is in the archive, or was named as lost.
        let whole = || {
            if !scratch.holds(ask.path, &saved, &still()?)? {
                return Ok(Some(MEANWHILE.to_owned()));
            }
            let lost = scratch.lost(ask.path, &saved)?;
            let new = lost.iter().find(|lost| !told.contains(lost));
            Ok(new.map(|new| {
                let path = new.shown().path;
                format!("{MEANWHILE}: {path} is new, and would be lost")
            }))
        };
        let unchanged = || {
            let changed =
                whole().unwrap_or_else(|err: io::Error| Some(format!("{MEANWHILE}: {err}")));
            changed.map_or(Ok(()), |why| Err(io::Error::other(why)))
        };
        let done = script().and_then(|()| unchanged()).and_then(|()| remove());
        done.map_err(|err| {
            // Whole still: the archive has nothing the worktree has not.
            if still().is_ok_and(|now| now == saved) {
                let _ = self.discard(id);
                return err;
            }
            let why = format!("{err}\nIts files as they were are kept in Archived worktrees");
            let risk = risk(&err);
            let err = io::Error::new(err.kind(), why);
            match risk {
                Some(risk) => risky(risk, err),
                None => err,
            }
        })
    }

    /// Writes the archive `id` of `saved`, reads it back, and only then gives it its name.
    fn keep(&self, id: u64, scratch: &Scratch, saved: &Saved, ask: Ask) -> io::Result<()> {
        let made = scratch.dir.join("archive");
        crate::mode::folder(&mut std::fs::DirBuilder::new(), 0o700).create(&made)?;
        let bundle = made.join(BUNDLE);
        let bases = scratch.bundle(ask.root, saved, &bundle)?;
        let written = std::fs::File::open(&bundle)?;
        crate::mode::set(&written, 0o600)?;
        written.sync_all()?;
        let check = Scratch::new(scratch.dir.join("check"), ask.root)?;
        check.load(ask.root, &bundle, (&saved.files, &saved.staged))?;
        let record = Record {
            project: text(ask.root)?.to_owned(),
            path: text(ask.path)?.to_owned(),
            branch: saved.branch.clone(),
            head: saved.head.clone(),
            files: saved.files.clone(),
            staged: saved.staged.clone(),
            session: ask.session.cloned(),
            changed: saved.changed,
            archived_ms: ask.now_ms,
            restored_ms: None,
        };
        Self::write(&made, &record)?;
        std::fs::File::open(&made)?.sync_all()?;
        std::fs::rename(&made, self.dir(id))?;
        std::fs::File::open(&self.root)?.sync_all()?;
        scratch.hold(ask.root, id, &bases)
    }

    /// Deletes the archive `id` for good. Answers what of it stays in its project, if anything.
    pub fn delete(&self, id: u64) -> io::Result<Option<String>> {
        let _entered = self.entered()?;
        self.discard(id)
    }

    fn discard(&self, id: u64) -> io::Result<Option<String>> {
        let gone = self.root.join(format!("{GONE}{id}"));
        // In one step: half deleted it would still be listed.
        match std::fs::rename(self.dir(id), &gone) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            renamed => renamed?,
        }
        Self::drop_dir(&gone, Some(&id.to_string()))
    }

    /// Deletes the folder `dir`, of the archive `id` if it is one's, and the refs it had made.
    /// Answers as [`Archives::delete`].
    fn drop_dir(dir: &Path, id: Option<&str>) -> io::Result<Option<String>> {
        let id = id.and_then(|id| id.parse().ok());
        let record = id.zip(Self::record(dir).ok());
        let stays = record.and_then(|(id, record)| Self::release(id, &record));
        std::fs::remove_dir_all(dir)?;
        Ok(stays)
    }

    /// The commits the archive `id` of `record` builds on are no longer kept for it. Says, and
    /// answers, why they still are: the archive goes all the same.
    fn release(id: u64, record: &Record) -> Option<String> {
        let (root, held) = (Path::new(&record.project), save::held(id));
        let stays = match root.exists() {
            true => format!(
                "Hive could not remove its refs under {held} in {}: {}",
                root.display(),
                save::release(root, id).err()?
            ),
            false => format!(
                "{} is no longer there. If the project was moved, Hive's refs under {held} stay \
                 in it, and git keeps the commits they name.",
                root.display()
            ),
        };
        eprintln!("hive: warning: {stays}");
        Some(stays)
    }

    /// Hive is being uninstalled, its archives with it: no repository keeps a ref for them.
    pub fn release_all(&self) {
        for id in self.ids().unwrap_or_default() {
            let record = self.read(id).ok();
            record.and_then(|record| Self::release(id, &record));
        }
    }

    /// The project of the archive `id`: its main worktree's path.
    pub fn project(&self, id: u64) -> io::Result<String> {
        Ok(self.read(id)?.project)
    }

    /// How the archive `id` would come back now, in its project at `root`.
    pub fn plan(&self, id: u64, root: &Path) -> io::Result<Back> {
        let _entered = self.entered()?;
        let record = self.read(id)?;
        let back = back(&record, root)?;
        let scratch = self.scratch(root)?;
        scratch.readable(&self.dir(id).join(BUNDLE))?;
        Ok(back)
    }

    /// Makes the archived worktree `id` again in its project at `root`, at `path` on `branch` as
    /// [`Archives::plan`] said. Answers what to tell.
    pub fn restore(
        &self,
        id: u64,
        root: &Path,
        (path, branch): (&str, Option<&str>),
        now_ms: u64,
    ) -> io::Result<Vec<String>> {
        let _entered = self.entered()?;
        let _one = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        let record = self.read(id)?;
        let back = back(&record, root)?;
        if (back.path.as_str(), back.branch.as_deref()) != (path, branch) {
            return Err(io::Error::other(REPLAN));
        }
        let scratch = self.scratch(root)?;
        // Read whole before anything is made.
        let ids = (record.files.as_str(), record.staged.as_str());
        scratch.load(root, &self.dir(id).join(BUNDLE), ids)?;
        scratch.give(root)?;
        let head = match branch {
            None => Head::Detached(&record.head),
            Some(branch) if worktree::has_branch(root, branch) => Head::Existing(branch),
            Some(branch) => Head::New {
                branch,
                start: Some(&record.head),
            },
        };
        let fill = Fill {
            // Again: reading the archive took a while.
            ready: &|| straight(Path::new(path)),
            files: &|at| scratch.fill(at, ids),
        };
        let notes = worktree::add_at(root, Path::new(path), head, TIME, Some(fill))?;
        let restored = Record {
            restored_ms: Some(now_ms),
            ..record
        };
        // It is back: a date that could not be written is no failure of that.
        if let Err(err) = Self::write(&self.dir(id), &restored) {
            eprintln!("hive: warning: cannot note that an archive was restored: {err}");
        }
        Ok(notes)
    }
}

/// A folder's name as text, which the record and git's arguments need.
fn text(path: &Path) -> io::Result<&str> {
    (path.to_str()).ok_or_else(|| io::Error::other("The folder's name is not text"))
}

/// Refuses the place `path` for a worktree unless it names one folder after the other, none of
/// those there a link: a branch checked out meanwhile may have put one in its way.
fn straight(path: &Path) -> io::Result<()> {
    let plain = |part| matches!(part, Component::RootDir | Component::Normal(_));
    let whole: PathBuf = path.components().collect();
    if !path.is_absolute() || !path.components().all(plain) || whole.as_os_str() != path.as_os_str()
    {
        return Err(io::Error::other(format!(
            "{} is not where a worktree was",
            path.display()
        )));
    }
    let folder = |over: &&Path| match over.symlink_metadata() {
        Ok(meta) => meta.is_dir(),
        Err(err) => err.kind() == io::ErrorKind::NotFound,
    };
    match path.ancestors().skip(1).find(|over| !folder(over)) {
        None => Ok(()),
        Some(over) => Err(io::Error::other(format!(
            "{} is a link, or no folder: the worktree does not come back through it",
            over.display()
        ))),
    }
}

/// Where and on what branch `record` comes back now in the project at `root`: as it was, or
/// beside what took its place.
fn back(record: &Record, root: &Path) -> io::Result<Back> {
    let mut notes = Vec::new();
    let listed = worktree::list(root)?;
    let path = Path::new(&record.path);
    straight(path)?;
    if path.starts_with(worktree::worktrees_dir(root)) {
        worktree::check_worktrees_dir(root)?;
    }
    // One whose folder is gone still has its place in git's list.
    let taken = |path: &str| {
        let path = Path::new(path);
        path.symlink_metadata().is_ok() || listed.iter().any(|wt| wt.path == path)
    };
    let at = beside(&record.path, &taken)?;
    if at != record.path {
        notes.push(format!(
            "{} is taken: it comes back in {at}, and what is there is not touched.",
            record.path
        ));
    }
    let short = &record.head[..7];
    let branch = match &record.branch {
        None => {
            notes.push(format!("It was on no branch: it comes back at {short}."));
            None
        }
        Some(branch) => {
            let holder = listed
                .iter()
                .find(|wt| wt.branch.as_deref() == Some(branch));
            let why = match (
                worktree::commit_of(root, &format!("refs/heads/{branch}")),
                holder,
            ) {
                (Some(tip), _) if tip != record.head => Some(format!(
                    "{branch} moved since: it is at {} now, and was at {short}",
                    &tip[..7]
                )),
                (Some(_), Some(holder)) => Some(format!(
                    "{branch} is checked out in {}",
                    holder.path.display()
                )),
                (Some(_), None) => None,
                (None, _) => {
                    notes.push(format!(
                        "{branch} was deleted: it is made again at {short}."
                    ));
                    None
                }
            };
            let on = match why {
                None => branch.clone(),
                Some(why) => {
                    let new = |name: &str| worktree::has_branch(root, name) || name == branch;
                    let on = beside(branch, &new)?;
                    notes.push(format!(
                        "{why}: it comes back on the new branch {on}, at {short}, and {branch} is \
                         not touched."
                    ));
                    on
                }
            };
            Some(on)
        }
    };
    let resume = record.session.as_ref().filter(|_| at == record.path);
    if resume.is_none()
        && let Some(session) = &record.session
    {
        notes.push(format!(
            "Its Claude session “{}” goes on only in the folder it was in.",
            session.title
        ));
    }
    Ok(Back {
        path: at,
        branch,
        resume: resume.map(|session| session.id.clone()),
        notes,
    })
}

/// `name`, or the first of `<name>-restored`, `<name>-restored-2`, … that is not `taken`.
fn beside(name: &str, taken: &dyn Fn(&str) -> bool) -> io::Result<String> {
    let others = (1..NAMES).map(|n| match n {
        1 => format!("{name}-restored"),
        n => format!("{name}-restored-{n}"),
    });
    let mut names = std::iter::once(name.to_owned()).chain(others);
    let free = names.find(|name| !taken(name));
    free.ok_or_else(|| io::Error::other(format!("{name} and every name beside it are taken")))
}

#[cfg(test)]
mod tests;

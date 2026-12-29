//! Putting a worktree's files back as they were at a turn, or before a restore (37.13). It can
//! destroy work, so:
//!
//! - **Planned, then done as planned.** [`Snapshots::plan`] lists every file it would change and
//!   every one it leaves (`kept`, with why), and a token of both; [`Snapshots::restore`] plans
//!   again and does nothing unless the token is the same.
//! - **Saved first.** Every file it changes is copied, byte for byte, and on the disk before the
//!   first is touched (`saves`); without that copy nothing is. [`Snapshots::undo`] puts back
//!   those it changed, whether it ended, stopped half way or was killed, unless one changed
//!   since.
//! - **Files only.** `HEAD`, the branch, the commits, the stash and the user's index are never
//!   written: what is staged stays staged.
//! - **Proven.** A file is written only with bytes the turn proves were its own, and deleted only
//!   when the turn proves that nothing was there (`proof`). Any other is kept, and named with why:
//!   so is one git ignores or was told not to look at, a repository nested in the worktree, a file
//!   larger than [`FILE_LIMIT`], and one with something else in its way.
//! - **No program of the repository runs:** git only reads its trees and its rules here, with no
//!   filter, no hook and no replaced object, and Hive itself writes the files, each blob checked
//!   against its id first.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::Instant;

use hive_protocol::{KeptFile, RestoreChange, RestoreFile, RestoreFrom, SavedFiles};

use super::disk::{Disk, Kind, Look, Seen, is_left};
use super::proof::{Proof, UNSEEN, over};
use super::saves::{self, Journal, Kept, Now, Save, Saved};
use super::{NOT_KEPT, Repo, Snapshots, Store, args, lock};
use crate::git;

/// The largest file restored or replaced: a larger one is left as it is.
pub const FILE_LIMIT: u64 = 100 << 20;
/// The most bytes one restore replaces and writes, together: past it nothing is restored.
const TOTAL_LIMIT: u64 = 512 << 20;
/// The most files one restore changes or names as left, and the most bytes of their names: the
/// user confirms a list that holds them all.
const FILES_LIMIT: usize = 5_000;
const NAMES_LIMIT: usize = 1 << 20;
/// The most entries looked at in a folder that is where a file was.
const FOLDER_LIMIT: usize = 10_000;

const CHANGED: &str = "The worktree changed since the list was made: look at the new one";
const IGNORED: &str = "git ignores it";

/// A worktree: its folder and its id.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub dir: &'a Path,
    pub id: &'a str,
}

/// What a restore would do.
#[derive(Debug, Default)]
pub struct Plan {
    pub files: Vec<RestoreFile>,
    pub kept: Vec<KeptFile>,
    /// Of what is there, what it becomes and what is kept: the same only while all of it is.
    pub token: String,
    steps: Vec<Step>,
}

/// A restore, or an undo, that ended: how many files it changed, and what puts them back.
#[derive(Debug, PartialEq, Eq)]
pub struct Done {
    pub files: u64,
    pub save: u64,
}

/// One that did not: when it stopped half way, how many files it had changed and what puts them
/// back; else nothing was changed.
#[derive(Debug, PartialEq, Eq)]
pub struct Failed {
    pub message: String,
    pub files: u64,
    pub save: Option<u64>,
}

impl From<io::Error> for Failed {
    fn from(err: io::Error) -> Self {
        Self {
            message: err.to_string(),
            files: 0,
            save: None,
        }
    }
}

/// What a file becomes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Goal {
    /// A blob's bytes.
    Blob { oid: String, exec: bool, link: bool },
    /// What another restore saved, in `bytes`.
    Saved {
        bytes: PathBuf,
        perm: u32,
        link: bool,
    },
    /// These bytes, its permissions as they are ([`Snapshots::rewrite`]).
    Text(Vec<u8>),
}

/// A file that may be restored: what git, or the save, says is there now (`Some(link)`; `None`:
/// nothing), and what it becomes (`None`: deleted).
#[derive(Debug, Clone)]
struct Want {
    path: String,
    now: Option<bool>,
    goal: Option<Goal>,
}

/// A file to change, as it was seen when it was planned.
#[derive(Debug)]
struct Step {
    path: String,
    seen: Option<Seen>,
    goal: Option<Goal>,
}

/// The store of the worktree a restore is of, held.
struct Held<'a> {
    store: Store,
    repo: Repo,
    index: PathBuf,
    at: Place<'a>,
    disk: Disk,
    _lock: MutexGuard<'a, Instant>,
}

impl Snapshots {
    /// Runs `work` with the store of the worktree `at` held: no snapshot, listing or other
    /// restore of the repository runs meanwhile.
    fn holding<T>(
        &self,
        at: Place,
        work: impl FnOnce(&Held) -> Result<T, Failed>,
    ) -> Result<T, Failed> {
        let repo = Repo::of(at.dir)?;
        let (store, held) = self.store(&repo);
        let index = store.index(at.id);
        let disk = Disk::open(at.dir)?;
        let comparing = self.comparing(&store, at.id);
        let _comparing = lock(&comparing);
        let _lock = lock(&held);
        self.stays()?;
        // Its turns may have gone while the repository was not there: what restores replaced
        // did not.
        store.create(&repo)?;
        work(&Held {
            store,
            repo,
            index,
            at,
            disk,
            _lock,
        })
    }

    /// Waits until the files of the worktree `at` are no longer being compared with a turn's: what
    /// restores there waits for that too, and this may be done before anything else is held.
    pub fn compared(&self, at: Place) -> io::Result<()> {
        let (store, _) = self.store(&Repo::of(at.dir)?);
        drop(lock(&self.comparing(&store, at.id)));
        Ok(())
    }

    /// What restoring the worktree `at`, or its one file `file`, to `from` would change now.
    pub fn plan(&self, at: Place, from: &RestoreFrom, file: Option<&str>) -> io::Result<Plan> {
        let planned = self.holding(at, |held| Ok(held.plan(from, file)?));
        planned.map_err(|failed| io::Error::other(failed.message))
    }

    /// Restores as [`Snapshots::plan`] said, which gave `token`. `may` is asked last, before the
    /// first file is changed.
    pub fn restore(
        &self,
        at: Place,
        (from, file): (&RestoreFrom, Option<&str>),
        token: &str,
        now_ms: u64,
        may: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        self.holding(at, |held| {
            let plan = held.plan(from, file)?;
            if plan.token != token {
                return Err(io::Error::other(CHANGED).into());
            }
            held.apply(plan.steps, (now_ms, false), may)
        })
    }

    /// Gives the file `path` the bytes `text` makes of it, as a restore of that one file: saved
    /// first, and put back by [`Snapshots::undo`]. It is looked at before `text` reads it, and
    /// nothing is written when it is another by then.
    pub fn rewrite(
        &self,
        at: Place,
        path: &str,
        text: impl FnOnce() -> io::Result<Vec<u8>>,
        now_ms: u64,
        may: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        self.holding(at, |held| {
            held.settled()?;
            let want = Want {
                path: path.to_owned(),
                now: Some(false),
                goal: None,
            };
            let seen = held.there(&want).map_err(io::Error::other)?;
            let step = Step {
                path: want.path,
                seen: Some(seen),
                goal: Some(Goal::Text(text()?)),
            };
            held.apply(vec![step], (now_ms, false), may)
        })
    }

    /// Puts back the files the restore `save` changed, unless one of them is no longer as the
    /// restore left it; `None` when all of them are back already.
    pub fn undo(
        &self,
        at: Place,
        save: u64,
        now_ms: u64,
        may: &dyn Fn() -> io::Result<()>,
    ) -> Result<Option<Done>, Failed> {
        self.holding(at, |held| {
            held.settled()?;
            let steps = held.undoing(save)?;
            if steps.is_empty() {
                return Ok(None);
            }
            held.apply(steps, (now_ms, true), may).map(Some)
        })
    }

    /// What the restores in the worktree `at` replaced, the latest first.
    pub fn saves(&self, at: Place) -> io::Result<Vec<SavedFiles>> {
        let (store, _) = self.store(&Repo::of(at.dir)?);
        Ok(saves::list(&store.saves(at.id)))
    }
}

impl Repo {
    /// Refuses while git is in the middle of something in the worktree at `dir`,
    /// this one's: a restore would confuse its files, and an archive (38.13) cannot keep it.
    pub(crate) fn settled(&self, dir: &Path) -> io::Result<()> {
        let going = [
            ("MERGE_HEAD", "A merge"),
            ("rebase-merge", "A rebase"),
            ("rebase-apply", "A rebase"),
            ("CHERRY_PICK_HEAD", "A cherry-pick"),
            ("REVERT_HEAD", "A revert"),
            // Between two of its commits, neither of those is there.
            ("sequencer", "A cherry-pick or a revert of several commits"),
        ];
        for (name, what) in going {
            // Beside the worktree's own index.
            if self.index.with_file_name(name).exists() {
                return Err(io::Error::other(format!(
                    "{what} is in progress in this worktree: finish it first"
                )));
            }
        }
        let unmerged = git::output(dir, &["ls-files", "--unmerged", "-z"], &[0])?;
        if !unmerged.is_empty() {
            return Err(io::Error::other(
                "Some files have conflicts to resolve in this worktree: resolve them first",
            ));
        }
        Ok(())
    }
}

impl Held<'_> {
    fn plan(&self, from: &RestoreFrom, file: Option<&str>) -> io::Result<Plan> {
        self.settled()?;
        let mut kept = Vec::new();
        let wants = match from {
            RestoreFrom::Turn { session, n } => self.since_turn((session, *n), file, &mut kept)?,
            RestoreFrom::Save { id } => self.since_save(*id, file, &mut kept)?,
        };
        let steps = self.steps(wants, &mut kept)?;
        kept.sort_by(|a, b| a.path.cmp(&b.path));
        let names = steps.iter().map(|s| &s.path);
        let names = names.chain(kept.iter().map(|k| &k.path));
        let (many, bytes) = names.fold((0, 0), |(n, b), path| (n + 1, b + path.len()));
        if many > FILES_LIMIT || bytes > NAMES_LIMIT {
            return Err(io::Error::other(format!(
                "{many} files differ, too many to restore at once: restore them one by one"
            )));
        }
        let mut token = DefaultHasher::new();
        (from, file).hash(&mut token);
        for step in &steps {
            (&step.path, &step.goal, &step.seen).hash(&mut token);
        }
        for left in &kept {
            (&left.path, &left.why).hash(&mut token);
        }
        let files = steps.iter().map(|step| RestoreFile {
            path: step.path.clone(),
            change: match (&step.seen, &step.goal) {
                (_, None) => RestoreChange::Delete,
                (None, _) => RestoreChange::BringBack,
                _ => RestoreChange::Write,
            },
        });
        Ok(Plan {
            files: files.collect(),
            kept,
            token: format!("{:016x}", token.finish()),
            steps,
        })
    }

    /// [`Repo::settled`] of the worktree this is of.
    fn settled(&self) -> io::Result<()> {
        self.repo.settled(self.at.dir)
    }

    /// The files that are not as they were when turn `n` of `session` started (its last one
    /// without `n`); those that cannot be put back go to `kept`.
    fn since_turn(
        &self,
        (session, n): (&str, Option<u64>),
        file: Option<&str>,
        kept: &mut Vec<KeptFile>,
    ) -> io::Result<Vec<Want>> {
        let mut turns = self.store.read().turns;
        let of = |id: &str| id == self.at.id;
        turns.retain(|t| of(&t.worktree) && t.session == session && n.is_none_or(|n| t.n == n));
        let turn = turns.into_iter().max_by_key(|t| t.n);
        let turn = turn.ok_or_else(|| io::Error::other(NOT_KEPT))?;
        let (store, dir) = (&self.store, self.at.dir);
        let proof = store.proof(turn.proof.as_deref())?;
        let tree = store.snapshot(dir, &self.repo, &self.index)?;
        let now: HashSet<Vec<u8>> = (store.inexact(dir, self.at.id, &tree)?.into_iter()).collect();
        let then = self.tree(&turn.tree)?;
        let mut entries = differing(&then, &self.tree(&tree)?);
        // The same to git, not on the disk: only their line endings changed, say.
        let same = {
            let differ: HashSet<&[u8]> = entries.iter().map(|e| e.name.as_slice()).collect();
            let other = |name: &[u8]| {
                proof.touched(dir, name) || now.contains(name) && !proof.inexact(name)
            };
            let same = then
                .iter()
                .filter(|e| !differ.contains(e.name.as_slice()) && other(&e.name));
            same.cloned().collect::<Vec<_>>()
        };
        entries.extend(same);
        let from = file.map(|file| self.renamed_from((&turn.tree, &tree), file));
        let from = from.transpose()?.flatten();
        let asked = |e: &Entry| {
            let is = |path: &[u8]| e.name == path;
            file.is_none_or(|file| is(file.as_bytes()) || from.as_deref().is_some_and(is))
        };
        let gone: HashSet<Vec<u8>> = (entries.iter())
            .filter(|e| e.now.is_none())
            .map(|e| e.name.clone())
            .collect();
        entries.retain(asked);
        self.restorable(entries, (&then, &gone), &proof, kept)
    }

    /// Every file of `tree`, as it was then and still is.
    fn tree(&self, tree: &str) -> io::Result<Vec<Entry>> {
        let ls = [
            "ls-tree",
            "-r",
            "-z",
            "--full-tree",
            "--end-of-options",
            tree,
        ];
        let out = self.store.plain(&ls, &[])?;
        let entry = |line: &[u8]| {
            let (meta, name) = line.split_at(line.iter().position(|&b| b == b'\t')?);
            let meta = String::from_utf8_lossy(meta);
            let mut meta = meta.split(' ');
            let (mode, _, oid) = (meta.next()?, meta.next()?, meta.next()?);
            let side = Some((mode.to_owned(), oid.to_owned()));
            Some(Entry {
                name: name[1..].to_vec(),
                then: side.clone(),
                now: side,
            })
        };
        Ok(out.split(|&b| b == 0).filter_map(entry).collect())
    }

    /// The name `file` had in the first of `trees`, when it was renamed until the second.
    fn renamed_from(&self, trees: (&str, &str), file: &str) -> io::Result<Option<Vec<u8>>> {
        let raw = (self.store).diff(self.at.dir, &self.index, trees, "--find-renames")?;
        let mut renames = crate::changes::parse_raw(&raw).into_iter();
        let renamed = renames.find(|(to, ..)| to == file.as_bytes());
        Ok(renamed.and_then(|(_, _, from)| from))
    }

    /// The `entries` that `proof` lets Hive put back, and that it may touch; the others go to
    /// `kept`. `then` are the turn's files, `gone` those that are there no more.
    fn restorable(
        &self,
        entries: Vec<Entry>,
        (then, gone): (&[Entry], &HashSet<Vec<u8>>),
        proof: &Proof,
        kept: &mut Vec<KeptFile>,
    ) -> io::Result<Vec<Want>> {
        let mut left = |name: &[u8], why: &str| kept.push(leave(name, why));
        let nested: HashSet<String> = (then.iter())
            .filter(|e| e.mode(NESTED))
            .map(|e| String::from_utf8_lossy(&e.name).to_lowercase())
            .collect();
        let mut wants = Vec::new();
        for entry in entries {
            let Ok(name) = std::str::from_utf8(&entry.name) else {
                left(&entry.name, "its name is not text");
                continue;
            };
            let proven = match entry.then {
                Some(_) => proof.exact(&entry.name),
                None => proof.absent(name, &nested),
            };
            if entry.mode(NESTED) {
                left(&entry.name, "it is a repository of its own");
            } else if proven {
                wants.push((name.to_owned(), entry));
            } else {
                left(&entry.name, proof.why(entry.then.is_some()));
            }
        }
        let hidden = self.hidden()?;
        let names = wants.iter().map(|(name, e)| (name, e.then.is_none()));
        let ignored = self.ignored(names)?;
        let blobs = wants
            .iter()
            .filter_map(|(_, e)| Some(e.then.as_ref()?.1.clone()));
        let sizes = self.store.sizes(blobs)?;
        let mut restorable = Vec::new();
        for (path, entry) in wants {
            let goal = entry.then.map(|(mode, oid)| Goal::Blob {
                exec: mode == "100755",
                link: mode == "120000",
                oid,
            });
            let size = match &goal {
                Some(Goal::Blob { oid, .. }) => sizes.get(oid).copied(),
                _ => Some(0),
            };
            let why = match size {
                _ if hidden.contains(path.as_bytes()) => "git was told not to look at its changes",
                _ if ignored.contains(&path) => IGNORED,
                None => "its content is no longer kept",
                Some(size) if size > FILE_LIMIT => TOO_LARGE,
                Some(_) => {
                    let now = entry.now.map(|(mode, _)| mode == "120000");
                    restorable.push(Want { path, now, goal });
                    continue;
                }
            };
            left(path.as_bytes(), why);
        }
        let paths = |deleted: bool| {
            let of = restorable
                .iter()
                .filter(move |w| w.goal.is_none() == deleted);
            of.map(|w| w.path.as_str())
        };
        let deleted: Vec<&str> = paths(true).collect();
        let back: HashSet<&[u8]> = paths(false).map(str::as_bytes).collect();
        let nested = (then.iter().filter(|e| e.mode(NESTED)))
            .map(|e| String::from_utf8_lossy(&e.name).into_owned());
        let there: Vec<String> = proof.names().iter().cloned().chain(nested).collect();
        let mut stay = self.twins(&deleted, then, |name| {
            gone.contains(name) && back.contains(name)
        });
        for name in self.spelled(&deleted, &there) {
            stay.insert(name, UNSEEN.to_owned());
        }
        restorable.retain(|w| match stay.get(&w.path) {
            Some(why) => {
                left(w.path.as_bytes(), why);
                false
            }
            None => true,
        });
        Ok(restorable)
    }

    /// The files the restore `id` changed that are not as they were before it.
    fn since_save(
        &self,
        id: u64,
        file: Option<&str>,
        kept: &mut Vec<KeptFile>,
    ) -> io::Result<Vec<Want>> {
        let mut wants = Vec::new();
        for (saved, now, look, bytes) in self.saved(id)? {
            if now != Now::Before && file.is_none_or(|file| file == saved.path) {
                wants.push(want(saved, &look, bytes));
            }
        }
        let names = wants.iter().map(|w| (&w.path, w.goal.is_none()));
        let ignored = self.ignored(names)?;
        wants.retain(|w| {
            let ignored = ignored.contains(&w.path);
            if ignored {
                kept.push(leave(w.path.as_bytes(), IGNORED));
            }
            !ignored
        });
        Ok(wants)
    }

    /// What puts back the files the restore `id` changed; an error when one of them is neither as
    /// it left it nor as it was before.
    fn undoing(&self, id: u64) -> io::Result<Vec<Step>> {
        let mut wants = Vec::new();
        for (saved, now, look, bytes) in self.saved(id)? {
            match now {
                Now::Before => {}
                Now::After => wants.push(want(saved, &look, bytes)),
                Now::Other => {
                    return Err(io::Error::other(format!(
                        "{} changed since the restore: its undo would lose that. The turn \
                         history can still put back what the restore replaced",
                        shown(&saved.path)
                    )));
                }
            }
        }
        let mut kept = Vec::new();
        let steps = self.steps(wants, &mut kept)?;
        if let Some(left) = kept.first() {
            let (path, why) = (shown(&left.path), &left.why);
            return Err(io::Error::other(format!("Cannot undo: {path}: {why}")));
        }
        Ok(steps)
    }

    /// Each file the restore `id` changed: what it is now, and where its bytes before it are.
    fn saved(&self, id: u64) -> io::Result<Vec<(Saved, Now, Look, PathBuf)>> {
        let (dir, mut save) = saves::read(&self.store.saves(self.at.id), id)?;
        let mut changed = Vec::new();
        for (i, saved) in std::mem::take(&mut save.files).into_iter().enumerate() {
            let look = self.disk.look(&saved.path)?;
            let (before, after) = (saves::before(&dir, i), saves::after(&dir, i));
            let now = if self.is(&saved.path, &look, saved.before.as_ref(), &before)? {
                Now::Before
            } else if self.is(&saved.path, &look, saved.after.as_ref(), &after)? {
                Now::After
            } else {
                Now::Other
            };
            if save.changed(i, now) {
                changed.push((saved, now, look, before));
            }
        }
        Ok(changed)
    }

    /// Whether what `look` found at `path` is what `kept` tells, whose bytes are in `saved`.
    fn is(&self, path: &str, look: &Look, kept: Option<&Kept>, saved: &Path) -> io::Result<bool> {
        match (look, kept) {
            (Look::There(seen), Some(kept)) => self.disk.holds(path, seen, kept, saved),
            // A folder is no file: what it holds is told on its own.
            (Look::There(seen), None) => Ok(seen.kind == Kind::Folder),
            (_, kept) => Ok(kept.is_none()),
        }
    }

    /// [`Held::steps_on`] the worktree's file system, asked itself whether it takes two names
    /// that differ only in case as one, whatever git's configuration says.
    fn steps(&self, wants: Vec<Want>, kept: &mut Vec<KeptFile>) -> io::Result<Vec<Step>> {
        self.steps_on(self.one(".git", ".GIT"), wants, kept)
    }

    /// The `wants` as steps, each file looked at now, deletions first (a file may go where a
    /// folder of theirs was); one that is not as told, or has something in its way, goes to
    /// `kept`. `cased`: the file system takes two names that differ only in case as one.
    fn steps_on(
        &self,
        cased: bool,
        wants: Vec<Want>,
        kept: &mut Vec<KeptFile>,
    ) -> io::Result<Vec<Step>> {
        let (deleted, written): (Vec<_>, Vec<_>) =
            wants.into_iter().partition(|w| w.goal.is_none());
        let twice = doubled(cased, written.iter().map(|w| w.path.as_str()));
        let twice = |want: &Want| twice.contains(&want.path.to_lowercase());
        let mut steps = Vec::new();
        for want in deleted {
            let seen = if twice(&want) {
                Err(TWICE.to_owned())
            } else {
                self.there(&want)
            };
            match seen {
                Ok(seen) => steps.push(Step {
                    seen: Some(seen),
                    path: want.path,
                    goal: None,
                }),
                Err(why) => kept.push(leave(want.path.as_bytes(), &why)),
            }
        }
        let going: HashMap<&str, [i128; 2]> = (steps.iter())
            .filter_map(|s| Some((s.path.as_str(), s.seen.as_ref()?.id)))
            .collect();
        let mut writes = Vec::new();
        for want in written {
            let seen = match want.now {
                _ if twice(&want) => Err(TWICE.to_owned()),
                Some(_) => self.there(&want).map(Some),
                None => self.free(&want.path, &going)?.map(|()| None),
            };
            match seen {
                Ok(seen) => writes.push(Step {
                    seen,
                    path: want.path,
                    goal: want.goal,
                }),
                Err(why) => kept.push(leave(want.path.as_bytes(), &why)),
            }
        }
        steps.extend(writes);
        Ok(steps)
    }

    /// The file or link there, as `want` says there is; else why it is left as it is.
    fn there(&self, want: &Want) -> Result<Seen, String> {
        let kind = if want.now == Some(true) {
            Kind::Link
        } else {
            Kind::File
        };
        match self.disk.look(&want.path).map_err(unseen)? {
            Look::There(seen) if seen.size > FILE_LIMIT => Err(TOO_LARGE.to_owned()),
            Look::There(seen) if seen.kind == kind => Ok(seen),
            Look::Blocked(by) => Err(in_the_way(&by)),
            _ => Err("it is not in the folder as git says".to_owned()),
        }
    }

    /// Whether nothing is at `path`, nor in its way, but the files `going`; else what is.
    fn free(&self, path: &str, going: &HashMap<&str, [i128; 2]>) -> io::Result<Result<(), String>> {
        let look = match self.disk.look(path) {
            Err(err) => return Ok(Err(unseen(err))),
            Ok(look) => look,
        };
        Ok(match look {
            Look::Missing => Ok(()),
            Look::Blocked(by) if going.contains_key(by.as_str()) => Ok(()),
            Look::Blocked(by) => Err(in_the_way(&by)),
            Look::There(seen) if seen.kind == Kind::Folder => {
                if self.only(path, going)? {
                    Ok(())
                } else {
                    Err("a folder is in its place".to_owned())
                }
            }
            // The same file by its name in another case, on a file system that ignores it.
            Look::There(seen) => {
                let same = |(name, id): (&&str, &[i128; 2])| {
                    *id == seen.id && name.to_lowercase() == path.to_lowercase()
                };
                if going.iter().any(same) {
                    Ok(())
                } else {
                    Err("a file git does not follow is in its place".to_owned())
                }
            }
        })
    }

    /// Whether every folder at and under `path` holds only files `going`, and some.
    fn only(&self, path: &str, going: &HashMap<&str, [i128; 2]>) -> io::Result<bool> {
        let mut folders = vec![path.to_owned()];
        let mut seen = 0;
        while let Some(folder) = folders.pop() {
            let mut empty = true;
            for entry in std::fs::read_dir(self.at.dir.join(&folder))? {
                let entry = entry?;
                empty = false;
                seen += 1;
                let name = format!("{folder}/{}", entry.file_name().to_string_lossy());
                let is_folder = entry.file_type()?.is_dir();
                if seen > FOLDER_LIMIT || !is_folder && !going.contains_key(name.as_str()) {
                    return Ok(false);
                }
                if is_folder {
                    folders.push(name);
                }
            }
            if empty {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// What the file system calls the file or folder `name`, if there.
    fn id(&self, name: &str) -> Option<(u64, u64)> {
        let there = self.at.dir.join(name).symlink_metadata();
        there.ok().map(|m| (m.dev(), m.ino()))
    }

    /// Whether the names `a` and `b` are one file.
    fn one(&self, a: &str, b: &str) -> bool {
        self.id(a).is_some_and(|id| self.id(b) == Some(id))
    }

    /// Of the files `deleted`, those that are one of `there`, or in it, spelled in another way:
    /// a file system may take several for one (an accent apart from its letter or not, whatever
    /// `core.precomposeUnicode` was or is), so it is asked itself.
    fn spelled(&self, deleted: &[&str], there: &[String]) -> Vec<String> {
        // Two names of plain letters differ in case at most, which [`Proof::absent`] knows.
        let plain = deleted.iter().all(|name| name.is_ascii());
        let other = there.iter().filter(|name| !plain || !name.is_ascii());
        let ids: HashSet<(u64, u64)> = other.filter_map(|name| self.id(name)).collect();
        let is = |name: &&&str| {
            let mut ids_over = over(name).filter_map(|part| self.id(part));
            ids_over.any(|id| ids.contains(&id))
        };
        (deleted.iter().filter(is)).map(|&n| n.to_owned()).collect()
    }

    /// Of the files `deleted`, not in the turn, those that are one of its files by another name
    /// (another case, another form of a letter), which this would delete with it: each with why it
    /// is left. `then` are the turn's files; those `back` come back under their own name.
    fn twins(
        &self,
        deleted: &[&str],
        then: &[Entry],
        back: impl Fn(&[u8]) -> bool,
    ) -> HashMap<String, String> {
        // Names of other letters are all compared by the file itself.
        let key = |name: &str| name.is_ascii().then(|| name.to_lowercase());
        let keys: HashSet<Option<String>> = deleted.iter().map(|name| key(name)).collect();
        let mut files = HashMap::new();
        for entry in then.iter().filter(|e| !back(&e.name)) {
            let name = String::from_utf8_lossy(&entry.name);
            if keys.contains(&key(&name))
                && let Ok(Look::There(seen)) = self.disk.look(&name)
            {
                files.insert(seen.id, name.into_owned());
            }
        }
        let mut twins = HashMap::new();
        for name in deleted {
            if let Ok(Look::There(seen)) = self.disk.look(name)
                && let Some(file) = files.get(&seen.id)
            {
                let why = format!("it is the same file as {}", shown(file));
                twins.insert((*name).to_owned(), why);
            }
        }
        twins
    }

    /// `git <args>` in the worktree with the user's index, given `paths` on stdin.
    fn asked<'p>(
        &self,
        git: &[&str],
        paths: impl Iterator<Item = &'p String>,
    ) -> io::Result<Vec<u8>> {
        let input: Vec<u8> = paths.flat_map(|p| [p.as_bytes(), b"\0"].concat()).collect();
        let command = self.store.working(self.at.dir, &self.repo.index, &[])?;
        let limits: (&[i32], u64) = (&[0, 1], super::proof::TREE_LIMIT);
        self.store.run_as(command, &args(git), &input, limits)
    }

    /// The files git was told not to look at (`--assume-unchanged`, a sparse checkout): what it
    /// says is there may not be.
    fn hidden(&self) -> io::Result<HashSet<Vec<u8>>> {
        let ls = args(&["ls-files", "-v", "-z"]);
        let git = self.store.working(self.at.dir, &self.repo.index, &[])?;
        let limits: (&[i32], u64) = (&[0], super::proof::TREE_LIMIT);
        let out = self.store.run_as(git, &ls, &[], limits)?;
        let hidden = out.split(|&b| b == 0).filter_map(|line| {
            let tag = line.first()?;
            (tag.is_ascii_lowercase() || *tag == b'S').then(|| line.get(2..))?
        });
        Ok(hidden.map(<[u8]>::to_vec).collect())
    }

    /// Those of `paths` that git ignores: one it does not track, and one a restore would delete
    /// (`true`) whatever tracks it now.
    fn ignored<'p>(
        &self,
        paths: impl Iterator<Item = (&'p String, bool)>,
    ) -> io::Result<HashSet<String>> {
        // What is past a link, or not there, is no file git ignores; and git refuses the first.
        let mut there = Vec::new();
        for (path, deleted) in paths {
            if matches!(self.disk.look(path), Ok(Look::There(_))) {
                there.push((path, deleted));
            }
        }
        let all = there.iter().map(|(path, _)| *path);
        let going = there.iter().filter(|(_, d)| *d).map(|(path, _)| *path);
        let mut out = self.asked(&["check-ignore", "-z", "--stdin"], all)?;
        out.extend(self.asked(&["check-ignore", "--no-index", "-z", "--stdin"], going)?);
        let found = out.split(|&b| b == 0).filter(|name| !name.is_empty());
        Ok(found
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect())
    }

    /// Does `steps`: saves every file they change, asks `may`, then changes them. A failure
    /// before the first is changed changes nothing. `undo`: they undo another restore.
    fn apply(
        &self,
        steps: Vec<Step>,
        (now_ms, undo): (u64, bool),
        may: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        if steps.is_empty() {
            return Err(io::Error::other("There is nothing to restore").into());
        }
        let saves = self.store.saves(self.at.id);
        let (id, dir) = saves::create(&saves, self.at.id, now_ms)?;
        let saved = self.save(&dir, &steps, (now_ms, undo)).and_then(|files| {
            may()?;
            Ok(files)
        });
        let files = saved.inspect_err(|_| saves::drop_dir(&dir))?;
        let total = steps.len();
        let mut journal = Journal::new(&dir);
        for (done, (step, saved)) in steps.iter().zip(&files).enumerate() {
            let (path, seen) = (&step.path, step.seen.as_ref());
            let bytes = saves::after(&dir, done);
            let changed = match &saved.after {
                Some(after) => self.disk.put(path, seen, (after, &bytes), id),
                // Nothing there and nothing wanted is never a step.
                None => seen.map_or(Ok(()), |seen| self.disk.remove(path, seen, id)),
            };
            if let Err(err) = changed {
                return Err(stopped((id, &dir), journal, (done, total), (path, &err)));
            }
            journal.step();
        }
        journal.end();
        saves::trim(&saves, now_ms, saves::SIZE_CAP);
        Ok(Done {
            files: total as u64,
            save: id,
        })
    }

    /// Saves in `dir` what `steps` replace and what they write, and their list.
    fn save(
        &self,
        dir: &Path,
        steps: &[Step],
        (now_ms, undo): (u64, bool),
    ) -> io::Result<Vec<Saved>> {
        let blob = |step: &Step| match &step.goal {
            Some(Goal::Blob { oid, .. }) => Some(oid.clone()),
            _ => None,
        };
        let blobs: Vec<(usize, String)> = (steps.iter().enumerate())
            .filter_map(|(i, step)| Some((i, blob(step)?)))
            .collect();
        let sizes = self.store.sizes(blobs.iter().map(|(_, oid)| oid.clone()))?;
        let written: u64 = (blobs.iter()).filter_map(|(_, oid)| sizes.get(oid)).sum();
        let replaced: u64 = steps
            .iter()
            .filter_map(|s| Some(s.seen.as_ref()?.size))
            .sum();
        if too_much(written, replaced) {
            return Err(io::Error::other(
                "These files are too large together to restore at once: restore them one by one",
            ));
        }
        let new = new_perm(dir)?;
        let mut files = Vec::new();
        for (i, step) in steps.iter().enumerate() {
            let before = match &step.seen {
                Some(seen) => {
                    self.disk.copy(&step.path, seen, &saves::before(dir, i))?;
                    let link = seen.kind == Kind::Link;
                    let perm = if link { 0 } else { seen.perm };
                    Some(Kept { perm, link })
                }
                None => None,
            };
            let after = match &step.goal {
                Some(Goal::Saved { bytes, perm, link }) => {
                    let from = std::fs::File::open(bytes)?;
                    let to = saves::after(dir, i);
                    crate::cow::copy_new(&crate::cow::System, from, &to)?;
                    attributed(bytes, &to);
                    Some(Kept {
                        perm: *perm,
                        link: *link,
                    })
                }
                Some(Goal::Text(text)) => {
                    let mut options = std::fs::File::options();
                    let options = crate::mode::create(options.write(true).create_new(true), 0o600);
                    let to = saves::after(dir, i);
                    options.open(&to)?.write_all(text)?;
                    attributed(&saves::before(dir, i), &to);
                    before.clone()
                }
                Some(Goal::Blob { exec, link, .. }) => {
                    let was = before.as_ref().filter(|b| !b.link);
                    let perm = with_exec(was.map_or(new, |was| was.perm), *exec);
                    let perm = if *link { 0 } else { perm };
                    Some(Kept { perm, link: *link })
                }
                None => None,
            };
            files.push(Saved {
                path: step.path.clone(),
                before,
                after,
            });
        }
        self.check_out(dir, &blobs, steps)?;
        for (i, _) in &blobs {
            // A tree tells none: a file written over keeps its own.
            attributed(&saves::before(dir, *i), &saves::after(dir, *i));
        }
        let save = Save {
            made_ms: now_ms,
            undo,
            files,
            done: None,
            ended: false,
        };
        saves::write(dir, &save)?;
        Ok(save.files)
    }

    /// Writes each blob's exact bytes to its file's `after` in `dir`: through an index of plain
    /// numbered files, away from the worktree, so no attribute, filter or line ending applies and
    /// no name of the repository's is used. Each is then read back against its id: git takes an
    /// object of a damaged repository at its word.
    fn check_out(&self, dir: &Path, blobs: &[(usize, String)], steps: &[Step]) -> io::Result<()> {
        if blobs.is_empty() {
            return Ok(());
        }
        let index = dir.join("index");
        let git = |args: &[&str], input: &[u8]| {
            let mut command = self.store.command(dir)?;
            command
                .args(["-c", "core.autocrlf=false", "-c", "core.eol=lf"])
                .args(["-c", "core.attributesFile=", "-c", "core.bare=false"])
                .arg("--git-dir")
                .arg(self.store.bare())
                .arg("--work-tree")
                .arg(dir)
                .env("GIT_ATTR_NOSYSTEM", "1")
                .env("GIT_INDEX_FILE", &index);
            self.store.run(command, &super::args(args), input)
        };
        let input: String = (blobs.iter())
            .map(|(i, oid)| format!("100644 {oid}\t{i}.after\n"))
            .collect();
        git(&["update-index", "--index-info"], input.as_bytes())?;
        git(&["checkout-index", "-a"], &[])?;
        std::fs::remove_file(&index)?;
        let names: String = (blobs.iter())
            .map(|(i, _)| format!("{i}.after\n"))
            .collect();
        let hash = ["hash-object", "--no-filters", "--stdin-paths"];
        let ids = git(&hash, names.as_bytes())?;
        let ids = String::from_utf8_lossy(&ids);
        let mut ids = ids.lines();
        for (i, oid) in blobs {
            if ids.next() != Some(oid) {
                let name = steps
                    .get(*i)
                    .map(|step| shown(&step.path))
                    .unwrap_or_default();
                let why = format!("The repository's copy of {name} is damaged");
                return Err(io::Error::other(why));
            }
        }
        Ok(())
    }
}

/// The end of the restore `id`, kept in `dir`, that `err` stopped at `path`, `done` of `total`
/// files before it. A file that could not go back to its place did change: it counts, and what
/// undoes it is kept.
fn stopped(
    (id, dir): (u64, &Path),
    mut journal: Journal,
    (done, total): (usize, usize),
    (path, err): (&str, &io::Error),
) -> Failed {
    let done = if is_left(err) {
        journal.step();
        done + 1
    } else {
        done
    };
    journal.end();
    if done == 0 {
        saves::drop_dir(dir);
    }
    let path = shown(path);
    Failed {
        message: format!("Stopped at {path}, after {done} of {total} files: {err}"),
        files: done as u64,
        save: (done > 0).then_some(id),
    }
}

const TOO_LARGE: &str = "it is larger than 100 MiB";
const TWICE: &str = "another file's name differs from its own only in case";

/// Gives the copy `to` the extended attributes of the copy `from`, when there is one.
fn attributed(from: &Path, to: &Path) {
    if let (Ok(from), Ok(to)) = (std::fs::File::open(from), std::fs::File::open(to)) {
        crate::cow::copy_attributes(&from, &to);
    }
}

/// Of `names`, in lower case, those that are the same but for their case, where the disk takes
/// them as one (`cased`).
fn doubled<'n>(cased: bool, names: impl Iterator<Item = &'n str>) -> HashSet<String> {
    let mut seen = HashSet::new();
    let names = names.filter(|_| cased).map(str::to_lowercase);
    names.filter(|name| !seen.insert(name.clone())).collect()
}

/// The mode of a repository nested in another.
const NESTED: &str = "160000";

/// Whether `written` and `replaced` bytes are too many for one restore.
fn too_much(written: u64, replaced: u64) -> bool {
    written.saturating_add(replaced) > TOTAL_LIMIT
}

/// A file of a diff between two trees: its mode and blob in each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub name: Vec<u8>,
    pub then: Option<(String, String)>,
    pub now: Option<(String, String)>,
}

impl Entry {
    /// Whether it has the mode `is` in either tree.
    fn mode(&self, is: &str) -> bool {
        let sides = [&self.then, &self.now];
        sides.iter().any(|s| s.as_ref().is_some_and(|s| s.0 == is))
    }
}

/// The files that differ between two trees ([`Held::tree`]), by name.
fn differing(then: &[Entry], now: &[Entry]) -> Vec<Entry> {
    let new = |entry: &Entry| Entry {
        then: None,
        ..entry.clone()
    };
    let mut all: BTreeMap<&[u8], Entry> = (now.iter())
        .map(|entry| (entry.name.as_slice(), new(entry)))
        .collect();
    for was in then {
        let now = all.remove(was.name.as_slice()).and_then(|entry| entry.now);
        if now != was.then {
            let entry = Entry { now, ..was.clone() };
            all.insert(&was.name, entry);
        }
    }
    all.into_values().collect()
}

/// The files of a git diff's `--raw -z --no-abbrev` output `raw`, without renames.
pub(super) fn entries(raw: &[u8]) -> Vec<Entry> {
    let fields: Vec<&[u8]> = raw.split(|&b| b == 0).collect();
    let entry = |[meta, name]: &[&[u8]; 2]| {
        let meta = String::from_utf8_lossy(meta.strip_prefix(b":")?).into_owned();
        let mut parts = meta.split(' ');
        let mut next = || parts.next();
        let (then, now, was, is) = (next()?, next()?, next()?, next()?);
        let side =
            |mode: &str, oid: &str| (mode != "000000").then(|| (mode.to_owned(), oid.to_owned()));
        Some(Entry {
            name: name.to_vec(),
            then: side(then, was),
            now: side(now, is),
        })
    };
    fields.as_chunks::<2>().0.iter().filter_map(entry).collect()
}

/// `saved` as it was before its restore, wanted where `look` was found.
fn want(saved: Saved, look: &Look, bytes: PathBuf) -> Want {
    let now = match look {
        Look::There(seen) if seen.kind != Kind::Folder => Some(seen.kind == Kind::Link),
        _ => None,
    };
    let goal = saved.before.map(|kept| Goal::Saved {
        bytes,
        perm: kept.perm,
        link: kept.link,
    });
    Want {
        path: saved.path,
        now,
        goal,
    }
}

fn leave(name: &[u8], why: &str) -> KeptFile {
    KeptFile {
        path: String::from_utf8_lossy(name).into_owned(),
        why: why.to_owned(),
    }
}

/// Why a file is left that could not be looked at.
fn unseen(err: io::Error) -> String {
    format!("Hive cannot look at it: {err}")
}

/// Why a file is left whose folder is a file, a link or a repository of its own.
fn in_the_way(by: &str) -> String {
    format!("{} is in its way", shown(by))
}

/// A file's name in a message.
fn shown(path: &str) -> String {
    crate::adapter::clip(path, super::NAME_CHARS)
}

/// The permissions a new program gets in `dir`, which the umask cuts.
fn new_perm(dir: &Path) -> io::Result<u32> {
    let path = dir.join("new");
    let mut options = std::fs::OpenOptions::new();
    let file = crate::mode::create(options.write(true).create_new(true), 0o777).open(&path)?;
    let perm = crate::mode::of(&file.metadata()?) & 0o777;
    std::fs::remove_file(path)?;
    Ok(perm)
}

/// `perm` for a program (`exec`), or not: who may read it may run it, as git does.
fn with_exec(perm: u32, exec: bool) -> u32 {
    if exec {
        perm | (perm & 0o444) >> 2
    } else {
        perm & !0o111
    }
}

#[cfg(test)]
mod tests;

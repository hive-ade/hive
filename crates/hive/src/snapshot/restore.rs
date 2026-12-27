//! Putting a worktree's files back as they were at a turn, or before a restore (37.13). It can
//! destroy work, so:
//!
//! - **Planned, then done as planned.** [`Snapshots::plan`] lists every file it would change and
//!   every one it leaves (`kept`, with why), and a token of both; [`Snapshots::restore`] plans
//!   again and does nothing unless the token is the same.
//! - **Saved first.** Every file it changes is copied, byte for byte, before the first is
//!   touched (`saves`); without that copy nothing is. [`Snapshots::undo`] puts them back,
//!   whether the restore ended or stopped half way, unless one changed since.
//! - **Files only.** `HEAD`, the branch, the commits, the stash and the user's index are never
//!   written: what is staged stays staged.
//! - **Exact.** A file git converts as it stores it (`Turn::converted`) cannot be given back as
//!   it was: it is kept, never written changed. So is one git ignores, now or at the turn, a
//!   repository nested in the worktree, a file larger than [`FILE_LIMIT`], and one with something
//!   else in its way.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::Instant;

use hive_protocol::{KeptFile, RestoreChange, RestoreFile, RestoreFrom, SavedFiles};

use super::disk::{Disk, Kind, Look, Seen};
use super::saves::{self, Kept, Save, Saved};
use super::{LISTED, NOT_KEPT, Repo, Snapshots, Store, args, lock};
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
        let _lock = lock(&held);
        work(&Held {
            store,
            repo,
            index,
            at,
            disk,
            _lock,
        })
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
            held.apply(plan.steps, now_ms, may)
        })
    }

    /// Puts back the files the restore `save` changed, unless one of them is no longer as the
    /// restore left it.
    pub fn undo(
        &self,
        at: Place,
        save: u64,
        now_ms: u64,
        may: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        self.holding(at, |held| {
            held.settled()?;
            let steps = held.undoing(save)?;
            held.apply(steps, now_ms, may)
        })
    }

    /// What the restores in the worktree `at` replaced, the latest first.
    pub fn saves(&self, at: Place) -> io::Result<Vec<SavedFiles>> {
        let (store, _) = self.store(&Repo::of(at.dir)?);
        Ok(saves::list(&store.saves(at.id)))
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

    /// Refuses while git is in the middle of something whose files a restore would confuse.
    fn settled(&self) -> io::Result<()> {
        let going = [
            ("MERGE_HEAD", "A merge"),
            ("rebase-merge", "A rebase"),
            ("rebase-apply", "A rebase"),
            ("CHERRY_PICK_HEAD", "A cherry-pick"),
            ("REVERT_HEAD", "A revert"),
        ];
        for (name, what) in going {
            // Beside the worktree's own index.
            if self.repo.index.with_file_name(name).exists() {
                return Err(io::Error::other(format!(
                    "{what} is in progress in this worktree: finish it first"
                )));
            }
        }
        let unmerged = git::output(self.at.dir, &["ls-files", "--unmerged", "-z"], &[0])?;
        if !unmerged.is_empty() {
            return Err(io::Error::other(
                "Some files have conflicts to resolve in this worktree: resolve them first",
            ));
        }
        Ok(())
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
        let then = match turn.converted.as_deref() {
            None => return Err(io::Error::other(LISTED)),
            Some("") => HashSet::new(),
            Some(list) => names(&self.git(&["cat-file", "blob", list], &[], &[0])?),
        };
        let (store, dir) = (&self.store, self.at.dir);
        let tree = store.snapshot(dir, &self.repo, &self.index)?;
        let now = names(&store.converted(dir, &self.index, &tree)?);
        let raw = store.diff(dir, &self.index, (&turn.tree, &tree), "--no-renames")?;
        let mut wants = wants(&raw);
        // The same to git, not on the disk: only their line endings changed, say.
        let listed: HashSet<&[u8]> = wants.iter().map(|w| w.name.as_slice()).collect();
        let same = then.symmetric_difference(&now);
        let same: Vec<&Vec<u8>> = same.filter(|p| !listed.contains(p.as_slice())).collect();
        let same = self.unchanged(&turn.tree, &same)?;
        wants.extend(same);
        let from = file.map(|file| self.renamed_from((&turn.tree, &tree), file));
        let from = from.transpose()?.flatten();
        let asked = |w: &Entry| {
            let is = |path: &[u8]| w.name == path;
            file.is_none_or(|file| is(file.as_bytes()) || from.as_deref().is_some_and(is))
        };
        // A `.gitignore` that changed since, restored or not, tells what was ignored then.
        let rules = |w: &Entry| w.name.ends_with(b".gitignore");
        let rules = wants.iter().any(rules).then_some(turn.tree.as_str());
        wants.retain(asked);
        self.restorable(wants, &then, rules, kept)
    }

    /// The files named `names`, the same in `tree` as now: as they were then.
    fn unchanged(&self, tree: &str, names: &[&Vec<u8>]) -> io::Result<Vec<Entry>> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let names: HashSet<&[u8]> = names.iter().map(|name| name.as_slice()).collect();
        let ls = args(&["ls-tree", "-r", "-z", "--end-of-options", tree]);
        let git = self.store.working(self.at.dir, &self.index, &[])?;
        let limits: (&[i32], u64) = (&[0], super::TREE_LIMIT);
        let out = self.store.run_as(git, &ls, &[], limits)?;
        let entry = |line: &[u8]| {
            let (meta, name) = line.split_at(line.iter().position(|&b| b == b'\t')?);
            let meta = String::from_utf8_lossy(meta);
            let mut meta = meta.split(' ');
            let (mode, _, oid) = (meta.next()?, meta.next()?, meta.next()?);
            let side = Some((mode.to_owned(), oid.to_owned()));
            names.contains(&name[1..]).then(|| Entry {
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

    /// The `entries` that git and Hive can put back exactly, and may touch; the others go to
    /// `kept`. `then` are the turn's converted files, `rules` its tree when its ignore rules are
    /// not today's.
    fn restorable(
        &self,
        entries: Vec<Entry>,
        then: &HashSet<Vec<u8>>,
        rules: Option<&str>,
        kept: &mut Vec<KeptFile>,
    ) -> io::Result<Vec<Want>> {
        let mut left = |name: &[u8], why: &str| kept.push(leave(name, why));
        let mut wants = Vec::new();
        for entry in entries {
            let sides = [&entry.then, &entry.now];
            let mode = |is: &str| sides.iter().any(|s| s.as_ref().is_some_and(|s| s.0 == is));
            let why = if mode("160000") {
                Some("it is a repository of its own")
            } else if entry.then.is_some() && then.contains(&entry.name) {
                Some("git had not stored its exact bytes (line endings, an encoding or Git LFS)")
            } else {
                None
            };
            match (std::str::from_utf8(&entry.name), why) {
                (Err(_), _) => left(&entry.name, "its name is not text"),
                (_, Some(why)) => left(&entry.name, why),
                (Ok(name), None) => wants.push((name.to_owned(), entry)),
            }
        }
        let hidden = self.hidden()?;
        let encoded = self.encoded(wants.iter().map(|(name, _)| name))?;
        let ignored = self.ignored(
            wants.iter().map(|(name, e)| (name, e.then.is_none())),
            rules,
        )?;
        let blobs = wants.iter().filter_map(|(_, e)| Some(&e.then.as_ref()?.1));
        let sizes = self.sizes(blobs)?;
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
                _ if encoded.contains(&path) => "git stores it in another encoding",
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
        Ok(restorable)
    }

    /// The files the restore `id` changed that are not as they were before it.
    fn since_save(
        &self,
        id: u64,
        file: Option<&str>,
        kept: &mut Vec<KeptFile>,
    ) -> io::Result<Vec<Want>> {
        let (dir, save) = saves::read(&self.store.saves(self.at.id), id)?;
        let mut wants = Vec::new();
        for (i, saved) in save.files.into_iter().enumerate() {
            if file.is_some_and(|file| file != saved.path) {
                continue;
            }
            let bytes = saves::before(&dir, i);
            let look = self.disk.look(&saved.path)?;
            if !self.is(&saved.path, &look, saved.before.as_ref(), &bytes)? {
                wants.push(want(saved, &look, bytes));
            }
        }
        let names = wants.iter().map(|w| (&w.path, w.goal.is_none()));
        let ignored = self.ignored(names, None)?;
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
        let (dir, save) = saves::read(&self.store.saves(self.at.id), id)?;
        let mut wants = Vec::new();
        for (i, saved) in save.files.into_iter().enumerate() {
            let look = self.disk.look(&saved.path)?;
            let bytes = saves::before(&dir, i);
            // Not reached when the restore stopped half way.
            if self.is(&saved.path, &look, saved.before.as_ref(), &bytes)? {
                continue;
            }
            let after = saves::after(&dir, i);
            if !self.is(&saved.path, &look, saved.after.as_ref(), &after)? {
                return Err(io::Error::other(format!(
                    "{} changed since the restore: its undo would lose that. The turn history \
                     can still put back what the restore replaced",
                    shown(&saved.path)
                )));
            }
            wants.push(want(saved, &look, bytes));
        }
        let mut kept = Vec::new();
        let steps = self.steps(wants, &mut kept)?;
        if let Some(left) = kept.first() {
            let (path, why) = (shown(&left.path), &left.why);
            return Err(io::Error::other(format!("Cannot undo: {path}: {why}")));
        }
        Ok(steps)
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

    /// The `wants` as steps, each file looked at now, deletions first (a file may go where a
    /// folder of theirs was); one that is not as told, or has something in its way, goes to
    /// `kept`.
    fn steps(&self, wants: Vec<Want>, kept: &mut Vec<KeptFile>) -> io::Result<Vec<Step>> {
        let (deleted, written): (Vec<_>, Vec<_>) =
            wants.into_iter().partition(|w| w.goal.is_none());
        let mut steps = Vec::new();
        for want in deleted {
            match self.there(&want)? {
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
        let cased = self.cased()?;
        let mut folded: HashMap<String, usize> = HashMap::new();
        for want in written.iter().filter(|_| cased) {
            *folded.entry(want.path.to_lowercase()).or_default() += 1;
        }
        let mut writes = Vec::new();
        for want in written {
            let twice = folded
                .get(&want.path.to_lowercase())
                .is_some_and(|&n| n > 1);
            let seen = match want.now {
                _ if twice => Err("another file's name differs from its own only in case".into()),
                Some(_) => self.there(&want)?.map(Some),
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
    fn there(&self, want: &Want) -> io::Result<Result<Seen, String>> {
        let kind = if want.now == Some(true) {
            Kind::Link
        } else {
            Kind::File
        };
        Ok(match self.disk.look(&want.path)? {
            Look::There(seen) if seen.size > FILE_LIMIT => Err(TOO_LARGE.to_owned()),
            Look::There(seen) if seen.kind == kind => Ok(seen),
            Look::Blocked(by) => Err(in_the_way(&by)),
            _ => Err("it is not in the folder as git says".to_owned()),
        })
    }

    /// Whether nothing is at `path`, nor in its way, but the files `going`; else what is.
    fn free(&self, path: &str, going: &HashMap<&str, [i128; 2]>) -> io::Result<Result<(), String>> {
        Ok(match self.disk.look(path)? {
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

    /// Whether the worktree's file system takes two names that differ only in case as one, as
    /// git found when it made the repository.
    fn cased(&self) -> io::Result<bool> {
        let ask = ["config", "--type=bool", "--get", "core.ignorecase"];
        Ok(git::output(self.at.dir, &ask, &[0, 1])?.starts_with(b"true"))
    }

    /// `git <args>` in the store with `input`.
    fn git(&self, git: &[&str], input: &[u8], ok: &[i32]) -> io::Result<Vec<u8>> {
        let mut command = self.store.command(&self.store.dir)?;
        command.arg("--git-dir").arg(self.store.bare());
        let limits = (ok, super::TREE_LIMIT);
        self.store.run_as(command, &args(git), input, limits)
    }

    /// `git <args>` in the worktree with `index`, given `paths` on stdin.
    fn asked<'p>(
        &self,
        index: &Path,
        git: &[&str],
        paths: impl Iterator<Item = &'p String>,
    ) -> io::Result<Vec<u8>> {
        let input: Vec<u8> = paths.flat_map(|p| [p.as_bytes(), b"\0"].concat()).collect();
        let command = self.store.working(self.at.dir, index, &[])?;
        let limits: (&[i32], u64) = (&[0, 1], super::TREE_LIMIT);
        self.store.run_as(command, &args(git), &input, limits)
    }

    /// The sizes of `blobs`; one git no longer has is left out.
    fn sizes<'b>(
        &self,
        blobs: impl Iterator<Item = &'b String>,
    ) -> io::Result<HashMap<String, u64>> {
        let input: String = blobs.map(|oid| format!("{oid}\n")).collect();
        let out = self.git(&["cat-file", "--batch-check"], input.as_bytes(), &[0])?;
        let out = String::from_utf8_lossy(&out);
        let size = |line: &str| {
            let (oid, rest) = line.split_once(" blob ")?;
            Some((oid.to_owned(), rest.parse().ok()?))
        };
        Ok(out.lines().filter_map(size).collect())
    }

    /// The files git was told not to look at (`--assume-unchanged`, a sparse checkout): what it
    /// says is there may not be.
    fn hidden(&self) -> io::Result<HashSet<Vec<u8>>> {
        let ls = args(&["ls-files", "-v", "-z"]);
        let git = self.store.working(self.at.dir, &self.index, &[])?;
        let limits: (&[i32], u64) = (&[0], super::TREE_LIMIT);
        let out = self.store.run_as(git, &ls, &[], limits)?;
        let hidden = out.split(|&b| b == 0).filter_map(|line| {
            let tag = line.first()?;
            (tag.is_ascii_lowercase() || *tag == b'S').then(|| line.get(2..))?
        });
        Ok(hidden.map(<[u8]>::to_vec).collect())
    }

    /// Those of `paths` that git stores in another encoding than the disk's.
    fn encoded<'p>(&self, paths: impl Iterator<Item = &'p String>) -> io::Result<HashSet<String>> {
        let ask = ["check-attr", "-z", "--stdin", "working-tree-encoding"];
        let out = self.asked(&self.repo.index, &ask, paths)?;
        let fields: Vec<&[u8]> = out.split(|&b| b == 0).collect();
        let set = fields.as_chunks::<3>().0.iter();
        let set = set.filter(|[_, _, value]| !matches!(*value, b"unspecified" | b"unset"));
        Ok(set
            .map(|[path, ..]| String::from_utf8_lossy(path).into_owned())
            .collect())
    }

    /// Those of `paths` that git ignores: one it does not track by today's rules; and one a
    /// restore would delete (`true`) by today's rules or the turn's (`rules`, its tree, when
    /// they are others), whatever tracks it now: an ignored file is not known to be new.
    fn ignored<'p>(
        &self,
        paths: impl Iterator<Item = (&'p String, bool)>,
        rules: Option<&str>,
    ) -> io::Result<HashSet<String>> {
        // What is past a link, or not there, is no file git ignores; and git refuses the first.
        let mut there = Vec::new();
        for (path, deleted) in paths {
            if matches!(self.disk.look(path)?, Look::There(_)) {
                there.push((path, deleted));
            }
        }
        let all = there.iter().map(|(path, _)| *path);
        let going = || there.iter().filter(|(_, d)| *d).map(|(path, _)| *path);
        let ask = ["check-ignore", "-z", "--stdin"];
        let by_rule = ["check-ignore", "--no-index", "-z", "--stdin"];
        let mut out = self.asked(&self.repo.index, &ask, all)?;
        out.extend(self.asked(&self.repo.index, &by_rule, going())?);
        if let Some(tree) = rules {
            out.extend(self.ignored_then(tree, going())?);
        }
        let found = names(&out).into_iter();
        Ok(found
            .map(|name| String::from_utf8_lossy(&name).into_owned())
            .collect())
    }

    /// Those of `paths` that `tree`'s own `.gitignore` files ignore.
    fn ignored_then<'p>(
        &self,
        tree: &str,
        paths: impl Iterator<Item = &'p String>,
    ) -> io::Result<Vec<u8>> {
        // Only its `.gitignore` files, in folders of their own.
        let (index, dir) = (
            self.store.dir.join("rules.index"),
            self.store.dir.join("rules"),
        );
        let clear = || {
            let _ = std::fs::remove_file(&index);
            let _ = std::fs::remove_dir_all(&dir);
        };
        clear();
        let found = (|| {
            crate::mode::folder(&mut std::fs::DirBuilder::new(), 0o700).create(&dir)?;
            let store = &self.store;
            store.work(self.at.dir, &index, &args(&["read-tree", tree]))?;
            let ls = ["ls-files", "-z", "--", ":(glob)**/.gitignore"];
            let files = store.work(self.at.dir, &index, &args(&ls))?;
            let run = |git: &[&str], input: &[u8]| {
                let mut command = store.command(&dir)?;
                command
                    .arg("--git-dir")
                    .arg(&self.repo.common)
                    .arg("--work-tree")
                    .arg(&dir)
                    .env("GIT_INDEX_FILE", &index)
                    .env("GIT_OBJECT_DIRECTORY", store.objects());
                let limits: (&[i32], u64) = (&[0, 1], super::TREE_LIMIT);
                store.run_as(command, &args(git), input, limits)
            };
            run(&["checkout-index", "-z", "--stdin"], &files)?;
            let input: Vec<u8> = paths.flat_map(|p| [p.as_bytes(), b"\0"].concat()).collect();
            run(&["check-ignore", "--no-index", "-z", "--stdin"], &input)
        })();
        clear();
        found
    }

    /// Does `steps`: saves every file they change, asks `may`, then changes them. A failure
    /// before the first is changed changes nothing.
    fn apply(
        &self,
        steps: Vec<Step>,
        now_ms: u64,
        may: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        if steps.is_empty() {
            return Err(io::Error::other("There is nothing to restore").into());
        }
        let saves = self.store.saves(self.at.id);
        let (id, dir) = saves::create(&saves, self.at.id, now_ms)?;
        let saved = self.save(&dir, &steps, now_ms).and_then(|files| {
            may()?;
            Ok(files)
        });
        let files = saved.inspect_err(|_| saves::drop_dir(&dir))?;
        let total = steps.len();
        for (done, (step, saved)) in steps.iter().zip(&files).enumerate() {
            let changed = match (&step.seen, &saved.after) {
                (Some(seen), None) => self.disk.remove(&step.path, seen),
                (seen, Some(after)) => {
                    let bytes = saves::after(&dir, done);
                    self.disk.put(&step.path, seen.as_ref(), after, &bytes)
                }
                // Nothing there, nothing wanted: never a step.
                (None, None) => Ok(()),
            };
            if let Err(err) = changed {
                if done == 0 {
                    saves::drop_dir(&dir);
                }
                return Err(Failed {
                    message: format!(
                        "Stopped at {}, after {done} of {total} files: {err}",
                        shown(&step.path)
                    ),
                    files: done as u64,
                    save: (done > 0).then_some(id),
                });
            }
        }
        saves::trim(&saves, now_ms, saves::SIZE_CAP);
        Ok(Done {
            files: total as u64,
            save: id,
        })
    }

    /// Saves in `dir` what `steps` replace and what they write, and their list.
    fn save(&self, dir: &Path, steps: &[Step], now_ms: u64) -> io::Result<Vec<Saved>> {
        let blob = |step: &Step| match &step.goal {
            Some(Goal::Blob { oid, .. }) => Some(oid.clone()),
            _ => None,
        };
        let blobs: Vec<(usize, String)> = (steps.iter().enumerate())
            .filter_map(|(i, step)| Some((i, blob(step)?)))
            .collect();
        let sizes = self.sizes(blobs.iter().map(|(_, oid)| oid))?;
        let written: u64 = (blobs.iter()).filter_map(|(_, oid)| sizes.get(oid)).sum();
        let replaced: u64 = steps
            .iter()
            .filter_map(|s| Some(s.seen.as_ref()?.size))
            .sum();
        if written + replaced > TOTAL_LIMIT {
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
                    Some(Kept {
                        perm: *perm,
                        link: *link,
                    })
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
        self.check_out(dir, &blobs)?;
        let save = Save {
            made_ms: now_ms,
            files,
        };
        saves::write(dir, &save)?;
        Ok(save.files)
    }

    /// Writes each blob's exact bytes to its file's `after` in `dir`: through an index of plain
    /// numbered files, away from the worktree, so no attribute, filter or line ending applies and
    /// no name of the repository's is used.
    fn check_out(&self, dir: &Path, blobs: &[(usize, String)]) -> io::Result<()> {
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
        std::fs::remove_file(&index)
    }
}

const TOO_LARGE: &str = "it is larger than 100 MiB";

/// A file of a diff between two trees: its mode and blob in each.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: Vec<u8>,
    then: Option<(String, String)>,
    now: Option<(String, String)>,
}

/// The files of `git diff-tree -r --raw -z --no-abbrev --no-renames`'s output `raw`.
fn wants(raw: &[u8]) -> Vec<Entry> {
    let fields: Vec<&[u8]> = raw.split(|&b| b == 0).collect();
    let entry = |[meta, name]: &[&[u8]; 2]| {
        let meta = String::from_utf8_lossy(meta.strip_prefix(b":")?).into_owned();
        let parts: Vec<&str> = meta.split(' ').collect();
        let [then, now, was, is, _] = parts[..] else {
            return None;
        };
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

/// NUL-ended names.
fn names(out: &[u8]) -> HashSet<Vec<u8>> {
    let names = out.split(|&b| b == 0).filter(|name| !name.is_empty());
    names.map(<[u8]>::to_vec).collect()
}

fn leave(name: &[u8], why: &str) -> KeptFile {
    KeptFile {
        path: String::from_utf8_lossy(name).into_owned(),
        why: why.to_owned(),
    }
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

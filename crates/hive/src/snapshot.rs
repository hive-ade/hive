//! Snapshots of a worktree at the start of each agent turn (27.2, `docs/spike/diff-bases.md`),
//! the base of "Since the agent's last turn".
//!
//! A snapshot is a git tree written through a **snapshot index** of Hive's (`GIT_INDEX_FILE`,
//! seeded from a copy of the user's index, so only changed files are hashed) into **Hive's own
//! object store**: a bare repository in Hive's folder (`snapshots/<repo>/store.git`) whose
//! `objects/info/alternates` names the repository's objects (`GIT_OBJECT_DIRECTORY`). Nothing
//! is created, moved or changed inside `.git` (#56, the human's reading of 2026-11-26: git
//! refreshing the time of an object it meets again is accepted). Refs in the store
//! (`refs/turns/<session>/<n>`) keep the kept snapshots alive across its prune, and
//! `turns.json` next to it lists them across a restart.
//!
//! The turns kept are a worktree's history (37.13, [`Snapshots::history`]), and its files can be
//! put back to one of them (`restore`). A tree tells neither which of its files git converted on
//! their way in, nor what was in the folder that git leaves out: each turn notes both
//! (`proof`), and a restore does only what they prove.
//!
//! Every git call of a snapshot runs with the repository's hooks (`core.hooksPath` = an empty
//! folder of Hive's), its clean filters and the split index turned off, as well as fsmonitor
//! ([`git::command`]): no program of the repository runs, nothing goes into `.git`.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::TurnFiles;
use serde::{Deserialize, Serialize};

use crate::git::{self, Stdout, read_limited};

#[cfg(unix)]
mod disk;
#[cfg(unix)]
mod proof;
#[cfg_attr(windows, path = "windows_restore.rs")]
pub mod restore;
#[cfg(unix)]
mod saves;

/// The turns kept per session (the human, 2026-11-26).
pub const KEEP: usize = 10;
/// The turns kept per worktree, whatever their sessions (37.13): those of ended sessions stay.
pub const WORKTREE_KEEP: usize = 50;
/// The turns kept per repository: what keeps its `turns.json` well under [`RECORD_LIMIT`].
const STORE_KEEP: usize = 1000;
/// The longest a turn is kept (the human, 2026-11-26): 7 days.
pub const AGE_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// The most bytes of one repository's store (the human, 2026-11-26): past it, its oldest
/// snapshots are dropped.
pub const SIZE_CAP: u64 = 1 << 30;
/// The longest one git call of a snapshot may take: a first one after a big checkout hashes
/// much.
const TIME_LIMIT: Duration = Duration::from_secs(60);
/// Most bytes of a git call's output.
const OUTPUT_LIMIT: u64 = 16 << 20;
/// Most bytes of a store's `turns.json`.
const RECORD_LIMIT: u64 = 16 << 20;
/// The files of a turn named with it, and the most characters of each name; all are counted.
const TURN_FILES: usize = 5;
const NAME_CHARS: usize = 200;
/// A store is pruned at most this often, unless snapshots were dropped.
const PRUNE_EVERY: Duration = Duration::from_secs(60);
/// The files a restore writes, or leaves, beside those it puts in place, and the user's own named
/// much as those ([`set_aside`]).
const LEFT: &str = ":(glob)**/.hive-restore-*.tmp";
/// The tools whose `PostToolUse` is an edit: one before the snapshot is done makes it late.
pub const EDITS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];
/// Why "since this turn" falls back to `HEAD` when the agent's turn has no snapshot kept.
pub const NO_SNAPSHOT: &str = "No snapshot of this agent's last turn in this worktree";
/// Why a turn of the history falls back to `HEAD`, or cannot be restored, once dropped.
pub const NOT_KEPT: &str = "This turn's snapshot is no longer kept";

/// One kept snapshot: the worktree `worktree` at the start of turn `n` of `session`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub session: String,
    pub n: u64,
    /// The tree id, from git's own output.
    pub tree: String,
    /// The worktree's id (its path).
    pub worktree: String,
    pub started_ms: u64,
    /// It finished after the agent's first edit of the turn: that edit may be in it.
    pub late: bool,
    /// The first line of its prompt (untrusted: cleaned and cut by `adapter::first_line`, never
    /// logged).
    #[serde(default)]
    pub prompt: Option<String>,
    /// The files changed in the worktree from this turn's start to the next one's; `None` until
    /// there is a next one.
    #[serde(default)]
    pub files: Option<TurnFiles>,
    /// Its session ended (37.13): the turn stays in the history, no longer offered as an agent's
    /// last one.
    #[serde(default)]
    pub ended: bool,
    /// What it proves of its files (`proof`): the blob noting it. `None`: nothing (an older
    /// Hive's turn, or one whose files could not be compared), so a restore of it only names
    /// what differs.
    #[serde(default)]
    pub proof: Option<String>,
}

impl Turn {
    /// Whether `other` is this turn, whatever was learned of it since.
    fn is(&self, other: &Self) -> bool {
        (&self.session, self.n, &self.tree) == (&other.session, other.n, &other.tree)
    }
}

/// A store's `turns.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    /// The repository's common folder, whose objects are the store's alternate.
    repo: PathBuf,
    turns: Vec<Turn>,
}

/// The snapshots of every repository, under Hive's `snapshots` folder.
pub struct Snapshots {
    root: PathBuf,
    /// One lock per store (by folder), holding when it was last pruned: a snapshot, a listing
    /// through its index and a prune never run at once.
    stores: Mutex<HashMap<PathBuf, Arc<Mutex<Instant>>>>,
    /// One lock per worktree (by its [`Store::exact`]) whose files are being compared with a
    /// turn's: that may read them all, so no store is held meanwhile. Taken before the store's.
    #[cfg(unix)]
    comparing: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
    /// The sessions whose snapshot is being taken, and whether they edited a file meanwhile.
    pending: Mutex<HashMap<String, bool>>,
    /// The turns being written, or waiting to be: the store's folder and the worktree of each,
    /// which the store's record may not name yet.
    writing: Mutex<Vec<(PathBuf, String)>>,
    /// Hive is being uninstalled ([`Snapshots::leave`]).
    left: AtomicBool,
    size_cap: u64,
    prune_every: Duration,
}

/// A turn being written ([`Snapshots::writing`]), until this is dropped.
struct Writing<'a> {
    all: &'a Mutex<Vec<(PathBuf, String)>>,
    one: (PathBuf, String),
}

impl<'a> Writing<'a> {
    fn new(all: &'a Mutex<Vec<(PathBuf, String)>>, one: (PathBuf, String)) -> Self {
        lock(all).push(one.clone());
        Self { all, one }
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        let mut all = lock(self.all);
        // One of them: two sessions may start a turn in one worktree.
        let at = all.iter().position(|one| *one == self.one);
        let _ = at.map(|at| all.swap_remove(at));
    }
}

/// The repository of a worktree, as git names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repo {
    /// Its common folder (`.git` of the main worktree).
    pub(crate) common: PathBuf,
    /// The worktree's own index (a linked worktree's is in `.git/worktrees/<name>`).
    pub(crate) index: PathBuf,
    /// `sha1` or `sha256`.
    format: String,
}

/// One repository's store: its folder under [`Snapshots`]'s root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Store {
    pub(crate) dir: PathBuf,
}

/// What "since this turn" compares with: a kept snapshot of a worktree, with what listing
/// against it needs.
#[derive(Debug)]
pub struct Since {
    pub turn: Turn,
    worktree: PathBuf,
    store: Store,
    repo: Repo,
    lock: Arc<Mutex<Instant>>,
    /// The store's size cap ([`SIZE_CAP`]).
    size_cap: u64,
    /// Why it cannot be listed once dropped: [`NO_SNAPSHOT`], or [`NOT_KEPT`] of the history's.
    gone: &'static str,
}

impl PartialEq for Since {
    fn eq(&self, other: &Self) -> bool {
        (&self.turn, &self.worktree, &self.store) == (&other.turn, &other.worktree, &other.store)
    }
}

impl Eq for Since {}

impl Snapshots {
    /// The snapshots kept under `root` (Hive's `snapshots` folder).
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            stores: Mutex::default(),
            #[cfg(unix)]
            comparing: Mutex::default(),
            pending: Mutex::default(),
            writing: Mutex::default(),
            left: AtomicBool::new(false),
            size_cap: SIZE_CAP,
            prune_every: PRUNE_EVERY,
        }
    }

    /// With another size cap and prune interval (tests).
    pub fn with_limits(self, size_cap: u64, prune_every: Duration) -> Self {
        Self {
            size_cap,
            prune_every,
            ..self
        }
    }

    /// A snapshot of `session` is about to be taken.
    pub fn started(&self, session: &str) {
        lock(&self.pending).insert(session.to_owned(), false);
    }

    /// `session` edited a file: its snapshot under way, if any, is late.
    pub fn edited(&self, session: &str) {
        if let Some(late) = lock(&self.pending).get_mut(session) {
            *late = true;
        }
    }

    /// Whether `session` edited a file since its snapshot started; it is no longer pending.
    fn finished(&self, session: &str) -> bool {
        lock(&self.pending).remove(session).unwrap_or(false)
    }

    /// Takes the snapshot of the worktree at `worktree` (id `id`) for a new turn of `session`
    /// started at `now_ms`, keeps it, and drops what the caps leave out. Runs git: call it off
    /// the hook's path, on a blocking thread.
    pub fn take(&self, worktree: &Path, id: &str, session: &str, now_ms: u64) -> io::Result<Turn> {
        self.take_prompted(worktree, id, session, now_ms, None)
    }

    /// [`Snapshots::take`] of a turn whose prompt's first line is `prompt` (37.13).
    pub fn take_prompted(
        &self,
        worktree: &Path,
        id: &str,
        session: &str,
        now_ms: u64,
        prompt: Option<String>,
    ) -> io::Result<Turn> {
        let taken = self.taken(worktree, id, session, now_ms, prompt);
        // Never left pending, whatever happened.
        self.finished(session);
        taken
    }

    fn taken(
        &self,
        worktree: &Path,
        id: &str,
        session: &str,
        now_ms: u64,
        prompt: Option<String>,
    ) -> io::Result<Turn> {
        valid(session)?;
        let repo = Repo::of(worktree)?;
        let (store, held) = self.store(&repo);
        let turn = Turn {
            session: session.to_owned(),
            n: 0,
            tree: String::new(),
            worktree: id.to_owned(),
            started_ms: now_ms,
            late: false,
            prompt,
            files: None,
            ended: false,
            proof: None,
        };
        #[cfg(unix)]
        let mut unseen = Ok(Vec::new());
        let listed = |tree: &str| {
            // Right after the tree and with the store still held, not once the files can be
            // compared, which may be minutes later: what was there and is gone by then would
            // count as never there.
            #[cfg(unix)]
            {
                unseen = store.unseen(worktree, &store.index(id), tree);
            }
            #[cfg(windows)]
            let _ = tree;
        };
        let turn = self.keep(worktree, &repo, (&store, &held), turn, listed)?;
        // Nothing is restored on native Windows.
        #[cfg(unix)]
        let turn = self.proven(worktree, (&store, &held), turn, unseen);
        Ok(turn)
    }

    /// Takes the tree of `turn`, just started, tells `listed` of it at once, and keeps it.
    fn keep(
        &self,
        worktree: &Path,
        repo: &Repo,
        (store, held): (&Store, &Mutex<Instant>),
        turn: Turn,
        listed: impl FnOnce(&str),
    ) -> io::Result<Turn> {
        let (id, session, now_ms) = (&turn.worktree, &turn.session, turn.started_ms);
        // Told before the store is waited for, until the record names it.
        let _writing = Writing::new(&self.writing, (store.dir.clone(), id.clone()));
        let mut pruned = lock(held);
        self.stays()?;
        // A record that cannot be read would leave refs no turn names, keeping their objects
        // forever: the store starts again.
        if store.read_whole().is_none() {
            store.reset()?;
        }
        store.create(repo)?;
        let index = store.index(id);
        let tree = store.snapshot(worktree, repo, &index)?;
        listed(&tree);
        // An edit after this point is not in the tree.
        let late = self.finished(session);
        // Here too, so that a service that runs for long keeps them no longer.
        #[cfg(unix)]
        saves::sweep(&store.dir.join("saves"), now_ms);
        let mut record = store.read();
        record.repo.clone_from(&repo.common);
        for t in record.turns.iter_mut().filter(|t| t.session == *session) {
            t.ended = false;
        }
        // The worktree's turn before this one is over: what changed during it.
        let before = record.turns.iter_mut().filter(|t| t.worktree == *id);
        if let Some(before) = before.max_by_key(|t| (t.started_ms, t.n)) {
            let raw = store.diff(worktree, &index, (&before.tree, &tree), "--find-renames");
            before.files = raw.ok().map(|raw| turn_files(&raw));
        }
        let n = record
            .turns
            .iter()
            .filter(|t| t.session == *session)
            .map(|t| t.n)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let turn = Turn {
            n,
            tree,
            late,
            ..turn
        };
        store.set_ref(&turn)?;
        record.turns.push(turn.clone());
        let dropped = trim(&mut record.turns, now_ms, |w| Path::new(w).exists());
        store.drop_refs(&dropped)?;
        store.write(&record)?;
        if !dropped.is_empty() || pruned.elapsed() >= self.prune_every {
            store.prune()?;
            *pruned = Instant::now();
        }
        // Past the cap, the last of the order they are kept in go first; at most every turn.
        while store.size() > self.size_cap {
            let Some(oldest) = record.turns.pop() else {
                break;
            };
            store.drop_refs(std::slice::from_ref(&oldest))?;
            store.write(&record)?;
            store.prune()?;
        }
        if !record.turns.contains(&turn) {
            return Err(io::Error::other(
                "this turn's snapshot was too large to keep",
            ));
        }
        Ok(turn)
    }

    /// `turn`, just kept, with what it proves of its files noted; `unseen` is what was there and
    /// not in its tree. Proving nothing is no failure: it is a diff's base all the same.
    #[cfg(unix)]
    fn proven(
        &self,
        worktree: &Path,
        (store, held): (&Store, &Mutex<Instant>),
        turn: Turn,
        unseen: io::Result<Vec<Vec<u8>>>,
    ) -> Turn {
        let comparing = self.comparing(store, &turn.worktree);
        let _comparing = lock(&comparing);
        let noted = unseen
            .and_then(|unseen| store.prove(worktree, &turn, unseen))
            .and_then(|noted| {
                let _held = lock(held);
                store.note(&turn, &noted)
            });
        match noted {
            Ok(proof) => Turn { proof, ..turn },
            Err(err) => {
                eprintln!("hive: warning: this turn cannot be restored, only compared with: {err}");
                turn
            }
        }
    }

    /// The lock of the worktree `id` whose files are being compared.
    #[cfg(unix)]
    fn comparing(&self, store: &Store, id: &str) -> Arc<Mutex<()>> {
        let mut all = lock(&self.comparing);
        all.retain(|_, one| Arc::strong_count(one) > 1);
        all.entry(store.exact(id)).or_default().clone()
    }

    /// Runs `work` while the files of the worktree at `worktree` (id `id`) are being compared,
    /// given what tells whether something waits for that.
    #[cfg(unix)]
    #[cfg(test)]
    pub fn while_comparing(&self, worktree: &Path, id: &str, work: impl FnOnce(&dyn Fn() -> bool)) {
        let (store, _) = self.store(&Repo::of(worktree).unwrap());
        let one = self.comparing(&store, id);
        let _comparing = lock(&one);
        // The map's, this one, and another's.
        work(&|| Arc::strong_count(&one) > 2);
    }

    /// The store of `repo`, and its lock.
    fn store(&self, repo: &Repo) -> (Store, Arc<Mutex<Instant>>) {
        let key = format!("{:016x}", fnv(repo.common.as_os_str().as_encoded_bytes()));
        let store = Store {
            dir: self.root.join(key),
        };
        let held = self.held(&store);
        (store, held)
    }

    /// The lock of `store`.
    fn held(&self, store: &Store) -> Arc<Mutex<Instant>> {
        let mut stores = lock(&self.stores);
        let held = stores.entry(store.dir.clone());
        held.or_insert_with(|| Arc::new(Mutex::new(Instant::now())))
            .clone()
    }

    /// The last kept turn of each session not ended whose last snapshot is of the worktree at
    /// `worktree` (id `id`), the latest first; none when git cannot name its repository.
    pub fn turns(&self, worktree: &Path, id: &str) -> Vec<Turn> {
        let Ok(repo) = Repo::of(worktree) else {
            return Vec::new();
        };
        let (store, _) = self.store(&repo);
        let mut all = store.read().turns;
        // Each session's highest first: the one kept.
        all.sort_by_key(|t| Reverse(t.n));
        let mut last: HashMap<String, Turn> = HashMap::new();
        for turn in all {
            last.entry(turn.session.clone()).or_insert(turn);
        }
        let here = |t: &Turn| t.worktree == id && !t.ended;
        let mut turns: Vec<Turn> = last.into_values().filter(here).collect();
        turns.sort_by_key(|t| Reverse((t.started_ms, t.session.clone())));
        turns
    }

    /// Every kept turn of the worktree at `worktree` (id `id`), ended sessions' included, the
    /// latest first (37.13); the latest one's files are those changed until now.
    pub fn history(&self, worktree: &Path, id: &str) -> io::Result<Vec<Turn>> {
        let (store, _) = self.store(&Repo::of(worktree)?);
        let mut turns = store.read().turns;
        turns.retain(|t| t.worktree == id);
        turns.sort_by_key(|t| Reverse((t.started_ms, t.n)));
        if let Some(latest) = turns.first_mut() {
            let since = self.of_turn(worktree, latest.clone(), NOT_KEPT)?;
            latest.files = since.raw().ok().map(|raw| turn_files(&raw));
        }
        Ok(turns)
    }

    /// Turn `n` of `session` (its last one without `n`), kept of the worktree at `worktree` (id
    /// `id`), whether its session ended or not (37.13).
    pub fn past(
        &self,
        worktree: &Path,
        id: &str,
        session: &str,
        n: Option<u64>,
    ) -> io::Result<Since> {
        let (store, _) = self.store(&Repo::of(worktree)?);
        let mut turns = store.read().turns;
        turns.retain(|t| t.worktree == id && t.session == session && n.is_none_or(|n| t.n == n));
        let turn = turns.into_iter().max_by_key(|t| t.n);
        let turn = turn.ok_or_else(|| io::Error::other(NOT_KEPT))?;
        self.of_turn(worktree, turn, NOT_KEPT)
    }

    /// The last kept turn of `session`, when it is of the worktree at `worktree` (id `id`).
    pub fn since(&self, worktree: &Path, id: &str, session: &str) -> io::Result<Since> {
        self.since_in(worktree, &self.turns(worktree, id), session)
    }

    /// [`Snapshots::since`] from `turns`, the worktree's [`Snapshots::turns`] read once: an
    /// answer that lists them as well names the same turns as its base, though a snapshot is
    /// taken or dropped meanwhile.
    pub fn since_in(&self, worktree: &Path, turns: &[Turn], session: &str) -> io::Result<Since> {
        valid(session)?;
        let turn = turns.iter().find(|t| t.session == session).cloned();
        let turn = turn.ok_or_else(|| io::Error::other(NO_SNAPSHOT))?;
        self.of_turn(worktree, turn, NO_SNAPSHOT)
    }

    fn of_turn(&self, worktree: &Path, turn: Turn, gone: &'static str) -> io::Result<Since> {
        let repo = Repo::of(worktree)?;
        let (store, lock) = self.store(&repo);
        Ok(Since {
            turn,
            worktree: worktree.to_owned(),
            store,
            repo,
            lock,
            size_cap: self.size_cap,
            gone,
        })
    }

    /// `session` ended (its `SessionEnd`): its turns stay in their worktrees' history until the
    /// caps drop them (37.13). What restores replaced longer than the age cap before `now_ms`
    /// goes too, in every repository: one with no more turns has no other time to.
    pub fn end(&self, session: &str, now_ms: u64) {
        self.each_store(None, &mut |store| {
            #[cfg(unix)]
            saves::sweep(&store.dir.join("saves"), now_ms);
            #[cfg(windows)]
            let _ = now_ms;
            store.change(&mut |record| {
                for turn in record.turns.iter_mut().filter(|t| t.session == session) {
                    turn.ended = true;
                }
                Vec::new()
            })
        });
    }

    /// Drops the turns of `worktrees`, removed, and what restores there replaced (37.13). Waits
    /// for no other repository's turn.
    pub fn forget(&self, worktrees: &[String]) {
        self.each_store(Some(worktrees), &mut |store| {
            for id in worktrees {
                let _ = std::fs::remove_dir_all(store.saves(id));
            }
            store.change(&mut |record| {
                let of = |t: &Turn| worktrees.contains(&t.worktree);
                let (gone, kept) = record.turns.drain(..).partition(of);
                record.turns = kept;
                gone
            })
        });
    }

    /// The worktree `from` is now `to` (4.5): its turns and what its restores replaced follow it.
    /// Waits for no other repository's turn.
    pub fn rename(&self, from: &str, to: &str) {
        self.each_store(Some(&[from.to_owned()]), &mut |store| {
            // Each whatever comes of the other.
            let turns = store.change(&mut |record| {
                for turn in record.turns.iter_mut().filter(|t| t.worktree == from) {
                    to.clone_into(&mut turn.worktree);
                }
                Vec::new()
            });
            #[cfg(unix)]
            saves::rename(&store.saves(from), &store.saves(to), to)?;
            turns
        });
    }

    /// Drops what is older than the age cap at `now_ms`, the turns of a worktree or a repository
    /// that is gone, and every store that holds nothing (at start). What restores replaced goes
    /// by its age and its caps alone: a worktree may be on a drive that is not there now.
    pub fn sweep(&self, now_ms: u64) {
        self.each_store(None, &mut |store| {
            #[cfg(unix)]
            {
                let all = store.dir.join("saves");
                saves::tidy(&all);
                saves::sweep(&all, now_ms);
            }
            store.change(&mut |record| trim(&mut record.turns, now_ms, |w| Path::new(w).exists()))
        });
    }

    /// Hive is being uninstalled: once this returns, no turn and no restore makes the folder
    /// again. One under way ends first; one that waits for a store does nothing.
    pub fn leave(&self) {
        self.left.store(true, Ordering::SeqCst);
        // Whoever holds a store looked before it was told.
        let stores: Vec<_> = lock(&self.stores).values().cloned().collect();
        for held in stores {
            drop(lock(&held));
        }
    }

    /// Fails once Hive is being uninstalled. Asked with the store held, before it is made.
    fn stays(&self) -> io::Result<()> {
        if self.left.load(Ordering::SeqCst) {
            return Err(io::Error::other("Hive is being uninstalled"));
        }
        Ok(())
    }

    /// Whether `store` has, or is about to have, something of one of `worktrees`. Holds no store.
    fn names(&self, store: &Store, worktrees: &[String]) -> bool {
        // In this order: a turn is no longer being written only once the record names it.
        let written = |(dir, id): &(PathBuf, String)| *dir == store.dir && worktrees.contains(id);
        lock(&self.writing).iter().any(written)
            || (store.read().turns.iter()).any(|t| worktrees.contains(&t.worktree))
            || worktrees.iter().any(|id| store.saves(id).exists())
    }

    /// Runs `work` on every store, or only on those with something of the worktrees `of`, held:
    /// the turns of one whose repository is gone are dropped first, and one left with nothing is
    /// deleted.
    fn each_store(&self, of: Option<&[String]>, work: &mut dyn FnMut(&Store) -> io::Result<()>) {
        let Ok(dirs) = std::fs::read_dir(&self.root) else {
            return;
        };
        for dir in dirs.filter_map(Result::ok) {
            let store = Store { dir: dir.path() };
            if of.is_some_and(|worktrees| !self.names(&store, worktrees)) {
                continue;
            }
            let held = self.held(&store);
            let _held = lock(&held);
            let there = if store.read().repo.exists() {
                Ok(())
            } else {
                store.reset()
            };
            let done = there.and_then(|()| work(&store)).and_then(|()| {
                if store.read().turns.is_empty() && !store.saved() {
                    std::fs::remove_dir_all(&store.dir)
                } else {
                    Ok(())
                }
            });
            if let Err(err) = done {
                eprintln!("hive: warning: cannot drop snapshots: {err}");
            }
        }
    }
}

/// A turn dropped (the caps, its worktree's removal, the sweep) after it was read, before its listing
/// held the store: [`Since::list`]'s error then, saying why ([`Since::gone`]).
#[derive(Debug)]
pub struct Dropped(&'static str);

impl std::fmt::Display for Dropped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Dropped {}

/// Whether `err` is [`Dropped`].
pub fn dropped(err: &io::Error) -> bool {
    err.get_ref().is_some_and(|inner| inner.is::<Dropped>())
}

impl Since {
    /// What changed in the worktree since the turn, through the worktree's snapshot index
    /// refreshed now: `git diff-index --cached --raw` and `--numstat` output, in that order.
    pub fn list(&self) -> io::Result<(Vec<u8>, Vec<u8>)> {
        self.diff(true)
    }

    /// [`Since::list`]'s `--raw` output only (where a file renamed since the turn came from).
    pub fn raw(&self) -> io::Result<Vec<u8>> {
        self.diff(false).map(|(raw, _)| raw)
    }

    /// Refreshes the worktree's snapshot index, then `git diff-index --cached` against the
    /// turn's tree: `--raw`, and `--numstat` when asked (else empty).
    fn diff(&self, numstat: bool) -> io::Result<(Vec<u8>, Vec<u8>)> {
        let _held = lock(&self.lock);
        // Still kept, now that nothing can drop it: else its store may be gone.
        if !self.store.read().turns.iter().any(|t| t.is(&self.turn)) {
            return Err(io::Error::other(Dropped(self.gone)));
        }
        let index = self.store.index(&self.turn.worktree);
        self.store.refresh(&self.worktree, &self.repo, &index)?;
        let run = |options: &[&str]| {
            let mut diff = vec!["diff-index", "--cached", "-z", "--find-renames"];
            diff.extend_from_slice(options);
            diff.extend(["--end-of-options", &self.turn.tree]);
            self.store.work(&self.worktree, &index, &args(&diff))
        };
        let raw = run(&["--raw"])?;
        let counts = ["--numstat", "--no-ext-diff", "--no-textconv"];
        let numstat = if numstat { run(&counts)? } else { Vec::new() };
        // A listing hashes what changed into the store: past its cap, what no snapshot keeps
        // goes now rather than at the next snapshot.
        if self.store.size() > self.size_cap {
            self.store.prune()?;
        }
        Ok((raw, numstat))
    }

    /// `git ls-tree -l -z` of `path` in the turn's tree. `path` is taken byte for byte.
    pub fn ls_tree(&self, path: &str) -> io::Result<Vec<u8>> {
        let tree = self.turn.tree.as_str();
        let ls = [
            "-c",
            "core.precomposeUnicode=false",
            "--literal-pathspecs",
            "ls-tree",
            "-l",
            "-z",
            tree,
            "--",
            path,
        ];
        let index = self.store.index(&self.turn.worktree);
        self.store.work(&self.worktree, &index, &args(&ls))
    }

    /// Git in the worktree with the store as its object folder, for a read of the turn's tree
    /// that goes through no filter and no index.
    pub fn git(&self) -> io::Result<Command> {
        let mut command = self.store.command(&self.worktree)?;
        command.env("GIT_OBJECT_DIRECTORY", self.store.objects());
        Ok(command)
    }

    /// The blob `oid` (from [`Since::ls_tree`]'s output).
    pub fn blob(&self, oid: &str) -> io::Result<Vec<u8>> {
        let index = self.store.index(&self.turn.worktree);
        let cat = args(&["cat-file", "blob", "--end-of-options", oid]);
        self.store.work(&self.worktree, &index, &cat)
    }
}

impl Repo {
    /// The repository of the worktree at `dir`.
    pub(crate) fn of(dir: &Path) -> io::Result<Self> {
        let asked = [
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--git-path",
            "index",
            "--show-object-format",
        ];
        let out = git::output(dir, &asked, &[0])?;
        let mut lines = out.split(|&b| b == b'\n').filter(|line| !line.is_empty());
        let mut next = || {
            let line = lines.next();
            line.ok_or("git did not name the repository")
                .map_err(io::Error::other)
        };
        let common = PathBuf::from(git::os_string(next()?));
        let index = dir.join(git::os_string(next()?));
        // Git's own output, passed back to git as one argument.
        let format = String::from_utf8_lossy(next()?).into_owned();
        Ok(Self {
            common,
            index,
            format,
        })
    }
}

impl Store {
    pub(crate) fn bare(&self) -> PathBuf {
        self.dir.join("store.git")
    }

    fn objects(&self) -> PathBuf {
        self.bare().join("objects")
    }

    /// The empty folder git is told holds the hooks: none runs.
    fn hooks(&self) -> PathBuf {
        self.dir.join("no-hooks")
    }

    /// The snapshot index of the worktree `id`.
    pub(crate) fn index(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{:016x}.index", fnv(id.as_bytes())))
    }

    fn record(&self) -> PathBuf {
        self.dir.join("turns.json")
    }

    /// Where what the restores in the worktree `id` replaced is kept (37.13).
    fn saves(&self, id: &str) -> PathBuf {
        let name = format!("{:016x}", fnv(id.as_bytes()));
        self.dir.join("saves").join(name)
    }

    /// Whether what some restore replaced is kept, or may be.
    fn saved(&self) -> bool {
        match std::fs::read_dir(self.dir.join("saves")) {
            Ok(mut saves) => saves.next().is_some(),
            Err(err) => err.kind() != io::ErrorKind::NotFound,
        }
    }

    /// Runs `change` on the record; the turns it returns, removed from it, lose their snapshots.
    fn change(&self, change: &mut dyn FnMut(&mut Record) -> Vec<Turn>) -> io::Result<()> {
        let mut record = self.read();
        let was = record.clone();
        let dropped = change(&mut record);
        if record == was {
            return Ok(());
        }
        self.drop_refs(&dropped)?;
        self.write(&record)?;
        if dropped.is_empty() {
            return Ok(());
        }
        self.prune()
    }

    /// Drops every turn, whatever its record says; what restores replaced stays.
    fn reset(&self) -> io::Result<()> {
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            if entry.file_name() == "saves" {
                continue;
            }
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Creates the store of `repo` (once) and names the repository's objects as its alternate.
    pub(crate) fn create(&self, repo: &Repo) -> io::Result<()> {
        for dir in [&self.dir, &self.hooks()] {
            crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(dir)?;
        }
        if !self.bare().join("HEAD").exists() {
            let format = format!("--object-format={}", repo.format);
            let init = ["init", "--bare", "--quiet", "--template=", &format];
            let mut init: Vec<&OsStr> = args(&init);
            let bare = self.bare();
            init.push(bare.as_os_str());
            self.run(self.command(&self.dir)?, &init, &[])?;
        }
        let info = self.objects().join("info");
        let alternates = info.join("alternates");
        let mut line = repo.common.join("objects").into_os_string();
        line.push("\n");
        let line = line.as_encoded_bytes();
        if std::fs::read(&alternates).ok().as_deref() != Some(line) {
            std::fs::create_dir_all(&info)?;
            crate::wrapper::write_atomic(&alternates, line, 0o600)?;
        }
        Ok(())
    }

    /// `git -C <dir>` with the repository's hooks and the split index turned off, fetching
    /// nothing ([`git::background`]: a snapshot is made on its own).
    pub(crate) fn command(&self, dir: &Path) -> io::Result<Command> {
        let mut command = git::background(dir)?;
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(self.hooks());
        command
            .arg("-c")
            .arg(hooks)
            .args(["-c", "core.splitIndex=false"])
            // A tree and a blob are what their id says, whatever the repository would put in
            // their place (`git replace`).
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env_remove("GIT_OBJECT_DIRECTORY")
            .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES");
        Ok(command)
    }

    /// Runs `command` with `args` and `input`, within [`TIME_LIMIT`].
    fn run(&self, command: Command, args: &[&OsStr], input: &[u8]) -> io::Result<Vec<u8>> {
        self.run_as(command, args, input, (&[0], OUTPUT_LIMIT))
    }

    /// [`Store::run`] with the exit codes that are no failure, and the most bytes of its output.
    fn run_as(
        &self,
        mut command: Command,
        args: &[&OsStr],
        input: &[u8],
        (ok, most): (&[i32], u64),
    ) -> io::Result<Vec<u8>> {
        command.args(args);
        git::limited(
            command,
            "git",
            args,
            input,
            ok,
            Stdout::Max(most),
            TIME_LIMIT,
        )
    }

    /// `git <args>` in the store.
    fn git(&self, args: &[&OsStr], input: &[u8]) -> io::Result<Vec<u8>> {
        let mut command = self.command(&self.dir)?;
        command.arg("--git-dir").arg(self.bare());
        self.run(command, args, input)
    }

    /// `git <args>` in the worktree at `worktree` with `index` as its index and the store as
    /// its object folder, its filters turned off.
    fn work(&self, worktree: &Path, index: &Path, args: &[&OsStr]) -> io::Result<Vec<u8>> {
        self.work_with(worktree, index, &git::filters(worktree)?, args)
    }

    /// [`Store::work`] with the `-c` options `filters`.
    fn work_with(
        &self,
        worktree: &Path,
        index: &Path,
        filters: &[OsString],
        args: &[&OsStr],
    ) -> io::Result<Vec<u8>> {
        self.run(self.working(worktree, index, filters)?, args, &[])
    }

    /// Git in the worktree at `worktree`, as [`Store::work_with`] runs it.
    fn working(&self, worktree: &Path, index: &Path, filters: &[OsString]) -> io::Result<Command> {
        let mut command = self.command(worktree)?;
        command.args(filters);
        command
            .env("GIT_INDEX_FILE", index)
            .env("GIT_OBJECT_DIRECTORY", self.objects());
        Ok(command)
    }

    /// What differs between two trees, `git diff-tree -r --raw -z` with `renames` (an option).
    fn diff(
        &self,
        worktree: &Path,
        index: &Path,
        (from, to): (&str, &str),
        renames: &str,
    ) -> io::Result<Vec<u8>> {
        let diff = ["diff-tree", "-r", "--raw", "-z", "--no-abbrev", renames];
        let diff = [&diff[..], &["--end-of-options", from, to]].concat();
        self.work(worktree, index, &args(&diff))
    }

    /// The `-c` options turning off the filter drivers of the worktree at `worktree` and of
    /// every repository nested in it that git looks into ([`git::filters_off`]): `git add -A`
    /// runs `git status` in each checked-out gitlink of `index`. At most `most` nested
    /// repositories.
    fn nested_filters(
        &self,
        worktree: &Path,
        index: &Path,
        most: usize,
    ) -> io::Result<Vec<OsString>> {
        let command = |dir: &Path| self.command(dir);
        git::filters_off(worktree, Some(index), most, &command, TIME_LIMIT)
    }

    /// Brings `index` up to the worktree at `worktree` (`git add -A`, but what a restore could
    /// not put back beside its files, which is none of the worktree's): seeded from a copy of
    /// the user's index when it is missing (a read only). A failure removes it, so the next one
    /// starts afresh.
    fn refresh(&self, worktree: &Path, repo: &Repo, index: &Path) -> io::Result<()> {
        let refreshed = (|| {
            // No index yet (nothing ever staged): the snapshot index starts empty.
            if !index.exists() && repo.index.exists() {
                seed(&repo.index, index)?;
            }
            let filters = self.nested_filters(worktree, index, git::NESTED)?;
            self.work_with(worktree, index, &filters, &args(&["add", "-A"]))?;
            // Not a pathspec of `git add`: one the user staged is in the index this starts from.
            let left = args(&["ls-files", "-z", "--", LEFT]);
            let left = self.work_with(worktree, index, &filters, &left)?;
            let left: Vec<u8> = left
                .split_inclusive(|byte| *byte == 0)
                .filter(|path| set_aside(path))
                .collect::<Vec<_>>()
                .concat();
            if left.is_empty() {
                return Ok(());
            }
            let out = args(&["update-index", "--force-remove", "-z", "--stdin"]);
            self.run(self.working(worktree, index, &filters)?, &out, &left)
                .map(drop)
        })();
        if refreshed.is_err() {
            let mut lock = index.as_os_str().to_owned();
            lock.push(".lock");
            let _ = std::fs::remove_file(index);
            let _ = std::fs::remove_file(lock);
        }
        refreshed
    }

    /// The tree of the worktree at `worktree` now, through `index`.
    pub(crate) fn snapshot(
        &self,
        worktree: &Path,
        repo: &Repo,
        index: &Path,
    ) -> io::Result<String> {
        self.refresh(worktree, repo, index)?;
        let out = self.work(worktree, index, &args(&["write-tree"]))?;
        let tree = String::from_utf8_lossy(out.trim_ascii()).into_owned();
        // Git's own output, checked as a stored one is.
        let written = object_id(&tree).then_some(tree);
        written.ok_or("git wrote no tree").map_err(io::Error::other)
    }

    /// The refs keeping `turn`'s tree and what it proves.
    fn set_ref(&self, turn: &Turn) -> io::Result<()> {
        for (name, id) in refs(turn) {
            self.git(&args(&["update-ref", &name, id]), &[])?;
        }
        Ok(())
    }

    /// Deletes the refs of `turns`.
    fn drop_refs(&self, turns: &[Turn]) -> io::Result<()> {
        if turns.is_empty() {
            return Ok(());
        }
        let input: String = turns
            .iter()
            .flat_map(refs)
            .map(|(name, _)| format!("delete {name}\n"))
            .collect();
        self.git(&args(&["update-ref", "--stdin"]), input.as_bytes())
            .map(drop)
    }

    /// Removes every object no kept snapshot holds, and the snapshot indexes, which may name
    /// some of them (the next snapshot or listing seeds them again).
    fn prune(&self) -> io::Result<()> {
        self.git(&args(&["prune", "--expire=now"]), &[])?;
        for entry in std::fs::read_dir(&self.dir)?.filter_map(Result::ok) {
            if entry.path().extension() == Some(OsStr::new("index")) {
                std::fs::remove_file(entry.path())?;
            }
        }
        #[cfg(unix)]
        self.drop_exact(&self.read().turns)?;
        Ok(())
    }

    /// The bytes of the store's objects.
    pub(crate) fn size(&self) -> u64 {
        let mut size = 0;
        let mut folders = vec![self.objects()];
        while let Some(folder) = folders.pop() {
            let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            let entries = entries.filter_map(|e| Some((e.path(), e.metadata().ok()?)));
            for (path, meta) in entries {
                if meta.is_dir() {
                    folders.push(path);
                } else {
                    size += meta.len();
                }
            }
        }
        size
    }

    /// The store's `turns.json`; an unreadable one holds none. A turn whose session or tree
    /// could not have been written by Hive (the file edited by hand) is left out.
    fn read(&self) -> Record {
        let mut record = self.read_whole().unwrap_or_default();
        let proof = |t: &Turn| t.proof.as_deref().is_none_or(object_id);
        record
            .turns
            .retain(|t| valid(&t.session).is_ok() && object_id(&t.tree) && proof(t));
        record
    }

    /// The store's `turns.json`: `None` when it is there but cannot be read (too large,
    /// corrupt), empty when it is not there.
    fn read_whole(&self) -> Option<Record> {
        let file = match std::fs::File::open(self.record()) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Some(Record::default()),
            file => file,
        };
        let bytes = file.and_then(|mut file| read_limited(&mut file, RECORD_LIMIT));
        serde_json::from_slice(&bytes.ok()?).ok()
    }

    fn write(&self, record: &Record) -> io::Result<()> {
        let json = serde_json::to_vec(record)?;
        crate::wrapper::write_atomic(&self.record(), &json, 0o600)
    }
}

/// Keeps the turns that are at most [`AGE_MS`] old at `now_ms` and of a worktree that `exists`,
/// at most [`KEEP`] of each session, [`WORKTREE_KEEP`] of each worktree and [`STORE_KEEP`] in all;
/// returns the others. They are kept in this order: the last turn of each session that has not
/// ended, the other turns of those, then those of ended sessions, each the latest first. So "since
/// the last turn" of an agent goes by no cap of its worktree's.
fn trim(turns: &mut Vec<Turn>, now_ms: u64, exists: impl Fn(&str) -> bool) -> Vec<Turn> {
    let mut last: HashMap<String, u64> = HashMap::new();
    for turn in turns.iter() {
        let n = last.entry(turn.session.clone()).or_default();
        *n = turn.n.max(*n);
    }
    let live = |t: &Turn| !t.ended && last.get(&t.session) == Some(&t.n);
    turns.sort_by_key(|t| (!live(t), t.ended, Reverse((t.started_ms, t.n))));
    let (mut sessions, mut worktrees, mut all) = (HashMap::new(), HashMap::new(), 0);
    let count = |counts: &mut HashMap<String, usize>, of: &str| {
        let count = counts.entry(of.to_owned()).or_default();
        *count += 1;
        *count
    };
    let mut dropped = Vec::new();
    turns.retain(|turn| {
        let fresh = now_ms.saturating_sub(turn.started_ms) <= AGE_MS && exists(&turn.worktree);
        let keep = fresh && {
            all += 1;
            let (of_session, here) = (
                count(&mut sessions, &turn.session),
                count(&mut worktrees, &turn.worktree),
            );
            of_session <= KEEP && all <= STORE_KEEP && (here <= WORKTREE_KEEP || live(turn))
        };
        if !keep {
            dropped.push(turn.clone());
        }
        keep
    });
    dropped
}

/// Whether `text` is an object id: 40 or 64 hex digits.
pub(crate) fn object_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A session id from a hook payload (untrusted) is used in a ref and a file name only when it
/// is `[A-Za-z0-9_-]{1,64}`.
fn valid(session: &str) -> io::Result<()> {
    let fits = (1..=64).contains(&session.len())
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if fits {
        Ok(())
    } else {
        Err(io::Error::other(
            "not a session id Hive keeps snapshots for",
        ))
    }
}

/// The refs of `turn`, each with what it keeps: its tree, and what it proves.
fn refs(turn: &Turn) -> Vec<(String, &str)> {
    let name = |kind| format!("refs/{kind}/{}/{}", turn.session, turn.n);
    std::iter::once((name("turns"), turn.tree.as_str()))
        .chain((turn.proof.as_deref()).map(|id| (name("proofs"), id)))
        .collect()
}

/// The files of `raw`, a diff's `--raw -z` output: how many, and the first [`TURN_FILES`] by
/// name, cleaned and cut.
fn turn_files(raw: &[u8]) -> TurnFiles {
    let entries = crate::changes::parse_raw(raw);
    let name = |path: &[u8]| crate::adapter::clip(&String::from_utf8_lossy(path), NAME_CHARS);
    TurnFiles {
        total: entries.len() as u64,
        paths: (entries.iter().take(TURN_FILES))
            .map(|(path, ..)| name(path))
            .collect(),
    }
}

fn args<'a>(args: &[&'a str]) -> Vec<&'a OsStr> {
    args.iter().map(|&arg| OsStr::new(arg)).collect()
}

/// FNV-1a: a short name that stays the same across runs and versions.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `path`, which a NUL may end, is one only a restore writes (`disk::temp`), with its
/// number: in no snapshot, and no work of its worktree's. Another name is the user's.
pub(crate) fn set_aside(path: &[u8]) -> bool {
    let path = path.strip_suffix(b"\0").unwrap_or(path);
    let name = path.rsplit(|byte| *byte == b'/').next();
    let id = name
        .and_then(|name| name.strip_prefix(b".hive-restore-"))
        .and_then(|name| name.strip_suffix(b".tmp"));
    id.is_some_and(|id| !id.is_empty() && id.iter().all(u8::is_ascii_digit))
}

/// Copies the `user`'s index to `index`, as old as it is, read first: a file as recent as its
/// index is one git compares, since it may have changed in the tick it was staged. A newer copy
/// (Linux) would have it taken as it was staged, so the copy has its name only once it is as old:
/// one a killed service left is written over, or goes with the indexes (`Store::prune`).
pub(crate) fn seed(user: &Path, index: &Path) -> io::Result<()> {
    let staged = user.metadata()?.modified()?;
    let new = index.with_extension("new.index");
    std::fs::copy(user, &new)?;
    let copy = std::fs::File::options().write(true).open(&new)?;
    copy.set_modified(staged)?;
    drop(copy);
    std::fs::rename(new, index)
}

#[cfg(test)]
mod tests;

//! The conflict radar (37.11, `docs/spike/conflict-radar.md`): which worktrees of a repository
//! would conflict with each other, or with the main branch, before anyone merges.
//!
//! Each worktree is read as a commit: its `HEAD`, or, with uncommitted work, a commit on top of
//! it whose tree is the worktree as it is now, written through an index and an object store of
//! Hive's own ([`crate::snapshot::Store`]). Pairs that may conflict are then merged with
//! `git merge-tree --write-tree`, which touches no worktree and no index, **in Hive's bare
//! store** (`radar/<repo>/store.git`, whose alternate is the repository's objects): the
//! repository's configuration is never read there, nor the user's, so none of their merge
//! drivers, hooks or filters can run, and every object written is Hive's. What the merges write
//! is deleted: only their conflicts are kept, in memory. It only reads: Hive never merges
//! anything (#12).
//!
//! It runs unasked in the service that owns every terminal, on repositories others wrote, so
//! everything is bounded ([`Limits`]) before it is done: a merge by the sizes of the files it
//! would read, a worktree by the sizes of what it holds uncommitted, what is kept by the bytes of
//! the names. Past a bound, a pair is **not compared** ([`NotCompared`]), never clean.
//!
//! The store is a cache. It goes when the service starts, when its repository leaves the current
//! space, and past [`Limits::store`].

mod diff;
mod run;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::{
    ConflictWith, NotCompared, Project, Unchecked, Worktree, WorktreeConflicts, WorktreeStatus,
};
use tokio::sync::Notify;

use self::diff::Diff;
use self::run::{Run, marks, merged_objects, new_merged_objects, shallow, version};
use crate::git;
use crate::snapshot::{Repo, Store};

/// How long after a change the worktrees are compared: a burst of them is one run.
pub const SETTLE: Duration = Duration::from_secs(2);
/// The shortest rest of a repository between two runs.
const REST: Duration = Duration::from_secs(5);
/// A run is followed by a rest of this many times what it took: at most a tenth of the time is
/// spent on one repository, however large.
const REST_TIMES: u32 = 9;
/// What the names kept cost beside their own bytes: the sizes, the hashes and the vectors.
const NAME: usize = 100;

/// The bounds of the radar.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// The first git whose `merge-tree` has `--write-tree`.
    git: (u32, u32),
    /// A repository's run: what is left goes on in the next one.
    budget: Duration,
    /// The part of it in which worktrees are read: the rest is the merges'.
    reads: Duration,
    /// Worktrees of a repository, the main one always among them.
    sides: usize,
    /// Pairs merged in a run.
    pairs: usize,
    /// Bytes of a git call's output: a listing past it is too much to compare.
    output: u64,
    /// The largest file a merge reads. Git's merge of a text file takes about 100 bytes of memory
    /// per byte of it in short lines, 250 at worst (measured).
    file: u64,
    /// All the files a merge reads, those compared to find renames included.
    merge: u64,
    /// What a worktree holds uncommitted, written to the store, and what all of a repository's do.
    uncommitted: u64,
    all_uncommitted: u64,
    /// The files a side changed since it left the main branch.
    changed: usize,
    /// The bytes of every name kept, of every repository ([`NAME`] for each one more).
    names: usize,
    /// Files told of a pair.
    files: usize,
    /// Bytes of a project's report: past it, conflicts are told without their files.
    report: usize,
    /// Bytes of a repository's store: past it, it is deleted, and written anew.
    store: u64,
}

const LIMITS: Limits = Limits {
    git: (2, 38),
    budget: Duration::from_secs(20),
    reads: Duration::from_secs(10),
    sides: 60,
    pairs: 500,
    output: 16 << 20,
    file: 1 << 20,
    merge: 32 << 20,
    uncommitted: 32 << 20,
    all_uncommitted: 128 << 20,
    changed: 5000,
    names: 32 << 20,
    files: 100,
    report: 1 << 20,
    store: 256 << 20,
};

/// How long to rest after a run that took `took`.
fn rest(took: Duration) -> Duration {
    REST.max(took.saturating_mul(REST_TIMES))
}

/// The radar: what changed since the last run, and what each repository's last run read.
pub struct Radar {
    /// Hive's `radar` folder, with a store per project.
    root: PathBuf,
    changed: Mutex<Changed>,
    /// Held by a run, whole.
    repos: Mutex<Repos>,
    poke: Notify,
    stopped: AtomicBool,
    limits: Limits,
}

/// What a run of the radar found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// The project compared, when what it is told changed, and those whose worktrees or place in
    /// the space did.
    pub news: Vec<(String, Vec<WorktreeConflicts>)>,
    /// When another repository is to be compared, with no other change: at the end of its rest.
    pub next: Option<Instant>,
}

/// What the service saw since the last run.
#[derive(Debug, Default)]
struct Changed {
    /// The last status seen of each worktree, by path.
    status: HashMap<String, Option<WorktreeStatus>>,
    /// The worktrees to read again, by path, and whether they may have uncommitted work.
    stale: HashMap<String, bool>,
    /// Something was seen: every worktree's uncommitted files are looked at again.
    look: bool,
}

#[derive(Debug, Default)]
struct Repos {
    /// What an earlier service left was deleted.
    cleared: bool,
    /// Counts the runs, for the repository compared longest ago to be the next one.
    runs: u64,
    /// By project id.
    kept: HashMap<String, Kept>,
}

/// What is kept of one repository between runs.
#[derive(Debug, Default)]
struct Kept {
    /// By worktree path; a trunk's at [`MAIN`].
    sides: HashMap<String, Side>,
    /// The worktrees to read again, and whether they may have uncommitted work.
    due: HashMap<String, bool>,
    answers: HashMap<Pair, Answer>,
    /// The pairs to merge, or to merge again (their answer is an old one), and the turn each was
    /// last tried.
    pending: HashMap<Pair, u64>,
    /// Where two commits left each other.
    bases: HashMap<Pair, Base>,
    /// Why nothing at all is compared.
    none: Option<NotCompared>,
    /// Something changed: every worktree is looked at.
    look: bool,
    /// Until when it is left alone.
    rests: Option<Instant>,
    /// The number of its last run ([`Repos::runs`]).
    ran: u64,
    /// Counts reads and merges: each starts with what was done longest ago.
    turn: u64,
    /// The worktrees listed at its last report: path, branch and name.
    listed: Vec<(String, Option<String>, String)>,
    /// Where its store is, once made.
    store: Option<PathBuf>,
    report: Vec<WorktreeConflicts>,
}

/// Two worktrees' paths ([`MAIN`] for the main branch), or two commits, in order.
type Pair = (String, String);
/// The main branch in a [`Pair`] of worktrees.
const MAIN: &str = "";

fn pair(one: &str, other: &str) -> Pair {
    let mut both = [one.to_owned(), other.to_owned()];
    both.sort();
    both.into()
}

/// A worktree as last read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Side {
    /// Its branch then, as listed.
    branch: Option<String>,
    read: Read,
    /// Against the main branch; not worked out for the main side itself.
    fork: Option<Fork>,
    /// Its uncommitted files' bytes in the store.
    bytes: u64,
    /// The turn it was last read, or tried ([`Kept::turn`]).
    at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Read {
    /// No commit yet: there is nothing to merge.
    Unborn,
    /// Not tried again until the worktree changes, unless it is only waiting.
    Not(NotCompared),
    Commit(Box<Tip>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Tip {
    head: String,
    /// `HEAD`'s, or the one holding the uncommitted work on top of it.
    commit: String,
    /// The first of the uncommitted files, and their [`marks`] when read.
    dirty: Vec<Vec<u8>>,
    marks: Option<u64>,
}

/// Where a side left the main branch.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fork {
    /// The main branch's `HEAD` and the side's commit it was worked out for.
    of: (String, String),
    /// The commit they share, and what the side changed since; `None` for unrelated histories,
    /// which nothing merges.
    since: Option<Result<Since, NotCompared>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Since {
    base: String,
    diff: Arc<Diff>,
    /// Its own commits, not the main branch's ([`hashed`], sorted).
    own: Vec<u64>,
    /// The main branch deleted or renamed, since then, something the side changed: a side that
    /// left later has it under a name this one does not.
    strayed: bool,
    /// The [`Diff::weight`] of merging it with the main branch; `None` when that cannot conflict.
    main: Option<(u64, u64)>,
}

/// The commits two histories share last.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Base {
    Unrelated,
    One(String),
    /// Histories that cross: git would first merge these together, whatever they hold.
    Several,
}

/// What merging a pair last gave.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    /// The commits merged, in the pair's order (they name both trees and both histories), and
    /// where each left the main branch.
    of: [String; 4],
    merge: Merge,
    /// The two left the main branch at different commits, and no rename hides whose change a file
    /// is: one that only one of them changed conflicts with what the main branch brought the other.
    apart: bool,
    /// The turn it was given ([`Kept::turn`]).
    at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Merge {
    Clean,
    /// The first files in conflict, sorted, and how many there are; none when it is about
    /// something else (two renames of a folder).
    Conflict(Vec<Vec<u8>>, usize),
    Not(NotCompared),
}

/// The main branch: the main worktree, or, when that one is detached in a jj repository, its
/// trunk (28.26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Main<'a> {
    Worktree(&'a Worktree),
    Trunk(&'a str),
}

impl<'a> Main<'a> {
    fn of(project: &'a Project) -> Option<Self> {
        let main = project.worktrees.iter().find(|w| w.main);
        match (main, project.trunk.as_deref()) {
            (Some(main), trunk) if main.branch.is_some() || trunk.is_none() => {
                Some(Self::Worktree(main))
            }
            (_, trunk) => trunk.map(Self::Trunk),
        }
    }

    fn is(self, w: &Worktree) -> bool {
        matches!(self, Self::Worktree(main) if main.path == w.path)
    }

    /// The branch's name, else the worktree's.
    fn name(self) -> &'a str {
        match self {
            Self::Worktree(main) => main.branch.as_deref().unwrap_or(&main.name),
            Self::Trunk(trunk) => trunk,
        }
    }

    fn path(self) -> Option<&'a str> {
        match self {
            Self::Worktree(main) => Some(&main.path),
            Self::Trunk(_) => None,
        }
    }
}

/// The bytes `names` cost to keep ([`Limits::names`]).
fn held(names: &[Vec<u8>]) -> usize {
    names.iter().map(|name| name.len() + NAME).sum()
}

impl Side {
    fn tip(&self) -> Option<&Tip> {
        match &self.read {
            Read::Commit(tip) => Some(tip),
            _ => None,
        }
    }

    /// Its [`Fork::since`], when it was worked out for its commit and for the main branch as it is
    /// now, at `main`.
    fn since(&self, main: &Tip) -> Option<Option<&Result<Since, NotCompared>>> {
        let (fork, tip) = (self.fork.as_ref()?, self.tip()?);
        (fork.of == (main.commit.clone(), tip.commit.clone())).then_some(fork.since.as_ref())
    }

    /// Whether its worktree `w`, no other sign of a change seen, is still as it was read.
    fn holds(&self, w: &Worktree) -> bool {
        let same = match &self.read {
            Read::Commit(tip) => {
                tip.marks.is_some() && marks(Path::new(&w.path), &tip.dirty, None) == tip.marks
            }
            read => *read != Read::Not(NotCompared::Waiting),
        };
        same && self.branch == w.branch
    }

    fn held(&self) -> usize {
        self.tip().map_or(0, |tip| held(&tip.dirty)) + self.fork_held()
    }

    fn fork_held(&self) -> usize {
        let since = self.fork.as_ref().and_then(|fork| fork.since.as_ref());
        let changed = since.and_then(|since| since.as_ref().ok());
        changed.map_or(0, |since| since.diff.held())
    }
}

/// How a side stands for its pairs.
#[derive(Debug, Clone, Copy)]
enum Stand<'a> {
    /// Nothing to merge: no commit yet, or no history shared with the main branch.
    Nothing,
    Not(NotCompared),
    /// The main branch has no [`Since`].
    Ready(&'a Tip, Option<&'a Since>),
}

/// How `key` ([`MAIN`] or a worktree's path) stands, the main branch being the side at `main`.
fn stand<'a>(sides: &'a HashMap<String, Side>, main: &str, key: &str) -> Stand<'a> {
    let trunk = match sides.get(main).map(|side| &side.read) {
        None => return Stand::Not(NotCompared::Waiting),
        Some(Read::Not(why)) => return Stand::Not(*why),
        // Every other is read against it.
        Some(Read::Unborn) => return Stand::Not(NotCompared::Failed),
        Some(Read::Commit(tip)) => tip,
    };
    if key == MAIN {
        return Stand::Ready(trunk, None);
    }
    let Some(side) = sides.get(key) else {
        return Stand::Not(NotCompared::Waiting);
    };
    let tip = match &side.read {
        Read::Not(why) => return Stand::Not(*why),
        Read::Unborn => return Stand::Nothing,
        Read::Commit(tip) => tip,
    };
    match side.since(trunk) {
        None => Stand::Not(NotCompared::Waiting),
        Some(None) => Stand::Nothing,
        Some(Some(Err(why))) => Stand::Not(*why),
        Some(Some(Ok(since))) => Stand::Ready(tip, Some(since)),
    }
}

/// A side ready to be merged, the main branch without a [`Since`], and one that is not it.
type Ready<'a> = ((&'a Tip, Option<&'a Since>), (&'a Tip, &'a Since));

/// The two sides of a pair, which stand so, when both are ready.
fn both_ready<'a>(sides: [Stand<'a>; 2]) -> Option<Ready<'a>> {
    match sides {
        [Stand::Ready(one, ours), Stand::Ready(other, Some(theirs))] => {
            Some(((one, ours), (other, theirs)))
        }
        _ => None,
    }
}

/// What a pair is merged from: [`Answer::of`].
fn names((one, ours): (&Tip, Option<&Since>), (other, theirs): (&Tip, &Since)) -> [String; 4] {
    let base = |since: &Since| since.base.clone();
    let left = ours.map_or_else(String::new, base);
    [one.commit.clone(), other.commit.clone(), left, base(theirs)]
}

impl Kept {
    /// Forgets what was read, and deletes the store.
    fn forget(&mut self) {
        self.empty();
        self.sides.clear();
        self.due.clear();
        self.answers.clear();
        self.pending.clear();
        self.bases.clear();
        self.none = None;
        self.look = false;
    }

    /// Deletes the store, with every side whose commit is in it.
    fn empty(&mut self) {
        if let Some(store) = self.store.take() {
            let _ = std::fs::remove_dir_all(store);
        }
        let in_git = |tip: &Tip| tip.commit == tip.head;
        self.sides.retain(|_, side| side.tip().is_none_or(in_git));
    }

    fn next_turn(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }

    /// Whether a run has something to do, or to look for.
    fn wants(&self) -> bool {
        self.look || !self.due.is_empty() || !self.pending.is_empty()
    }

    /// The bytes of the names kept.
    fn held(&self) -> usize {
        let sides: usize = self.sides.values().map(Side::held).sum();
        let answers = self.answers.values().map(|answer| match &answer.merge {
            Merge::Conflict(files, _) => held(files),
            _ => 0,
        });
        sides + answers.sum::<usize>()
    }

    /// Takes in what `project` lists now: of the worktrees no longer among `sides` nothing is
    /// kept (their pairs in `pending` go with the next plan). Whether it lists something else
    /// than before.
    fn list(&mut self, project: &Project, sides: &[&Worktree]) -> bool {
        let named = |w: &Worktree| (w.path.clone(), w.branch.clone(), w.name.clone());
        let listed: Vec<_> = project.worktrees.iter().map(named).collect();
        if listed == self.listed {
            return false;
        }
        self.listed = listed;
        self.look = true;
        let paths: HashSet<&str> = sides.iter().map(|w| w.path.as_str()).collect();
        let stays = |path: &str| path == MAIN || paths.contains(path);
        self.sides.retain(|path, _| stays(path));
        self.due.retain(|path, _| stays(path));
        self.answers
            .retain(|(one, other), _| stays(one) && stays(other));
        true
    }
}

/// The names kept of every repository, in bytes, and the most.
#[derive(Debug, Clone, Copy)]
struct Room {
    used: usize,
    most: usize,
}

impl Room {
    /// Takes `new` bytes in place of `old`; not when that is too much.
    fn take(&mut self, old: usize, new: usize) -> bool {
        self.used = self.used.saturating_sub(old);
        let fits = self.used.saturating_add(new) <= self.most;
        if fits {
            self.used += new;
        }
        fits
    }
}

impl Radar {
    /// The radar keeping its stores under `root` (Hive's `radar` folder), which holds nothing
    /// else: what an earlier service left there goes at the first run.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            changed: Mutex::default(),
            repos: Mutex::default(),
            poke: Notify::new(),
            stopped: AtomicBool::new(false),
            limits: LIMITS,
        }
    }

    /// The worktree at `path` has `status` now: it is read again when that is news. A run
    /// follows either way, as a file changed twice may leave the same counts.
    pub fn noted(&self, path: &str, status: &Option<WorktreeStatus>) {
        let mut changed = lock(&self.changed);
        let before = changed.status.insert(path.to_owned(), status.clone());
        if before.as_ref() != Some(status) {
            let clean = status.as_ref().is_some_and(|s| s.changes == 0);
            *changed.stale.entry(path.to_owned()).or_default() |= !clean;
        }
        changed.look = true;
        drop(changed);
        self.poke.notify_one();
    }

    /// An agent edited a file in the worktree at `path`.
    pub fn touched(&self, path: &str) {
        lock(&self.changed).stale.insert(path.to_owned(), true);
        self.poke.notify_one();
    }

    /// Waits until something may have changed since the last run.
    pub async fn woken(&self) {
        self.poke.notified().await;
    }

    /// The service ends: a run under way stops at its next git call.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// Compares the worktrees that changed of one of `projects`' repositories (the current
    /// space's): the one compared longest ago, of those whose rest is over at `now`. What is kept
    /// of any other project goes. Runs git: call it on a blocking thread.
    pub fn run(&self, projects: &[Project], now: Instant) -> Ran {
        let start = Instant::now();
        let mut repos = lock(&self.repos);
        if !repos.cleared {
            let _ = std::fs::remove_dir_all(&self.root);
            repos.cleared = true;
        }
        let followed: Vec<&Project> = projects.iter().filter(|p| !p.group && !p.folder).collect();
        let ids: HashSet<&str> = followed.iter().map(|p| p.id.as_str()).collect();
        let mut news = Vec::new();
        repos.kept.retain(|id, kept| {
            let stays = ids.contains(id.as_str());
            if !stays {
                kept.forget();
                if !kept.report.is_empty() {
                    news.push((id.clone(), Vec::new()));
                }
            }
            stays
        });
        // Told once each, after the run.
        let mut other = self.take_in(&followed, &mut repos);
        let ready = followed.iter().filter(|project| {
            let kept = &repos.kept[&project.id];
            kept.wants() && kept.rests.is_none_or(|until| until <= now)
        });
        if let Some(project) = ready.min_by_key(|project| repos.kept[&project.id].ran) {
            repos.runs += 1;
            let ran = repos.runs;
            let mut room = Room {
                used: repos.kept.values().map(Kept::held).sum(),
                most: self.limits.names,
            };
            if let Some(kept) = repos.kept.get_mut(&project.id) {
                kept.ran = ran;
                self.compare(kept, project, &mut room);
                let took = start.elapsed();
                kept.rests = Some(now + took + rest(took));
            }
            other.insert(&project.id);
        }
        for project in followed {
            let kept = repos.kept.get_mut(&project.id);
            if let Some(kept) = kept.filter(|_| other.contains(project.id.as_str())) {
                let report = self.report(kept, project);
                if report != kept.report {
                    kept.report.clone_from(&report);
                    news.push((project.id.clone(), report));
                }
            }
        }
        let wanting = repos.kept.values().filter(|kept| kept.wants());
        let next = wanting.map(|kept| kept.rests.unwrap_or(now)).min();
        Ran { news, next }
    }

    /// What changed since the last run, and what each project lists now; those that list something
    /// else than before: a worktree that is gone is told of no more, whatever its repository's rest.
    fn take_in<'a>(&self, followed: &[&'a Project], repos: &mut Repos) -> HashSet<&'a str> {
        let (mut stale, look) = {
            let mut changed = lock(&self.changed);
            let listed = followed.iter().flat_map(|p| &p.worktrees);
            let paths: HashSet<&str> = listed.map(|w| w.path.as_str()).collect();
            changed
                .status
                .retain(|path, _| paths.contains(path.as_str()));
            let look = std::mem::take(&mut changed.look);
            (std::mem::take(&mut changed.stale), look)
        };
        let mut listed = HashSet::new();
        for project in followed {
            let kept = repos.kept.entry(project.id.clone()).or_default();
            kept.look |= look;
            let sides = self.sides(project);
            if kept.list(project, &sides) {
                listed.insert(project.id.as_str());
            }
            for w in sides {
                if let Some(dirty) = stale.remove(&w.path) {
                    *kept.due.entry(w.path.clone()).or_default() |= dirty;
                }
            }
        }
        listed
    }

    /// The worktrees of `project` to compare, the main one first: every other is read against it.
    fn sides<'a>(&self, project: &'a Project) -> Vec<&'a Worktree> {
        let mut sides: Vec<&Worktree> = project.worktrees.iter().collect();
        sides.sort_by_key(|w| !w.main);
        sides.truncate(self.limits.sides);
        sides
    }

    /// Reads what changed in `project`, then merges the pairs that may conflict, within the run's
    /// time; `kept` says what is left.
    fn compare(&self, kept: &mut Kept, project: &Project, room: &mut Room) {
        let main = Main::of(project);
        let others = |main: Main<'_>| project.worktrees.iter().any(|w| !main.is(w));
        // No worktree but the main one: nothing to compare, and no git to run.
        let Some(main) = main.filter(|&main| others(main)) else {
            kept.forget();
            return;
        };
        let sides = self.sides(project);
        for &w in &sides {
            if !kept.sides.get(&w.path).is_some_and(|side| side.holds(w)) {
                kept.due.entry(w.path.clone()).or_insert(true);
            }
        }
        kept.look = false;
        if kept.due.is_empty() && kept.pending.is_empty() {
            return;
        }
        let store = match self.store(project) {
            Ok(store) => store,
            Err(why) => {
                // Asked again at the next change.
                kept.forget();
                kept.none = Some(why);
                return;
            }
        };
        kept.none = None;
        kept.store = Some(store.dir.clone());
        let start = Instant::now();
        let run = Run {
            store: &store,
            limits: &self.limits,
            until: start + self.limits.budget,
            stopped: &self.stopped,
        };
        let mut pass = Pass {
            run: &run,
            kept,
            room,
            main: main.path().unwrap_or(MAIN),
            fresh: true,
        };
        if let Main::Trunk(trunk) = main {
            let read = run.trunk(Path::new(&project.path), trunk);
            pass.keep(MAIN, None, read.unwrap_or_else(Read::Not), 0);
        }
        pass.read(&sides, start + self.limits.reads);
        pass.forks();
        let mut keys = vec![MAIN];
        let own = sides.iter().filter(|w| !main.is(w));
        keys.extend(own.map(|w| w.path.as_str()));
        let ready = pass.plan(&keys);
        pass.merge(ready);
        // One left behind is only reused by the next run.
        let _ = std::fs::remove_dir_all(merged_objects(&store));
        if store.size() > self.limits.store {
            // What went is read again.
            kept.empty();
            kept.look = true;
        }
    }

    /// `project`'s store, ready for a run.
    fn store(&self, project: &Project) -> Result<Store, NotCompared> {
        let dir = Path::new(&project.path);
        let mut name = DefaultHasher::new();
        project.id.hash(&mut name);
        let store = Store {
            dir: self.root.join(format!("{:016x}", name.finish())),
        };
        let made = || {
            if version(&git::output(dir, &["version"], &[0])?) < self.limits.git {
                return Ok(false);
            }
            let repo = Repo::of(dir)?;
            store.create(&repo)?;
            shallow(&repo, &store)?;
            new_merged_objects(&store)?;
            Ok(true)
        };
        match made() {
            Ok(true) => Ok(store),
            Ok(false) => Err(NotCompared::Git),
            Err::<_, io::Error>(_) => Err(NotCompared::Failed),
        }
    }

    /// What is known of every worktree of `project` but the main branch's, in its order: those
    /// with nothing to tell are left out.
    fn report(&self, kept: &Kept, project: &Project) -> Vec<WorktreeConflicts> {
        let Some(main) = Main::of(project) else {
            return Vec::new();
        };
        let main_key = main.path().unwrap_or(MAIN);
        let compared = self.sides(project);
        let compared: HashSet<&str> = compared.iter().map(|w| w.path.as_str()).collect();
        let others: Vec<&Worktree> = project.worktrees.iter().filter(|w| !main.is(w)).collect();
        let mut room = self.limits.report;
        let mut found = Vec::new();
        for &w in &others {
            let mut with = Vec::new();
            // By reason, in their order.
            let mut unchecked: BTreeMap<NotCompared, u64> = BTreeMap::new();
            let mut not = |why| *unchecked.entry(why).or_default() += 1;
            let sides = std::iter::once(None).chain(others.iter().copied().map(Some));
            for other in sides.filter(|other| other.is_none_or(|other| other.path != w.path)) {
                let key = other.map_or(MAIN, |other| other.path.as_str());
                let past = [w.path.as_str(), key]
                    .iter()
                    .any(|&key| key != MAIN && !compared.contains(key));
                if past {
                    not(NotCompared::Many);
                    continue;
                }
                let (files, more, old) = match kept.told(main_key, &w.path, key) {
                    Told::Nothing => continue,
                    Told::Not(why) => {
                        not(why);
                        continue;
                    }
                    Told::Conflict(files, more, old) => (files, more, old),
                };
                let mut entry = ConflictWith {
                    worktree: other
                        .map_or(main.path(), |w| Some(&w.path))
                        .map(str::to_owned),
                    name: other.map_or(main.name(), |w| &w.name).to_owned(),
                    more: more as u64,
                    files,
                    old,
                };
                let size = |entry: &ConflictWith| serde_json::to_vec(entry).map_or(0, |e| e.len());
                // Past what a message holds, its files are only counted, then it is not told: not
                // as if it were clean.
                if size(&entry) > room {
                    entry.more += entry.files.len() as u64;
                    entry.files.clear();
                }
                match room.checked_sub(size(&entry)) {
                    Some(left) => {
                        room = left;
                        with.push(entry);
                    }
                    None => not(NotCompared::Many),
                }
            }
            let unchecked: Vec<Unchecked> = unchecked
                .into_iter()
                .map(|(why, others)| Unchecked { why, others })
                .collect();
            if !with.is_empty() || !unchecked.is_empty() {
                found.push(WorktreeConflicts {
                    path: w.path.clone(),
                    with,
                    unchecked,
                });
            }
        }
        found
    }
}

/// What is told of a pair.
enum Told {
    Nothing,
    Not(NotCompared),
    /// Its files, how many more, and whether that was before the last change of one of them.
    Conflict(Vec<String>, usize, bool),
}

impl Kept {
    /// What to tell of the worktree at `path` and of `other`, the main branch being the side at
    /// `main`.
    fn told(&self, main: &str, path: &str, other: &str) -> Told {
        if let Some(why) = self.none {
            return Told::Not(why);
        }
        let stands = [path, other].map(|key| stand(&self.sides, main, key));
        for stand in stands {
            match stand {
                Stand::Nothing => return Told::Nothing,
                Stand::Not(why) if why != NotCompared::Waiting => return Told::Not(why),
                _ => {}
            }
        }
        let key = pair(path, other);
        let place = |key| if key == MAIN { main } else { key };
        let due = [path, other]
            .iter()
            .any(|key| self.due.contains_key(place(key)));
        let waits = |stand: &Stand<'_>| matches!(stand, Stand::Not(_));
        let old = due || self.pending.contains_key(&key) || stands.iter().any(waits);
        let Some(answer) = self.answers.get(&key) else {
            return Told::Not(NotCompared::Waiting);
        };
        let (files, all) = match &answer.merge {
            Merge::Conflict(files, all) => (files, *all),
            // An old answer that says nothing of a conflict is no word on what is there now.
            _ if old => return Told::Not(NotCompared::Waiting),
            Merge::Not(why) => return Told::Not(*why),
            Merge::Clean => return Told::Nothing,
        };
        // A file only one of the two changed since it left the main branch conflicts with what the
        // main branch brought the other: that is told of the main branch. In doubt, of both.
        let brought = |file: &[u8]| match both_ready(stands) {
            Some(((_, Some(one)), (_, two))) if answer.apart => {
                let changed = |since: &Since| since.diff.change(file).is_some();
                match (changed(one), changed(two)) {
                    (true, false) => self.on_main(path, file),
                    (false, true) => self.on_main(other, file),
                    _ => false,
                }
            }
            _ => false,
        };
        let shown = files.iter().filter(|file| !brought(file));
        let shown: Vec<String> = shown
            .map(|file| String::from_utf8_lossy(file).into_owned())
            .collect();
        let more = all - files.len();
        if shown.is_empty() && more == 0 && all > 0 {
            return match old {
                true => Told::Not(NotCompared::Waiting),
                false => Told::Nothing,
            };
        }
        Told::Conflict(shown, more, old)
    }

    /// Whether the side at `path` conflicts with the main branch on `file`.
    fn on_main(&self, path: &str, file: &[u8]) -> bool {
        let answer = self.answers.get(&pair(MAIN, path));
        answer.is_some_and(|answer| match &answer.merge {
            Merge::Conflict(files, _) => files.binary_search_by(|f| f[..].cmp(file)).is_ok(),
            _ => false,
        })
    }
}

/// One run over a repository.
struct Pass<'a> {
    run: &'a Run<'a>,
    kept: &'a mut Kept,
    room: &'a mut Room,
    /// The key of the main branch's side.
    main: &'a str,
    /// Nothing was asked of git yet: what the run's end cuts now had all of its time, and would be
    /// cut again.
    fresh: bool,
}

impl Pass<'_> {
    /// Keeps what was read at `path`.
    fn keep(&mut self, path: &str, branch: Option<String>, read: Read, bytes: u64) {
        let at = self.kept.next_turn();
        let old = self.kept.sides.get(path);
        let mut side = Side {
            branch,
            read,
            // What it changed since it left the main branch is worked out again only if it moved.
            fork: old.and_then(|old| old.fork.clone()),
            bytes,
            at,
        };
        if !self.room.take(old.map_or(0, Side::held), side.held()) {
            side.read = Read::Not(NotCompared::Many);
            side.fork = None;
        }
        self.kept.sides.insert(path.to_owned(), side);
    }

    /// Reads the worktrees that are due, the main one first, then the one read longest ago; none
    /// is started past `until`.
    fn read(&mut self, sides: &[&Worktree], until: Instant) {
        let mut due: Vec<&Worktree> = sides.to_vec();
        due.retain(|w| self.kept.due.contains_key(&w.path));
        let at = |w: &&Worktree| {
            let side = self.kept.sides.get(&w.path);
            (w.path != self.main, side.map_or(0, |side| side.at))
        };
        due.sort_by_key(at);
        for w in due {
            if self.run.over() || Instant::now() >= until {
                return;
            }
            let dirty = self.kept.due.get(&w.path).copied().unwrap_or(true);
            let others = self.kept.sides.iter().filter(|(path, _)| **path != w.path);
            let others: u64 = others.map(|(_, side)| side.bytes).sum();
            let limits = self.run.limits;
            let left = limits.all_uncommitted.saturating_sub(others);
            let read = self.run.read(w, dirty, limits.uncommitted.min(left));
            let (read, bytes) = match self.settled(read) {
                Ok(read) => read,
                Err(NotCompared::Waiting) => {
                    if !self.kept.sides.contains_key(&w.path) {
                        let read = Read::Not(NotCompared::Waiting);
                        self.keep(&w.path, w.branch.clone(), read, 0);
                    }
                    self.put_last(&w.path);
                    return;
                }
                Err(why) => (Read::Not(why), 0),
            };
            self.kept.due.remove(&w.path);
            self.keep(&w.path, w.branch.clone(), read, bytes);
        }
    }

    /// The side at `path` was cut: the others go before it next time.
    fn put_last(&mut self, path: &str) {
        let at = self.kept.next_turn();
        let side = self.kept.sides.get_mut(path);
        side.into_iter().for_each(|side| side.at = at);
    }

    /// `result`, unless it had the whole run and was cut: that is a failure, or it would be tried
    /// for ever.
    fn settled<T>(&mut self, result: Result<T, NotCompared>) -> Result<T, NotCompared> {
        let fresh = std::mem::replace(&mut self.fresh, false);
        result.map_err(|why| match why {
            NotCompared::Waiting if fresh => NotCompared::Failed,
            why => why,
        })
    }

    /// Works out where each side left the main branch, those read longest ago first.
    fn forks(&mut self) {
        let main = self.kept.sides.get(self.main).and_then(Side::tip);
        let Some(main) = main.cloned() else { return };
        let left = self.kept.sides.iter().filter(|(path, side)| {
            *path != self.main && side.tip().is_some() && side.since(&main).is_none()
        });
        let mut sides: Vec<_> = left.map(|(path, side)| (side.at, path.clone())).collect();
        sides.sort();
        let mut moved = None;
        let run = self.run;
        for (_, path) in sides.into_iter().take_while(|_| !run.over()) {
            let kept = &mut *self.kept;
            let side = kept.sides.get(&path);
            let tip = side.and_then(Side::tip);
            let since = tip.map_or(Ok(None), |tip| {
                let before = side.and_then(|side| side.fork.as_ref());
                run.since(&mut kept.bases, &main, (tip, before), &mut moved)
            });
            let old = side.map_or(0, Side::fork_held);
            let commit = tip.map_or_else(String::new, |tip| tip.commit.clone());
            let mut since = match self.settled(since) {
                Err(NotCompared::Waiting) => return self.put_last(&path),
                since => since.transpose(),
            };
            let new = match &since {
                Some(Ok(since)) => since.diff.held(),
                _ => 0,
            };
            if !self.room.take(old, new) {
                since = Some(Err(NotCompared::Many));
            }
            let of = (main.commit.clone(), commit);
            let side = self.kept.sides.get_mut(&path);
            let fork = Some(Fork { of, since });
            side.into_iter()
                .for_each(|side| side.fork.clone_from(&fork));
        }
    }

    /// The pairs of `keys` (the main branch first) to merge now, those tried longest ago first. A
    /// pair that cannot conflict is answered here.
    fn plan(&mut self, keys: &[&str]) -> Vec<Pair> {
        let tried = std::mem::take(&mut self.kept.pending);
        let mut ready = Vec::new();
        let mut left = keys;
        while let Some((&one, others)) = left.split_first() {
            left = others;
            for &other in others {
                let key = pair(one, other);
                // The main branch stays the first of its pairs.
                let sides = [&key.0, &key.1].map(|key| stand(&self.kept.sides, self.main, key));
                let answer = self.kept.answers.get(&key);
                let at = tried.get(&key).copied();
                let at = at.unwrap_or_else(|| answer.map_or(0, |answer| answer.at));
                let not = |stand: &Stand<'_>| match stand {
                    Stand::Nothing => true,
                    Stand::Not(why) => *why != NotCompared::Waiting,
                    Stand::Ready(..) => false,
                };
                if sides.iter().any(not) {
                    self.answered(key, None);
                    continue;
                }
                let Some((one, other)) = both_ready(sides) else {
                    self.kept.pending.insert(key, at);
                    continue;
                };
                let of = names(one, other);
                if answer.is_some_and(|answer| answer.of == of) {
                    continue;
                }
                let may = match one.1 {
                    None => other.1.main.is_some(),
                    // Working that out takes time too.
                    Some(ours) => self.run.over() || ours.suspects(other.1),
                };
                if may {
                    self.kept.pending.insert(key.clone(), at);
                    ready.push((at, key));
                } else {
                    let (merge, apart) = (Merge::Clean, false);
                    let at = self.kept.turn;
                    self.answered(
                        key,
                        Some(Answer {
                            of,
                            merge,
                            apart,
                            at,
                        }),
                    );
                }
            }
        }
        // Stable: in their order when never tried.
        ready.sort_by_key(|(at, _)| *at);
        ready.into_iter().map(|(_, key)| key).collect()
    }

    /// Keeps `answer` for the pair `key`.
    fn answered(&mut self, key: Pair, answer: Option<Answer>) {
        let cost = |answer: &Answer| match &answer.merge {
            Merge::Conflict(files, _) => held(files),
            _ => 0,
        };
        let old = self.kept.answers.remove(&key).as_ref().map_or(0, cost);
        let new = answer.as_ref().map_or(0, cost);
        let fits = self.room.take(old, new);
        if let Some(mut answer) = answer {
            // Its files are only counted then.
            if let (false, Merge::Conflict(files, _)) = (fits, &mut answer.merge) {
                files.clear();
            }
            self.kept.answers.insert(key, answer);
        }
    }

    /// Merges the pairs of `ready`, within the run's time and [`Limits::pairs`].
    fn merge(&mut self, ready: Vec<Pair>) {
        let run = self.run;
        let ready = ready.into_iter().take(run.limits.pairs).enumerate();
        for (i, key) in ready.take_while(|_| !run.over()) {
            self.merge_pair(key, i == 0);
        }
    }

    /// Merges the pair `key`, whose sides are ready. One the run's end cut is the first of the next
    /// run; one that was the `first` and was cut goes after the others.
    fn merge_pair(&mut self, key: Pair, first: bool) {
        let sides = [&key.0, &key.1].map(|key| stand(&self.kept.sides, self.main, key));
        let ready = both_ready(sides);
        let about = ready.map(|(one, other)| {
            let apart = one.1.is_some_and(|ours| ours.apart(other.1));
            (names(one, other), apart)
        });
        let bases = &mut self.kept.bases;
        let merge = ready.map_or(Err(NotCompared::Waiting), |(one, other)| {
            self.run.pair(bases, one, other)
        });
        let merge = self.settled(merge);
        let at = self.kept.next_turn();
        if merge == Err(NotCompared::Waiting) {
            if first {
                self.kept.pending.insert(key, at);
            }
            return;
        }
        let (of, apart) = about.unwrap_or_default();
        let merge = merge.unwrap_or_else(Merge::Not);
        self.kept.pending.remove(&key);
        let answer = Answer {
            of,
            merge,
            apart,
            at,
        };
        self.answered(key, Some(answer));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;

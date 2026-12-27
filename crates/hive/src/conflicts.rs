//! The conflict radar (37.11, `docs/spike/conflict-radar.md`): which worktrees of a repository
//! would conflict with each other, or with the main branch, before anyone merges.
//!
//! Each worktree is read as a commit: its `HEAD`, or, with uncommitted work, a commit on top of
//! it whose tree is the worktree as it is now, written as the turn snapshots write theirs
//! ([`crate::snapshot`]: Hive's own index and object store). Pairs that changed a file in common
//! since they left the main branch are then merged with `git merge-tree --write-tree`, which
//! touches no worktree and no index, **in Hive's bare store** (`radar/<repo>/store.git`, whose
//! alternate is the repository's objects): the repository's configuration is never read there,
//! nor the user's, so none of their merge drivers, hooks or filters can run, and every object
//! written is Hive's. What the merges write is deleted after each run: only their conflicts are
//! kept, in memory. It only reads: Hive never merges anything (#12).
//!
//! The store is a cache. It goes when the service starts, when its repository leaves the current
//! space, and past [`STORE_CAP`].

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use hive_protocol::{ConflictWith, Project, Worktree, WorktreeConflicts, WorktreeStatus};
use tokio::sync::Notify;

use crate::git::{self, FiltersOff, Stdout};
use crate::snapshot::{Repo, Store, object_id};

/// How long after a change the worktrees are compared: a burst of them is one run.
pub const SETTLE: Duration = Duration::from_secs(2);
/// The shortest rest between two runs.
const REST: Duration = Duration::from_secs(5);
/// A run is followed by a rest of this many times what it took: at most a tenth of the time is
/// spent comparing, however large the repositories.
const REST_TIMES: u32 = 9;
/// The longest one run compares a repository's worktrees; what is left goes on in the next.
const BUDGET: Duration = Duration::from_secs(20);
/// The longest one git call on the store may take.
const CALL: Duration = Duration::from_secs(10);
/// The most worktrees of a repository compared.
const SIDES: usize = 60;
/// The most pairs merged in one run; the others are in the next.
const PAIRS: usize = 500;
/// The most files listed of one pair.
const FILES: usize = 100;
/// The most bytes of JSON of one repository's report, well under `MAX_PAYLOAD`.
const REPORT: usize = 1 << 20;
/// The most uncommitted files of a worktree looked at to tell whether one changed again.
const LOOKED: usize = 2000;
/// The most bytes of a repository's store: past it, the store is deleted, and the repository
/// compared again only after [`PAUSE`].
const STORE_CAP: u64 = 256 << 20;
/// How long a repository whose store grew past [`STORE_CAP`] is left alone.
const PAUSE: Duration = Duration::from_secs(10 * 60);
/// Most bytes of a git call's output.
const OUTPUT_LIMIT: u64 = 16 << 20;
/// Files written this short a time before they were read may have changed while they were: a
/// file system's clock is coarser than the service's.
const SLACK: Duration = Duration::from_millis(100);

/// The first git whose `merge-tree` has `--write-tree`: with an older one the radar says
/// nothing.
const GIT: (u32, u32) = (2, 38);

/// The bounds of a run.
#[derive(Debug, Clone, Copy)]
struct Limits {
    git: (u32, u32),
    sides: usize,
    pairs: usize,
    budget: Duration,
    files: usize,
    report: usize,
    store: u64,
}

const LIMITS: Limits = Limits {
    git: GIT,
    sides: SIDES,
    pairs: PAIRS,
    budget: BUDGET,
    files: FILES,
    report: REPORT,
    store: STORE_CAP,
};

/// How long to rest after a run that took `took`.
pub fn rest(took: Duration) -> Duration {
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

/// What the service saw since the last run, by worktree path.
#[derive(Debug, Default)]
struct Changed {
    /// The last status seen of each worktree.
    status: HashMap<String, Option<WorktreeStatus>>,
    /// The worktrees to read again, and whether they may have uncommitted work.
    stale: HashMap<String, bool>,
}

#[derive(Debug, Default)]
struct Repos {
    /// Whether what a service before this one left was removed.
    cleared: bool,
    /// By project id.
    kept: HashMap<String, Kept>,
}

/// What is kept of one repository between runs.
#[derive(Debug, Default)]
struct Kept {
    /// By worktree path.
    sides: HashMap<String, Side>,
    /// By the two commits, which name both trees and both histories.
    merges: HashMap<(String, String), Merge>,
    /// Something was left for the next run.
    unfinished: bool,
    /// Its store grew too large then.
    paused: Option<Instant>,
    /// Where its store is, once made.
    store: Option<PathBuf>,
    report: Vec<WorktreeConflicts>,
}

/// A worktree as last read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Side {
    /// Its branch then, as listed.
    branch: Option<String>,
    read: Read,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Read {
    /// No commit yet: there is nothing to merge.
    Unborn,
    /// Git failed: not tried again until the worktree changes.
    Failed,
    Commit(Box<Tip>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Tip {
    /// `HEAD`'s, or the one holding the uncommitted work on top of it.
    commit: String,
    /// The uncommitted files, and their [`marks`] when read.
    dirty: BTreeSet<Vec<u8>>,
    marks: Option<u64>,
    /// Against the main branch's commit; not worked out for the main side itself.
    fork: Option<Fork>,
}

/// Where a side left the main branch.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fork {
    /// The main branch's commit it was worked out against.
    main: String,
    /// The commit they share; `None` for unrelated histories, which nothing merges.
    base: Option<String>,
    /// The files changed since, uncommitted ones included.
    files: BTreeSet<Vec<u8>>,
}

/// What merging two commits gave.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Merge {
    Clean,
    /// The files in conflict; none when it is about something else (a folder's rename).
    Conflict(Vec<Vec<u8>>),
    /// Git failed.
    Failed,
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
}

/// A side as the planner sees it: its commit, the one it left the main branch at, and the files
/// it changed since. The first of a list is the main branch, with no files.
#[derive(Debug, Clone, Copy)]
struct Candidate<'a> {
    commit: &'a str,
    base: &'a str,
    files: &'a BTreeSet<Vec<u8>>,
}

/// The pairs of `sides` (the main branch first) that may conflict, as indexes, the main branch's
/// first: a side against the main branch when both moved since it left, two sides when they
/// changed a file in common. Any other pair merges without a conflict of files.
fn suspects(sides: &[Candidate<'_>]) -> Vec<(usize, usize)> {
    let Some((main, others)) = sides.split_first() else {
        return Vec::new();
    };
    let moved = |side: &Candidate<'_>| side.base != main.commit && !side.files.is_empty();
    let with_main = others.iter().enumerate().filter(|(_, side)| moved(side));
    let mut pairs: Vec<_> = with_main.map(|(i, _)| (0, i + 1)).collect();
    for (i, one) in others.iter().enumerate() {
        for (j, other) in others.iter().enumerate().skip(i + 1) {
            if one.commit != other.commit && share(one.files, other.files) {
                pairs.push((i + 1, j + 1));
            }
        }
    }
    pairs
}

/// Whether `one` and `other` name a file in common, or a file of one is a folder of the other's.
fn share(one: &BTreeSet<Vec<u8>>, other: &BTreeSet<Vec<u8>>) -> bool {
    let within = |files: &BTreeSet<Vec<u8>>, of: &BTreeSet<Vec<u8>>| {
        files.iter().any(|file| {
            let folders = file.iter().enumerate().filter(|&(_, &b)| b == b'/');
            of.contains(file) || { folders }.any(|(end, _)| of.contains(&file[..end]))
        })
    };
    within(one, other) || within(other, one)
}

/// The pairs of `suspects` to merge now: those not `known`, at most `most`.
fn plan(
    suspects: &[(usize, usize)],
    known: impl Fn((usize, usize)) -> bool,
    most: usize,
) -> Vec<(usize, usize)> {
    let new = suspects.iter().copied().filter(|&pair| !known(pair));
    new.take(most).collect()
}

/// A run's git calls on one store: none once the run's time is over or the service ends.
struct Run<'a> {
    store: &'a Store,
    until: Instant,
    stopped: &'a AtomicBool,
}

impl Run<'_> {
    fn over(&self) -> bool {
        self.stopped.load(Ordering::SeqCst) || Instant::now() >= self.until
    }

    /// `git <args>` in the bare store, within [`CALL`] and the run's time. Its configuration is
    /// the store's alone, not even the user's: a merge driver is only a name in the attributes.
    /// `env`: a merge's own: the commit whose `.gitattributes` it follows (git 2.41; an older
    /// one ignores it), and where its objects go. An error once the run is over.
    fn git(&self, args: &[&str], env: &[(&str, &OsStr)]) -> io::Result<git::Ran> {
        if self.over() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let mut command = self.store.command(&self.store.dir)?;
        command
            .arg("--git-dir")
            .arg(self.store.bare())
            .args(&args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_CONFIG_COUNT")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env_remove("GIT_ATTR_SOURCE")
            .envs(env.iter().copied());
        let time = CALL.min(self.until.saturating_duration_since(Instant::now()));
        let keep = Stdout::Max(OUTPUT_LIMIT);
        git::ran(command, "git", &args, &[], keep, time)
    }

    /// The output of [`Run::git`], which must exit with one of `ok`.
    fn out(&self, args: &[&str], ok: &[i32]) -> io::Result<Vec<u8>> {
        let ran = self.git(args, &[])?;
        let named: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let keep = Stdout::Max(OUTPUT_LIMIT);
        git::checked(ran, "git", &named, ok, keep).map(|ran| ran.out)
    }

    /// The files that differ between two commits (a renamed one is both its names).
    fn files(&self, from: &str, to: &str) -> io::Result<BTreeSet<Vec<u8>>> {
        let diff = ["diff-tree", "-r", "-z", "--name-only", "--no-renames"];
        let out = self.out(&[&diff[..], &[from, to]].concat(), &[0])?;
        Ok(names(&out).collect())
    }

    /// Where `commit` left `main`.
    fn fork(&self, main: &str, commit: &str) -> io::Result<Fork> {
        // It exits with 1 and says nothing when they share no commit.
        let out = self.out(&["merge-base", main, commit], &[0, 1])?;
        let base = text(&out);
        let base = object_id(&base).then_some(base);
        let files = match &base {
            Some(base) => self.files(base, commit)?,
            None => BTreeSet::new(),
        };
        let main = main.to_owned();
        Ok(Fork { main, base, files })
    }

    /// What merging `other` into `one` gives, by `git merge-tree --write-tree`'s exit status and
    /// output ([`merged`]).
    /// The objects it writes go to [`merged_objects`].
    fn merge(&self, one: &str, other: &str) -> Merge {
        let merge = [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            one,
            other,
        ];
        let objects = merged_objects(self.store);
        let env = [
            ("GIT_ATTR_SOURCE", OsStr::new(one)),
            ("GIT_OBJECT_DIRECTORY", objects.as_os_str()),
        ];
        self.git(&merge, &env)
            .map_or(Merge::Failed, |ran| merged(ran.code, &ran.out))
    }
}

/// The object folder of a run's merges, which reads the store's objects: nothing in it is needed
/// once a merge has said its conflicts.
fn merged_objects(store: &Store) -> PathBuf {
    store.dir.join("merged")
}

/// Makes [`merged_objects`] anew.
fn new_merged_objects(store: &Store) -> io::Result<()> {
    let info = merged_objects(store).join("info");
    std::fs::create_dir_all(&info)?;
    let mut line = store.bare().join("objects").into_os_string();
    line.push("\n");
    crate::wrapper::write_atomic(&info.join("alternates"), line.as_encoded_bytes(), 0o600)
}

/// What `git merge-tree --write-tree --name-only --no-messages -z` said: 0 is a clean merge and
/// 1 one with conflicts, both printing the merged tree first, then each file in conflict, every
/// one ended by a NUL. Any other status is a failure, and so is a 1 that printed no tree: git
/// also ends so on a commit it cannot read.
fn merged(code: Option<i32>, out: &[u8]) -> Merge {
    let mut fields = names(out);
    let tree = fields.next().unwrap_or_default();
    match (code, object_id(&String::from_utf8_lossy(&tree))) {
        (Some(0), true) => Merge::Clean,
        (Some(1), true) => {
            let mut files: Vec<_> = fields.collect();
            files.sort();
            Merge::Conflict(files)
        }
        _ => Merge::Failed,
    }
}

/// The parts of `out` ended by a NUL.
fn names(out: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    out.split(|&b| b == 0)
        .filter(|name| !name.is_empty())
        .map(<[u8]>::to_vec)
}

/// `out`'s text, trimmed.
fn text(out: &[u8]) -> String {
    String::from_utf8_lossy(out.trim_ascii()).into_owned()
}

/// The version of git its `git version` output `out` names, 0.0 when none is: "git version 2.39.5
/// (Apple Git-154)".
fn version(out: &[u8]) -> (u32, u32) {
    let out = text(out);
    let version = out.split_whitespace().nth(2).unwrap_or_default();
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    let mut next = || parts.next().flatten().unwrap_or(0);
    (next(), next())
}

/// What `files` of `dir` look like now (size and time of change), at most [`LOOKED`] of them:
/// `None` when one changed since `since`, as it may have been read before that.
fn marks(dir: &Path, files: &BTreeSet<Vec<u8>>, since: Option<SystemTime>) -> Option<u64> {
    let now = SystemTime::now();
    let mut hasher = DefaultHasher::new();
    for file in files.iter().take(LOOKED) {
        let meta = std::fs::symlink_metadata(dir.join(git::os_string(file))).ok();
        let at = meta.as_ref().and_then(|meta| meta.modified().ok());
        let during = |since: SystemTime| at.is_some_and(|at| (since..=now).contains(&at));
        if since.is_some_and(during) {
            return None;
        }
        (meta.map(|meta| meta.len()), at).hash(&mut hasher);
    }
    Some(hasher.finish())
}

impl Side {
    /// Whether its worktree `w`, no other sign of a change seen, is still as it was read.
    fn holds(&self, w: &Worktree) -> bool {
        let same = match &self.read {
            Read::Commit(tip) => {
                tip.marks.is_some() && marks(Path::new(&w.path), &tip.dirty, None) == tip.marks
            }
            _ => true,
        };
        same && self.branch == w.branch
    }

    fn tip(&self) -> Option<&Tip> {
        match &self.read {
            Read::Commit(tip) => Some(tip),
            _ => None,
        }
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

    /// Compares the worktrees of `projects`' repositories (the current space's) that changed
    /// since the last run: each project's report that is not the one of before. What is kept of
    /// any other project goes. Runs git: call it on a blocking thread.
    pub fn run(&self, projects: &[Project], now: Instant) -> Vec<(String, Vec<WorktreeConflicts>)> {
        let mut repos = lock(&self.repos);
        if !repos.cleared {
            let _ = std::fs::remove_dir_all(&self.root);
            repos.cleared = true;
        }
        let followed: HashMap<&str, &Project> = (projects.iter())
            .filter(|p| !p.group && !p.folder)
            .map(|p| (p.id.as_str(), p))
            .collect();
        let paths: HashSet<&str> = (followed.values())
            .flat_map(|p| p.worktrees.iter().map(|w| w.path.as_str()))
            .collect();
        let mut stale = {
            let mut changed = lock(&self.changed);
            changed
                .status
                .retain(|path, _| paths.contains(path.as_str()));
            std::mem::take(&mut changed.stale)
        };
        let mut news = Vec::new();
        repos.kept.retain(|id, kept| {
            let stays = followed.contains_key(id.as_str());
            if !stays {
                kept.clear();
                if !kept.report.is_empty() {
                    news.push((id.clone(), Vec::new()));
                }
            }
            stays
        });
        for project in projects {
            if !followed.contains_key(project.id.as_str()) {
                continue;
            }
            let kept = repos.kept.entry(project.id.clone()).or_default();
            // Left alone: what changed meanwhile is read once it no longer is.
            if kept.paused.is_some_and(|until| now < until) {
                continue;
            }
            kept.paused = None;
            // Git failing here (a repository gone, no git): said nowhere, tried at the next
            // change.
            let Ok(Some(report)) = self.compare(kept, project, &mut stale) else {
                continue;
            };
            if kept.unfinished {
                self.poke.notify_one();
            }
            let size = kept.store.clone().map_or(0, |dir| Store { dir }.size());
            if size > self.limits.store {
                kept.clear();
                kept.paused = Some(now + PAUSE);
            }
            if report != kept.report {
                kept.report.clone_from(&report);
                news.push((project.id.clone(), report));
            }
        }
        news
    }

    /// `project`'s report, when something changed since `kept`; `stale`: the worktrees to read
    /// again, and whether they may have uncommitted work.
    fn compare(
        &self,
        kept: &mut Kept,
        project: &Project,
        stale: &mut HashMap<String, bool>,
    ) -> io::Result<Option<Vec<WorktreeConflicts>>> {
        let Some(main) = Main::of(project) else {
            return Ok(None);
        };
        // No worktree but the main one: nothing to compare, and no git to run.
        if project.worktrees.iter().all(|w| main.is(w)) {
            kept.clear();
            return Ok(Some(Vec::new()));
        }
        // The main one first: every other is read against it.
        let mut listed: Vec<&Worktree> = project.worktrees.iter().collect();
        listed.sort_by_key(|w| !w.main);
        listed.truncate(self.limits.sides);
        let before = kept.sides.len();
        kept.sides
            .retain(|path, _| listed.iter().any(|w| &w.path == path));
        let gone = kept.sides.len() != before;
        let due: Vec<(&Worktree, bool)> = (listed.iter())
            .filter_map(|&w| {
                let told = stale.remove(&w.path);
                let holds = kept.sides.get(&w.path).is_some_and(|side| side.holds(w));
                (told.is_some() || !holds).then(|| (w, told.unwrap_or(true)))
            })
            .collect();
        if due.is_empty() && !gone && !kept.unfinished {
            return Ok(None);
        }
        // Until all of it is done; an error below leaves what is due to the next change.
        for (w, _) in &due {
            kept.sides.remove(&w.path);
        }
        let dir = Path::new(&project.path);
        if version(&git::output(dir, &["version"], &[0])?) < self.limits.git {
            return Ok(None);
        }
        let repo = Repo::of(dir)?;
        let mut name = DefaultHasher::new();
        project.id.hash(&mut name);
        let store = Store {
            dir: self.root.join(format!("{:016x}", name.finish())),
        };
        kept.store = Some(store.dir.clone());
        store.create(&repo)?;
        shallow(&repo, &store)?;
        new_merged_objects(&store)?;
        kept.unfinished = false;
        let run = Run {
            store: &store,
            until: Instant::now() + self.limits.budget,
            stopped: &self.stopped,
        };
        for (w, dirty) in due {
            if run.over() || store.size() > self.limits.store {
                kept.unfinished = true;
                break;
            }
            let read = read(&run, w, dirty).unwrap_or(Read::Failed);
            let branch = w.branch.clone();
            kept.sides.insert(w.path.clone(), Side { branch, read });
        }
        let tip = match main {
            Main::Worktree(main) => (kept.sides.get(&main.path))
                .and_then(Side::tip)
                .map(|tip| tip.commit.clone()),
            Main::Trunk(trunk) => head_of(dir, trunk)?,
        };
        if let Some(tip) = &tip {
            forks(&run, kept, tip, main);
        }
        let report = self.report(&run, kept, project, (main, tip), &listed);
        // One left behind is only reused by the next run.
        let _ = std::fs::remove_dir_all(merged_objects(&store));
        Ok(Some(report))
    }

    /// Merges the pairs that may conflict and are not known yet, and tells of every one.
    fn report(
        &self,
        run: &Run<'_>,
        kept: &mut Kept,
        project: &Project,
        (main, tip): (Main<'_>, Option<String>),
        listed: &[&Worktree],
    ) -> Vec<WorktreeConflicts> {
        let none = BTreeSet::new();
        // Each side to compare, with its worktree (the main branch has none here), and how many
        // could not be read.
        let mut sides = Vec::new();
        let mut unread = project.worktrees.len() - listed.len();
        match &tip {
            Some(tip) => sides.push((
                None,
                Candidate {
                    commit: tip,
                    base: tip,
                    files: &none,
                },
            )),
            None => unread += 1,
        }
        let mut failed = Vec::new();
        let read = kept.sides.clone();
        for &w in listed.iter().filter(|w| !main.is(w)) {
            let side = read.get(&w.path);
            if side.is_some_and(|side| side.read == Read::Unborn) {
                continue;
            }
            // Read, and against the main branch as it is now.
            let known = side.and_then(Side::tip).and_then(|side| {
                let fork = side.fork.as_ref()?;
                (tip.as_ref() == Some(&fork.main)).then_some((&side.commit, fork))
            });
            let Some((commit, Fork { base, files, .. })) = known else {
                failed.push(w);
                continue;
            };
            // Unrelated to the main branch: nothing merges it.
            let Some(base) = base else { continue };
            let side = Candidate {
                commit,
                base,
                files,
            };
            sides.push((Some(w), side));
        }
        unread += failed.len();
        let candidates: Vec<Candidate<'_>> = sides.iter().map(|(_, side)| *side).collect();
        let suspects = match tip {
            Some(_) => suspects(&candidates),
            None => Vec::new(),
        };
        let key = |(i, j): (usize, usize)| {
            let commit = |i: usize| candidates[i].commit.to_owned();
            let (one, other) = (commit(i), commit(j));
            if one <= other {
                (one, other)
            } else {
                (other, one)
            }
        };
        let known = |pair| kept.merges.contains_key(&key(pair));
        let missing = suspects.iter().filter(|&&pair| !known(pair)).count();
        let test = plan(&suspects, known, self.limits.pairs);
        if test.len() < missing {
            kept.unfinished = true;
        }
        for (i, j) in test {
            let merge = run.merge(candidates[i].commit, candidates[j].commit);
            // Cut by the run's end, not by its own time: the next run tries it again.
            if merge == Merge::Failed && run.over() {
                kept.unfinished = true;
                break;
            }
            kept.merges.insert(key((i, j)), merge);
        }
        let wanted: HashSet<_> = suspects.iter().map(|&pair| key(pair)).collect();
        kept.merges.retain(|key, _| wanted.contains(key));
        // What each side conflicts with the main branch on.
        let on_main = |side: usize, file: &Vec<u8>| {
            let merge = kept.merges.get(&key((0, side)));
            matches!(merge, Some(Merge::Conflict(files)) if files.contains(file))
        };
        let mut found: Vec<WorktreeConflicts> = Vec::new();
        let mut room = self.limits.report;
        for (side, w) in (sides.iter().enumerate()).filter_map(|(i, (w, _))| Some((i, (*w)?))) {
            let mut with = Vec::new();
            let mut unchecked = unread;
            for &(i, j) in suspects.iter().filter(|(i, j)| [*i, *j].contains(&side)) {
                let other = if i == side { j } else { i };
                let files = match kept.merges.get(&key((i, j))) {
                    None | Some(Merge::Failed) => {
                        unchecked += 1;
                        continue;
                    }
                    Some(Merge::Clean) => continue,
                    Some(Merge::Conflict(files)) => files,
                };
                // A file only one of the two changed since it left the main branch conflicts
                // with what the main branch brought the other: that is told of the main branch.
                let theirs = |file: &&Vec<u8>| {
                    let only = |one: usize, other: usize| {
                        other != 0 && !candidates[other].files.contains(*file) && on_main(one, file)
                    };
                    i == 0 || !(only(i, j) || only(j, i))
                };
                let shown: Vec<_> = files.iter().filter(theirs).collect();
                if shown.is_empty() && !files.is_empty() {
                    continue;
                }
                let listed = shown.iter().take(self.limits.files);
                let entry = ConflictWith {
                    worktree: match (other, main) {
                        (0, Main::Worktree(main)) => Some(main.path.clone()),
                        _ => sides[other].0.map(|w| w.path.clone()),
                    },
                    name: sides[other].0.map_or(main.name(), |w| &w.name).to_owned(),
                    files: { listed }
                        .map(|f| String::from_utf8_lossy(f).into_owned())
                        .collect(),
                    more: (shown.len().saturating_sub(self.limits.files)) as u64,
                };
                let size = serde_json::to_vec(&entry).unwrap_or_default().len();
                // Past what a message holds, it is not told, so not as if it were clean.
                match room.checked_sub(size) {
                    Some(left) => {
                        room = left;
                        with.push(entry);
                    }
                    None => unchecked += 1,
                }
            }
            if !with.is_empty() || unchecked > 0 {
                found.push(WorktreeConflicts {
                    path: w.path.clone(),
                    with,
                    unchecked: unchecked as u64,
                });
            }
        }
        // Those not compared with any.
        let others = sides.len() + unread - 1;
        let past = project.worktrees.iter().filter(|w| {
            let one = |other: &&Worktree| other.path == w.path;
            failed.iter().any(one) || !listed.iter().any(one)
        });
        found.extend(past.map(|w| WorktreeConflicts {
            path: w.path.clone(),
            with: Vec::new(),
            unchecked: others as u64,
        }));
        let place = |found: &WorktreeConflicts| {
            let mut worktrees = project.worktrees.iter();
            worktrees.position(|w| w.path == found.path)
        };
        found.sort_by_key(place);
        found
    }
}

impl Kept {
    /// Forgets what was read, and deletes the store; the report stays.
    fn clear(&mut self) {
        if let Some(store) = self.store.take() {
            let _ = std::fs::remove_dir_all(store);
        }
        self.sides.clear();
        self.merges.clear();
        self.unfinished = false;
    }
}

/// Works out where each side of `kept` left the main branch, now at `tip`.
fn forks(run: &Run<'_>, kept: &mut Kept, tip: &str, main: Main<'_>) {
    for (path, side) in &mut kept.sides {
        let is_main = matches!(main, Main::Worktree(main) if &main.path == path);
        let Read::Commit(read) = &mut side.read else {
            continue;
        };
        if is_main || read.fork.as_ref().is_some_and(|fork| fork.main == tip) {
            continue;
        }
        read.fork = None;
        match run.fork(tip, &read.commit) {
            Ok(fork) => read.fork = Some(fork),
            Err(_) if run.over() => kept.unfinished = true,
            Err(_) => side.read = Read::Failed,
        }
    }
}

/// The worktree `w` as a commit: `HEAD`'s, or, when it may be `dirty` and is, one on top of it
/// in the store.
fn read(run: &Run<'_>, w: &Worktree, dirty: bool) -> io::Result<Read> {
    let dir = Path::new(&w.path);
    let asked = [
        "rev-parse",
        "--is-bare-repository",
        "HEAD^{commit}",
        "HEAD^{tree}",
    ];
    // Without a commit yet it still says whether the repository is bare, then fails.
    let out = git::output_off(dir, &FiltersOff::NONE, &asked, &[0, 128])?;
    let out = text(&out);
    let mut lines = out.lines();
    let bare = lines.next().ok_or("git did not name the repository");
    let bare = bare.map_err(io::Error::other)? == "true";
    let mut id = || lines.next().filter(|id| object_id(id)).map(str::to_owned);
    let (Some(head), Some(tree)) = (id(), id()) else {
        return Ok(Read::Unborn);
    };
    let mut tip = Tip {
        commit: head.clone(),
        dirty: BTreeSet::new(),
        marks: marks(dir, &BTreeSet::new(), None),
        fork: None,
    };
    if dirty && !bare {
        let since = SystemTime::now() - SLACK;
        let now = written(run, dir)?;
        if now != tree {
            tip.commit = commit(run, &now, &head)?;
            tip.dirty = run.files(&head, &tip.commit)?;
            tip.marks = marks(dir, &tip.dirty, Some(since));
        }
    }
    Ok(Read::Commit(Box::new(tip)))
}

/// The tree of the worktree at `dir` as it is now, in the store ([`Store::snapshot`]), through an
/// index copied from the user's each time: as fast as one kept, and only one is ever on disk.
fn written(run: &Run<'_>, dir: &Path) -> io::Result<String> {
    let repo = Repo::of(dir)?;
    let index = run.store.index("");
    let _ = std::fs::remove_file(&index);
    let tree = run.store.snapshot(dir, &repo, &index);
    let _ = std::fs::remove_file(&index);
    tree
}

/// A commit of `tree` on top of `head`, in the store: the same one for the same two, by nobody,
/// and newer than any other, as git expects of a child.
fn commit(run: &Run<'_>, tree: &str, head: &str) -> io::Result<String> {
    let by = "Hive <hive@localhost> 4102444800 +0000";
    let commit =
        format!("tree {tree}\nparent {head}\nauthor {by}\ncommitter {by}\n\nuncommitted\n");
    let args = ["hash-object", "-t", "commit", "-w", "--stdin"].map(OsStr::new);
    let mut command = run.store.command(&run.store.dir)?;
    command.arg("--git-dir").arg(run.store.bare()).args(args);
    let keep = Stdout::Max(OUTPUT_LIMIT);
    let out = git::limited(command, "git", &args, commit.as_bytes(), &[0], keep, CALL)?;
    let id = text(&out);
    let written = object_id(&id).then_some(id);
    written
        .ok_or("git wrote no commit")
        .map_err(io::Error::other)
}

/// The commit of the branch `trunk` of the repository at `dir`; `None` without one.
fn head_of(dir: &Path, trunk: &str) -> io::Result<Option<String>> {
    let name = format!("refs/heads/{trunk}^{{commit}}");
    let args = [
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &name,
    ];
    let out = git::output_off(dir, &FiltersOff::NONE, &args, &[0, 1])?;
    Ok(Some(text(&out)).filter(|id| object_id(id)))
}

/// Tells the store where the history of `repo` ends when it is a shallow clone, as `repo`'s own
/// `shallow` file does: else a missing parent would fail every merge.
fn shallow(repo: &Repo, store: &Store) -> io::Result<()> {
    let own = store.bare().join("shallow");
    match std::fs::copy(repo.common.join("shallow"), &own) {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => match std::fs::remove_file(own) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        },
        Err(err) => Err(err),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;

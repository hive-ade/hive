//! The tokens Claude Code used, by day, project, worktree and model (37.10), counted from its
//! session logs (`<claude dir>/projects/<encoded cwd>/<id>.jsonl`) and their subagents'
//! (`<id>/subagents/**/*.jsonl`), of the followed projects and of every Claude account.
//!
//! **Counted once.** What is kept is the messages themselves, each by a hash of its
//! `message.id` and `requestId`, with the most each of its counts ever said: Claude writes a
//! message's blocks as records repeating its usage, and a resumed, forked, moved, copied or
//! rewritten log says messages again. Taking a message in again changes nothing, so how the logs
//! are split into reads, in which order and how often never changes a total, and a log that goes
//! (Claude removes them after `cleanupPeriodDays`, 30 by default) leaves its totals. Where each
//! log was read to only saves reading: kept in the same file, written at once
//! ([`JsonStore`]), it is never ahead of what was counted.
//!
//! **Bounded.** A pass reads at most [`Limits::pass`] bytes; what is left is the next one's. Past
//! [`Limits::messages`], once every log is read, the oldest messages become plain sums and their
//! time is closed: nothing is added there any more, so nothing is counted twice there either.
//! Everything goes after [`KEEP_DAYS`].
//!
//! **Never lost in silence.** A log that cannot be read keeps its place and is tried at every
//! pass, and [`Pass::error`] says so. What a bound left out, or a log that went before it was
//! read, is [`Report::missing_ms`].
//!
//! Logs are untrusted and only ever read: real files of real folders ([`crate::file::open_plain`]),
//! lines of at most [`Limits::line`] bytes, counts of at most [`TOKEN_LIMIT`].

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet, btree_map};
use std::fs::{DirEntry, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hive_protocol::{
    Project, USAGE_MODELS, USAGE_WORKTREES, UsageDay, UsageModel, UsageOthers, UsageProject,
    UsageTokens, UsageWorktree,
};
use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::adapter::clip;
use crate::anchor::{FNV_OFFSET, fnv};
use crate::file::open_plain;
use crate::json_store::JsonStore;
use crate::paths::canonical;
use crate::sessions::normalized;
use crate::transcript::TOKEN_LIMIT;
use crate::worktree::worktrees_dir;
use crate::{projects, running};

/// Messages are kept by quarter of an hour (UTC): every time zone's midnight is on one, so the
/// app's days, a daylight saving one included, are sums of them.
const SLOT_MS: u64 = 15 * 60 * 1000;
const SLOTS_A_DAY: u32 = 96;
/// How long a day's tokens are kept: 13 months.
const KEEP_DAYS: u32 = 400;
/// How far before the closed time messages are still known (an hour): the records of one written
/// across it are still taken as that one's.
const MARGIN: u32 = 4;
/// How many bytes before where a log was read to are looked at again, to tell that it is still
/// the same log.
const TAIL: u64 = 64;
/// Longest folder kept for a message outside every followed worktree, in bytes.
const CWD_LIMIT: usize = 1024;
/// Most models told apart; one more is an unknown one.
const MODELS: usize = 255;
/// How deep the folders in a session's `subagents` are followed.
const DEPTH: u8 = 4;
/// Most worktrees listed of one project.
const WORKTREES: usize = 100;
/// Most models listed by name of a project or a worktree; the others are one more.
const MODELS_SHOWN: usize = USAGE_MODELS - 1;
/// Longest name of a removed worktree shown, in characters.
const NAME: usize = 100;
/// How much of a log is counted at a time before it goes, the time left looked at between two.
const SLICE: u64 = 16_777_216; // 16 MiB
/// How often a count that must not wait long looks whether the one going on has ended.
const LOOK: Duration = Duration::from_millis(20);
/// What a line too long to read has when it is an assistant's: inside a text its quotes would
/// be escaped.
const ASSISTANT: &[u8] = br#""type":"assistant""#;

/// What bounds the count and its file.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Most bytes of logs read by one [`UsageHistory::pass`] (and the rest of its last line).
    pub pass: u64,
    /// Longest line read, its end included; a longer one is skipped.
    pub line: u64,
    /// Most messages kept one by one, once every log is read.
    pub messages: usize,
    /// The same while some are not: the oldest message may be in the next one read.
    pub unread: usize,
    /// Most sums kept, each of a quarter of an hour, a place and a model.
    pub sums: usize,
    /// Most places kept in worktrees, as many in no worktree, and most worktrees known.
    pub places: usize,
    /// Most folders whose place is looked for in one pass.
    pub folders: usize,
    /// Most entries of folders looked at for logs, all together.
    pub entries: usize,
    /// Largest file written, in bytes.
    pub file: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            pass: 134_217_728, // 128 MiB
            line: 8_388_608,   // 8 MiB
            messages: 400_000,
            unread: 1_200_000,
            sums: 200_000,
            places: 5000,
            folders: 10_000,
            entries: 100_000,
            file: 134_217_728, // 128 MiB
        }
    }
}

/// Input, output, cache read and cache written.
type Counts = [u32; 4];
type Sums = [u64; 4];
/// A project and one of its worktrees, their ids.
type Owner = (String, String);

/// A message counted: its quarter of an hour, its place, its model (0: unknown, else one more
/// than its index) and the most each count said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Message(u32, u32, u32, Counts);

/// What `usage-history.json` holds.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Counted {
    /// The first quarter of an hour still open.
    closed: u32,
    /// By projects folder, when its logs were first counted: every one since is known.
    since: BTreeMap<String, u32>,
    /// The last quarter of an hour of which some tokens may not be counted; 0: none.
    missing: u32,
    /// Every worktree a followed project had (its id), with its project's id and when it was
    /// found gone (0: it is there).
    worktrees: BTreeMap<String, (String, u32)>,
    places: Vec<Place>,
    models: Vec<String>,
    logs: HashMap<String, Log>,
    messages: HashMap<u64, Message>,
    /// By quarter of an hour, the closed messages' place, model and sums.
    sums: BTreeMap<u32, Vec<(u32, u32, Sums)>>,
    /// Where each of `places` is in them.
    #[serde(skip)]
    index: HashMap<Place, u32>,
    /// It holds something the file does not.
    #[serde(skip)]
    unsaved: bool,
}

/// Where messages were written.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct Place {
    /// The projects folder of its log: its account.
    root: String,
    /// The project and the worktree that held the folder when it was read.
    at: Option<Owner>,
    /// The folder, when no worktree held it.
    cwd: String,
}

/// How far a log was read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Log {
    offset: u64,
    /// The hash of the [`TAIL`] bytes before `offset`.
    tail: u64,
    /// `offset` is inside a line too long to read.
    skipping: bool,
    /// The length and time of the log it was last read to the end of.
    len: u64,
    modified: u64,
    /// It held more than that when it was last looked at.
    unread: bool,
}

/// A log on disk.
#[derive(Debug, Clone)]
struct Found {
    /// The projects folder it is in, as configured, and resolved.
    root: PathBuf,
    real: PathBuf,
    /// Its path in it.
    path: PathBuf,
    len: u64,
    modified: u64,
}

impl Found {
    fn key(&self) -> String {
        self.root.join(&self.path).to_string_lossy().into_owned()
    }

    /// The bytes not read yet, when `log` is how far it was.
    fn left(&self, log: Option<&Log>) -> u64 {
        match log {
            Some(log) if (log.len, log.modified) == (self.len, self.modified) => 0,
            Some(log) if log.offset <= self.len => self.len - log.offset,
            _ => self.len,
        }
    }
}

/// What a pass did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// The bytes read.
    pub read: u64,
    /// The bytes still to read: 0 once every log is counted.
    pub left: u64,
    /// Why some logs were not counted, or the count not kept: each is tried again.
    pub error: Option<String>,
}

/// What [`UsageHistory::report`] says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub days: Vec<UsageDay>,
    pub projects: Vec<UsageProject>,
    /// When what is known begins: what was used before is only what the logs still said.
    pub since_ms: u64,
    /// When the last tokens that may not be counted were used, when it is in the days asked.
    pub missing_ms: Option<u64>,
}

/// The tokens Claude Code used, kept in a file.
pub struct UsageHistory {
    file: JsonStore<Counted>,
    limits: Limits,
    /// What the file holds, from the first use on: read again each time, its large buffers would
    /// stay with the allocator, more of them at every opening (measured on macOS).
    counted: Mutex<Option<Counted>>,
    /// [`Counted::missing`], learnt while `counted` was held.
    lost: AtomicU32,
}

impl UsageHistory {
    pub fn new(file: PathBuf) -> Self {
        Self::with_limits(file, Limits::default())
    }

    pub fn with_limits(file: PathBuf, limits: Limits) -> Self {
        Self {
            file: JsonStore::new(file, limits.file),
            limits,
            counted: Mutex::default(),
            lost: AtomicU32::new(0),
        }
    }

    fn counted(&self) -> MutexGuard<'_, Option<Counted>> {
        self.counted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`UsageHistory::counted`], unless a count going on still holds it at `deadline`.
    fn counted_by(&self, deadline: Instant) -> Option<MutexGuard<'_, Option<Counted>>> {
        let left = deadline.saturating_duration_since(Instant::now());
        for _ in 0..=left.as_millis().div_ceil(LOOK.as_millis()) {
            match self.counted.try_lock() {
                Ok(counted) => return Some(counted),
                Err(TryLockError::Poisoned(counted)) => return Some(counted.into_inner()),
                Err(TryLockError::WouldBlock) => std::thread::sleep(LOOK),
            }
        }
        None
    }

    /// What `kept` holds, read from the file the first time.
    fn known<'a>(&self, kept: &'a mut Option<Counted>) -> &'a mut Counted {
        let counted = kept.get_or_insert_with(|| self.file.read().unwrap_or_default().indexed());
        counted.miss(self.lost.load(Ordering::Relaxed));
        counted
    }

    /// Says that tokens used until `now_ms` may not be counted: a log went before it was read.
    pub fn lose(&self, now_ms: u64) {
        self.lost.fetch_max(slot_of(now_ms), Ordering::Relaxed);
    }

    /// Counts what the logs of `projects` in the projects folders `roots` gained since the last
    /// time, the newest logs first, at most [`Limits::pass`] bytes of them.
    pub fn pass(&self, roots: &[PathBuf], projects: &[Project], now_ms: u64) -> Pass {
        let now = slot_of(now_ms);
        let folders = {
            let mut kept = self.counted();
            let counted = self.known(&mut kept);
            counted.meet(projects, now, &self.limits);
            counted.folders(projects)
        };
        // Off the lock: a session deleted meanwhile does not wait for it.
        let Listing { logs, error, .. } = listed(roots, &folders, &self.limits);
        let mut kept = self.counted();
        let counted = self.known(&mut kept);
        counted.begin(roots, now);
        let keys: HashSet<String> = logs.iter().map(Found::key).collect();
        // A folder that could not be read has not lost its logs, unless they are too many.
        if error.is_none() || counted.logs.len() > self.limits.entries {
            counted.forget_logs(&keys, now);
        }
        let mut pass = Pass {
            error,
            ..Pass::default()
        };
        let mut reading = Reading::new(counted, projects, self.limits, now_ms);
        for log in &logs {
            let budget = self.limits.pass.saturating_sub(pass.read);
            match reading.log(log, budget) {
                Ok(read) => {
                    pass.read += read;
                    pass.left += log.left(reading.counted.logs.get(&log.key()));
                }
                Err(error) => {
                    pass.error.get_or_insert(error);
                }
            }
        }
        let whole = pass.left == 0 && pass.error.is_none();
        let error = self.save(counted, now, whole);
        pass.error = pass.error.or(error);
        pass
    }

    /// Counts everything the log at `path`, in one of `roots`, and its subagents' still hold,
    /// before it is deleted or moves to another account; whether it could by `deadline`.
    pub fn finish(
        &self,
        path: &Path,
        roots: &[PathBuf],
        projects: &[Project],
        now_ms: u64,
        deadline: Instant,
    ) -> bool {
        let Some(root) = roots.iter().find(|root| path.starts_with(root)) else {
            return true;
        };
        let mut listing = Listing::new(root, &self.limits);
        listing.log(path);
        listing.tree(path.with_extension("").join("subagents"));
        self.count(listing, projects, (now_ms, deadline), true)
    }

    /// Counts what the logs of the worktree `path` of one of `projects` hold before it is
    /// removed, until `deadline`. They stay, and are looked for after it too: only one never
    /// known is lost.
    pub fn leave(
        &self,
        path: &str,
        roots: &[PathBuf],
        projects: &[Project],
        now_ms: u64,
        deadline: Instant,
    ) {
        let known = self.counted_by(deadline).map(|mut kept| {
            let counted = self.known(&mut kept);
            counted.meet(projects, slot_of(now_ms), &self.limits);
        });
        if known.is_none() {
            self.lose(now_ms);
        }
        let listing = listed(roots, &[normalized(path)], &self.limits);
        self.count(listing, projects, (now_ms, deadline), false);
    }

    /// Counts the logs of `listing` to their ends; whether it could by `deadline`. `going`: the
    /// logs go too, and whoever asked says what they took: it is not said once more.
    fn count(
        &self,
        listing: Listing,
        projects: &[Project],
        (now_ms, deadline): (u64, Instant),
        going: bool,
    ) -> bool {
        let Some(mut kept) = self.counted_by(deadline) else {
            return false;
        };
        let counted = self.known(&mut kept);
        let mut reading = Reading::new(counted, projects, self.limits, now_ms);
        let whole = (listing.logs.iter()).all(|log| reading.read_out(log, deadline));
        for log in listing.logs.iter().filter(|_| going) {
            if let Some(at) = reading.counted.logs.get_mut(&log.key()) {
                at.unread = false;
            }
        }
        if let Some(error) = self.save(counted, slot_of(now_ms), false) {
            // It stays in memory: the next pass tries again, and says it.
            eprintln!("hive: warning: {error}");
        }
        whole && listing.error.is_none()
    }

    /// Writes `counted`, bounded, when the file does not hold it; why not when it could not.
    /// `whole`: every log is read.
    fn save(&self, counted: &mut Counted, now: u32, whole: bool) -> Option<String> {
        if !counted.unsaved {
            return None;
        }
        counted.bound(now, &self.limits, whole);
        let saved = self.file.write(counted);
        counted.unsaved = saved.is_err();
        let error = saved.err()?;
        Some(format!("Cannot keep the usage counted: {error}"))
    }

    /// The tokens of each of the days `days` (when each begins, then when the last one ends),
    /// and of each of `projects` over them; of the logs in the projects folder `root` only, when
    /// given.
    pub fn report(&self, projects: &[Project], days: &[u64], root: Option<&Path>) -> Report {
        let mut kept = self.counted();
        let counted = self.known(&mut kept);
        let root = root.map(Path::to_string_lossy);
        let of = |other: &str| root.as_ref().is_none_or(|root| *root == other);
        let homes = Homes::new(counted, projects);
        // Where each place's messages go now; none for another account's or in no project.
        let places: Vec<Option<Owner>> = (counted.places.iter())
            .map(|place| {
                let at = || homes.place(projects, &place.cwd);
                let at = place.at.clone().or_else(at)?;
                projects.iter().any(|p| p.id == at.0).then_some(at)
            })
            .collect();
        let since = counted.since.iter().filter(|(root, _)| of(root));
        let mut since = since.map(|(_, slot)| *slot).min().unwrap_or_default();
        let mut by_day = vec![[0; 4]; days.len().saturating_sub(1)];
        // With the project and the worktree of each place.
        let mut by_place: HashMap<(u32, u32), (&Owner, Sums)> = HashMap::new();
        let messages = counted.messages.values();
        let messages = messages.map(|m| (m.0, m.1, m.2, m.3.map(u64::from)));
        let sums = counted.sums.iter();
        let sums = sums.flat_map(|(slot, sums)| sums.iter().map(move |s| (*slot, s.0, s.1, s.2)));
        for (slot, place, model, tokens) in messages.chain(sums) {
            if !(counted.places.get(place as usize)).is_some_and(|place| of(&place.root)) {
                continue;
            }
            since = since.min(slot);
            let at = u64::from(slot) * SLOT_MS;
            let day = days.partition_point(|&from| from <= at).checked_sub(1);
            let Some(day) = day.and_then(|day| by_day.get_mut(day)) else {
                continue;
            };
            let Some(Some(at)) = places.get(place as usize) else {
                continue;
            };
            add(day, &tokens);
            let used = by_place.entry((place, model)).or_insert((at, [0; 4]));
            add(&mut used.1, &tokens);
        }
        let shown = by_day.iter().zip(days).map(|(sums, &from_ms)| UsageDay {
            from_ms,
            tokens: tokens(sums),
        });
        let mut tree: BTreeMap<&str, BTreeMap<&str, BTreeMap<u32, Sums>>> = BTreeMap::new();
        for ((_, model), ((project, worktree), sums)) in &by_place {
            let worktree = (tree.entry(project).or_default().entry(worktree)).or_default();
            add(worktree.entry(*model).or_default(), sums);
        }
        let missing = u64::from(counted.missing) * SLOT_MS;
        Report {
            days: shown.collect(),
            projects: rows(projects, &tree, &counted.models),
            since_ms: u64::from(since) * SLOT_MS,
            missing_ms: Some(missing).filter(|ms| *ms > 0 && days.first() <= Some(ms)),
        }
    }
}

/// The projects' rows of a report, from each project's, worktree's and model's sums.
fn rows(
    projects: &[Project],
    tree: &BTreeMap<&str, BTreeMap<&str, BTreeMap<u32, Sums>>>,
    names: &[String],
) -> Vec<UsageProject> {
    let mut rows: Vec<UsageProject> = (projects.iter())
        .filter_map(|project| {
            let mut models: BTreeMap<u32, Sums> = BTreeMap::new();
            let mut worktrees = Vec::new();
            for (path, used) in tree.get(project.id.as_str())? {
                for (model, sums) in used {
                    add(models.entry(*model).or_default(), sums);
                }
                let live = project.worktrees.iter().find(|w| w.id == *path);
                let folder = || Path::new(path).file_name().unwrap_or_default();
                worktrees.push(UsageWorktree {
                    path: (*path).to_owned(),
                    name: live.map_or_else(
                        || clip(&folder().to_string_lossy(), NAME),
                        |w| w.name.clone(),
                    ),
                    removed: live.is_none(),
                    tokens: total(used),
                    models: by_model(used, names),
                });
            }
            worktrees.sort_by_key(|w| std::cmp::Reverse(weight(&w.tokens)));
            Some(UsageProject {
                id: project.id.clone(),
                name: project.name.clone(),
                tokens: total(&models),
                models: by_model(&models, names),
                worktrees,
                others: None,
            })
        })
        .collect();
    rows.sort_by_key(|p| std::cmp::Reverse(weight(&p.tokens)));
    let mut room = USAGE_WORKTREES;
    for row in &mut rows {
        let rest = row
            .worktrees
            .split_off(row.worktrees.len().min(WORKTREES).min(room));
        room -= row.worktrees.len();
        if !rest.is_empty() {
            let mut sums = [0; 4];
            rest.iter().for_each(|w| add(&mut sums, &parts(&w.tokens)));
            row.others = Some(UsageOthers {
                count: rest.len() as u32,
                tokens: tokens(&sums),
            });
        }
    }
    rows
}

/// Adds `more` to `sums` (saturating: the file may have been written by hand).
fn add(sums: &mut Sums, more: &Sums) {
    for (sum, more) in sums.iter_mut().zip(more) {
        *sum = sum.saturating_add(*more);
    }
}

fn tokens(&[input, output, cache_read, cache_written]: &Sums) -> UsageTokens {
    UsageTokens {
        input,
        output,
        cache_read,
        cache_written,
    }
}

fn parts(tokens: &UsageTokens) -> Sums {
    [
        tokens.input,
        tokens.output,
        tokens.cache_read,
        tokens.cache_written,
    ]
}

/// What rows are ordered by: every token.
fn weight(tokens: &UsageTokens) -> u64 {
    let all = parts(tokens).into_iter();
    all.fold(0, u64::saturating_add)
}

fn total(models: &BTreeMap<u32, Sums>) -> UsageTokens {
    let mut sums = [0; 4];
    models.values().for_each(|model| add(&mut sums, model));
    tokens(&sums)
}

/// Each model's tokens, the most first; the unknown one's, and those past [`MODELS_SHOWN`], in
/// one of no name, last.
fn by_model(models: &BTreeMap<u32, Sums>, names: &[String]) -> Vec<UsageModel> {
    let name = |model: u32| names.get((model as usize).checked_sub(1)?).cloned();
    let (mut known, unknown): (Vec<_>, Vec<_>) = (models.iter())
        .map(|(model, sums)| UsageModel {
            model: name(*model),
            tokens: tokens(sums),
        })
        .partition(|m| m.model.is_some());
    known.sort_by_key(|m| std::cmp::Reverse(weight(&m.tokens)));
    let rest = known.split_off(known.len().min(MODELS_SHOWN));
    let mut sums = [0; 4];
    let rest = rest.iter().chain(&unknown);
    rest.for_each(|m| add(&mut sums, &parts(&m.tokens)));
    if sums != [0; 4] {
        known.push(UsageModel {
            model: None,
            tokens: tokens(&sums),
        });
    }
    known
}

/// The folders a message's may be in, each found at once.
struct Homes {
    /// Every worktree there is or was, and its project.
    worktrees: HashMap<String, String>,
    /// The folder of each project's Claude worktrees, and the project.
    claude: HashMap<PathBuf, String>,
}

impl Homes {
    fn new(counted: &Counted, projects: &[Project]) -> Self {
        let places = counted.places.iter().filter_map(|p| p.at.clone());
        let known = counted.worktrees.iter();
        let known = known.map(|(id, (project, _))| (project.clone(), id.clone()));
        let live = projects
            .iter()
            .flat_map(|p| (p.worktrees.iter()).map(|w| (p.id.clone(), w.id.clone())));
        let all = places.chain(known).chain(live);
        Self {
            worktrees: all.map(|(project, id)| (id, project)).collect(),
            claude: (projects.iter().filter(|p| !p.group))
                .map(|p| (worktrees_dir(Path::new(&p.path)), p.id.clone()))
                .collect(),
        }
    }

    /// The project and worktree (their ids) `cwd` lies in: the followed one holding it, else,
    /// once it is gone, the deepest its path was in: a worktree there is or was, or a removed
    /// one of Claude's (`<project>/.claude/worktrees/<name>`).
    fn place(&self, projects: &[Project], cwd: &str) -> Option<Owner> {
        if let Some(place) = projects::place(projects, cwd) {
            return Some(place);
        }
        let cwd = Path::new(cwd);
        if cwd.components().any(|part| part == Component::ParentDir) {
            return None;
        }
        cwd.ancestors().find_map(|folder| {
            let id = folder.to_str()?;
            let project = (self.worktrees.get(id)).or_else(|| self.claude.get(folder.parent()?))?;
            Some((project.clone(), id.to_owned()))
        })
    }
}

impl Counted {
    /// The same, its places found by what they are.
    fn indexed(mut self) -> Self {
        let places = self.places.iter().cloned();
        self.index = places.zip(0..).collect();
        self
    }

    /// Some tokens used at `slot` may not be counted.
    fn miss(&mut self, slot: u32) {
        if slot > self.missing {
            self.missing = slot;
            self.unsaved = true;
        }
    }

    /// Keeps the worktrees `projects` have at `now`, and that the others are gone.
    fn meet(&mut self, projects: &[Project], now: u32, limits: &Limits) {
        let live = projects
            .iter()
            .flat_map(|p| p.worktrees.iter().map(move |w| (p, w)));
        let live: BTreeMap<&str, &str> = live.map(|(p, w)| (&*w.id, &*p.id)).collect();
        let before = self.worktrees.clone();
        for (id, (_, gone)) in &mut self.worktrees {
            if *gone == 0 && !live.contains_key(&**id) {
                *gone = now;
            }
        }
        for (id, project) in live {
            self.worktrees
                .insert(id.to_owned(), (project.to_owned(), 0));
        }
        let oldest = oldest(now);
        self.worktrees
            .retain(|_, (_, gone)| *gone == 0 || *gone >= oldest);
        // Past the most, the first gone go: a log of theirs not read yet is not looked for.
        let over = self.worktrees.len().saturating_sub(limits.places);
        let gone = self.worktrees.iter().filter(|(_, (_, gone))| *gone > 0);
        let mut gone: Vec<(u32, String)> = gone.map(|(id, w)| (w.1, id.clone())).collect();
        gone.sort_unstable();
        for (_, id) in gone.into_iter().take(over) {
            self.worktrees.remove(&id);
            self.miss(now);
        }
        self.unsaved |= self.worktrees != before;
    }

    /// What Claude names the folders of the logs of `projects` after, none inside another, in
    /// order: their folders and their worktrees', those gone too.
    fn folders(&self, projects: &[Project]) -> Vec<String> {
        let ids: HashSet<&str> = projects.iter().map(|p| &*p.id).collect();
        let known = self.worktrees.iter().filter(|(_, w)| ids.contains(&*w.0));
        let live = projects
            .iter()
            .flat_map(|p| (p.worktrees.iter()).map(|w| &w.path).chain([&p.path]));
        let mut folders: Vec<String> = known
            .map(|w| w.0)
            .chain(live)
            .map(|f| normalized(f))
            .collect();
        folders.sort_unstable();
        folders.dedup_by(|folder, before| folder.starts_with(&**before));
        folders
    }

    /// The logs in `roots` are known from now on.
    fn begin(&mut self, roots: &[PathBuf], now: u32) {
        for root in roots {
            let root = root.to_string_lossy().into_owned();
            if let btree_map::Entry::Vacant(root) = self.since.entry(root) {
                root.insert(now);
                self.unsaved = true;
            }
        }
    }

    /// Forgets the logs not in `keys`; one that went from the disk before it was read to its
    /// end took tokens with it.
    fn forget_logs(&mut self, keys: &HashSet<String>, now: u32) {
        let before = self.logs.len();
        let mut lost = false;
        self.logs.retain(|key, log| {
            let kept = keys.contains(key);
            lost |= !kept && log.unread && !Path::new(key).exists();
            kept
        });
        self.unsaved |= self.logs.len() < before;
        if lost {
            self.miss(now);
        }
    }

    /// Keeps everything within `limits` at the quarter of an hour `now`; `whole`: every log is
    /// read, so the oldest messages are the oldest there are.
    fn bound(&mut self, now: u32, limits: &Limits, whole: bool) {
        let oldest = oldest(now);
        self.closed = self.closed.max(oldest);
        let kept = oldest.saturating_sub(MARGIN);
        self.messages.retain(|_, m| m.0 >= kept);
        self.sums = self.sums.split_off(&kept);
        let most = if whole {
            limits.messages
        } else {
            limits.unread
        };
        if self.messages.len() > most {
            // Down to three quarters, so it is not done at every pass.
            let mut slots: Vec<u32> = self.messages.values().map(|m| m.0).collect();
            slots.sort_unstable_by(|a, b| b.cmp(a));
            let from = slots[most * 3 / 4].saturating_add(1);
            self.closed = self.closed.max(from);
            self.close(from.saturating_sub(MARGIN));
            if self.messages.len() > most {
                self.close(from);
            }
        }
        let sums: usize = self.sums.values().map(Vec::len).sum();
        let mut over = sums.saturating_sub(limits.sums);
        while over > 0
            && let Some((slot, sums)) = self.sums.pop_first()
        {
            over = over.saturating_sub(sums.len());
            self.miss(slot);
        }
        self.forget_places();
    }

    /// The messages before `slot` become sums.
    fn close(&mut self, slot: u32) {
        let mut closing: HashMap<u32, HashMap<(u32, u32), Sums>> = HashMap::new();
        self.messages.retain(|_, m| {
            if m.0 >= slot {
                return true;
            }
            let sums = closing.entry(m.0).or_default();
            let sum = sums.entry((m.1, m.2)).or_default();
            add(sum, &m.3.map(u64::from));
            false
        });
        // A quarter of an hour closes whole: it has no sums yet.
        for (slot, closing) in closing {
            let sums = closing.into_iter();
            let sums = sums.map(|((place, model), sum)| (place, model, sum));
            self.sums.entry(slot).or_default().extend(sums);
        }
    }

    /// Drops the places nothing was written in.
    fn forget_places(&mut self) {
        let closed = self.sums.values().flatten().map(|s| s.0);
        let used: HashSet<u32> = self.messages.values().map(|m| m.1).chain(closed).collect();
        let mut to = HashMap::new();
        for (place, at) in std::mem::take(&mut self.places).into_iter().zip(0..) {
            if used.contains(&at) {
                to.insert(at, self.places.len() as u32);
                self.places.push(place);
            }
        }
        // One of no place (a file written by hand) goes to one there is not either.
        let to = |at: u32| to.get(&at).copied().unwrap_or(u32::MAX);
        self.messages.values_mut().for_each(|m| m.1 = to(m.1));
        let sums = self.sums.values_mut().flatten();
        sums.for_each(|s| s.0 = to(s.0));
        self.index = self.places.iter().cloned().zip(0..).collect();
    }

    /// The index of `place`, added when it is new; none past `most` of its kind (in a worktree,
    /// or in none).
    fn place(&mut self, place: Place, most: usize) -> Option<u32> {
        if let Some(&at) = self.index.get(&place) {
            return Some(at);
        }
        let like = |p: &&Place| p.at.is_some() == place.at.is_some();
        if self.places.iter().filter(like).count() >= most {
            return None;
        }
        Some(self.new_place(place))
    }

    /// The index `place` gets.
    fn new_place(&mut self, place: Place) -> u32 {
        let at = self.places.len() as u32;
        self.places.push(place.clone());
        self.index.insert(place, at);
        at
    }

    /// What a message of `model` has as its model.
    fn model(&mut self, model: Option<String>) -> u32 {
        let Some(model) = model else { return 0 };
        let known = self.models.iter().position(|m| *m == model);
        let at = known.or_else(|| {
            let room = self.models.len() < MODELS;
            room.then(|| {
                self.models.push(model);
                self.models.len() - 1
            })
        });
        at.map_or(0, |at| at as u32 + 1)
    }
}

/// A field of a log: a string or a whole number, whatever else it is read past and never kept.
#[derive(Debug, Default, PartialEq)]
enum Plain {
    /// There is none.
    #[default]
    Missing,
    Text(String),
    Number(u64),
    Other,
}

impl Plain {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

struct PlainVisitor;

impl<'de> Visitor<'de> for PlainVisitor {
    type Value = Plain;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_str<E>(self, text: &str) -> Result<Plain, E> {
        Ok(Plain::Text(text.to_owned()))
    }

    fn visit_u64<E>(self, number: u64) -> Result<Plain, E> {
        Ok(Plain::Number(number))
    }

    fn visit_i64<E>(self, _: i64) -> Result<Plain, E> {
        Ok(Plain::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Plain, E> {
        Ok(Plain::Other)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Plain, E> {
        Ok(Plain::Other)
    }

    fn visit_unit<E>(self) -> Result<Plain, E> {
        Ok(Plain::Other)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Plain, A::Error> {
        IgnoredAny.visit_seq(seq).map(|_| Plain::Other)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Plain, A::Error> {
        IgnoredAny.visit_map(map).map(|_| Plain::Other)
    }
}

impl<'de> Deserialize<'de> for Plain {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        json.deserialize_any(PlainVisitor)
    }
}

/// A log's record, its usage only.
#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type", default)]
    kind: Plain,
    #[serde(default)]
    timestamp: Plain,
    #[serde(default)]
    cwd: Plain,
    #[serde(rename = "requestId", default)]
    request: Plain,
    message: Option<Said>,
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    id: Plain,
    #[serde(default)]
    model: Plain,
    usage: Option<Used>,
}

#[derive(Deserialize)]
struct Used {
    #[serde(default)]
    input_tokens: Plain,
    #[serde(default)]
    output_tokens: Plain,
    #[serde(default)]
    cache_read_input_tokens: Plain,
    #[serde(default)]
    cache_creation_input_tokens: Plain,
}

impl Used {
    /// Its counts, the ones missing, not whole numbers or over [`TOKEN_LIMIT`] as 0.
    fn counts(&self) -> Counts {
        let fields = [
            &self.input_tokens,
            &self.output_tokens,
            &self.cache_read_input_tokens,
            &self.cache_creation_input_tokens,
        ];
        fields.map(|field| match field {
            Plain::Number(n) if *n <= TOKEN_LIMIT => *n as u32,
            _ => 0,
        })
    }
}

/// Logs being read into the count.
struct Reading<'a> {
    counted: &'a mut Counted,
    projects: &'a [Project],
    homes: Homes,
    limits: Limits,
    now: u32,
    /// The place of each folder met, by the projects folder of its log; none for one there was
    /// no room for.
    folders: HashMap<(String, String), Option<u32>>,
}

impl<'a> Reading<'a> {
    fn new(counted: &'a mut Counted, projects: &'a [Project], limits: Limits, now_ms: u64) -> Self {
        Self {
            homes: Homes::new(counted, projects),
            counted,
            projects,
            limits,
            now: slot_of(now_ms),
            folders: HashMap::new(),
        }
    }

    /// Reads what `log` gained, until `budget` bytes were read; how many were. One that cannot
    /// be read, and why, keeps how far it was: it is read from there the next time.
    fn log(&mut self, log: &Found, budget: u64) -> Result<u64, String> {
        let key = log.key();
        let before = self.counted.logs.get(&key).copied();
        if log.left(before.as_ref()) == 0 {
            return Ok(0);
        }
        let mut at = before.unwrap_or_default();
        let mut read = 0;
        let done = if budget == 0 {
            Ok(false)
        } else {
            open_plain(&log.real, &log.path)
                .and_then(|mut file| self.read(&mut file, log, &mut at, budget, &mut read))
        };
        match &done {
            Ok(whole) => {
                at.unread = !whole;
                if *whole {
                    (at.len, at.modified) = (log.len, log.modified);
                }
            }
            Err(_) => {
                at = Log {
                    unread: true,
                    ..before.unwrap_or_default()
                }
            }
        }
        self.counted.unsaved |= before != Some(at);
        self.counted.logs.insert(key, at);
        let cannot = |err| uncounted(format!("cannot read {}: {err}", log.key()));
        done.map(|_| read).map_err(cannot)
    }

    /// Reads all that `log` still holds; whether it could by `deadline`.
    fn read_out(&mut self, log: &Found, deadline: Instant) -> bool {
        // Each turn reads a slice, or its end.
        (0..=log.len.div_ceil(SLICE)).any(|_| {
            let left = deadline.saturating_duration_since(Instant::now());
            let read = !left.is_zero() && self.log(log, SLICE).is_ok();
            read && log.left(self.counted.logs.get(&log.key())) == 0
        })
    }

    /// Takes in the lines of `file` past `at`, whole ones only; whether it came to its end.
    /// `read` grows by the bytes read.
    fn read(
        &mut self,
        file: &mut File,
        log: &Found,
        at: &mut Log,
        budget: u64,
        read: &mut u64,
    ) -> io::Result<bool> {
        // Cut or written again since: from its start.
        if tail(file, at.offset)? != at.tail {
            *at = Log::default();
        }
        file.seek(SeekFrom::Start(at.offset))?;
        // What it grows meanwhile is read next time.
        let more = log.len.saturating_sub(at.offset);
        let mut lines = BufReader::with_capacity(1 << 18, (&*file).take(more));
        let mut line = Vec::new();
        let mut whole = true;
        // Each turn reads at least a byte.
        for _ in 0..more {
            line.clear();
            let size = (&mut lines)
                .take(self.limits.line)
                .read_until(b'\n', &mut line)? as u64;
            let ended = line.ends_with(b"\n");
            // Its end, or a line still being written.
            if size == 0 || (!ended && !at.skipping && size < self.limits.line) {
                break;
            }
            if ended && !at.skipping {
                self.record(&line, &log.root);
            } else if line.windows(ASSISTANT.len()).any(|part| part == ASSISTANT) {
                self.counted.miss(self.now);
            }
            at.skipping = !ended;
            at.offset += size;
            *read += size;
            if *read >= budget {
                whole = at.offset == log.len;
                break;
            }
        }
        at.tail = tail(file, at.offset)?;
        Ok(whole)
    }

    /// Takes in the record `line` of a log in the projects folder `root`: an assistant's message
    /// with a usage and a time. A subagent's counts as any other.
    fn record(&mut self, line: &[u8], root: &Path) -> Option<()> {
        let record: Record = serde_json::from_slice(line).ok()?;
        if record.kind.text() != Some("assistant") {
            return None;
        }
        let message = record.message?;
        let counts = message.usage?.counts();
        let time = record.timestamp.text()?;
        let slot = slot(time)?;
        // One of tomorrow is no time to keep (the clocks of a machine agree to minutes).
        if counts == [0; 4] || slot > self.now + 1 {
            return None;
        }
        let model = message.model.text().and_then(running::model);
        let id = message.id.text().filter(|id| !id.is_empty());
        let request = record.request.text().unwrap_or_default();
        let key = match id {
            Some(id) => hash(&[id, request]),
            // Of no name: the same record is the same message.
            None => hash(&[time, request, &format!("{model:?}{counts:?}")]),
        };
        if let Entry::Occupied(mut known) = self.counted.messages.entry(key) {
            let message = known.get_mut();
            // Its first record's time, unless that is closed: it would be forgotten sooner.
            if slot >= self.counted.closed {
                message.0 = message.0.min(slot);
            }
            for (most, count) in message.3.iter_mut().zip(counts) {
                *most = count.max(*most);
            }
            return None;
        }
        if slot < self.counted.closed {
            // Counted then, or never: that is not known any more.
            self.counted.miss(slot);
            return None;
        }
        let place = self.folder(root, record.cwd.text().unwrap_or_default(), slot);
        let model = self.counted.model(model);
        let message = Message(slot, place, model, counts);
        self.counted.messages.insert(key, message);
        None
    }

    /// The place of the folder `cwd` (untrusted) of a log in `root`, for a message of `slot`:
    /// past the most there is room for, in no folder.
    fn folder(&mut self, root: &Path, cwd: &str, slot: u32) -> u32 {
        let nowhere = Place {
            root: root.to_string_lossy().into_owned(),
            at: None,
            cwd: String::new(),
        };
        if cwd.len() > CWD_LIMIT || cwd.contains(char::is_control) {
            return self.nowhere(nowhere);
        }
        let folder = (nowhere.root.clone(), cwd.to_owned());
        let mut place = self.folders.get(&folder).copied();
        if place.is_none() && self.folders.len() < self.limits.folders {
            let at = self.homes.place(self.projects, cwd);
            let new = Place {
                cwd: if at.is_some() { "" } else { cwd }.to_owned(),
                at,
                ..nowhere.clone()
            };
            let new = self.counted.place(new, self.limits.places);
            self.folders.insert(folder, new);
            place = Some(new);
        }
        if let Some(place) = place.flatten() {
            return place;
        }
        self.counted.miss(slot);
        self.nowhere(nowhere)
    }

    /// There is always room for `place`, in no folder: one for each account.
    fn nowhere(&mut self, place: Place) -> u32 {
        self.counted.place(place, usize::MAX).unwrap_or(u32::MAX)
    }
}

/// The hash of the [`TAIL`] bytes of `file` before `offset`.
fn tail(file: &mut File, offset: u64) -> io::Result<u64> {
    let from = offset.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(offset - from).read_to_end(&mut bytes)?;
    Ok(if bytes.is_empty() {
        0
    } else {
        fnv(FNV_OFFSET, &bytes)
    })
}

/// The hash of `parts`, each apart from the next.
fn hash(parts: &[&str]) -> u64 {
    let hash = |seed, part: &&str| fnv(fnv(seed, part.as_bytes()), &[0]);
    parts.iter().fold(FNV_OFFSET, hash)
}

/// The quarter of an hour of `ms` since the epoch.
fn slot_of(ms: u64) -> u32 {
    u32::try_from(ms / SLOT_MS).unwrap_or(u32::MAX / 2)
}

/// The quarter of an hour of a log's `timestamp`, as JavaScript writes it in UTC:
/// `2026-12-27T10:03:04.123Z`.
fn slot(time: &str) -> Option<u32> {
    let bytes = time.as_bytes();
    let number = |from: usize, to: usize| -> Option<u32> {
        let digits = bytes.get(from..to)?;
        digits.iter().try_fold(0, |n, b| {
            b.is_ascii_digit().then(|| n * 10 + u32::from(b - b'0'))
        })
    };
    let marks = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':')];
    let shaped = marks.iter().all(|&(at, mark)| bytes.get(at) == Some(&mark));
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute) = (number(11, 13)?, number(14, 16)?);
    let valid = (1970..).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60;
    if !shaped || !time.ends_with('Z') || !valid {
        return None;
    }
    // The days since 0000-03-01, a year beginning in March so the leap day is its last.
    let (year, month) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    // 1970-01-01 is day 719,468 of them.
    Some((days - 719_468) * SLOTS_A_DAY + hour * 4 + minute / 15)
}

/// The first quarter of an hour kept at `now`.
fn oldest(now: u32) -> u32 {
    now.saturating_sub(KEEP_DAYS * SLOTS_A_DAY)
}

/// Why some logs are not counted.
fn uncounted(why: String) -> String {
    format!("Some session logs are not counted: {why}")
}

/// The logs found in a projects folder.
struct Listing {
    /// The projects folder, and what it resolves to.
    root: PathBuf,
    real: PathBuf,
    logs: Vec<Found>,
    /// How many more entries are looked at.
    room: usize,
    entries: usize,
    /// Why the first of what could not be looked at was not.
    error: Option<String>,
}

impl Listing {
    fn new(root: &Path, limits: &Limits) -> Self {
        let mut listing = Self {
            root: PathBuf::new(),
            real: PathBuf::new(),
            logs: Vec::new(),
            room: limits.entries,
            entries: limits.entries,
            error: None,
        };
        listing.enter(root);
        listing
    }

    /// Goes on in the projects folder `root`.
    fn enter(&mut self, root: &Path) {
        root.clone_into(&mut self.root);
        self.real = canonical(root).unwrap_or_default();
    }

    fn miss(&mut self, why: String) {
        self.error.get_or_insert_with(|| uncounted(why));
    }

    /// What `read` of `path` is; none when it is not there.
    fn there<T>(&mut self, path: &Path, read: io::Result<T>) -> Option<T> {
        match read {
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => {
                self.miss(format!("cannot read {}: {err}", path.display()));
                None
            }
            Ok(read) => Some(read),
        }
    }

    /// The entries of the folder `dir`, as many as there is room for: their paths, and whether
    /// each is a real folder.
    fn entries(&mut self, dir: &Path) -> Vec<(PathBuf, bool)> {
        // An entry itself holds a kilobyte.
        let kind = |entry: io::Result<DirEntry>| {
            entry.map(|e| (e.path(), e.file_type().is_ok_and(|t| t.is_dir())))
        };
        // One more tells that they are too many.
        let read = std::fs::read_dir(dir)
            .and_then(|all| all.take(self.room + 1).map(kind).collect::<io::Result<_>>());
        let read: io::Result<Vec<_>> = read;
        let mut found = self.there(dir, read).unwrap_or_default();
        if found.len() > self.room {
            found.truncate(self.room);
            self.miss(format!("there are over {} files to look at", self.entries));
        }
        self.room -= found.len();
        found
    }

    /// Adds the log at `path`, when it is one and a real file.
    fn log(&mut self, path: &Path) {
        if path.extension().is_none_or(|e| e != "jsonl") {
            return;
        }
        let meta = self.there(path, path.symlink_metadata());
        let Some(meta) = meta.filter(std::fs::Metadata::is_file) else {
            return;
        };
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        self.logs.push(Found {
            root: self.root.clone(),
            real: self.real.clone(),
            path: path.strip_prefix(&self.root).unwrap_or(path).to_owned(),
            len: meta.len(),
            modified: since_epoch(modified),
        });
    }

    /// Adds the logs in the folder `dir`, and in the ones in it, [`DEPTH`] deep.
    fn tree(&mut self, dir: PathBuf) {
        let mut dirs = vec![(dir, DEPTH)];
        while let Some((dir, depth)) = dirs.pop() {
            // A link is not followed.
            let meta = self.there(&dir, dir.symlink_metadata());
            if !meta.is_some_and(|meta| meta.is_dir()) {
                continue;
            }
            for (path, is_dir) in self.entries(&dir) {
                match is_dir {
                    true if depth > 0 => dirs.push((path, depth - 1)),
                    true => {}
                    false => self.log(&path),
                }
            }
        }
    }

    /// Adds the logs of the project folder `dir`: each session's, and in the folder of the same
    /// name its subagents'.
    fn sessions(&mut self, dir: &Path) {
        for (path, is_dir) in self.entries(dir) {
            match is_dir {
                true => self.tree(path.join("subagents")),
                false => self.log(&path),
            }
        }
    }
}

/// The time of a file, in milliseconds since the epoch.
fn since_epoch(time: SystemTime) -> u64 {
    let since = time.duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as u64)
}

/// The logs of the project folders named after `folders` (as [`Counted::folders`] gives them) in
/// the projects folders `roots`, the last written first. When there are too many files, those of
/// the project folders changed last are looked at.
fn listed(roots: &[PathBuf], folders: &[String], limits: &Limits) -> Listing {
    let mut listing = Listing::new(Path::new(""), limits);
    let mut dirs = Vec::new();
    for root in roots {
        listing.enter(root);
        for (dir, is_dir) in listing.entries(root) {
            // Claude names it after the folder it ran in, one inside a worktree's too.
            let name = normalized(&dir.file_name().unwrap_or_default().to_string_lossy());
            // The only one it can begin with: none begins with another.
            let before = folders.partition_point(|folder| *folder <= name);
            let folder = folders[..before].last();
            if is_dir && folder.is_some_and(|folder| name.starts_with(folder)) {
                let modified = dir.metadata().and_then(|meta| meta.modified());
                let modified = since_epoch(modified.unwrap_or(UNIX_EPOCH));
                dirs.push((modified, root, listing.real.clone(), dir));
            }
        }
    }
    dirs.sort_by_key(|dir| std::cmp::Reverse(dir.0));
    for (_, root, real, dir) in dirs {
        root.clone_into(&mut listing.root);
        listing.real = real;
        listing.sessions(&dir);
    }
    listing
        .logs
        .sort_by_key(|log| std::cmp::Reverse(log.modified));
    listing
}

#[cfg(test)]
mod tests;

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
//! [`Limits::messages`], the oldest messages become plain sums and their time is closed: nothing
//! is added there any more, so nothing is counted twice there either. Everything goes after
//! [`KEEP_DAYS`].
//!
//! Logs are untrusted and only ever read: real files of real folders ([`crate::file::open_plain`]),
//! lines of at most [`Limits::line`] bytes, counts of at most [`TOKEN_LIMIT`].

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

use hive_protocol::{
    Project, UsageDay, UsageModel, UsageOthers, UsageProject, UsageTokens, UsageWorktree,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
/// Most worktrees listed of one project, and in all.
const WORKTREES: usize = 100;
const ROWS: usize = 1000;
/// Most models listed of a project or a worktree.
const MODELS_SHOWN: usize = 8;
/// Longest name of a removed worktree shown, in characters.
const NAME: usize = 100;

/// What bounds the count and its file.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Most bytes of logs read by one [`UsageHistory::pass`] (and the rest of its last line).
    pub pass: u64,
    /// Longest line read, its end included; a longer one is skipped.
    pub line: u64,
    /// Most messages kept one by one.
    pub messages: usize,
    /// Most sums kept, each of a quarter of an hour, a place and a model.
    pub sums: usize,
    /// Most places kept, each a worktree or a folder in none.
    pub places: usize,
    /// Most logs followed, the newest.
    pub logs: usize,
    /// Most entries of a projects folder looked at, and of a project's folder in it.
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
            sums: 200_000,
            places: 5000,
            logs: 50_000,
            entries: 100_000,
            file: 134_217_728, // 128 MiB
        }
    }
}

/// Input, output, cache read and cache written.
type Counts = [u32; 4];
type Sums = [u64; 4];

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
    places: Vec<Place>,
    models: Vec<String>,
    logs: HashMap<String, Log>,
    messages: HashMap<u64, Message>,
    /// By quarter of an hour, the closed messages' place, model and sums.
    sums: BTreeMap<u32, Vec<(u32, u32, Sums)>>,
}

/// Where messages were written.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct Place {
    /// The projects folder of its log: its account.
    root: String,
    /// The project and the worktree (their ids) that held the folder when it was read.
    at: Option<(String, String)>,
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
    /// Why a projects folder could not be read, or the count not kept.
    pub error: Option<String>,
}

/// The tokens Claude Code used, kept in a file.
pub struct UsageHistory {
    file: JsonStore<Counted>,
    limits: Limits,
    /// What the file holds, from the first use on: read again each time, its large buffers would
    /// stay with the allocator, more of them at every opening (measured on macOS).
    counted: Mutex<Option<Counted>>,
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
        }
    }

    fn counted(&self) -> MutexGuard<'_, Option<Counted>> {
        self.counted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts what the logs of `projects` in the projects folders `roots` gained since the last
    /// time, the newest logs first, at most [`Limits::pass`] bytes of them.
    pub fn pass(&self, roots: &[PathBuf], projects: &[Project], now_ms: u64) -> Pass {
        let (logs, error) = listed(roots, projects, &self.limits);
        let mut kept = self.counted();
        let counted = kept.get_or_insert_with(|| self.file.read().unwrap_or_default());
        let keys: HashSet<String> = logs.iter().map(Found::key).collect();
        let before = counted.logs.len();
        counted.logs.retain(|key, _| keys.contains(key));
        let gone = counted.logs.len() < before;
        let mut reading = Reading::new(counted, projects, self.limits, now_ms);
        let mut pass = Pass {
            error,
            ..Pass::default()
        };
        for log in &logs {
            let budget = self.limits.pass.saturating_sub(pass.read);
            pass.read += reading.log(log, budget);
            pass.left += log.left(reading.counted.logs.get(&log.key()));
        }
        if reading.changed || gone {
            pass.error = pass.error.or(self.save(counted, now_ms));
        }
        pass
    }

    /// Counts everything the log at `path`, in one of `roots`, and its subagents' still hold,
    /// before it is deleted or moves to another account.
    pub fn finish(&self, path: &Path, roots: &[PathBuf], projects: &[Project], now_ms: u64) {
        let Some(root) = roots.iter().find(|root| path.starts_with(root)) else {
            return;
        };
        let mut logs = Vec::new();
        let folder = path.parent().unwrap_or(root);
        in_folder(
            root,
            folder,
            path.file_stem(),
            self.limits.entries,
            &mut logs,
        );
        let mut kept = self.counted();
        let counted = kept.get_or_insert_with(|| self.file.read().unwrap_or_default());
        let mut reading = Reading::new(counted, projects, self.limits, now_ms);
        for log in &logs {
            reading.log(log, u64::MAX);
        }
        if reading.changed
            && let Some(error) = self.save(counted, now_ms)
        {
            eprintln!("hive: warning: {error}");
        }
    }

    /// Writes `counted`, bounded; why not when it could not.
    fn save(&self, counted: &mut Counted, now_ms: u64) -> Option<String> {
        counted.bound(slot_of(now_ms), &self.limits);
        let saved = self.file.write(counted);
        let error = saved.err()?;
        Some(format!("Cannot keep the usage counted: {error}"))
    }

    /// The tokens of each of the days `days` (when each begins, then when the last one ends),
    /// and of each of `projects` over them; of the logs in the projects folder `root` only, when
    /// given.
    pub fn report(
        &self,
        projects: &[Project],
        days: &[u64],
        root: Option<&Path>,
    ) -> (Vec<UsageDay>, Vec<UsageProject>) {
        let mut kept = self.counted();
        let counted = kept.get_or_insert_with(|| self.file.read().unwrap_or_default());
        let root = root.map(Path::to_string_lossy);
        let worktrees = counted.worktrees();
        // Where each place's messages go now; none for another account's or in no project.
        let places: Vec<Option<(String, String)>> = (counted.places.iter())
            .map(|place| {
                if root.as_ref().is_some_and(|root| *root != place.root) {
                    return None;
                }
                let at = || placed(projects, &worktrees, &place.cwd);
                let at = place.at.clone().or_else(at)?;
                projects.iter().any(|p| p.id == at.0).then_some(at)
            })
            .collect();
        let mut by_day = vec![[0; 4]; days.len().saturating_sub(1)];
        let mut by_place: HashMap<(u32, u32), Sums> = HashMap::new();
        let messages = counted.messages.values();
        let messages = messages.map(|m| (m.0, m.1, m.2, m.3.map(u64::from)));
        let sums = counted.sums.iter();
        let sums = sums.flat_map(|(slot, sums)| sums.iter().map(move |s| (*slot, s.0, s.1, s.2)));
        for (slot, place, model, tokens) in messages.chain(sums) {
            let at = u64::from(slot) * SLOT_MS;
            let day = days.partition_point(|&from| from <= at).checked_sub(1);
            let Some(day) = day.and_then(|day| by_day.get_mut(day)) else {
                continue;
            };
            if places.get(place as usize).is_none_or(Option::is_none) {
                continue;
            }
            add(day, &tokens);
            add(by_place.entry((place, model)).or_default(), &tokens);
        }
        let shown = by_day.iter().zip(days).map(|(sums, &from_ms)| UsageDay {
            from_ms,
            tokens: tokens(sums),
        });
        let mut tree: BTreeMap<&str, BTreeMap<&str, BTreeMap<u32, Sums>>> = BTreeMap::new();
        for ((place, model), sums) in &by_place {
            if let Some(Some((project, worktree))) = places.get(*place as usize) {
                let worktree = (tree.entry(project).or_default().entry(worktree)).or_default();
                add(worktree.entry(*model).or_default(), sums);
            }
        }
        (shown.collect(), rows(projects, &tree, &counted.models))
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
    let mut room = ROWS;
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

/// The project and worktree (their ids) `cwd` lies in: the followed one holding it, else, once
/// it is gone, the deepest of the worktrees its path was in: a live one, one of `known` (each
/// with its project), or a removed one of Claude's (`<project>/.claude/worktrees/<name>`).
fn placed(
    projects: &[Project],
    known: &HashSet<(String, String)>,
    cwd: &str,
) -> Option<(String, String)> {
    if let Some(place) = projects::place(projects, cwd) {
        return Some(place);
    }
    let cwd = Path::new(cwd);
    if cwd.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    let removed = |p: &Project| {
        let folder = worktrees_dir(Path::new(&p.path));
        let name = cwd.strip_prefix(&folder).ok()?.components().next()?;
        let path = folder.join(name).to_string_lossy().into_owned();
        Some((p.id.clone(), path))
    };
    let live = (projects.iter())
        .flat_map(|p| (p.worktrees.iter()).map(|w| (p.id.clone(), w.id.clone())))
        .chain(known.iter().cloned())
        .filter(|(_, worktree)| cwd.starts_with(worktree));
    (projects.iter().filter(|p| !p.group))
        .filter_map(removed)
        .chain(live)
        .max_by_key(|(_, worktree)| worktree.len())
}

impl Counted {
    /// Every worktree messages were written in, with its project.
    fn worktrees(&self) -> HashSet<(String, String)> {
        self.places.iter().filter_map(|p| p.at.clone()).collect()
    }

    /// Keeps everything within `limits` at the quarter of an hour `now`.
    fn bound(&mut self, now: u32, limits: &Limits) {
        let oldest = now.saturating_sub(KEEP_DAYS * SLOTS_A_DAY);
        self.closed = self.closed.max(oldest);
        let kept = oldest.saturating_sub(MARGIN);
        self.messages.retain(|_, m| m.0 >= kept);
        self.sums = self.sums.split_off(&kept);
        if self.messages.len() > limits.messages {
            // Down to three quarters, so it is not done at every pass.
            let mut slots: Vec<u32> = self.messages.values().map(|m| m.0).collect();
            slots.sort_unstable_by(|a, b| b.cmp(a));
            let from = slots[limits.messages * 3 / 4].saturating_add(1);
            self.closed = self.closed.max(from);
            self.close(from.saturating_sub(MARGIN));
            if self.messages.len() > limits.messages {
                self.close(from);
            }
        }
        let mut sums: usize = self.sums.values().map(Vec::len).sum();
        while sums > limits.sums {
            let oldest = self.sums.pop_first();
            sums -= oldest.map_or(sums, |(_, sums)| sums.len());
        }
        if self.places.len() > limits.places {
            self.forget_places(limits.places);
        }
    }

    /// The messages before `slot` become sums.
    fn close(&mut self, slot: u32) {
        let sums = &mut self.sums;
        self.messages.retain(|_, m| {
            if m.0 >= slot {
                return true;
            }
            let sums = sums.entry(m.0).or_default();
            let same = |s: &&mut (u32, u32, Sums)| (s.0, s.1) == (m.1, m.2);
            let tokens = m.3.map(u64::from);
            match sums.iter_mut().find(same) {
                Some(sum) => add(&mut sum.2, &tokens),
                None => sums.push((m.1, m.2, tokens)),
            }
            false
        });
    }

    /// Drops the places nothing was written in; past `most`, the ones in no worktree first, what
    /// was written there is in no folder any more, one for each account.
    fn forget_places(&mut self, most: usize) {
        let closed = self.sums.values().flatten().map(|s| s.0);
        let used: HashSet<u32> = self.messages.values().map(|m| m.1).chain(closed).collect();
        let mut used: Vec<u32> = used.into_iter().collect();
        used.sort_unstable_by_key(|&at| {
            let place = self.places.get(at as usize);
            (place.is_none_or(|p| p.at.is_none()), at)
        });
        let old = std::mem::take(&mut self.places);
        let mut to: HashMap<u32, u32> = HashMap::new();
        for (n, at) in used.into_iter().enumerate() {
            let Some(place) = old.get(at as usize) else {
                continue;
            };
            let place = match n < most {
                true => place.clone(),
                false => Place {
                    root: place.root.clone(),
                    at: None,
                    cwd: String::new(),
                },
            };
            to.insert(at, self.place(place));
        }
        // One of no place (a file written by hand) goes to one there is not either.
        let to = |at: u32| to.get(&at).copied().unwrap_or(u32::MAX);
        self.messages.values_mut().for_each(|m| m.1 = to(m.1));
        let sums = self.sums.values_mut().flatten();
        sums.for_each(|s| s.0 = to(s.0));
    }

    /// The index of `place`, added when it is new.
    fn place(&mut self, place: Place) -> u32 {
        let known = self.places.iter().position(|p| *p == place);
        known.unwrap_or_else(|| {
            self.places.push(place);
            self.places.len() - 1
        }) as u32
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

/// A log's record, its usage only.
#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type", default)]
    kind: Value,
    #[serde(default)]
    timestamp: Value,
    #[serde(default)]
    cwd: Value,
    #[serde(rename = "requestId", default)]
    request: Value,
    message: Option<Said>,
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    model: Value,
    usage: Option<Used>,
}

#[derive(Deserialize)]
struct Used {
    #[serde(default)]
    input_tokens: Value,
    #[serde(default)]
    output_tokens: Value,
    #[serde(default)]
    cache_read_input_tokens: Value,
    #[serde(default)]
    cache_creation_input_tokens: Value,
}

impl Used {
    /// Its counts, the ones missing, not numbers or over [`TOKEN_LIMIT`] as 0.
    fn counts(&self) -> Counts {
        let fields = [
            &self.input_tokens,
            &self.output_tokens,
            &self.cache_read_input_tokens,
            &self.cache_creation_input_tokens,
        ];
        fields.map(|n| {
            let n = n.as_u64().filter(|&n| n <= TOKEN_LIMIT);
            n.unwrap_or_default() as u32
        })
    }
}

/// Logs being read into the count.
struct Reading<'a> {
    counted: &'a mut Counted,
    projects: &'a [Project],
    known: HashSet<(String, String)>,
    limits: Limits,
    now: u32,
    /// The place of each folder met, by the projects folder of its log.
    folders: HashMap<(String, String), u32>,
    /// Something was read.
    changed: bool,
}

impl<'a> Reading<'a> {
    fn new(counted: &'a mut Counted, projects: &'a [Project], limits: Limits, now_ms: u64) -> Self {
        Self {
            known: counted.worktrees(),
            counted,
            projects,
            limits,
            now: slot_of(now_ms),
            folders: HashMap::new(),
            changed: false,
        }
    }

    /// Reads what `log` gained, until `budget` bytes were read; how many were. One that cannot be
    /// read is left for the next time it changes.
    fn log(&mut self, log: &Found, budget: u64) -> u64 {
        let key = log.key();
        let mut at = self.counted.logs.get(&key).copied().unwrap_or_default();
        if log.left(Some(&at)) == 0 || budget == 0 {
            return 0;
        }
        let mut read = 0;
        let whole = open_plain(&log.real, &log.path)
            .and_then(|mut file| self.read(&mut file, log, &mut at, budget, &mut read));
        if whole.unwrap_or(true) {
            (at.len, at.modified) = (log.len, log.modified);
        }
        self.counted.logs.insert(key, at);
        self.changed = true;
        read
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
        if at.offset > log.len || tail(file, at.offset)? != at.tail {
            *at = Log::default();
        }
        file.seek(SeekFrom::Start(at.offset))?;
        // What it grows meanwhile is read next time.
        let mut lines = BufReader::with_capacity(1 << 18, (&*file).take(log.len - at.offset));
        let mut line = Vec::new();
        let mut whole = true;
        // Each turn reads at least a byte.
        for _ in at.offset..log.len {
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
        if record.kind != "assistant" {
            return None;
        }
        let message = record.message?;
        let counts = message.usage?.counts();
        let time = record.timestamp.as_str()?;
        let slot = slot(time)?;
        // One of tomorrow is no time to keep (the clocks of a machine agree to minutes).
        if counts == [0; 4] || slot > self.now + 1 {
            return None;
        }
        let model = message.model.as_str().and_then(running::model);
        let id = message.id.as_str().filter(|id| !id.is_empty());
        let request = record.request.as_str().unwrap_or_default();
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
            return None;
        }
        let place = self.folder(root, record.cwd.as_str().unwrap_or_default());
        let model = self.counted.model(model);
        let message = Message(slot, place, model, counts);
        self.counted.messages.insert(key, message);
        None
    }

    /// The place of the folder `cwd` (untrusted) of a log in `root`.
    fn folder(&mut self, root: &Path, cwd: &str) -> u32 {
        let fits = cwd.len() <= CWD_LIMIT && !cwd.contains(char::is_control);
        let cwd = if fits { cwd } else { "" };
        let folder = (root.to_string_lossy().into_owned(), cwd.to_owned());
        if let Some(&place) = self.folders.get(&folder) {
            return place;
        }
        let at = placed(self.projects, &self.known, cwd);
        let place = self.counted.place(Place {
            root: folder.0.clone(),
            cwd: if at.is_some() { "" } else { cwd }.to_owned(),
            at,
        });
        self.folders.insert(folder, place);
        place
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

/// The logs of `projects` in the projects folders `roots`, the last written first, within
/// `limits`; and why the first folder that could not be read was skipped.
fn listed(
    roots: &[PathBuf],
    projects: &[Project],
    limits: &Limits,
) -> (Vec<Found>, Option<String>) {
    let folders = projects.iter().flat_map(|p| {
        let worktrees = p.worktrees.iter().map(|w| normalized(&w.path));
        worktrees.chain([normalized(&p.path)])
    });
    let folders: Vec<String> = folders.collect();
    let mut logs = Vec::new();
    let mut error = None;
    for root in roots {
        let dirs = match std::fs::read_dir(root) {
            Ok(dirs) => dirs,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                error.get_or_insert_with(|| format!("Cannot read {}: {err}", root.display()));
                continue;
            }
        };
        for dir in dirs.flatten().take(limits.entries) {
            // Claude names it after the folder it ran in, one inside a worktree's too.
            let name = normalized(&dir.file_name().to_string_lossy());
            let real = dir.file_type().is_ok_and(|t| t.is_dir());
            if real && folders.iter().any(|folder| name.starts_with(folder)) {
                in_folder(root, &dir.path(), None, limits.entries, &mut logs);
            }
        }
    }
    logs.sort_by_key(|log| std::cmp::Reverse(log.modified));
    logs.truncate(limits.logs);
    (logs, error)
}

/// Adds the logs of the project folder `dir` of the projects folder `root` to `logs`, with their
/// subagents'; only the session `id`'s, when given. Looks at `room` entries, no more.
fn in_folder(
    root: &Path,
    dir: &Path,
    id: Option<&std::ffi::OsStr>,
    mut room: usize,
    logs: &mut Vec<Found>,
) {
    let Ok(real) = canonical(root) else { return };
    let mut found = |path: PathBuf| {
        let meta = path.symlink_metadata().ok().filter(|m| m.is_file())?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        logs.push(Found {
            path: path.strip_prefix(root).ok()?.to_owned(),
            root: root.to_owned(),
            real: real.clone(),
            len: meta.len(),
            modified: modified.as_millis() as u64,
        });
        Some(())
    };
    let is_log = |path: &Path| path.extension().is_some_and(|e| e == "jsonl");
    // The folders left to look in, each with how deep the ones in it still go.
    let mut dirs = vec![(dir.to_owned(), None)];
    while let Some((dir, depth)) = dirs.pop() {
        // A link is not followed.
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let entries = std::fs::read_dir(&dir).into_iter().flatten().flatten();
        for entry in entries.take(room) {
            room -= 1;
            let path = entry.path();
            // At the top, each session's log and the folder of the same name.
            if depth.is_none() && id.is_some_and(|id| path.file_stem() != Some(id)) {
                continue;
            }
            let folder = entry.file_type().is_ok_and(|t| t.is_dir());
            match (folder, depth) {
                (false, _) if is_log(&path) => drop(found(path)),
                (false, _) | (true, Some(0)) => {}
                (true, None) => dirs.push((path.join("subagents"), Some(DEPTH))),
                (true, Some(depth)) => dirs.push((path, Some(depth - 1))),
            }
        }
    }
}

#[cfg(test)]
mod tests;

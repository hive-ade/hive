//! Files marked "seen" in a worktree's diff (27.1). A mark is kept per worktree and diff base
//! (`head` or `branch`, the base the list was made against) with the file's diff identity when it
//! was marked: git's blob id of its base side (from `git diff --raw`) and of its side on disk
//! (`git hash-object --no-filters`). A file whose identity changed since is "changed since seen",
//! unseen again. Marks live in `<data>/seen.json` ([`WorktreeStore`]), never inside `.git`
//! (#56), and go with the worktree.
//!
//! Marks are per person (29.17): the owner's, and each teammate's by login. A worktree's entry
//! has a format version (`"v": 2`); one without (written before 29.17, when only the owner
//! marked) is read as the owner's marks, and saved in the new form at its next change.
//!
//! What the owner marks also keeps its text ([`crate::seen_texts`], 37.12): a file changed since
//! is offered the difference with it ("Since I saw it"). A teammate's mark keeps none.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use hive_protocol::multiplayer::{SEEN_BY_MOST, SeenBy};
use hive_protocol::{ChangedFile, DiffBase, PEOPLE_LIMIT, SeenMark};
use serde::{Deserialize, Serialize};

use crate::changes::{self, Against};
use crate::seen_texts::{self, SeenTexts, hash, id_of, is_id};
use crate::worktree_store::WorktreeStore;
use crate::{file, git};

/// Room in the marks file for the owner's marks: about ten thousand.
pub const OWNER_LIMIT: u64 = 1_048_576; // 1 MiB
/// Room in the marks file for one teammate's marks, so no teammate can fill the file and stop
/// the owner's, or another's, marks from being saved.
pub const GUEST_LIMIT: u64 = 65_536; // 64 KiB
/// Largest marks file: the owner's room and every teammate's.
pub const FILE_LIMIT: u64 = OWNER_LIMIT + PEOPLE_LIMIT as u64 * GUEST_LIMIT;
/// A larger file is not hashed: its size and modification time stand for its content.
const HASH_LIMIT: u64 = 33_554_432; // 32 MiB
/// The identity of a side that does not exist (an added file's base, a deleted file on disk).
const NONE: &str = "-";

/// A worktree's marks: by base, each marked file's diff identity.
type Marks = BTreeMap<String, BTreeMap<String, String>>;

/// The format of a worktree's entry.
const VERSION: u8 = 2;

/// Whose marks (29.17): the owner's, or a teammate's by login. The owner is never named in the
/// file, so marks made before sharing are theirs whatever their login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Person<'a> {
    Owner,
    Guest(&'a str),
}

/// A worktree's marks by person.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "serde_json::Value", into = "Saved")]
struct People {
    owner: Marks,
    /// By login.
    guests: BTreeMap<String, Marks>,
    /// An entry of a later format (a later Hive wrote it), kept as it is: never read, never
    /// rewritten.
    later: Option<serde_json::Value>,
}

impl People {
    fn of(&mut self, person: Person<'_>) -> &mut Marks {
        match person {
            Person::Owner => &mut self.owner,
            Person::Guest(login) => self.guests.entry(login.to_owned()).or_default(),
        }
    }

    fn get(&self, person: Person<'_>) -> Option<&Marks> {
        match person {
            Person::Owner => Some(&self.owner),
            Person::Guest(login) => self.guests.get(login),
        }
    }
}

/// Who a `changes` is for (29.17): the asker, whose own marks it carries, and the other people
/// whose counts it names (`seen_by`), each with the name it names them by.
pub struct Asker<'a> {
    pub seen: &'a Seen,
    pub person: Person<'a>,
    pub others: Vec<(Person<'a>, &'a str)>,
    /// The logins on the Sharing list, when known, read as a marking is written: it keeps
    /// only theirs ([`Seen::mark_listed`]).
    pub listed: Option<Listed<'a>>,
}

/// The logins on the Sharing list, read under the seen marks' lock as a marking is written, so
/// a person taken off the list meanwhile (whose marks then go) never marks again (29.18).
pub trait Roster: Sync {
    fn people(&self) -> Vec<String>;
}

/// Where a marking reads the logins on the Sharing list ([`Roster`]).
pub type Listed<'a> = &'a dyn Roster;

/// Who a `changes` is for, owned (29.17): the teammate asking (`None`: the owner), the owner's
/// login, and the logins on the Sharing list now (only theirs and the owner's are counted).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marking {
    pub guest: Option<String>,
    pub owner: String,
    pub people: Vec<String>,
}

impl Marking {
    /// The [`Asker`]: the teammate or the owner, and everyone else; its marks kept to the
    /// people `listed` reads.
    pub fn asker<'a>(&'a self, seen: &'a Seen, listed: Listed<'a>) -> Asker<'a> {
        let person = match &self.guest {
            Some(login) => Person::Guest(login),
            None => Person::Owner,
        };
        let owner = (self.guest.is_some()).then_some((Person::Owner, self.owner.as_str()));
        let people = (self.people.iter())
            .filter(|login| self.guest.as_ref() != Some(*login))
            .map(|login| (Person::Guest(login), login.as_str()));
        Asker {
            seen,
            person,
            others: owner.into_iter().chain(people).collect(),
            listed: Some(listed),
        }
    }
}

impl<'a> From<&'a Seen> for Asker<'a> {
    /// The owner, with no one else's counts.
    fn from(seen: &'a Seen) -> Self {
        Self {
            seen,
            person: Person::Owner,
            others: Vec::new(),
            listed: None,
        }
    }
}

impl TryFrom<serde_json::Value> for People {
    type Error = String;

    fn try_from(value: serde_json::Value) -> Result<Self, String> {
        let version = value.get("v").and_then(serde_json::Value::as_u64);
        if version.is_some_and(|v| v > u64::from(VERSION)) {
            return Ok(Self {
                later: Some(value),
                ..Self::default()
            });
        }
        let entry: Entry = serde_json::from_value(value).map_err(|err| err.to_string())?;
        Ok(match entry {
            Entry::Current { owner, guests, .. } => Self {
                owner,
                guests,
                later: None,
            },
            Entry::Old(owner) => Self {
                owner,
                ..Self::default()
            },
        })
    }
}

/// A worktree's entry as read: versioned, or the marks of before 29.17 (the owner's).
#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Current {
        /// Only told apart from the marks of before.
        #[serde(rename = "v")]
        _version: u8,
        #[serde(default)]
        owner: Marks,
        #[serde(default)]
        guests: BTreeMap<String, Marks>,
    },
    Old(Marks),
}

/// A worktree's entry as saved: this version's, or a later one's as it was read.
#[derive(Serialize)]
#[serde(untagged)]
enum Saved {
    Later(serde_json::Value),
    Current {
        v: u8,
        #[serde(skip_serializing_if = "BTreeMap::is_empty")]
        owner: Marks,
        #[serde(skip_serializing_if = "BTreeMap::is_empty")]
        guests: BTreeMap<String, Marks>,
    },
}

impl From<People> for Saved {
    fn from(people: People) -> Self {
        match people.later {
            Some(later) => Self::Later(later),
            None => Self::Current {
                v: VERSION,
                owner: people.owner,
                guests: people.guests,
            },
        }
    }
}

/// The marks one request asks (27.1).
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    pub paths: &'a [String],
    /// Marked as seen, or not.
    pub seen: bool,
    /// The version the one file of `paths` was shown at (`file::version`), empty when it was shown
    /// as gone: marked seen only as it was shown (37.12). `None`: the files are, as they are.
    pub shown: Option<&'a str>,
}

impl<'a> From<(&'a [String], bool)> for Asked<'a> {
    fn from((paths, seen): (&'a [String], bool)) -> Self {
        Self {
            paths,
            seen,
            shown: None,
        }
    }
}

/// The seen marks of every worktree.
pub struct Seen {
    store: WorktreeStore<People>,
    /// The most bytes one teammate's marks take in the file: [`GUEST_LIMIT`].
    guest_limit: u64,
    /// The texts of the files the owner marked (37.12), in the folder `seen` next to the file.
    texts: SeenTexts,
}

impl Seen {
    pub fn new(file: PathBuf) -> Self {
        Self::with_limits(file, FILE_LIMIT, GUEST_LIMIT)
    }

    pub fn with_limit(file: PathBuf, limit: u64) -> Self {
        Self::with_limits(file, limit, GUEST_LIMIT)
    }

    /// Marks in a `file` of at most `limit` bytes, at most `guest_limit` of them a teammate's.
    pub fn with_limits(file: PathBuf, limit: u64, guest_limit: u64) -> Self {
        let texts = file.with_extension("");
        Self {
            store: WorktreeStore::new(file, limit),
            guest_limit,
            texts: SeenTexts::new(texts, seen_texts::BATCH_LIMIT, seen_texts::SIZE_CAP),
        }
    }

    /// Drops the texts kept that no mark names (37.12), at start: of a worktree removed outside
    /// Hive, or left by a service that stopped as it marked.
    pub fn sweep(&self) {
        self.clean(&self.texts.hold());
    }

    /// Drops the texts no mark of the owner's names in a worktree still there, those past their
    /// age and those over the cap. While the marks cannot all be told (a file that cannot be read,
    /// a later Hive's marks) only their age and the cap drop any. `held`: a marking whose texts
    /// are not named yet is over.
    fn clean(&self, held: &seen_texts::Held<'_>) {
        let named = self.store.told().and_then(|all| {
            let known = all.values().all(|people| people.later.is_none());
            known.then(|| {
                (all.into_iter())
                    .filter(|(worktree, _)| Path::new(worktree).is_dir())
                    .flat_map(|(_, people)| people.owner.into_values())
                    .flat_map(BTreeMap::into_values)
                    .map(|mark| disk_side(&mark).to_owned())
                    .collect()
            })
        });
        held.clean(named.as_ref());
    }

    /// The text of the file `path` when the owner marked it seen in `worktree` against `against`
    /// (37.12), under its old path when it was renamed since; `None` when none is kept.
    pub fn text(&self, worktree: &str, against: &Against, path: &str) -> Option<Vec<u8>> {
        let people = self.store.get(worktree);
        let marks = people.owner.get(&key(against))?;
        let mark = match marks.get(path) {
            Some(mark) => mark,
            None => marks.get(&renamed_from(against, path)?)?,
        };
        self.texts.read(&against.dir, disk_side(mark))
    }

    /// Drops every mark of the teammate `login` (removed from the Sharing list).
    pub fn forget_guest(&self, login: &str) -> io::Result<()> {
        self.store.update_all(&mut |all| {
            for people in all.values_mut() {
                people.guests.remove(login);
            }
            Ok(())
        })
    }

    /// Drops the marks of `worktrees` (removed ones), and the texts only they named.
    pub fn forget(&self, worktrees: &[String]) -> io::Result<()> {
        let forgotten = self.store.forget(worktrees);
        self.sweep();
        forgotten
    }

    /// Sets the owner's marks on `files`: [`Seen::apply_for`] the owner.
    pub fn apply(&self, worktree: &str, against: &Against, files: &mut [ChangedFile]) {
        self.apply_for(Person::Owner, worktree, against, files);
    }

    /// Sets `person`'s mark of each of `files` (the worktree's changes `against` its base) that
    /// has one: seen while its diff is the one it was marked on, else changed (also when git
    /// cannot tell: a seen file is never shown seen unchecked). A file renamed since it was
    /// marked is changed too, by the mark of its old path. One of the owner's whose text on disk
    /// is not the one it was marked with, still kept, offers it (`since_seen`, 37.12).
    pub fn apply_for(
        &self,
        person: Person<'_>,
        worktree: &str,
        against: &Against,
        files: &mut [ChangedFile],
    ) {
        let asker = Asker {
            seen: self,
            person,
            others: Vec::new(),
            listed: None,
        };
        self.apply_with(&asker, worktree, against, files);
    }

    /// Sets the `asker`'s own marks on `files`, as [`Seen::apply_for`]; how many of them each of
    /// its others saw as they are now against the same base, those with at least one, the most
    /// first (then by name), at most [`SEEN_BY_MOST`]. One git run tells every identity.
    pub fn apply_with(
        &self,
        asker: &Asker<'_>,
        worktree: &str,
        against: &Against,
        files: &mut [ChangedFile],
    ) -> Vec<SeenBy> {
        let people = self.store.get(worktree);
        let base = key(against);
        let of = |person| people.get(person).and_then(|marks| marks.get(&base));
        let own = of(asker.person);
        let others: Vec<(&str, &BTreeMap<String, String>)> = (asker.others.iter())
            .filter_map(|(person, name)| Some((*name, of(*person)?)))
            .collect();
        let listed: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
        // By the file's path: the asker's own mark of it.
        let owns: HashMap<String, &String> = (own.into_iter())
            .flat_map(|marks| {
                files
                    .iter()
                    .filter_map(|f| Some((f, mark_of(marks, f, &listed)?)))
            })
            .map(|(file, mark)| (file.path.clone(), mark))
            .collect();
        let marked_by = |path: &String| {
            owns.contains_key(path) || others.iter().any(|(_, m)| m.contains_key(path))
        };
        let marked: Vec<&ChangedFile> = files.iter().filter(|f| marked_by(&f.path)).collect();
        if marked.is_empty() {
            return Vec::new();
        }
        let now = identities(against, &marked, &|paths| hash(&against.dir, paths));
        let now = now.unwrap_or_default();
        let same = |marks: &BTreeMap<String, String>, path: &String| {
            marks
                .get(path)
                .is_some_and(|mark| now.get(path) == Some(mark))
        };
        let mut seen_by: Vec<SeenBy> = (others.iter())
            .map(|(name, marks)| {
                let seen = || files.iter().filter(|f| same(marks, &f.path));
                SeenBy {
                    name: (*name).to_owned(),
                    count: seen().count() as u32,
                    noise: seen().filter(|f| f.class.is_noise()).count() as u32,
                }
            })
            .filter(|seen| seen.count > 0)
            .collect();
        seen_by.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        seen_by.truncate(SEEN_BY_MOST);
        for file in files.iter_mut() {
            let Some(mark) = owns.get(&file.path) else {
                continue;
            };
            if own.is_some_and(|marks| same(marks, &file.path)) {
                file.seen = Some(SeenMark::Seen);
                continue;
            }
            file.seen = Some(SeenMark::Changed);
            let now = now.get(&file.path).map(|now| disk_side(now));
            file.since_seen = asker.person == Person::Owner && self.offers(disk_side(mark), now);
        }
        seen_by
    }

    /// Whether a file whose side on disk was `marked` and is `now` is offered what changed since
    /// (37.12): its text then is kept and is another one, and it is now a file git hashes, or
    /// deleted.
    fn offers(&self, marked: &str, now: Option<&str>) -> bool {
        now.is_some_and(|now| now != marked && (now == NONE || is_id(now)))
            && self.texts.has(marked)
    }

    /// Marks files as the owner: [`Seen::mark_for`] the owner.
    pub fn mark(
        &self,
        worktree: &str,
        against: &Against,
        files: &[ChangedFile],
        paths: &[String],
        seen: bool,
    ) -> io::Result<()> {
        self.mark_for(Person::Owner, worktree, against, files, paths, seen)
    }

    /// Marks, as `person`, the `paths` among `files` (the worktree's changes `against` its base)
    /// as seen as they are now, or not (`seen` false); other paths are ignored. Their marks of
    /// files no longer changed go too. The owner's keep the files' texts (37.12), and the texts
    /// no mark names any more go.
    pub fn mark_for(
        &self,
        person: Person<'_>,
        worktree: &str,
        against: &Against,
        files: &[ChangedFile],
        paths: &[String],
        seen: bool,
    ) -> io::Result<()> {
        let asked = Asked::from((paths, seen));
        self.mark_listed((person, None), worktree, against, files, asked)
            .map(drop)
    }

    /// [`Seen::mark_for`], with the logins on the Sharing list now when `people` (29.17): a
    /// teammate not on it marks nothing (a request of theirs still at work when they were taken
    /// off), and every teammate's marks not on it go with the change. With `asked.shown`, a
    /// file no longer as it was shown is returned, not marked (37.12); refused for more than one,
    /// since each would take a git run.
    pub fn mark_listed(
        &self,
        (person, people): (Person<'_>, Option<Listed<'_>>),
        worktree: &str,
        against: &Against,
        files: &[ChangedFile],
        asked: Asked<'_>,
    ) -> io::Result<Option<String>> {
        if asked.shown.is_some() && asked.paths.len() != 1 {
            return Err(io::Error::other("only one file is marked as it was shown"));
        }
        let paths: HashSet<&str> = asked.paths.iter().map(String::as_str).collect();
        let chosen: Vec<&ChangedFile> = files
            .iter()
            .filter(|f| paths.contains(f.path.as_str()))
            .collect();
        if chosen.is_empty() {
            return Ok(None);
        }
        let held = (person == Person::Owner).then(|| self.texts.hold());
        let read = |paths: &[&str]| match &held {
            // Texts that cannot be kept (a full disk) never stop a marking.
            Some(held) => held
                .keep(&against.dir, paths)
                .or_else(|_| hash(&against.dir, paths)),
            None => hash(&against.dir, paths),
        };
        let now = if asked.seen {
            identities(against, &chosen, &read)
        } else {
            Ok(HashMap::new())
        };
        let to = (worktree, against);
        let saved = now.and_then(|now| {
            let shown = asked.shown.filter(|_| asked.seen);
            let moved = shown.and_then(|at| {
                let file = chosen.first()?;
                let same = as_shown(&against.dir, &file.path, at, now.get(&file.path));
                (!same).then_some(file)
            });
            match moved {
                Some(file) => Ok(Some(file.path.clone())),
                None => (self.save((person, people), to, files, &chosen, &now)).map(|()| None),
            }
        });
        if let Some(held) = &held {
            self.clean(held);
        }
        saved
    }

    /// Saves the marks of `chosen`, among `files`, as [`Seen::mark_listed`] says: each with its
    /// identity in `now`, dropped without one.
    fn save(
        &self,
        (person, people): (Person<'_>, Option<Listed<'_>>),
        (worktree, against): (&str, &Against),
        files: &[ChangedFile],
        chosen: &[&ChangedFile],
        now: &HashMap<String, String>,
    ) -> io::Result<()> {
        let listed: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
        // Where the renamed ones were: a mark there is still theirs.
        let renamed: HashSet<&str> = files.iter().filter_map(|f| f.old_path.as_deref()).collect();
        let base = key(against);
        self.store.update_all(&mut |worktrees| {
            // Read now, under the marks' lock (29.18).
            if let Some(people) = people.map(Roster::people) {
                let on = |login: &str| people.iter().any(|p| p == login);
                if let Person::Guest(login) = person
                    && !on(login)
                {
                    let why = format!("{login} is no longer on the Sharing list");
                    return Err(io::Error::other(why));
                }
                for kept in worktrees.values_mut() {
                    kept.guests.retain(|login, _| on(login));
                }
            }
            let people = worktrees.entry(worktree.to_owned()).or_default();
            if people.later.is_some() {
                let why =
                    format!("the seen marks of {worktree} are a later Hive's: left as they are");
                eprintln!("hive: warning: {why}");
                return Err(io::Error::other(why));
            }
            let all = people.of(person);
            let marks = all.entry(key(against)).or_default();
            marks.retain(|path, _| {
                listed.contains(path.as_str()) || renamed.contains(path.as_str())
            });
            for file in chosen {
                // Its mark is at its path from now on, or gone.
                if let Some(old) = &file.old_path
                    && !listed.contains(old.as_str())
                {
                    marks.remove(old);
                }
                match now.get(&file.path) {
                    Some(id) => marks.insert(file.path.clone(), id.clone()),
                    None => marks.remove(&file.path),
                };
            }
            if marks.is_empty() {
                all.remove(&base);
            }
            let Person::Guest(login) = person else {
                return Ok(());
            };
            if people.guests.get(login).is_some_and(BTreeMap::is_empty) {
                people.guests.remove(login);
            }
            budget(worktrees, login, (worktree, &base), self.guest_limit)
        })
    }
}

/// Keeps the teammate `login`'s marks in `worktrees` within `limit` bytes: their marks under
/// other worktrees and bases than `kept` (the one just marked) go first; still over, it fails.
fn budget(
    worktrees: &mut BTreeMap<String, People>,
    login: &str,
    kept: (&str, &str),
    limit: u64,
) -> io::Result<()> {
    let others: Vec<(String, String)> = worktrees
        .iter()
        .filter_map(|(worktree, people)| Some((worktree, people.guests.get(login)?)))
        .flat_map(|(worktree, marks)| {
            marks
                .keys()
                .map(move |base| (worktree.clone(), base.clone()))
        })
        .filter(|(worktree, base)| (worktree.as_str(), base.as_str()) != kept)
        .collect();
    let mut others = others.into_iter();
    while guest_size(worktrees, login) > limit {
        let Some((worktree, base)) = others.next() else {
            return Err(io::Error::other(format!(
                "{login}'s seen marks would be over {limit} bytes"
            )));
        };
        let theirs = worktrees.get_mut(&worktree);
        let marks = theirs.and_then(|people| people.guests.get_mut(login));
        marks.into_iter().for_each(|marks| {
            marks.remove(&base);
        });
    }
    for people in worktrees.values_mut() {
        people.guests.retain(|_, marks| !marks.is_empty());
    }
    Ok(())
}

/// The bytes the teammate `login`'s marks take in the file, at most: their marks, their login
/// and each worktree they have marks in.
fn guest_size(worktrees: &BTreeMap<String, People>, login: &str) -> u64 {
    let size = worktrees.iter().filter_map(|(worktree, people)| {
        let marks = people.guests.get(login)?;
        let json = serde_json::to_vec(marks).map_or(0, |json| json.len());
        Some((json + login.len() + worktree.len() + 32) as u64)
    });
    size.sum()
}

/// The base the marks of a listing `against` are kept under: `head`, `branch`, and since 27.2
/// `turn:<session>` and `commit:<id>`, and since 37.13 `turn:<session>:<n>`.
fn key(against: &Against) -> String {
    match &against.base {
        DiffBase::Head => "head".to_owned(),
        DiffBase::Branch => "branch".to_owned(),
        DiffBase::Turn { session } => format!("turn:{session}"),
        DiffBase::PastTurn { session, n } => format!("turn:{session}:{n}"),
        DiffBase::Commit { id } => format!("commit:{id}"),
    }
}

/// The mark of `file` in `marks`: its own, else, renamed since it was marked, its old path's
/// (unless another file, among those `listed`, is there now).
fn mark_of<'m>(
    marks: &'m BTreeMap<String, String>,
    file: &ChangedFile,
    listed: &HashSet<&str>,
) -> Option<&'m String> {
    marks.get(&file.path).or_else(|| {
        let old = file.old_path.as_ref()?;
        marks.get(old).filter(|_| !listed.contains(old.as_str()))
    })
}

/// The side on disk of a diff identity ([`identities`]).
fn disk_side(identity: &str) -> &str {
    identity.split_once(' ').map_or("", |(_, disk)| disk)
}

/// Whether the file `path` of the worktree at `dir`, whose diff identity is `now`, is as it was
/// shown, at version `shown`: what the identity names is what was shown, whatever is written
/// meanwhile. A link's is its target's name, so its text is only compared, and one to nothing
/// is shown as gone.
fn as_shown(dir: &Path, path: &str, shown: &str, now: Option<&String>) -> bool {
    let disk = now.map_or(NONE, |now| disk_side(now));
    file::is_shown(dir, path, shown, |bytes| match bytes {
        Some(bytes) if is_id(disk) => id_of(dir, bytes).as_deref() == Some(disk),
        Some(_) => disk != NONE,
        None => disk == NONE || disk.starts_with("link:"),
    })
}

/// Where the file `path` was at `against`'s base, when it was renamed since, as the listing says.
fn renamed_from(against: &Against, path: &str) -> Option<String> {
    let Some(since) = &against.since else {
        return file::renamed_from(&against.dir, path, against.commit.as_deref()).ok()?;
    };
    let entries = changes::parse_raw(&since.raw().ok()?);
    let entry = entries.into_iter().find(|(to, ..)| to == path.as_bytes());
    let from = entry.and_then(|(_, _, from)| from)?;
    Some(String::from_utf8_lossy(&from).into_owned())
}

/// `git diff --raw` of the worktree against `against`'s base, with the filter drivers `off`.
fn base_ids(against: &Against, off: &git::FiltersOff) -> io::Result<Vec<u8>> {
    // At an agent's turn (27.2), the base side is the snapshot's.
    if let Some(since) = &against.since {
        return since.raw();
    }
    let base = match &against.commit {
        Some(commit) => commit.clone(),
        None => changes::head(&against.dir)?,
    };
    let args = [
        "diff",
        "--raw",
        "-z",
        "--no-abbrev",
        "--find-renames",
        &base,
        "--",
    ];
    git::output_off(&against.dir, off, &args, &[0])
}

/// The diff identity of each of `files`: its base side's blob id and its side on disk, read with
/// the filter drivers the listing turned off (`against.off`); `hash` gives the blob ids of the
/// files on disk to hash ([`hash`]).
fn identities(
    against: &Against,
    files: &[&ChangedFile],
    hash: &dyn Fn(&[&str]) -> io::Result<Vec<String>>,
) -> io::Result<HashMap<String, String>> {
    let dir = &against.dir;
    let before = base_ids(against, &against.off)?;
    let before = parse_ids(&before);
    let mut after = HashMap::new();
    let mut hashed = Vec::new();
    for file in files {
        match on_disk(dir, &file.path) {
            Some(id) => after.insert(file.path.as_str(), id),
            None => {
                hashed.push(file.path.as_str());
                None
            }
        };
    }
    if !hashed.is_empty() {
        let ids = hash(&hashed)?;
        after.extend(hashed.into_iter().zip(ids));
    }
    let side = |id: Option<&String>| id.map_or(NONE, String::as_str).to_owned();
    Ok(files
        .iter()
        .map(|f| {
            let path = f.path.as_str();
            let id = format!("{} {}", side(before.get(path)), side(after.get(path)));
            (f.path.clone(), id)
        })
        .collect())
}

/// What stands for the file `path` of the worktree at `dir` on disk, or `None` when git is to
/// hash it: a regular file of at most [`HASH_LIMIT`] bytes whose name `--stdin-paths` can take.
/// A link is its target (never followed: a link to a FIFO would block git), a larger file (or
/// one whose name `--stdin-paths` would read otherwise: a line break, or a leading `"`, which
/// git C-unquotes, so `"..\057x"` would name another file) its size and time, anything else
/// none.
fn on_disk(dir: &Path, path: &str) -> Option<String> {
    let full = dir.join(path);
    let Ok(meta) = full.symlink_metadata() else {
        return Some(NONE.to_owned());
    };
    if meta.is_symlink() {
        let target = std::fs::read_link(&full).unwrap_or_default();
        return Some(format!("link:{}", target.display()));
    }
    if !meta.is_file() {
        return Some(NONE.to_owned());
    }
    let plain = !path.contains(['\n', '\r']) && !path.starts_with('"');
    let hashable = meta.len() <= HASH_LIMIT && plain;
    if hashable {
        return None;
    }
    let time = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let nanos = time.unwrap_or_default().as_nanos();
    Some(format!("stat:{}:{nanos}", meta.len()))
}

/// The base side's blob id by path (a rename's new path) in `git diff --raw -z --no-abbrev`.
fn parse_ids(out: &[u8]) -> HashMap<String, String> {
    let mut ids = HashMap::new();
    let mut records = out.split(|&b| b == 0);
    while let Some(meta) = records.next() {
        let fields: Vec<&[u8]> = meta.split(|&b| b == b' ').collect();
        let (Some(id), Some(code)) = (fields.get(2), fields.get(4)) else {
            continue;
        };
        let mut path = records.next().unwrap_or_default();
        if code.first() == Some(&b'R') {
            path = records.next().unwrap_or_default();
        }
        let path = String::from_utf8_lossy(path).into_owned();
        ids.insert(path, String::from_utf8_lossy(id).into_owned());
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The logins a marking reads, as given.
    struct Listing(Vec<String>);

    impl Roster for Listing {
        fn people(&self) -> Vec<String> {
            self.0.clone()
        }
    }

    /// No logins, and how many times they were read.
    #[derive(Default)]
    struct Counted(std::sync::atomic::AtomicUsize);

    impl Roster for Counted {
        fn people(&self) -> Vec<String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Vec::new()
        }
    }
    use crate::health::tests::{commit, run};
    use hive_protocol::FileClass;

    struct Repo {
        _tmp: tempfile::TempDir,
        dir: PathBuf,
        file: PathBuf,
        seen: Seen,
    }

    impl Repo {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let top = crate::paths::canonical(tmp.path()).unwrap();
            let dir = top.join("r");
            std::fs::create_dir(&dir).unwrap();
            run(&dir, &["init", "-q", "-b", "main"]);
            commit(&dir, "a");
            commit(&dir, "b");
            let file = top.join("hive/seen.json");
            Self {
                seen: Seen::new(file.clone()),
                _tmp: tmp,
                dir,
                file,
            }
        }

        fn path(&self) -> String {
            self.dir.display().to_string()
        }

        fn head(&self) -> Against {
            Against {
                dir: self.dir.clone(),
                ..Against::default()
            }
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.dir.join(name), text).unwrap();
        }

        /// The changes against `against`, with their marks.
        fn listed(&self, against: &Against) -> Vec<ChangedFile> {
            let mut files = changes::list(
                &self.dir,
                against.commit.as_deref(),
                &crate::git::FiltersOff::NONE,
            )
            .unwrap()
            .files;
            self.seen.apply(&self.path(), against, &mut files);
            files
        }

        fn marks(&self, against: &Against) -> Vec<(String, Option<SeenMark>)> {
            let files = self.listed(against);
            files.into_iter().map(|f| (f.path, f.seen)).collect()
        }

        fn mark(&self, against: &Against, paths: &[&str], seen: bool) {
            let files = self.listed(against);
            let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
            let path = self.path();
            self.seen
                .mark(&path, against, &files, &paths, seen)
                .unwrap();
        }
    }

    use SeenMark::{Changed, Seen as Marked};

    fn of(pairs: &[(&str, Option<SeenMark>)]) -> Vec<(String, Option<SeenMark>)> {
        pairs.iter().map(|(p, m)| ((*p).to_owned(), *m)).collect()
    }

    #[test]
    fn marks_are_kept_until_the_diff_changes() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        repo.write("b", "b2");
        repo.write("u", "new");
        assert_eq!(
            repo.marks(&head),
            of(&[("a", None), ("b", None), ("u", None)])
        );
        // Nothing marked: nothing is hashed, nor written.
        repo.mark(&head, &["nope"], true);
        assert!(!repo.file.exists());
        repo.mark(&head, &["a", "u", "nope"], true);
        assert_eq!(
            repo.marks(&head),
            of(&[("a", Some(Marked)), ("b", None), ("u", Some(Marked))])
        );
        // Kept across restarts, in Hive's folder: nothing inside `.git`.
        let again = Seen::new(repo.file.clone());
        let mut files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        again.apply(&repo.path(), &head, &mut files);
        assert_eq!(files[0].seen, Some(Marked));
        // A new change to a seen file makes it changed since seen; the same text again, seen.
        repo.write("a", "a3");
        repo.write("u", "new");
        assert_eq!(
            repo.marks(&head),
            of(&[("a", Some(Changed)), ("b", None), ("u", Some(Marked))])
        );
        repo.write("a", "a2");
        assert_eq!(repo.marks(&head)[0].1, Some(Marked));
        // The base side counts too: committing part of the work changes the diff.
        repo.write("a", "a3");
        run(&repo.dir, &["add", "a"]);
        run(&repo.dir, &["commit", "-q", "-m", "a3"]);
        repo.write("a", "a2");
        assert_eq!(repo.marks(&head)[0].1, Some(Changed));
        // Unmarked.
        repo.mark(&head, &["u"], false);
        assert_eq!(
            repo.marks(&head),
            of(&[("a", Some(Changed)), ("b", None), ("u", None)])
        );
    }

    #[test]
    fn each_base_has_its_own_marks_and_unchanged_files_lose_theirs() {
        let repo = Repo::new();
        let head = repo.head();
        let fork = changes::head(&repo.dir).unwrap();
        commit(&repo.dir, "c");
        repo.write("a", "a2");
        let branch = Against {
            commit: Some(fork),
            base: DiffBase::Branch,
            ..repo.head()
        };
        repo.mark(&branch, &["c"], true);
        assert_eq!(repo.marks(&head), of(&[("a", None)]));
        assert_eq!(repo.marks(&branch), of(&[("a", None), ("c", Some(Marked))]));
        repo.mark(&head, &["a"], true);
        // Back to its committed text: no longer changed, so its mark goes with the next marking.
        repo.write("a", "a");
        repo.write("b", "b2");
        repo.mark(&head, &["b"], true);
        repo.write("a", "a2");
        assert_eq!(repo.marks(&head), of(&[("a", None), ("b", Some(Marked))]));
        // The last mark of a base goes, and the worktree with it.
        repo.mark(&head, &["b"], false);
        repo.mark(&branch, &["c"], false);
        assert_eq!(std::fs::read_to_string(&repo.file).unwrap(), "{}");
    }

    #[test]
    fn deleted_renamed_linked_and_large_files_have_identities() {
        let repo = Repo::new();
        let head = repo.head();
        std::fs::remove_file(repo.dir.join("a")).unwrap();
        run(&repo.dir, &["mv", "b", "moved"]);
        #[cfg(unix)]
        std::os::unix::fs::symlink("a", repo.dir.join("link")).unwrap();
        repo.write("big", "");
        std::fs::File::options()
            .write(true)
            .open(repo.dir.join("big"))
            .unwrap()
            .set_len(HASH_LIMIT + 1)
            .unwrap();
        // A deleted file alone: nothing to hash.
        repo.mark(&head, &["a"], true);
        assert_eq!(repo.marks(&head)[0], ("a".to_owned(), Some(Marked)));
        let all = ["a", "moved", "link", "big"];
        repo.mark(&head, &all, true);
        let seen: Vec<_> = repo.marks(&head).into_iter().map(|(_, m)| m).collect();
        assert!(seen.iter().all(|m| *m == Some(Marked)), "{seen:?}");
        // Each changes with its own side.
        #[cfg(unix)]
        {
            std::fs::remove_file(repo.dir.join("link")).unwrap();
            std::os::unix::fs::symlink("b", repo.dir.join("link")).unwrap();
        }
        repo.write("moved", "other");
        std::fs::File::options()
            .write(true)
            .open(repo.dir.join("big"))
            .unwrap()
            .set_len(HASH_LIMIT + 2)
            .unwrap();
        let marks = repo.marks(&head);
        let changed: Vec<&str> = marks
            .iter()
            .filter(|(_, m)| *m == Some(Changed))
            .map(|(p, _)| p.as_str())
            .collect();
        let mut expected = vec!["big", "link", "moved"];
        expected.retain(|p| cfg!(unix) || *p != "link");
        assert_eq!(changed, expected);
    }

    #[test]
    fn what_stands_for_a_file_on_disk() {
        let repo = Repo::new();
        assert_eq!(on_disk(&repo.dir, "a"), None);
        assert_eq!(on_disk(&repo.dir, "gone"), Some(NONE.to_owned()));
        assert_eq!(on_disk(&repo.dir, ".git"), Some(NONE.to_owned()));
        // A name `--stdin-paths` cannot take: its size and time.
        // A leading `"` is C-unquoted by git: never sent (`"..\057x"` would be `../x`, `"bad`
        // would fail the whole batch).
        let odd_names = ["odd\rname", "cr\r", "\"..\\057x\"", "\"bad"];
        #[cfg(unix)]
        {
            for odd in odd_names {
                repo.write(odd, "x");
                let id = on_disk(&repo.dir, odd).unwrap_or_default();
                assert!(id.starts_with("stat:1:"), "{id}");
            }
            repo.write("odd\nname", "x");
            assert!(on_disk(&repo.dir, "odd\nname").is_some());
        }
        // Windows refuses these names (`"`, CR, LF), so no worktree there holds one: never on
        // disk, never sent.
        #[cfg(windows)]
        for odd in odd_names.into_iter().chain(["odd\nname"]) {
            assert!(std::fs::write(repo.dir.join(odd), "x").is_err(), "{odd:?}");
            assert_eq!(on_disk(&repo.dir, odd), Some(NONE.to_owned()), "{odd:?}");
        }
        // At the cap, hashed.
        let at = std::fs::File::create(repo.dir.join("at")).unwrap();
        at.set_len(HASH_LIMIT).unwrap();
        assert_eq!(on_disk(&repo.dir, "at"), None);
    }

    #[test]
    fn a_failing_git_is_changed_or_an_error() {
        let repo = Repo::new();
        repo.write("a", "a2");
        repo.mark(&repo.head(), &["a"], true);
        let listed = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let paths = vec!["a".to_owned()];
        // A base git cannot read: its marks are under `branch`, none yet; marking fails.
        let gone = Against {
            commit: Some("0".repeat(40)),
            base: DiffBase::Branch,
            ..repo.head()
        };
        let mut files = listed.clone();
        repo.seen.apply(&repo.path(), &gone, &mut files);
        assert_eq!(files[0].seen, None);
        assert!(
            repo.seen
                .mark(&repo.path(), &gone, &files, &paths, true)
                .is_err()
        );
        // Git cannot tell (the folder is gone): changed, never seen unchecked.
        let broken = Against {
            dir: repo.dir.join("nope"),
            ..repo.head()
        };
        let mut files = listed.clone();
        repo.seen.apply(&repo.path(), &broken, &mut files);
        assert_eq!(files[0].seen, Some(Changed));
        assert!(
            repo.seen
                .mark(&repo.path(), &broken, &listed, &paths, true)
                .is_err()
        );
    }

    #[test]
    fn raw_ids_are_parsed() {
        let z = "0".repeat(40);
        let out = format!(
            ":100644 100644 {a} {z} M\0a\0:100644 100644 {b} {z} R100\0b\0c\0:000000 100644 {z} {z} A\0n\0junk\0",
            a = "1".repeat(40),
            b = "2".repeat(40)
        );
        let ids = parse_ids(out.as_bytes());
        assert_eq!(ids.len(), 3);
        assert_eq!(ids["a"], "1".repeat(40));
        assert_eq!(ids["c"], "2".repeat(40));
        assert_eq!(ids["n"], z);
        assert!(!ids.contains_key("b"));
    }

    /// `person`'s marks of the changes against `against`.
    fn marks_of(repo: &Repo, person: Person<'_>, against: &Against) -> Vec<Option<SeenMark>> {
        let mut files = changes::list(
            &repo.dir,
            against.commit.as_deref(),
            &crate::git::FiltersOff::NONE,
        )
        .unwrap()
        .files;
        repo.seen
            .apply_for(person, &repo.path(), against, &mut files);
        files.into_iter().map(|f| f.seen).collect()
    }

    fn mark_as(repo: &Repo, person: Person<'_>, paths: &[&str], seen: bool) {
        let head = repo.head();
        let files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        let path = repo.path();
        repo.seen
            .mark_for(person, &path, &head, &files, &paths, seen)
            .unwrap();
    }

    fn json(repo: &Repo) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(&repo.file).unwrap()).unwrap()
    }

    #[test]
    fn each_person_has_their_own_marks() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        repo.write("b", "b2");
        let bob = Person::Guest("bob");
        mark_as(&repo, bob, &["a"], true);
        mark_as(&repo, Person::Guest("carol"), &["b"], true);
        repo.mark(&head, &["a", "b"], true);
        assert_eq!(marks_of(&repo, bob, &head), [Some(Marked), None]);
        assert_eq!(
            marks_of(&repo, Person::Guest("carol"), &head),
            [None, Some(Marked)]
        );
        assert_eq!(marks_of(&repo, Person::Owner, &head), [Some(Marked); 2]);
        assert_eq!(marks_of(&repo, Person::Guest("dave"), &head), [None, None]);
        // Versioned, the owner unnamed, teammates by login.
        let worktree = &json(&repo)[repo.path()];
        assert_eq!(worktree["v"], 2);
        assert_eq!(worktree["owner"]["head"].as_object().unwrap().len(), 2);
        let guests: Vec<&String> = worktree["guests"].as_object().unwrap().keys().collect();
        assert_eq!(guests, ["bob", "carol"]);
        // A teammate's last mark gone: their key goes; the others' marks stay.
        mark_as(&repo, bob, &["a"], false);
        let worktree = &json(&repo)[repo.path()];
        let guests: Vec<&String> = worktree["guests"].as_object().unwrap().keys().collect();
        assert_eq!(guests, ["carol"]);
        assert_eq!(marks_of(&repo, Person::Owner, &head), [Some(Marked); 2]);
        mark_as(&repo, Person::Guest("carol"), &["b"], false);
        let worktree = &json(&repo)[repo.path()];
        assert!(worktree.get("guests").is_none(), "{worktree}");
        // The owner's last ones too: nothing is left of the worktree.
        repo.mark(&head, &["a", "b"], false);
        assert_eq!(std::fs::read_to_string(&repo.file).unwrap(), "{}");
    }

    #[test]
    fn marks_from_before_people_are_the_owner_s() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        repo.write("b", "b2");
        repo.mark(&head, &["a"], true);
        // Today's file without people: `{worktree: {base: {path: id}}}`.
        let mut all = json(&repo);
        let worktree = all[repo.path()]["owner"].take();
        all[repo.path()] = worktree;
        std::fs::write(&repo.file, all.to_string()).unwrap();
        assert!(all[repo.path()].get("v").is_none(), "{all}");
        assert_eq!(marks_of(&repo, Person::Owner, &head), [Some(Marked), None]);
        assert_eq!(marks_of(&repo, Person::Guest("bob"), &head), [None, None]);
        // A teammate's mark saves the new form, the owner's marks kept as theirs.
        mark_as(&repo, Person::Guest("bob"), &["b"], true);
        let worktree = &json(&repo)[repo.path()];
        assert_eq!(worktree["v"], 2);
        assert_eq!(worktree["owner"]["head"].as_object().unwrap().len(), 1);
        assert_eq!(marks_of(&repo, Person::Owner, &head), [Some(Marked), None]);
        assert_eq!(
            marks_of(&repo, Person::Guest("bob"), &head),
            [None, Some(Marked)]
        );
    }

    #[test]
    fn a_later_hive_s_marks_are_left_as_they_are() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        repo.mark(&head, &["a"], true);
        let mut all = json(&repo);
        all[repo.path()]["v"] = 3.into();
        all[repo.path()]["new"] = "field".into();
        std::fs::write(&repo.file, all.to_string()).unwrap();
        // Not read, not marked, and not rewritten by a change elsewhere.
        assert_eq!(marks_of(&repo, Person::Owner, &head), [None]);
        let files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let path = repo.path();
        let err = repo
            .seen
            .mark(&path, &head, &files, &["a".into()], true)
            .unwrap_err();
        let why = format!("the seen marks of {path} are a later Hive's: left as they are");
        assert_eq!(err.to_string(), why);
        repo.seen.forget_guest("bob").unwrap();
        assert_eq!(json(&repo), all);
        // A version that is not a number is an entry of this one.
        all[repo.path()]["v"] = "3".into();
        std::fs::write(&repo.file, all.to_string()).unwrap();
        assert_eq!(marks_of(&repo, Person::Owner, &head), [None]);
        all[repo.path()]["v"] = 2.into();
        std::fs::write(&repo.file, all.to_string()).unwrap();
        assert_eq!(marks_of(&repo, Person::Owner, &head), [Some(Marked)]);
    }

    #[test]
    fn a_teammate_s_marks_have_their_own_room() {
        let repo = Repo::new();
        let head = repo.head();
        let fork = changes::head(&repo.dir).unwrap();
        commit(&repo.dir, "c");
        repo.write("a", "a2");
        repo.write("b", "b2");
        let branch = Against {
            commit: Some(fork),
            base: DiffBase::Branch,
            ..repo.head()
        };
        let bob = Person::Guest("bob");
        let mark = |seen: &Seen, person, against: &Against, paths: &[&str]| {
            let files = changes::list(
                &repo.dir,
                against.commit.as_deref(),
                &crate::git::FiltersOff::NONE,
            )
            .unwrap()
            .files;
            let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
            seen.mark_for(person, &repo.path(), against, &files, &paths, true)
        };
        let commit = Against {
            commit: branch.commit.clone(),
            base: DiffBase::Commit {
                id: branch.commit.clone().unwrap(),
            },
            ..repo.head()
        };
        mark(&repo.seen, bob, &branch, &["c"]).unwrap();
        let one = guest_size(&repo.seen.store.all(), "bob") + 10;
        mark(&repo.seen, bob, &commit, &["c"]).unwrap();
        let room = guest_size(&repo.seen.store.all(), "bob") + 10;
        let seen = Seen::with_limits(repo.file.clone(), FILE_LIMIT, room);
        // Another base marked: bob's first one makes room (only it), the owner's and carol's
        // stay.
        mark(&seen, Person::Owner, &branch, &["c"]).unwrap();
        mark(&seen, Person::Guest("carol"), &branch, &["c"]).unwrap();
        mark(&seen, bob, &head, &["a"]).unwrap();
        assert!(guest_size(&seen.store.all(), "bob") <= room);
        assert_eq!(marks_of(&repo, bob, &branch), [None, None, None]);
        assert_eq!(marks_of(&repo, bob, &commit)[2], Some(Marked));
        assert_eq!(marks_of(&repo, bob, &head), [Some(Marked), None]);
        assert_eq!(marks_of(&repo, Person::Owner, &branch)[2], Some(Marked));
        assert_eq!(
            marks_of(&repo, Person::Guest("carol"), &branch)[2],
            Some(Marked)
        );
        // More than the room in one listing: the others go, then it is refused; the owner
        // still marks.
        let small = Seen::with_limits(repo.file.clone(), FILE_LIMIT, one);
        let err = mark(&small, bob, &head, &["a", "b"]).unwrap_err();
        let message = format!("bob's seen marks would be over {one} bytes");
        assert_eq!(err.to_string(), message);
        assert_eq!(marks_of(&repo, bob, &head), [Some(Marked), None]);
        assert_eq!(marks_of(&repo, bob, &commit)[2], Some(Marked));
        mark(&seen, Person::Owner, &head, &["a", "b"]).unwrap();
        // A teammate removed: their marks go, everyone else's stay.
        seen.forget_guest("bob").unwrap();
        assert_eq!(marks_of(&repo, bob, &head), [None, None]);
        assert_eq!(marks_of(&repo, Person::Owner, &head), [Some(Marked); 2]);
        assert_eq!(
            marks_of(&repo, Person::Guest("carol"), &branch)[2],
            Some(Marked)
        );
        assert!(!std::fs::read_to_string(&repo.file).unwrap().contains("bob"));
        // The file's room: the owner's and every teammate's.
        assert_eq!(FILE_LIMIT, OWNER_LIMIT + 32 * GUEST_LIMIT);
    }

    #[test]
    fn a_teammate_s_size_counts_at_least_what_they_take_in_the_file() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        repo.mark(&head, &["a"], true);
        let without = std::fs::read(&repo.file).unwrap().len() as u64;
        mark_as(&repo, Person::Guest("bob"), &["a"], true);
        let with = std::fs::read(&repo.file).unwrap().len() as u64;
        let all = repo.seen.store.all();
        let size = guest_size(&all, "bob");
        let marks = serde_json::to_vec(&all[&repo.path()].guests["bob"]).unwrap();
        assert_eq!(size, (marks.len() + 3 + repo.path().len() + 32) as u64);
        assert!(size >= with - without, "{size} {with} {without}");
        // Exactly at the room: kept, nothing of theirs goes.
        let exact = Seen::with_limits(repo.file.clone(), FILE_LIMIT, size);
        let files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let path = repo.path();
        let bob = Person::Guest("bob");
        exact
            .mark_for(bob, &path, &head, &files, &["a".into()], true)
            .unwrap();
        assert_eq!(marks_of(&repo, bob, &head), [Some(Marked)]);
        let small = Seen::with_limits(repo.file.clone(), FILE_LIMIT, size - 1);
        assert!(
            small
                .mark_for(bob, &path, &head, &files, &["a".into()], true)
                .is_err()
        );
    }

    #[test]
    fn a_worktree_removed_forgets_its_marks_and_the_file_is_capped() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        repo.mark(&head, &["a"], true);
        repo.seen.forget(&[repo.path()]).unwrap();
        assert_eq!(repo.marks(&head), of(&[("a", None)]));
        let small = Seen::with_limit(repo.file.clone(), 16);
        let files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let err = small
            .mark(&repo.path(), &head, &files, &["a".into()], true)
            .unwrap_err();
        assert_eq!(err.to_string(), "seen.json would be over 16 bytes");
    }

    #[test]
    fn the_others_counts_are_of_their_seen_files_against_the_same_base() {
        let repo = Repo::new();
        let head = repo.head();
        let fork = changes::head(&repo.dir).unwrap();
        repo.write("a", "a2");
        repo.write("b", "b2");
        repo.write("c", "new");
        let branch = Against {
            commit: Some(fork),
            base: DiffBase::Branch,
            ..repo.head()
        };
        mark_as(&repo, Person::Guest("bob"), &["a", "b"], true);
        mark_as(&repo, Person::Guest("carol"), &["c"], true);
        mark_as(&repo, Person::Guest("gus"), &["b"], true);
        mark_as(&repo, Person::Owner, &["a", "b", "c"], true);
        // Dave's marks are of another base: not counted here.
        let files = changes::list(
            &repo.dir,
            branch.commit.as_deref(),
            &crate::git::FiltersOff::NONE,
        )
        .unwrap()
        .files;
        let path = repo.path();
        let dave = Person::Guest("dave");
        (repo.seen)
            .mark_for(dave, &path, &branch, &files, &["a".into()], true)
            .unwrap();
        // Bob's "b" changed since he saw it: not counted, and his own mark says so.
        repo.write("b", "b3");
        let asker = |person, others| Asker {
            seen: &repo.seen,
            person,
            others,
            listed: None,
        };
        let count = |name: &str, count, noise| SeenBy {
            name: name.to_owned(),
            count,
            noise,
        };
        let mut files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let others = vec![
            (Person::Owner, "alice"),
            (Person::Guest("carol"), "carol"),
            (Person::Guest("dave"), "dave"),
            (Person::Guest("erin"), "erin"),
            (Person::Guest("gus"), "gus"),
        ];
        let bob = asker(Person::Guest("bob"), others);
        // Of those they saw, the ones that hold nothing to read are told apart (37.14).
        files[0].class = FileClass::Generated;
        let seen_by = (repo.seen).apply_with(&bob, &path, &head, &mut files);
        // The most first; dave and erin have none here, gus none as it is now.
        assert_eq!(seen_by, [count("alice", 2, 1), count("carol", 1, 0)]);
        let marks: Vec<_> = files.iter().map(|f| f.seen).collect();
        assert_eq!(marks, [Some(Marked), Some(Changed), None]);
        // With no marks of anyone's in the list, none are named.
        let mut none = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let nobody = asker(Person::Guest("erin"), vec![(Person::Guest("zed"), "zed")]);
        let named = (repo.seen).apply_with(&nobody, &path, &head, &mut none);
        assert!(named.is_empty());
        assert!(none.iter().all(|f| f.seen.is_none()));
        // At most eight are named, ties by name.
        let logins: Vec<String> = (0..10).map(|i| format!("p{i}")).collect();
        for login in &logins {
            mark_as(&repo, Person::Guest(login), &["a"], true);
        }
        let many = (logins.iter())
            .map(|l| (Person::Guest(l), l.as_str()))
            .collect();
        let mut files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let owner = asker(Person::Owner, many);
        let seen_by = (repo.seen).apply_with(&owner, &path, &head, &mut files);
        let names: Vec<&str> = seen_by.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["p0", "p1", "p2", "p3", "p4", "p5", "p6", "p7"]);
        // A plain `Seen` asks as the owner, with no one else's counts.
        let plain: Asker = (&repo.seen).into();
        assert_eq!(plain.person, Person::Owner);
        assert!(plain.others.is_empty());
    }

    #[test]
    fn a_marking_asks_as_its_person_counting_everyone_else() {
        let seen = Seen::new(PathBuf::from("/nowhere/seen.json"));
        let people = vec!["bob".to_owned(), "carol".to_owned()];
        let bob = Marking {
            guest: Some("bob".into()),
            owner: "alice".into(),
            people: people.clone(),
        };
        let listed = Listing(Vec::new());
        let asker = bob.asker(&seen, &listed);
        assert_eq!(asker.person, Person::Guest("bob"));
        let others = [(Person::Owner, "alice"), (Person::Guest("carol"), "carol")];
        assert_eq!(asker.others, others);
        let owner = Marking {
            guest: None,
            owner: "alice".into(),
            people,
        };
        let asker = owner.asker(&seen, &listed);
        assert_eq!(asker.person, Person::Owner);
        let others = [
            (Person::Guest("bob"), "bob"),
            (Person::Guest("carol"), "carol"),
        ];
        assert_eq!(asker.others, others);
    }

    #[test]
    fn only_the_people_on_the_list_keep_or_make_marks() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        mark_as(&repo, Person::Guest("bob"), &["a"], true);
        mark_as(&repo, Person::Guest("carol"), &["a"], true);
        let files = changes::list(&repo.dir, None, &crate::git::FiltersOff::NONE)
            .unwrap()
            .files;
        let path = repo.path();
        let a = ["a".to_owned()];
        // Bob is no longer on the list: his change is refused, nothing of it kept.
        let listed = Listing(vec!["carol".to_owned()]);
        let refused = (repo.seen)
            .mark_listed(
                (Person::Guest("bob"), Some(&listed)),
                &path,
                &head,
                &files,
                Asked::from((&a[..], false)),
            )
            .unwrap_err();
        assert_eq!(refused.to_string(), "bob is no longer on the Sharing list");
        assert_eq!(marks_of(&repo, Person::Guest("bob"), &head), [Some(Marked)]);
        // Anyone's change prunes those not on it: the owner's here.
        (repo.seen)
            .mark_listed(
                (Person::Owner, Some(&listed)),
                &path,
                &head,
                &files,
                Asked::from((&a[..], true)),
            )
            .unwrap();
        assert_eq!(marks_of(&repo, Person::Guest("bob"), &head), [None]);
        assert_eq!(
            marks_of(&repo, Person::Guest("carol"), &head),
            [Some(Marked)]
        );
        assert_eq!(marks_of(&repo, Person::Owner, &head), [Some(Marked)]);
        // A marking's asker reads the list as it writes, not as it was made (29.18): carol,
        // listed when her request came, taken off before its marking is written, marks nothing.
        let marking = Marking {
            guest: Some("carol".into()),
            owner: "alice".into(),
            people: vec!["carol".into()],
        };
        let now = Counted::default();
        let asker = marking.asker(&repo.seen, &now);
        assert_eq!(now.0.load(std::sync::atomic::Ordering::Relaxed), 0);
        let refused = (repo.seen)
            .mark_listed(
                (asker.person, asker.listed),
                &path,
                &head,
                &files,
                Asked::from((&a[..], false)),
            )
            .unwrap_err();
        assert_eq!(
            refused.to_string(),
            "carol is no longer on the Sharing list"
        );
        assert_eq!(now.0.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(
            marks_of(&repo, Person::Guest("carol"), &head),
            [Some(Marked)]
        );
    }
    /// The files offered "Since I saw it" against `against`.
    fn offered(repo: &Repo, against: &Against) -> Vec<String> {
        let files = repo.listed(against).into_iter();
        files.filter(|f| f.since_seen).map(|f| f.path).collect()
    }

    /// The text of `path` as the owner saw it.
    fn text(repo: &Repo, against: &Against, path: &str) -> Option<String> {
        let text = repo.seen.text(&repo.path(), against, path)?;
        Some(String::from_utf8(text).unwrap())
    }

    /// How many texts are kept.
    fn kept(repo: &Repo) -> usize {
        std::fs::read_dir(repo.file.with_file_name("seen")).map_or(0, Iterator::count)
    }

    #[test]
    fn a_file_changed_since_the_owner_saw_it_is_offered_its_text_of_then() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2\r\n");
        repo.write("new", "one\n");
        repo.write("b", "b2");
        repo.mark(&head, &["a", "new"], true);
        // Seen as it is: nothing to offer. `b` was never seen.
        assert_eq!(offered(&repo, &head), [""; 0]);
        repo.write("a", "a3\n");
        repo.write("new", "one\ntwo\n");
        repo.write("b", "b3");
        assert_eq!(offered(&repo, &head), ["a", "new"]);
        assert_eq!(text(&repo, &head, "a").unwrap(), "a2\r\n");
        assert_eq!(text(&repo, &head, "new").unwrap(), "one\n");
        assert_eq!(text(&repo, &head, "b"), None);
        // Marked again: the text kept is the one seen now, and the one before goes.
        repo.mark(&head, &["a"], true);
        assert_eq!(offered(&repo, &head), ["new"]);
        assert_eq!(text(&repo, &head, "a").unwrap(), "a3\n");
        assert_eq!(kept(&repo), 2);
        // Not seen any more: nor is its text kept.
        repo.mark(&head, &["new"], false);
        assert_eq!(text(&repo, &head, "new"), None);
        assert_eq!(kept(&repo), 1);
        // A text that is gone is not offered.
        repo.write("a", "a4");
        assert_eq!(offered(&repo, &head), ["a"]);
        std::fs::remove_dir_all(repo.file.with_file_name("seen")).unwrap();
        assert_eq!(offered(&repo, &head), [""; 0]);
        assert_eq!(repo.marks(&head)[0].1, Some(Changed));
        assert_eq!(text(&repo, &head, "a"), None);
    }

    #[test]
    fn a_file_deleted_committed_or_back_since_it_was_seen() {
        let repo = Repo::new();
        let head = repo.head();
        let fork = changes::head(&repo.dir).unwrap();
        repo.write("a", "a2");
        repo.write("b", "b2");
        repo.mark(&head, &["a", "b"], true);
        // Deleted: all of what was seen is gone.
        std::fs::remove_file(repo.dir.join("a")).unwrap();
        assert_eq!(offered(&repo, &head), ["a"]);
        assert_eq!(text(&repo, &head, "a").unwrap(), "a2");
        // Seen deleted, then back: nothing was seen to compare with.
        repo.mark(&head, &["a"], true);
        repo.write("a", "a5");
        assert_eq!(repo.marks(&head)[0].1, Some(Changed));
        assert_eq!(offered(&repo, &head), [""; 0]);
        assert_eq!(text(&repo, &head, "a"), None);
        // Committed and changed again: with what was seen, not with the commit.
        run(&repo.dir, &["commit", "-q", "-am", "work"]);
        repo.write("b", "b3");
        assert_eq!(offered(&repo, &head), ["b"]);
        assert_eq!(text(&repo, &head, "b").unwrap(), "b2");
        // The same text against another commit is changed, with nothing new to read in it.
        repo.mark(&head, &["b"], true);
        run(&repo.dir, &["commit", "-q", "--allow-empty", "-m", "x"]);
        run(&repo.dir, &["reset", "-q", "--soft", &fork]);
        run(&repo.dir, &["reset", "-q"]);
        let marks = repo.marks(&head);
        assert!(
            marks.contains(&("b".to_owned(), Some(Changed))),
            "{marks:?}"
        );
        assert_eq!(offered(&repo, &head), [""; 0]);
        // Under another base, its own marks, so no offer; back, the offer again.
        repo.write("b", "b4");
        let branch = Against {
            commit: Some(fork),
            base: DiffBase::Branch,
            ..repo.head()
        };
        assert_eq!(offered(&repo, &branch), [""; 0]);
        assert_eq!(text(&repo, &branch, "b"), None);
        assert_eq!(offered(&repo, &head), ["b"]);
    }

    #[test]
    fn a_file_renamed_since_it_was_seen_is_changed_with_its_text_kept() {
        let repo = Repo::new();
        let head = repo.head();
        let long = "line\n".repeat(20);
        for name in ["a", "b"] {
            repo.write(name, &long);
        }
        run(&repo.dir, &["add", "."]);
        run(&repo.dir, &["commit", "-q", "-m", "long"]);
        let seen = format!("{long}seen\n");
        repo.write("a", &seen);
        repo.mark(&head, &["a"], true);
        run(&repo.dir, &["add", "a"]);
        run(&repo.dir, &["mv", "a", "z"]);
        // Only renamed: changed since seen, with the same text.
        assert_eq!(repo.marks(&head), of(&[("z", Some(Changed))]));
        assert_eq!(offered(&repo, &head), [""; 0]);
        repo.write("z", &format!("{seen}more\n"));
        assert_eq!(offered(&repo, &head), ["z"]);
        assert_eq!(text(&repo, &head, "z").unwrap(), seen);
        // Another file marked meanwhile leaves its mark.
        repo.write("b", "b2");
        repo.mark(&head, &["b"], true);
        assert_eq!(offered(&repo, &head), ["z"]);
        // Another file at the old path has the mark there, and the renamed one none.
        repo.write("a", "back");
        let marks = repo.marks(&head);
        assert_eq!(marks[0], ("a".to_owned(), Some(Changed)));
        assert_eq!(marks[2], ("z".to_owned(), None));
        std::fs::remove_file(repo.dir.join("a")).unwrap();
        // Unmarked, or marked, at its new path: nothing of it stays at the old one.
        repo.mark(&head, &["z"], false);
        assert_eq!(repo.marks(&head)[1], ("z".to_owned(), None));
        repo.mark(&head, &["z"], true);
        assert_eq!(repo.marks(&head)[1], ("z".to_owned(), Some(Marked)));
        let marks = json(&repo)[repo.path()]["owner"]["head"].clone();
        let paths: Vec<&String> = marks.as_object().unwrap().keys().collect();
        assert_eq!(paths, ["b", "z"]);
        // A repository git cannot read tells no rename.
        let broken = Against {
            dir: repo.dir.join("nope"),
            ..repo.head()
        };
        assert_eq!(renamed_from(&broken, "z"), None);
        assert_eq!(renamed_from(&head, "b"), None);
        assert_eq!(renamed_from(&head, "nope"), None);
        assert_eq!(renamed_from(&head, "z").unwrap(), "a");
    }

    #[test]
    fn a_file_renamed_and_mostly_rewritten_is_offered_and_told_the_text_it_was_seen_with() {
        let repo = Repo::new();
        let head = repo.head();
        let long = "line\n".repeat(20);
        repo.write("a", &long);
        run(&repo.dir, &["commit", "-q", "-am", "long"]);
        let seen = format!("{long}seen\n");
        repo.write("a", &seen);
        repo.mark(&head, &["a"], true);
        run(&repo.dir, &["mv", "a", "z"]);
        // `git diff HEAD` sees another file by now; the index, and so the list, a rename.
        repo.write("z", &"other\n".repeat(200));
        assert_eq!(repo.listed(&head)[0].old_path.as_deref(), Some("a"));
        assert_eq!(offered(&repo, &head), ["z"]);
        assert_eq!(text(&repo, &head, "z"), Some(seen));
    }

    /// Marks `path` as seen by `person` as it was shown at `shown`: the file not marked, if any.
    fn mark_shown(repo: &Repo, person: Person<'_>, path: &str, shown: &str) -> Option<String> {
        let head = repo.head();
        let files = repo.listed(&head);
        let asked = Asked {
            paths: &[path.to_owned()],
            seen: true,
            shown: Some(shown),
        };
        let marked = (repo.seen).mark_listed((person, None), &repo.path(), &head, &files, asked);
        marked.unwrap()
    }

    #[test]
    fn a_file_is_marked_only_as_it_was_shown() {
        let repo = Repo::new();
        let head = repo.head();
        let version = |text: &str| file::version(text.as_bytes());
        repo.write("a", "a2");
        let not = Some("a".to_owned());
        for person in [Person::Owner, Person::Guest("bob")] {
            // Shown before the last edit, or as gone: neither marked nor kept.
            assert_eq!(mark_shown(&repo, person, "a", &version("a1")), not);
            assert_eq!(mark_shown(&repo, person, "a", ""), not);
            assert!(!repo.file.exists());
            assert_eq!(kept(&repo), 0);
        }
        assert_eq!(mark_shown(&repo, Person::Owner, "a", &version("a2")), None);
        assert_eq!(repo.marks(&head)[0].1, Some(Marked));
        assert_eq!(text(&repo, &head, "a").unwrap(), "a2");
        // The mark there stays when a later one is refused, with its text.
        repo.write("a", "a3");
        assert_eq!(mark_shown(&repo, Person::Owner, "a", &version("a2")), not);
        assert_eq!(repo.marks(&head)[0].1, Some(Changed));
        assert_eq!(text(&repo, &head, "a").unwrap(), "a2");
        // Deleted: only as gone.
        std::fs::remove_file(repo.dir.join("a")).unwrap();
        assert_eq!(mark_shown(&repo, Person::Owner, "a", &version("a3")), not);
        assert_eq!(mark_shown(&repo, Person::Owner, "a", ""), None);
        assert_eq!(repo.marks(&head)[0].1, Some(Marked));
        // Unmarked, whatever was shown.
        let asked = Asked {
            paths: &["a".to_owned()],
            seen: false,
            shown: Some("old"),
        };
        let files = repo.listed(&head);
        let owner = (Person::Owner, None);
        let marked = (repo.seen).mark_listed(owner, &repo.path(), &head, &files, asked);
        assert_eq!(marked.unwrap(), None);
        assert_eq!(repo.marks(&head)[0].1, None);
    }

    #[test]
    fn one_file_alone_is_marked_as_it_was_shown() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        let files = repo.listed(&head);
        let shown = file::version(b"a2");
        let owner = (Person::Owner, None);
        for paths in [&[][..], &["a".to_owned(), "a".to_owned()]] {
            let asked = Asked {
                paths,
                seen: true,
                shown: Some(&shown),
            };
            let marked = (repo.seen).mark_listed(owner, &repo.path(), &head, &files, asked);
            let refused = marked.unwrap_err().to_string();
            assert_eq!(refused, "only one file is marked as it was shown");
        }
        assert!(!repo.file.exists());
        assert_eq!(mark_shown(&repo, Person::Owner, "a", &shown), None);
        // Not in the list: nothing to mark, nor to say.
        assert_eq!(mark_shown(&repo, Person::Owner, "nope", &shown), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_nothing_is_marked_as_the_gone_file_it_shows_as() {
        let repo = Repo::new();
        std::fs::remove_file(repo.dir.join("a")).unwrap();
        std::os::unix::fs::symlink("nowhere", repo.dir.join("a")).unwrap();
        assert_eq!(mark_shown(&repo, Person::Owner, "a", ""), None);
        assert_eq!(repo.marks(&repo.head())[0].1, Some(Marked));
    }

    #[test]
    fn a_file_renamed_since_an_agent_s_turn_is_told_the_text_it_was_seen_with() {
        let repo = Repo::new();
        let long = "line\n".repeat(20);
        repo.write("a", &long);
        run(&repo.dir, &["commit", "-q", "-am", "long"]);
        let snapshots = crate::snapshot::Snapshots::new(repo.file.with_file_name("snapshots"));
        snapshots.take(&repo.dir, &repo.path(), "s", 1).unwrap();
        let turn = Against {
            base: DiffBase::Turn {
                session: "s".into(),
            },
            since: Some(snapshots.since(&repo.dir, &repo.path(), "s").unwrap()),
            ..repo.head()
        };
        let seen = format!("{long}seen\n");
        repo.write("a", &seen);
        repo.mark(&turn, &["a"], true);
        run(&repo.dir, &["mv", "a", "z"]);
        repo.write("z", &format!("{seen}more\n"));
        // Changed too, and listed before it: not taken for the renamed one.
        repo.write("b", "b2");
        assert_eq!(text(&repo, &turn, "z"), Some(seen));
        assert_eq!(text(&repo, &turn, "b"), None);
    }

    #[test]
    fn what_a_mark_names_is_what_was_shown() {
        let repo = Repo::new();
        let dir = &repo.dir;
        repo.write("a", "a2");
        let shown = file::version(b"a2");
        let id = hash(dir, &["a"]).unwrap().remove(0);
        let is = |disk: &str, path: &str, shown: &str| {
            as_shown(dir, path, shown, Some(&format!("x {disk}")))
        };
        assert!(is(&id, "a", &shown));
        // Read as another text, or as gone, just before: not what was shown.
        assert!(!is(&"0".repeat(40), "a", &shown));
        assert!(!is(NONE, "a", &shown));
        assert!(!as_shown(dir, "a", &shown, None));
        // One git is not asked about (a link, an odd name): by its text alone.
        assert!(is("link:a", "a", &shown));
        assert!(!is("link:a", "a", "other"));
        assert!(is(NONE, "gone", ""));
        assert!(!is(NONE, "gone", &shown));
        assert!(!is(&id, "gone", ""));
        // A link to nothing is shown as gone.
        assert!(is("link:nowhere", "gone", ""));
        assert!(!is("link:nowhere", "gone", &shown));
        // Too large to be shown by now, or outside the worktree.
        repo.write("large", &"a".repeat(1_048_577));
        assert!(!is(&id, "large", &shown));
        assert!(!is(&id, "../r/a", &shown));
    }

    #[test]
    fn what_cannot_be_compared_is_not_offered() {
        let repo = Repo::new();
        let head = repo.head();
        let binary = |name: &str| std::fs::write(repo.dir.join(name), b"\0\x01").unwrap();
        binary("binary");
        repo.write("large", &"a".repeat(1_048_577));
        repo.write("text", "text");
        #[cfg(unix)]
        std::os::unix::fs::symlink("a", repo.dir.join("link")).unwrap();
        repo.mark(&head, &["binary", "large", "text", "link"], true);
        assert_eq!(kept(&repo), 1);
        repo.write("binary", "now text");
        repo.write("large", "now small");
        #[cfg(unix)]
        {
            std::fs::remove_file(repo.dir.join("link")).unwrap();
            repo.write("link", "now a file");
        }
        // Now too large for git to be asked its id.
        let text = std::fs::File::options()
            .write(true)
            .open(repo.dir.join("text"))
            .unwrap();
        text.set_len(HASH_LIMIT + 1).unwrap();
        let marks = repo.marks(&head);
        assert!(marks.iter().all(|(_, m)| *m == Some(Changed)), "{marks:?}");
        assert_eq!(offered(&repo, &head), [""; 0]);
        // Back to a text the viewer shows, it is offered.
        text.set_len(2).unwrap();
        assert_eq!(offered(&repo, &head), ["text"]);
    }

    #[test]
    fn a_teammate_s_mark_keeps_no_text_and_is_offered_none() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        let bob = Person::Guest("bob");
        mark_as(&repo, bob, &["a"], true);
        assert_eq!(kept(&repo), 0);
        repo.mark(&head, &["a"], true);
        repo.write("a", "a3");
        let mut files = repo.listed(&head);
        assert!(files[0].since_seen);
        files[0].since_seen = false;
        repo.seen.apply_for(bob, &repo.path(), &head, &mut files);
        assert_eq!(files[0].seen, Some(Changed));
        assert!(!files[0].since_seen);
    }

    #[test]
    fn a_file_written_while_it_is_marked_keeps_the_text_its_mark_names() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "0\n");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 1..=300 {
                    let text = format!("{n}\n").repeat(n);
                    let next = repo.dir.with_extension("next");
                    std::fs::write(&next, text).unwrap();
                    // Windows refuses it while the marking reads the file: tried again.
                    let moved = (0..100_000).any(|_| {
                        std::thread::yield_now();
                        std::fs::rename(&next, repo.dir.join("a")).is_ok()
                    });
                    assert!(moved);
                }
            });
            for _ in 0..8 {
                repo.mark(&head, &["a"], true);
                // One whole text it had, checked to be the one its mark names.
                let text = text(&repo, &head, "a").unwrap();
                let n: usize = text.lines().next().unwrap().parse().unwrap();
                assert_eq!(text, format!("{n}\n").repeat(n.max(1)));
            }
        });
        assert_eq!(kept(&repo), 1);
    }

    #[test]
    fn five_thousand_files_are_marked_with_their_texts_at_once() {
        let repo = Repo::new();
        let head = repo.head();
        let names: Vec<String> = (0..5000).map(|n| format!("f{n:04}")).collect();
        for name in &names {
            repo.write(name, &format!("{name}\n"));
        }
        let paths: Vec<&str> = names.iter().map(String::as_str).collect();
        repo.mark(&head, &paths, true);
        assert_eq!(kept(&repo), 5000);
        repo.write("f4999", "more\n");
        assert_eq!(offered(&repo, &head), ["f4999"]);
        assert_eq!(text(&repo, &head, "f4999").unwrap(), "f4999\n");
    }

    #[test]
    fn a_marking_whose_texts_cannot_be_kept_still_marks() {
        let repo = Repo::new();
        let head = repo.head();
        // A file where the texts' folder would be.
        std::fs::create_dir_all(repo.file.parent().unwrap()).unwrap();
        std::fs::write(repo.file.with_file_name("seen"), "").unwrap();
        repo.write("a", "a2");
        repo.mark(&head, &["a"], true);
        assert_eq!(repo.marks(&head)[0].1, Some(Marked));
        repo.write("a", "a3");
        assert_eq!(repo.marks(&head)[0].1, Some(Changed));
        assert_eq!(offered(&repo, &head), [""; 0]);
    }

    #[test]
    fn texts_go_with_their_worktree_and_never_while_the_marks_are_unknown() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        repo.mark(&head, &["a"], true);
        let marks = std::fs::read(&repo.file).unwrap();
        // Marks that cannot be read, or a later Hive's: what they name is not known.
        std::fs::write(&repo.file, "{").unwrap();
        repo.seen.sweep();
        assert_eq!(kept(&repo), 1);
        let mut later = serde_json::from_slice::<serde_json::Value>(&marks).unwrap();
        later["/elsewhere"] = serde_json::json!({ "v": 3 });
        std::fs::write(&repo.file, later.to_string()).unwrap();
        repo.seen.sweep();
        assert_eq!(kept(&repo), 1);
        std::fs::write(&repo.file, &marks).unwrap();
        repo.seen.forget(&["/other".into()]).unwrap();
        assert_eq!(kept(&repo), 1);
        repo.seen.forget(&[repo.path()]).unwrap();
        assert_eq!(kept(&repo), 0);
        // A worktree removed outside Hive: at the next start, though its marks are still there.
        repo.mark(&head, &["a"], true);
        std::fs::rename(&repo.dir, repo.dir.with_extension("gone")).unwrap();
        assert_eq!(kept(&repo), 1);
        repo.seen.sweep();
        assert_eq!(kept(&repo), 0);
        // No marks file at all.
        std::fs::remove_file(&repo.file).unwrap();
        std::fs::write(repo.file.with_file_name("seen").join("copy-0"), "x").unwrap();
        repo.seen.sweep();
        assert_eq!(kept(&repo), 0);
    }

    #[test]
    fn a_clean_up_waits_for_a_marking_under_way() {
        let repo = Repo::new();
        let head = repo.head();
        repo.write("a", "a2");
        let files = repo.listed(&head);
        let chosen: Vec<&ChangedFile> = files.iter().collect();
        std::thread::scope(|scope| {
            // As a marking: its text is kept, its mark not saved yet.
            let held = repo.seen.texts.hold();
            let read = |paths: &[&str]| held.keep(&repo.dir, paths);
            let now = identities(&head, &chosen, &read).unwrap();
            let cleaning = scope.spawn(|| repo.seen.sweep());
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert!(!cleaning.is_finished());
            assert_eq!(kept(&repo), 1);
            let path = repo.path();
            let saved =
                (repo.seen).save((Person::Owner, None), (&path, &head), &files, &chosen, &now);
            saved.unwrap();
            drop(held);
            cleaning.join().unwrap();
        });
        assert_eq!(text(&repo, &head, "a").unwrap(), "a2");
    }
}

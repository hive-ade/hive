//! `@name` mentions in review comments (29.17, `docs/spike/multiplayer.md` §7): which people a
//! comment's body names ([`parse`]), and the mentions kept for each person
//! ([`Mentions`], `<data>/hive/mentions.json`, `0600`, written atomically, at most
//! [`MENTIONS_MOST`] per person and [`FILE_LIMIT`] bytes in all).
//!
//! A mention is `@` at the start of the body or after a character that is not a word's
//! (a letter, a digit or `_`), followed by a person's login, or by their display name when it
//! has no space, is no one else's (letter case aside) and is not someone else's login; the name
//! ends where a name's characters (letters, digits, `_`, `-`) end. Unknown names stay text.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::check_login;
use hive_protocol::multiplayer::{MENTIONS_MOST, Mention};
use serde::{Deserialize, Serialize};

use crate::wrapper::write_atomic;

/// The most people one comment mentions; later names stay text.
pub const PER_COMMENT: usize = 8;
/// Largest mentions file.
pub const FILE_LIMIT: u64 = 256 << 10; // 256 KiB
/// How long a mention an edit took away is remembered: named again by its comment within it,
/// it comes back as it was, by its id (so the app does not alert again), unread.
pub const AGAIN: Duration = Duration::from_secs(600);
/// The most of those remembered at once; the oldest goes first.
const AGAIN_MOST: usize = 256;

/// The logins `body` mentions, in the order first named, at most [`PER_COMMENT`], never its
/// `author`'s. `people` are who may be named: each one's login and display name (the Sharing
/// list's, and the owner's).
pub fn parse(body: &str, people: &[(&str, &str)], author: &str) -> Vec<String> {
    let names = names(people);
    let mut found: Vec<String> = Vec::new();
    let mut before: Option<char> = None;
    for (at, c) in body.char_indices() {
        let starts = c == '@' && !before.is_some_and(is_word);
        before = Some(c);
        if !starts {
            continue;
        }
        let Some(login) = named(&body[at + 1..], &names) else {
            continue;
        };
        if login != author && !found.iter().any(|f| f == login) {
            found.push(login.to_owned());
            if found.len() == PER_COMMENT {
                break;
            }
        }
    }
    found
}

/// A name a mention may use, and whose login it is.
struct Name<'a> {
    /// A login as is; a display name lowercased.
    text: String,
    login: &'a str,
    /// A display name: matched letter case aside.
    display: bool,
}

/// What `people` may be named by: each person whose login is valid ([`check_login`]; any
/// other, the owner's on a directory-backed host say, is never mentioned), by their login and
/// by their display name when it has no space, is no one else's (letter case aside) and is not
/// another person's login.
fn names<'a>(people: &[(&'a str, &'a str)]) -> Vec<Name<'a>> {
    let mut names = Vec::new();
    for &(login, display) in people {
        if check_login(login).is_err() {
            continue;
        }
        names.push(Name {
            text: login.to_owned(),
            login,
            display: false,
        });
        let lower = display.trim().to_lowercase();
        let spaceless = !lower.is_empty() && !lower.chars().any(char::is_whitespace);
        let theirs = |(other, shown): &(&str, &str)| {
            let same = shown.trim().to_lowercase() == lower || other.to_lowercase() == lower;
            *other != login && same && check_login(other).is_ok()
        };
        if spaceless && !people.iter().any(theirs) {
            names.push(Name {
                text: lower,
                login,
                display: true,
            });
        }
    }
    names
}

/// The login of the longest of `names` that `rest` starts with and that ends there.
fn named<'a>(rest: &str, names: &[Name<'a>]) -> Option<&'a str> {
    let ending = names.iter().filter_map(|name| {
        let len = prefix(rest, name)?;
        let ends = !rest[len..].chars().next().is_some_and(is_name);
        ends.then_some((len, name.login))
    });
    ending.max_by_key(|(len, _)| *len).map(|(_, login)| login)
}

/// How many bytes of `rest` `name` takes when `rest` starts with it.
fn prefix(rest: &str, name: &Name<'_>) -> Option<usize> {
    if !name.display {
        return rest.starts_with(&name.text).then_some(name.text.len());
    }
    let count = name.text.chars().count();
    let len = rest
        .char_indices()
        .nth(count)
        .map_or(rest.len(), |(at, _)| at);
    let taken = &rest[..len];
    (taken.chars().count() == count && taken.to_lowercase() == name.text).then_some(len)
}

/// A character of a word: an `@` after one is not a mention (`a@b.c`).
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A character of a name: a mention's name ends before the first that is not one.
fn is_name(c: char) -> bool {
    is_word(c) || c == '-'
}

/// A comment that may mention people: where it is and who wrote it when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Commented<'a> {
    pub worktree: &'a str,
    /// Its id in its worktree.
    pub id: u64,
    /// Its file and first line now.
    pub file: &'a str,
    pub line: u32,
    /// Its author's login, and when it was written or edited.
    pub by: &'a str,
    pub ms: u64,
}

/// The mentions file's content.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    /// The last id given.
    next: u64,
    /// By login: their mentions, oldest first.
    people: BTreeMap<String, Vec<Mention>>,
}

/// The mentions kept for every person.
pub struct Mentions {
    file: PathBuf,
    limit: u64,
    kept: Mutex<Kept>,
    /// The mentions an edit took away within [`AGAIN`], when, by person, worktree and comment.
    taken: Mutex<Vec<(Instant, String, Mention)>>,
}

impl Mentions {
    /// Reads `file`; a missing one is no mentions, an unreadable, invalid, oversized or
    /// inconsistent one ([`check`]) is moved aside to `mentions.json.corrupt` with a warning,
    /// and none are kept.
    pub fn load(file: PathBuf) -> Self {
        Self::with_limit(file, FILE_LIMIT)
    }

    /// As [`Mentions::load`], with a file of at most `limit` bytes.
    pub fn with_limit(file: PathBuf, limit: u64) -> Self {
        let read = std::fs::File::open(&file)
            .and_then(|mut f| crate::git::read_limited(&mut f, limit))
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::other))
            .and_then(|kept: Kept| check(valid(kept)).map_err(io::Error::other));
        let kept = match read {
            Ok(kept) => kept,
            Err(err) => {
                if err.kind() != io::ErrorKind::NotFound {
                    let aside = file.with_extension("json.corrupt");
                    let moved =
                        std::fs::rename(&file, &aside).map(|()| aside.display().to_string());
                    let moved = moved.unwrap_or_else(|err| format!("nowhere ({err})"));
                    eprintln!(
                        "hive: warning: {} is ignored, moved to {moved}: {err}",
                        file.display()
                    );
                }
                Kept::default()
            }
        };
        Self {
            file,
            limit,
            kept: Mutex::new(kept),
            taken: Mutex::default(),
        }
    }

    /// Whether no one has a mention.
    pub fn is_empty(&self) -> bool {
        self.lock().people.is_empty()
    }

    /// `login`'s mentions, oldest first.
    pub fn list(&self, login: &str) -> Vec<Mention> {
        self.lock().people.get(login).cloned().unwrap_or_default()
    }

    /// Sets who `comment` mentions: `logins` (from [`parse`]; none for a comment deleted).
    /// Those it no longer names lose its mention, those it names anew get one, the others keep
    /// theirs as it was. The people whose mentions changed, to tell them.
    pub fn set(&self, comment: &Commented<'_>, logins: &[String]) -> io::Result<Vec<String>> {
        self.set_at(comment, logins, Instant::now())
    }

    /// [`Mentions::set`] at `now`: a person named again by a comment whose mention of them was
    /// taken away within [`AGAIN`] before gets that one back (its id), unread.
    pub fn set_at(
        &self,
        comment: &Commented<'_>,
        logins: &[String],
        now: Instant,
    ) -> io::Result<Vec<String>> {
        for login in logins {
            check_login(login).map_err(io::Error::other)?;
        }
        let mut kept = self.lock();
        let mut next = kept.clone();
        let of = |m: &Mention| m.worktree == comment.worktree && m.comment == comment.id;
        let mut held = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        // Changed only once the file is saved.
        let mut taken = held.clone();
        taken.retain(|(at, ..)| now.saturating_duration_since(*at) < AGAIN);
        let mut changed = Vec::new();
        for (login, list) in &mut next.people {
            let before = list.len();
            if !logins.contains(login) {
                let gone = list.iter().filter(|m| of(m));
                let gone: Vec<_> = gone.map(|m| (now, login.clone(), m.clone())).collect();
                taken.extend(gone);
                list.retain(|m| !of(m));
            }
            if list.len() != before {
                changed.push(login.clone());
            }
        }
        for login in logins {
            let list = next.people.entry(login.clone()).or_default();
            if list.iter().any(of) {
                continue;
            }
            let again = taken.iter().position(|(_, who, m)| who == login && of(m));
            if let Some(at) = again {
                let (_, _, mention) = taken.remove(at);
                // In its place among the oldest first (ids only grow).
                list.push(Mention {
                    read: false,
                    ..mention
                });
                list.sort_by_key(|m| m.id.parse::<u64>().unwrap_or(0));
                if list.len() > MENTIONS_MOST {
                    drop_oldest(list);
                }
                changed.push(login.clone());
                continue;
            }
            next.next = next
                .next
                .checked_add(1)
                .ok_or_else(|| io::Error::other("no mention ids are left"))?;
            list.push(Mention {
                id: next.next.to_string(),
                worktree: comment.worktree.to_owned(),
                comment: comment.id,
                file: comment.file.to_owned(),
                line: comment.line,
                by: comment.by.to_owned(),
                ms: comment.ms,
                read: false,
                quiet: false,
            });
            if list.len() > MENTIONS_MOST {
                drop_oldest(list);
            }
            changed.push(login.clone());
        }
        let over = taken.len().saturating_sub(AGAIN_MOST);
        taken.drain(..over);
        if changed.is_empty() {
            *held = taken;
            return Ok(changed);
        }
        self.save(&mut kept, next)?;
        *held = taken;
        changed.sort();
        changed.dedup();
        Ok(changed)
    }

    /// Marks `login`'s mention `id` read: whether it was there unread.
    pub fn read(&self, login: &str, id: &str) -> io::Result<bool> {
        let mut kept = self.lock();
        let mut next = kept.clone();
        let unread = next
            .people
            .get_mut(login)
            .and_then(|list| list.iter_mut().find(|m| m.id == id && !m.read));
        let Some(mention) = unread else {
            return Ok(false);
        };
        mention.read = true;
        self.save(&mut kept, next)?;
        Ok(true)
    }

    /// Drops the mentions of the people `gone` says (removed from the Sharing list) and of the
    /// worktrees it says (forgotten, or in a space no longer shared): the people who lost some,
    /// to tell them.
    pub fn forget(&self, gone: impl Fn(&str, &Mention) -> bool) -> io::Result<Vec<String>> {
        let mut kept = self.lock();
        let mut next = kept.clone();
        let mut changed = Vec::new();
        for (login, list) in &mut next.people {
            let before = list.len();
            list.retain(|m| !gone(login, m));
            if list.len() != before {
                changed.push(login.clone());
            }
        }
        if changed.is_empty() {
            return Ok(changed);
        }
        self.save(&mut kept, next)?;
        Ok(changed)
    }

    /// Saves `next` as `kept`, the oldest mentions dropped first while the file is over its
    /// cap (a read one before any unread); nothing changes when it cannot be saved.
    fn save(&self, kept: &mut Kept, mut next: Kept) -> io::Result<()> {
        next.people.retain(|_, list| !list.is_empty());
        // One more turn than there are mentions: the last finds none left to drop.
        let mentions: usize = next.people.values().map(Vec::len).sum();
        for _ in 0..=mentions {
            let json = serde_json::to_vec(&next)?;
            if json.len() as u64 <= self.limit {
                self.file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
                write_atomic(&self.file, &json, 0o600)?;
                *kept = next;
                return Ok(());
            }
            drop_from_most(&mut next);
        }
        Err(io::Error::other(format!(
            "mentions.json would be over {} bytes",
            self.limit
        )))
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Drops a mention of whoever has the most (the first of them by login), so no one's
/// mentions push out another's.
fn drop_from_most(kept: &mut Kept) {
    let most = kept.people.values_mut().rev().max_by_key(|list| list.len());
    let Some(list) = most else {
        return;
    };
    drop_oldest(list);
    kept.people.retain(|_, list| !list.is_empty());
}

/// Drops the oldest of `list`'s mentions, a read one if any.
fn drop_oldest(list: &mut Vec<Mention>) {
    let at = list.iter().position(|m| m.read).unwrap_or(0);
    list.drain(at..list.len().min(at + 1));
}

/// `kept` as read from the file without the people whose login is not one ([`check_login`]),
/// with a warning: theirs alone are dropped.
fn valid(mut kept: Kept) -> Kept {
    kept.people.retain(|login, _| {
        let valid = check_login(login);
        if let Err(why) = &valid {
            eprintln!("hive: warning: mentions.json: dropping the mentions of {login:?}: {why}");
        }
        valid.is_ok()
    });
    kept
}

/// `kept`, as read from the file, when it holds together: every person with at most
/// [`MENTIONS_MOST`] mentions, every id a number up to `next`, given once.
fn check(kept: Kept) -> Result<Kept, String> {
    let mut ids = std::collections::BTreeSet::new();
    for (login, list) in &kept.people {
        if list.len() > MENTIONS_MOST {
            return Err(format!("{login} has more than {MENTIONS_MOST} mentions"));
        }
        for mention in list {
            let id: u64 = mention
                .id
                .parse()
                .map_err(|_| format!("the mention id {:?} is not a number", mention.id))?;
            if id > kept.next {
                return Err(format!("the mention id {id} is past the last one given"));
            }
            if !ids.insert(id) {
                return Err(format!("the mention id {id} is given twice"));
            }
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests;

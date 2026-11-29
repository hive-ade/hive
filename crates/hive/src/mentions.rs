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

use hive_protocol::check_login;
use hive_protocol::multiplayer::{MENTIONS_MOST, Mention};
use serde::{Deserialize, Serialize};

use crate::wrapper::write_atomic;

/// The most people one comment mentions; later names stay text.
pub const PER_COMMENT: usize = 8;
/// Largest mentions file.
pub const FILE_LIMIT: u64 = 256 << 10; // 256 KiB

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

/// What `people` may be named by: each valid login, and each display name that has no space,
/// is no one else's (letter case aside) and is not another person's login.
fn names<'a>(people: &[(&'a str, &'a str)]) -> Vec<Name<'a>> {
    let mut names = Vec::new();
    for &(login, display) in people {
        if check_login(login).is_ok() {
            names.push(Name {
                text: login.to_owned(),
                login,
                display: false,
            });
        }
        let lower = display.trim().to_lowercase();
        let spaceless = !lower.is_empty() && !lower.chars().any(char::is_whitespace);
        let theirs = |(other, shown): &(&str, &str)| {
            let same = shown.trim().to_lowercase() == lower || other.to_lowercase() == lower;
            *other != login && same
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
    let mut best: Option<(usize, &'a str)> = None;
    for name in names {
        let Some(len) = prefix(rest, name) else {
            continue;
        };
        let ends = !rest[len..].chars().next().is_some_and(is_name);
        if ends && best.is_none_or(|(longest, _)| len > longest) {
            best = Some((len, name.login));
        }
    }
    best.map(|(_, login)| login)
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
}

impl Mentions {
    /// Reads `file`; a missing one is no mentions, an unreadable, invalid or oversized one is
    /// moved aside to `mentions.json.corrupt` with a warning, and none are kept.
    pub fn load(file: PathBuf) -> Self {
        Self::with_limit(file, FILE_LIMIT)
    }

    /// As [`Mentions::load`], with a file of at most `limit` bytes.
    pub fn with_limit(file: PathBuf, limit: u64) -> Self {
        let read = std::fs::File::open(&file)
            .and_then(|mut f| crate::git::read_limited(&mut f, limit))
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::other));
        let kept = match read {
            Ok(kept) => kept,
            Err(err) => {
                if err.kind() != io::ErrorKind::NotFound {
                    let aside = file.with_extension("json.corrupt");
                    eprintln!(
                        "hive: warning: ignoring {} ({err}); moved to {}",
                        file.display(),
                        aside.display()
                    );
                    let _ = std::fs::rename(&file, aside);
                }
                Kept::default()
            }
        };
        Self {
            file,
            limit,
            kept: Mutex::new(kept),
        }
    }

    /// `login`'s mentions, oldest first.
    pub fn list(&self, login: &str) -> Vec<Mention> {
        self.lock().people.get(login).cloned().unwrap_or_default()
    }

    /// Sets who the comment `comment` of `worktree`, by `by` at `ms`, mentions: `logins` (from
    /// [`parse`]; none for a comment deleted). Those it no longer names lose its mention, those
    /// it names anew get one, the others keep theirs as it was. The people whose mentions
    /// changed, to tell them.
    pub fn set(
        &self,
        worktree: &str,
        comment: u64,
        (by, ms): (&str, u64),
        logins: &[String],
    ) -> io::Result<Vec<String>> {
        let mut kept = self.lock();
        let mut next = kept.clone();
        let of = |m: &Mention| m.worktree == worktree && m.comment == comment;
        let mut changed = Vec::new();
        for (login, list) in &mut next.people {
            let before = list.len();
            if !logins.contains(login) {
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
            next.next += 1;
            list.push(Mention {
                id: next.next.to_string(),
                worktree: worktree.to_owned(),
                comment,
                by: by.to_owned(),
                ms,
                read: false,
            });
            if list.len() > MENTIONS_MOST {
                let oldest = list.iter().position(|m| m.read).unwrap_or(0);
                list.remove(oldest);
            }
            changed.push(login.clone());
        }
        if changed.is_empty() {
            return Ok(changed);
        }
        self.save(&mut kept, next)?;
        changed.sort();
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
    /// worktrees it says (forgotten, or in a space no longer shared).
    pub fn forget(&self, gone: impl Fn(&str, &Mention) -> bool) -> io::Result<()> {
        let mut kept = self.lock();
        let mut next = kept.clone();
        for (login, list) in &mut next.people {
            list.retain(|m| !gone(login, m));
        }
        next.people.retain(|_, list| !list.is_empty());
        if next == *kept {
            return Ok(());
        }
        self.save(&mut kept, next)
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
            drop_oldest(&mut next);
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

/// Drops the oldest mention of `kept`, a read one if any.
fn drop_oldest(kept: &mut Kept) {
    // Ids count up: the shorter is the older, then the smaller.
    let age = |m: &Mention| (m.id.len(), m.id.clone());
    let oldest = |read: bool| {
        let all = kept.people.iter().flat_map(|(login, list)| {
            let at = list
                .iter()
                .enumerate()
                .filter(move |(_, m)| m.read || !read);
            at.map(move |(i, m)| (age(m), login.clone(), i))
        });
        all.min()
    };
    let Some((_, login, at)) = oldest(true).or_else(|| oldest(false)) else {
        return;
    };
    if let Some(list) = kept.people.get_mut(&login) {
        list.remove(at);
    }
    kept.people.retain(|_, list| !list.is_empty());
}

#[cfg(test)]
mod tests;

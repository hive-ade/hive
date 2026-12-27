//! The user's own notes on worktrees and sessions (36.12): one plain line each ("test the
//! login"), shown on the resume card and in the sidebar, and found by the Sessions search. They
//! live in `<data>/notes.json` ([`WorktreeStore`]), never in a repository (#56), and go with
//! their worktree; a session's is kept under the worktree it runs in. The owner's alone: no
//! teammate is ever sent one (`daemon::roles`).

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use hive_protocol::{Note, NoteTarget};
use serde::{Deserialize, Serialize};

use crate::adapter::{clip, invisible};
use crate::worktree_store::WorktreeStore;

/// The most characters of a note; a longer one is cut.
pub const NOTE_LIMIT: usize = 500;
/// Largest notes file: about two thousand of the longest notes.
const FILE_LIMIT: u64 = 1_048_576; // 1 MiB

/// A worktree's notes: its own, and those of the sessions run in it, by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    note: String,
    sessions: BTreeMap<String, String>,
}

/// Every note the user has.
pub struct Notes {
    store: WorktreeStore<Kept>,
}

impl Notes {
    pub fn new(file: PathBuf) -> Self {
        Self {
            store: WorktreeStore::new(file, FILE_LIMIT),
        }
    }

    /// Every note, by worktree: its own, then its sessions'.
    pub fn list(&self) -> Vec<Note> {
        let mut notes = Vec::new();
        for (path, kept) in self.store.all() {
            let target = NoteTarget::Worktree { path };
            let sessions = kept.sessions.into_iter();
            let sessions = sessions.map(|(id, text)| (NoteTarget::Session { id }, text));
            let all = std::iter::once((target, kept.note)).chain(sessions);
            let shown = all.filter(|(_, text)| !text.is_empty());
            notes.extend(shown.map(|(target, text)| Note { target, text }));
        }
        notes
    }

    /// The worktree the note of the session `id` is kept under.
    pub fn worktree_of(&self, id: &str) -> Option<String> {
        let mut all = self.store.all().into_iter();
        all.find_map(|(path, kept)| kept.sessions.contains_key(id).then_some(path))
    }

    /// `worktree`'s own note is now `text` ([`one_line`]); an empty one is dropped.
    pub fn set_worktree(&self, worktree: &str, text: &str) -> io::Result<()> {
        self.store
            .update(worktree, |kept| kept.note = one_line(text))
    }

    /// The note of the session `id`, which runs in `worktree`, is now `text` ([`one_line`]); an
    /// empty one is dropped.
    pub fn set_session(&self, worktree: &str, id: &str, text: &str) -> io::Result<()> {
        let text = one_line(text);
        self.store.update_all(&mut |all| {
            // Kept once: it may have run in another worktree when it was noted.
            for kept in all.values_mut() {
                kept.sessions.remove(id);
            }
            if !text.is_empty() {
                let kept = all.entry(worktree.to_owned()).or_default();
                kept.sessions.insert(id.to_owned(), text.clone());
            }
            Ok(())
        })
    }

    /// Moves the notes of the worktree `from`, just renamed, to `to`.
    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.store.rename(from, to)
    }

    /// Drops the notes of `worktrees`, removed, and of their sessions.
    pub fn forget(&self, worktrees: &[String]) -> io::Result<()> {
        self.store.forget(worktrees)
    }
}

/// `text` as a note: whitespace (a line break too) as single spaces, control and invisible
/// characters dropped, at most [`NOTE_LIMIT`] characters.
fn one_line(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| word.chars().filter(|&c| !invisible(c)).collect())
        .collect();
    clip(&words.join(" "), NOTE_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tmp: &tempfile::TempDir, name: &str) -> String {
        let dir = tmp.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        dir.display().to_string()
    }

    fn worktree(path: &str, text: &str) -> Note {
        let target = NoteTarget::Worktree { path: path.into() };
        let text = text.into();
        Note { target, text }
    }

    fn session(id: &str, text: &str) -> Note {
        let target = NoteTarget::Session { id: id.into() };
        let text = text.into();
        Note { target, text }
    }

    #[test]
    fn notes_are_kept_across_restarts_in_a_private_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        let file = tmp.path().join("hive/notes.json");
        let notes = Notes::new(file.clone());
        assert_eq!(notes.list(), []);
        notes.set_session(&a, "s1", "test the login").unwrap();
        notes.set_worktree(&b, "for the demo").unwrap();
        notes.set_session(&b, "s2", "ask Ana").unwrap();
        let again = Notes::new(file.clone());
        let all = [
            session("s1", "test the login"),
            worktree(&b, "for the demo"),
            session("s2", "ask Ana"),
        ];
        assert_eq!(again.list(), all);
        assert_eq!(again.worktree_of("s2"), Some(b.clone()));
        assert_eq!(again.worktree_of("s3"), None);
        #[cfg(unix)]
        assert_eq!(
            crate::mode::of(&std::fs::metadata(&file).unwrap()) & 0o777,
            0o600
        );
        // An empty one is dropped, and the other notes stay.
        again.set_worktree(&b, "  ").unwrap();
        again.set_session(&a, "s1", "").unwrap();
        assert_eq!(again.list(), [session("s2", "ask Ana")]);
    }

    #[test]
    fn a_sessions_note_is_kept_once_wherever_it_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        let notes = Notes::new(tmp.path().join("notes.json"));
        notes.set_session(&a, "s", "one").unwrap();
        notes.set_session(&b, "s", "two").unwrap();
        assert_eq!(notes.list(), [session("s", "two")]);
        assert_eq!(notes.worktree_of("s"), Some(b));
    }

    #[test]
    fn a_note_is_one_plain_line_of_at_most_500_characters() {
        let tmp = tempfile::tempdir().unwrap();
        let a = folder(&tmp, "a");
        let notes = Notes::new(tmp.path().join("notes.json"));
        let text = " test\r\n\tthe \u{202E}login\u{1b}[31m\u{200B} ";
        notes.set_worktree(&a, text).unwrap();
        assert_eq!(notes.list(), [worktree(&a, "test the login[31m")]);
        let most = "é".repeat(NOTE_LIMIT);
        notes.set_session(&a, "s", &most).unwrap();
        notes.set_worktree(&a, "").unwrap();
        assert_eq!(notes.list(), [session("s", &most)]);
        notes.set_session(&a, "s", &format!("{most}é")).unwrap();
        let cut = format!("{}…", "é".repeat(NOTE_LIMIT - 1));
        assert_eq!(notes.list(), [session("s", &cut)]);
    }

    #[test]
    fn notes_follow_a_rename_and_go_with_their_worktree() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        let notes = Notes::new(tmp.path().join("notes.json"));
        notes.set_worktree(&a, "mine").unwrap();
        notes.set_session(&a, "s", "its").unwrap();
        notes.set_worktree(&b, "other").unwrap();
        let to = tmp.path().join("c").display().to_string();
        std::fs::rename(&a, &to).unwrap();
        notes.rename(&a, &to).unwrap();
        let moved = [worktree(&b, "other"), worktree(&to, "mine")];
        assert_eq!(notes.list(), [&moved[..], &[session("s", "its")]].concat());
        notes.forget(std::slice::from_ref(&to)).unwrap();
        assert_eq!(notes.list(), [worktree(&b, "other")]);
    }

    #[test]
    fn a_full_file_refuses_a_note_and_keeps_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let a = folder(&tmp, "a");
        let file = tmp.path().join("notes.json");
        let long = "x".repeat(NOTE_LIMIT);
        let sessions: BTreeMap<String, &str> = (0..2000)
            .map(|i| (format!("s{i:04}"), long.as_str()))
            .collect();
        let kept = serde_json::json!({ &a: { "note": "", "sessions": sessions } }).to_string();
        assert!((kept.len() as u64) < FILE_LIMIT, "{}", kept.len());
        std::fs::write(&file, &kept).unwrap();
        let notes = Notes::new(file.clone());
        assert_eq!(notes.list().len(), 2000);
        for i in 0..100 {
            let _ = notes.set_session(&a, &format!("t{i}"), &long);
        }
        assert!(notes.set_session(&a, "last", &long).is_err());
        assert!(std::fs::metadata(&file).unwrap().len() <= FILE_LIMIT);
        assert!(notes.list().contains(&session("s0000", &long)));
    }
}

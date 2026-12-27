//! The resume card and the user's notes (36.12), answered to the owner's apps only: a teammate's
//! requests are refused, and none of these messages is ever theirs (`roles`).

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use hive_protocol::{Control, NoteTarget};

use super::{Session, State};
use crate::resume_card;
use crate::sessions::valid_id;

/// A live agent's transcript, Claude account and worktree.
type Placed = (Option<PathBuf>, Option<String>, Option<String>);

impl State {
    /// Answers `get_resume_card` off the frame loop: its session's log and snapshot are read
    /// now. A session no terminal of Hive runs has nothing to show.
    pub(super) fn resume_card(self: &Arc<Self>, session: &Arc<Session>, id: String) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let placed = {
                let agents = state.agents.lock().await;
                let agent = agents.get(&id);
                agent.map(|a| {
                    (
                        a.transcript.clone(),
                        a.claude_dir.clone(),
                        a.worktree.clone(),
                    )
                })
            };
            let placed = placed.unwrap_or_default();
            let card = tokio::task::block_in_place(|| state.card(id, placed));
            state.reply(&session, 0, &card);
        });
    }

    fn card(&self, id: String, (transcript, claude_dir, worktree): Placed) -> Control {
        // Its log must be inside Claude's projects folders, as when its usage is read.
        let log = transcript.and_then(|path| {
            let roots = self.accounts_sessions(claude_dir.as_deref()).roots();
            crate::transcript::open_inside(&roots, &path).ok()
        });
        let since = worktree.and_then(|worktree| {
            let dir = self.projects.worktree(&worktree).ok()?;
            self.snapshots.since(&dir, &worktree, &id).ok()
        });
        resume_card::card(id, log, since.as_ref())
    }

    /// Answers `set_note` off the frame loop: every app of the owner's gets the notes, or this
    /// one why it was not saved.
    pub(super) fn set_note(
        self: &Arc<Self>,
        session: &Arc<Session>,
        target: NoteTarget,
        text: String,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let live = match &target {
                NoteTarget::Session { id } => {
                    let agents = state.agents.lock().await;
                    agents.get(id).and_then(|agent| agent.worktree.clone())
                }
                NoteTarget::Worktree { .. } => None,
            };
            let saved = tokio::task::block_in_place(|| state.save_note(&target, live, &text));
            match saved {
                Ok(()) => tokio::task::block_in_place(|| state.send_notes()),
                Err(err) => {
                    let message = format!("Cannot save the note: {err}");
                    state.reply(&session, 0, &Control::NoteFailed { message });
                }
            }
        });
    }

    /// Saves a note: a worktree's of a followed project, or a session's under the worktree it
    /// runs in (`live`), it was noted in, or the list says.
    fn save_note(&self, target: &NoteTarget, live: Option<String>, text: &str) -> io::Result<()> {
        match target {
            NoteTarget::Worktree { path } => {
                self.projects.worktree(path)?;
                self.notes.set_worktree(path, text)
            }
            NoteTarget::Session { id } => {
                let listed = || {
                    let sessions = self.accounts_sessions(None);
                    let found = sessions.find(&self.projects.list(), id);
                    found.map(|session| session.worktree)
                };
                // A live agent's id is what a hook said: one Claude never writes is refused, as
                // the list does.
                let live = live.filter(|_| valid_id(id));
                let known = live.or_else(|| self.notes.worktree_of(id));
                let worktree = known.map_or_else(listed, Ok)?;
                self.notes.set_session(&worktree, id, text)
            }
        }
    }

    /// Sends every app of the owner's the notes, one sending at a time: an older list never
    /// comes after a newer one.
    fn send_notes(&self) {
        let _sending = (self.notes_sent.lock()).unwrap_or_else(PoisonError::into_inner);
        let items = self.notes.list();
        let message = Control::Notes { items };
        for session in self.apps.all().iter().filter(|s| s.owner()) {
            self.reply(session, 0, &message);
        }
    }

    /// A new app of the owner's gets the notes after its `welcome`, when there are some; for a
    /// teammate's their file is not even read.
    pub(super) fn welcome_notes(&self, session: &Session) {
        if !session.owner() {
            return;
        }
        // The file is read and parsed: off the frame loops of the other apps.
        tokio::task::block_in_place(|| {
            let _sending = (self.notes_sent.lock()).unwrap_or_else(PoisonError::into_inner);
            let items = self.notes.list();
            if !items.is_empty() {
                self.reply(session, 0, &Control::Notes { items });
            }
        });
    }

    /// Drops the notes of `worktrees`, removed, and of the sessions run in them.
    pub(super) fn forget_notes(&self, worktrees: &[String]) {
        self.change_notes("drop", || self.notes.forget(worktrees));
    }

    /// Drops the note of the session `id`, deleted.
    pub(super) fn forget_note(&self, id: &str) {
        if self.notes.worktree_of(id).is_some() {
            self.change_notes("drop", || self.notes.set_session("", id, ""));
        }
    }

    /// The notes of the worktree `from` are now those of `to`, its new path.
    pub(super) fn move_notes(&self, from: &str, to: &str) {
        self.change_notes("move", || self.notes.rename(from, to));
    }

    /// Runs `change` and tells the owner's apps when the notes changed; one that fails is only
    /// a warning, what it followed is done.
    fn change_notes(&self, what: &str, change: impl FnOnce() -> io::Result<()>) {
        let before = self.notes.list();
        if let Err(err) = change() {
            eprintln!("hive: warning: cannot {what} notes: {err}");
        }
        if self.notes.list() != before {
            self.send_notes();
        }
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use hive_protocol::{Note, ShareRole};

    use super::*;

    /// `dir` as a folder project, followed: not in Hive's own folder, which is never one.
    fn followed(state: &State, dir: &std::path::Path) -> String {
        let path = crate::paths::canonical(dir).unwrap().display().to_string();
        state.projects.add(&path).unwrap();
        path
    }

    fn worktree(path: &str) -> NoteTarget {
        NoteTarget::Worktree { path: path.into() }
    }

    /// The next message queued for an app, at most 5 s from now.
    async fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<hive_protocol::Frame>) -> Control {
        let wait = std::time::Duration::from_secs(5);
        let frame = tokio::time::timeout(wait, rx.recv()).await.unwrap();
        frame.unwrap().to_control().unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn every_app_of_the_owners_gets_the_notes_and_no_teammate_ever_does() {
        let (tmp, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let state = super::super::test_state(tmp.path());
        let path = followed(&state, project.path());
        let (one, mut one_rx, _) = super::super::test_app(&state, None);
        let (two, mut two_rx, _) = super::super::test_app(&state, None);
        let role = ShareRole::Collaborator;
        let space = Some(crate::spaces::DEFAULT_ID);
        let (bob, mut bob_rx, _) = super::super::test_guest(&state, role, space);
        // Nothing to welcome with yet.
        state.welcome_notes(&one);
        assert!(one_rx.try_recv().is_err());
        state.set_note(&one, worktree(&path), "SECRET-MARK".into());
        let items = vec![Note {
            target: worktree(&path),
            text: "SECRET-MARK".into(),
        }];
        let notes = Control::Notes { items };
        assert_eq!(next(&mut one_rx).await, notes);
        assert_eq!(next(&mut two_rx).await, notes);
        state.welcome_notes(&two);
        assert_eq!(next(&mut two_rx).await, notes);
        // Every way a note is sent; and one sent him by mistake is not delivered.
        state.welcome_notes(&bob);
        state.resynced(&bob);
        state.reply(&bob, 0, &notes);
        let failed = Control::NoteFailed {
            message: "SECRET-MARK".into(),
        };
        state.reply(&bob, 0, &failed);
        let card = Control::ResumeCard {
            id: "s".into(),
            prompt: Some("SECRET-MARK".into()),
            answer: None,
            files: None,
        };
        state.reply(&bob, 0, &card);
        // His first message is the one that is his to get: none of those before it left.
        let his = Control::Error {
            message: "his".into(),
        };
        state.reply(&bob, 0, &his);
        assert_eq!(next(&mut bob_rx).await, his);
        assert!(bob_rx.try_recv().is_err());
    }

    #[test]
    fn notes_that_cannot_be_dropped_are_only_a_warning() {
        let (tmp, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let state = super::super::test_state(tmp.path());
        let (_one, mut rx, _) = super::super::test_app(&state, None);
        let path = followed(&state, project.path());
        state.notes.set_worktree(&path, "x").unwrap();
        // The temporary file of the save is taken: nothing is saved, so nothing is sent.
        std::fs::create_dir_all(tmp.path().join("notes.tmp/x")).unwrap();
        state.forget_notes(std::slice::from_ref(&path));
        assert_eq!(state.notes.list().len(), 1);
        assert!(rx.try_recv().is_err());
        std::fs::remove_dir_all(tmp.path().join("notes.tmp")).unwrap();
        state.forget_notes(&[path]);
        assert_eq!(state.notes.list(), []);
        let sent = rx.try_recv().unwrap().to_control().unwrap();
        assert_eq!(sent, Control::Notes { items: vec![] });
    }
}

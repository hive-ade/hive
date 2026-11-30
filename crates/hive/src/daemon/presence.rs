//! Presence on a shared service (29.15, `docs/spike/multiplayer.md` §6): each session's `view`
//! says where its app is, and every session is sent where the others are ([`crate::presence`]'s
//! `Room`, given the sessions as they are now).
//!
//! Only within the shared spaces: a worktree no shared space holds is never named (the owner's
//! in an unshared space shows with worktree, tab and line null). Nothing is sent while the
//! service is not shared, and an empty list once sharing turns off. A teammate's `view`s past 20
//! a second are dropped, silently (D29.10); a tab's path is checked before anything of the view
//! is taken. Whom a session follows is kept for 29.16's alerts, never sent.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Instant;

use hive_protocol::Control;
use hive_protocol::multiplayer::{Following, ViewTab};
use tokio::sync::Notify;

use super::State;
use super::app::Ended;
use super::session::Session;
use crate::presence::{Left, Member, Place, Room};

/// The service's presence: the room, and the task that sends what waits for a time (a list a
/// throttle kept, a window becoming away, a grace ending).
#[derive(Default)]
pub(super) struct Presence {
    room: Mutex<Room>,
    /// Woken when the room changed, so the task waits for its next time anew.
    wake: Arc<Notify>,
    /// Set once that task runs.
    ticking: OnceLock<()>,
}

/// The service ends: its task wakes, finds no service, and ends too.
impl Drop for Presence {
    fn drop(&mut self) {
        self.wake.notify_one();
    }
}

impl Presence {
    fn room(&self) -> MutexGuard<'_, Room> {
        self.room.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a `view` says of where its app is (29.15).
pub(super) struct Viewed {
    /// The channel of the terminal its app shows, if any (`view.terminal`).
    pub(super) terminal: Option<u32>,
    pub(super) worktree: Option<String>,
    pub(super) tab: Option<ViewTab>,
    pub(super) line: Option<u32>,
    pub(super) focused: bool,
    pub(super) following: Option<Following>,
}

/// A session as presence names it: its person's login and display name, and its app's id
/// (`#<session>` for an app that gave none).
struct Named {
    id: u64,
    name: String,
    display: String,
    app: String,
}

impl Named {
    fn member(&self) -> Member<'_> {
        Member {
            id: self.id,
            name: &self.name,
            display: &self.display,
            app: &self.app,
        }
    }
}

impl State {
    /// How presence names `session`: a teammate by who the kernel said, the owner by the
    /// service's own login.
    fn named(&self, session: &Session) -> Named {
        let (name, display) = match &session.who {
            Some(guest) => (guest.name.clone(), guest.display.clone()),
            None => (self.owner_login(), self.owner_login()),
        };
        let app = (session.app_id.clone()).unwrap_or_else(|| format!("#{}", session.id));
        Named {
            id: session.id,
            name,
            display,
            app,
        }
    }

    /// The owner's login (the Sharing settings'); none on Windows, never shared.
    pub(super) fn owner_login(&self) -> String {
        #[cfg(unix)]
        return self.share.owner().to_owned();
        #[cfg(windows)]
        return String::new();
    }

    /// Whether the service is shared now; never on Windows.
    fn sharing_on(&self) -> bool {
        #[cfg(unix)]
        return self.shared();
        #[cfg(windows)]
        return false;
    }

    /// Whether `person` may be followed: the owner, or a teammate on the Sharing list now.
    pub(super) fn on_list(&self, person: &str) -> bool {
        #[cfg(unix)]
        return person == self.share.owner() || self.share.store.guest(person).is_some();
        #[cfg(windows)]
        return {
            let _ = person;
            false
        };
    }

    /// The key an agent knows `session`'s app by (29.16): its person and app launch, as
    /// presence names them, so the same app back after a drop (a takeover) is the same app.
    pub(super) fn app_key(&self, session: &Session) -> String {
        let named = self.named(session);
        format!("{}\n{}", named.name, named.app)
    }

    /// The login of the person the session `id` follows (29.16 alerts it as that person is).
    pub(super) fn follows(&self, id: u64) -> Option<String> {
        let room = self.presence.room();
        room.following(id).map(|f| f.name.clone())
    }

    /// `session` connected: it is nowhere yet, and is sent where the others are.
    pub(super) fn presence_join(self: &Arc<Self>, session: &Session) {
        let presence = &self.presence;
        presence.ticking.get_or_init(|| {
            let wake = presence.wake.clone();
            drop(tokio::spawn(tick(Arc::downgrade(self), wake)));
        });
        presence
            .room()
            .join(self.named(session).member(), Instant::now());
        self.represence();
    }

    /// `session` ended as `ended` says: dropped, it shows as reconnecting for a while.
    pub(super) fn presence_leave(&self, session: &Session, ended: &Ended) {
        let left = match ended {
            Ended::Dropped => Left::Dropped,
            Ended::Bye { .. } => Left::Bye,
            Ended::Replaced => Left::Replaced,
        };
        let named = self.named(session);
        (self.presence.room()).leave(named.member(), left, Instant::now());
        self.represence();
    }

    /// Whether a teammate's `view` arriving now is taken: past 20 a second it is dropped,
    /// silently (D29.10; the owner's apps are not counted).
    #[cfg(unix)]
    pub(super) fn view_taken(&self, session: &Session) -> bool {
        self.presence.room().take(session.id, Instant::now())
    }

    /// `session`'s `view`: where it is (named only in a shared space: a worktree of a shared
    /// project it was sent, so nothing is listed) and whom it follows, when that is another app
    /// connected now of the owner or of a teammate on the Sharing list (else nobody). Whether
    /// the person it follows changed (its alerts, 29.16).
    pub(super) fn presence_view(&self, session: &Session, viewed: Viewed) -> bool {
        let shown = (viewed.worktree.as_deref()).is_some_and(self.shared_known());
        let following = viewed.following.filter(|f| {
            let others = self.apps.all();
            let named = others.iter().filter(|s| s.id != session.id);
            let connected = named
                .map(|s| self.named(s))
                .any(|n| n.name == f.name && n.app == f.app);
            connected && self.on_list(&f.name)
        });
        // A terminal tab is named by the shared terminal it shows (29.14b): its own or one it
        // watches, listed in the shared scope; never an id the app gave.
        let tab = match viewed.tab {
            Some(ViewTab::Terminal { .. }) => {
                let shown = viewed
                    .terminal
                    .and_then(|c| self.terminal_typed(session, c));
                let id = shown.filter(|t| self.in_scope().contains(t));
                Some(ViewTab::Terminal { id })
            }
            tab => tab,
        };
        let place = Place {
            worktree: viewed.worktree,
            tab,
            line: viewed.line,
        };
        let now = Instant::now();
        let mut room = self.presence.room();
        let before = room.following(session.id).map(|f| f.name.clone());
        let after = following.as_ref().map(|f| f.name.clone());
        room.view(session.id, (place, shown), viewed.focused, following, now);
        drop(room);
        self.represence();
        before != after
    }

    /// The Sharing settings or the projects changed: each app's worktree is named again only
    /// when a shared space still holds it, and an empty list goes out once sharing is off.
    pub(super) fn reshow_presence(&self) {
        let shared = self.shared_known();
        self.presence.room().reshow(shared);
        self.represence();
    }

    /// Whether a worktree is one presence may name: of a shared space's project, and sent to
    /// some app connected now (a teammate knows only those it was sent). Nothing is listed.
    fn shared_known(&self) -> impl Fn(&str) -> bool {
        let sessions = self.apps.all();
        let scope = self.shared_scope();
        move |worktree| (sessions.iter()).any(|s| s.sees(worktree, Some(&scope)))
    }

    /// `message` went to the apps: a project or worktree that came or went changes what
    /// presence may name.
    pub(super) fn presence_after(&self, message: &Control) {
        if matches!(
            message,
            Control::Projects { .. }
                | Control::ProjectAdded { .. }
                | Control::ProjectRemoved { .. }
                | Control::WorktreeCreated { .. }
                | Control::WorktreeRemoved { .. }
                | Control::WorktreeRenamed { .. }
        ) {
            self.reshow_presence();
        }
    }

    /// Sends what is due now, then has the task wait for the next time anew.
    fn represence(&self) {
        self.send_presence();
        self.presence.wake.notify_one();
    }

    /// Sends each session what is due for it now ([`Room::due`]); when the next is due.
    fn send_presence(&self) -> Option<Instant> {
        let now = Instant::now();
        let on = self.sharing_on();
        // The sessions as they are under the room's lock: one that joins (its `apps` first,
        // then the room, under that lock) is never seen in the room but not among them, which
        // would make it leave as closed. Nothing holds `apps` while taking the room.
        let mut room = self.presence.room();
        let sessions = self.apps.all();
        let named: Vec<Named> = sessions.iter().map(|s| self.named(s)).collect();
        let members: Vec<Member<'_>> = named.iter().map(Named::member).collect();
        let due = room.due(&members, on, now);
        let next = room.next(now);
        drop(room);
        // Each of them among `sessions` (the members `due` was given).
        let to = |(id, people)| Some((sessions.iter().find(|s| s.id == id)?, people));
        for (session, people) in due.into_iter().filter_map(to) {
            self.reply(session, 0, &Control::Presence { people });
        }
        next
    }
}

/// Sends what waits for a time, while the service lives: at each next time the room names, or
/// when it changed.
async fn tick(state: Weak<State>, wake: Arc<Notify>) {
    loop {
        let Some(next) = state.upgrade().map(|state| state.send_presence()) else {
            return;
        };
        match next {
            Some(at) => {
                let at = tokio::time::Instant::from_std(at);
                tokio::select! {
                    () = tokio::time::sleep_until(at) => {}
                    () = wake.notified() => {}
                }
            }
            None => wake.notified().await,
        }
    }
}

// Over a shared service: Unix only, as `share::testing` is.
#[cfg(test)]
#[cfg(unix)]
mod tests;

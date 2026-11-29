//! Presence on a shared service (29.15, `docs/spike/multiplayer.md` §6): each session's `view`
//! says where its app is, and every session is sent where the others are ([`crate::presence`]'s
//! `Room`, given the sessions as they are now).
//!
//! Only within the shared spaces: a worktree no shared space holds is never named (the owner's
//! in an unshared space shows with worktree, tab and line null). Nothing is sent while the
//! service is not shared, and an empty list once sharing turns off. A teammate's `view`s past 20
//! a second are dropped, silently (D29.10); a tab's path is checked before anything of the view
//! is taken. Whom a session follows is kept for 29.16's alerts, never sent.

use std::collections::HashSet;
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

impl Presence {
    fn room(&self) -> MutexGuard<'_, Room> {
        self.room.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a `view` says of where its app is (29.15).
pub(super) struct Viewed {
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
    fn owner_login(&self) -> String {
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

    /// The worktrees of the shared spaces' projects. It lists the projects: off the async
    /// threads.
    fn shared_worktrees(&self) -> HashSet<String> {
        let scope = self.shared_scope();
        let projects = self.projects.list();
        let shared = projects.iter().filter(|project| scope.holds(project));
        (shared.flat_map(|project| project.worktrees.iter()))
            .map(|worktree| worktree.path.clone())
            .collect()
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

    /// Whether a `view` of `session`'s arriving now is taken: a teammate's past 20 a second is
    /// dropped (D29.10); the owner's apps are not counted.
    pub(super) fn view_taken(&self, session: &Session) -> bool {
        session.owner() || self.presence.room().take(session.id, Instant::now())
    }

    /// `session`'s `view`, its tab already checked ([`crate::presence::check_tab`]): where it is
    /// (named only in a shared space) and whom it follows, when that is another app connected
    /// now (else nobody).
    pub(super) async fn presence_view(self: &Arc<Self>, session: &Session, viewed: Viewed) {
        let shown = match &viewed.worktree {
            Some(worktree) => {
                let state = self.clone();
                let worktree = worktree.clone();
                let shared = tokio::task::spawn_blocking(move || {
                    state.shared_worktrees().contains(&worktree)
                });
                shared.await.unwrap_or(false)
            }
            None => false,
        };
        let following = viewed.following.filter(|f| {
            let others = self.apps.all();
            let named = others.iter().filter(|s| s.id != session.id);
            named
                .map(|s| self.named(s))
                .any(|n| n.name == f.name && n.app == f.app)
        });
        let place = Place {
            worktree: viewed.worktree,
            tab: viewed.tab,
            line: viewed.line,
        };
        let now = Instant::now();
        (self.presence.room()).view(session.id, (place, shown), viewed.focused, following, now);
        self.represence();
    }

    /// The Sharing settings changed: each app's worktree is named again only when a shared
    /// space still holds it, and an empty list goes out once sharing is off. It lists the
    /// projects: off the async threads.
    pub(super) fn reshow_presence(&self) {
        // Listed only when some app is somewhere: a listing fills the projects' cache.
        if self.presence.room().placed() {
            let shared = self.shared_worktrees();
            (self.presence.room()).reshow(|worktree| shared.contains(worktree));
        }
        self.represence();
    }

    /// Sends what is due now, then has the task wait for the next time anew.
    fn represence(&self) {
        self.send_presence();
        self.presence.wake.notify_one();
    }

    /// Sends each session what is due for it now ([`Room::due`]); when the next is due.
    fn send_presence(&self) -> Option<Instant> {
        let sessions = self.apps.all();
        let named: Vec<Named> = sessions.iter().map(|s| self.named(s)).collect();
        let members: Vec<Member<'_>> = named.iter().map(Named::member).collect();
        let now = Instant::now();
        let (due, next) = {
            let mut room = self.presence.room();
            let due = room.due(&members, self.sharing_on(), now);
            (due, room.next(now))
        };
        for (id, people) in due {
            if let Some(session) = sessions.iter().find(|s| s.id == id) {
                self.reply(session, 0, &Control::Presence { people });
            }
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

#[cfg(test)]
mod tests;

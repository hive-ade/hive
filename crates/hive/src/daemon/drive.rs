//! Who drives a shared terminal (29.14b, spike §5.1–5.2): one app at a time, the opener's at
//! first. Only the driver's input and resize reach the PTY and only its acknowledgements pace
//! it; everyone else watches. The driver hands it over to a connected Collaborator watching it;
//! the driver, the opener and the owner take it back. All of it is the service's: the app only
//! renders `driving` and sends what its user asks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::{Control, ShareRole};

use super::{Session, State};
use crate::terminal;

/// How often one person may ask to drive one terminal (29.14b, the orchestrator's default).
pub(super) const ASK_EVERY: Duration = Duration::from_secs(10);

/// Who drives one terminal: the session (person and app) whose input reaches its PTY. Kept by
/// login and `app_id` too, so the same app back after a drop drives it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Drive {
    /// Its session; `None` while no connected app drives it (nobody types in it).
    pub(super) session: Option<u64>,
    pub(super) login: String,
    pub(super) name: String,
    pub(super) app_id: Option<String>,
    /// Whether a teammate drives it (else an app of the owner's).
    pub(super) guest: bool,
}

/// The drivers of the terminals open, and the asks to drive them (29.14b).
#[derive(Default)]
pub(super) struct Drives {
    drives: Mutex<HashMap<u32, Drive>>,
    /// When each person last asked to drive each terminal, while that ask is open.
    asks: Mutex<HashMap<(u32, String), Instant>>,
    /// Whether each terminal's opener is a teammate (else the owner, 29.18): a teammate named
    /// as the owner is never taken for them.
    openers: Mutex<HashMap<u32, bool>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drives {
    pub(super) fn get(&self, terminal: u32) -> Option<Drive> {
        lock(&self.drives).get(&terminal).cloned()
    }

    pub(super) fn set(&self, terminal: u32, drive: Drive) {
        lock(&self.drives).insert(terminal, drive);
        lock(&self.asks).retain(|(t, _), _| *t != terminal);
    }

    /// The terminal ended: no driver, no ask.
    pub(super) fn forget(&self, terminal: u32) {
        lock(&self.drives).remove(&terminal);
        lock(&self.openers).remove(&terminal);
        lock(&self.asks).retain(|(t, _), _| *t != terminal);
    }

    /// Whether `login` may ask to drive `terminal` at `now`: no ask of theirs open there within
    /// [`ASK_EVERY`]; if so, noted as asked.
    fn ask(&self, terminal: u32, login: &str, now: Instant) -> bool {
        let mut asks = lock(&self.asks);
        let key = (terminal, login.to_owned());
        let recent = asks
            .get(&key)
            .is_some_and(|at| now.saturating_duration_since(*at) < ASK_EVERY);
        if !recent {
            asks.insert(key, now);
        }
        !recent
    }

    /// `login` left: their asks are dropped; the terminals they had asked to drive.
    fn left(&self, login: &str) -> Vec<u32> {
        let mut asks = lock(&self.asks);
        let theirs: Vec<u32> = (asks.keys())
            .filter(|(_, by)| by == login)
            .map(|(terminal, _)| *terminal)
            .collect();
        asks.retain(|(_, by), _| by != login);
        theirs
    }

    /// Nobody connected drives `terminal` now (its app left, or dropped): its driver's login
    /// and `app_id` are kept, so the same app back drives it again.
    /// Only while `session` drives it: one given to another app meanwhile stays theirs.
    pub(super) fn orphan(&self, terminal: u32, session: u64) {
        let mut drives = lock(&self.drives);
        let drive = drives
            .get_mut(&terminal)
            .filter(|d| d.session == Some(session));
        if let Some(drive) = drive {
            drive.session = None;
        }
    }

    /// Whether `terminal`'s opener is a teammate; an owner's when not known.
    pub(super) fn opener_guest(&self, terminal: u32) -> bool {
        lock(&self.openers).get(&terminal).copied().unwrap_or(false)
    }

    /// The terminals `session` drives.
    fn driven_by(&self, session: u64) -> Vec<u32> {
        let drives = lock(&self.drives);
        let mine = drives.iter().filter(|(_, d)| d.session == Some(session));
        mine.map(|(terminal, _)| *terminal).collect()
    }
}

impl State {
    /// `session` as a terminal's driver.
    fn drive_of(&self, session: &Session) -> Drive {
        Drive {
            session: Some(session.id),
            login: self.login_of(session),
            name: self.name_of(session),
            app_id: session.app_id.clone(),
            guest: session.who.is_some(),
        }
    }

    /// The terminal `terminal`, just opened by `session`: its opener drives it.
    pub(super) fn opened_by(&self, terminal: u32, session: &Session) {
        let drive = self.drive_of(session);
        lock(&self.drives.openers).insert(terminal, drive.guest);
        self.drives.set(terminal, drive);
    }

    /// Whether `drive` is `terminal`'s opener's: the same login, and the same kind (a teammate
    /// or the owner, 29.18).
    fn opener_drives(&self, terminal: u32, drive: &Drive) -> bool {
        let opener = self.listed().get(&terminal).map(|t| t.opener.clone());
        opener.as_deref() == Some(drive.login.as_str())
            && self.drives.opener_guest(terminal) == drive.guest
    }

    /// Whether `session` drives `terminal`: its input and resize reach the PTY, its
    /// acknowledgements pace it. One with no driver known is its opener's: the session mapping it.
    pub(super) fn drives(&self, session: &Session, terminal: u32) -> bool {
        match self.drives.get(terminal) {
            Some(drive) => drive.session == Some(session.id),
            None => session.spectating.channel_of(terminal).is_none(),
        }
    }

    /// The channel `session` knows `terminal` by: its own (opened or attached), or its watch's.
    pub(super) fn channel_for(&self, session: &Session, terminal: u32) -> Option<u32> {
        let own = session.channels().channel(terminal, false);
        own.or_else(|| session.spectating.channel_of(terminal))
    }

    /// The terminal `session`'s `channel` names for its input, resize and acknowledgements:
    /// its own, or one it watches (29.14b: a watcher may drive it).
    pub(super) fn terminal_typed(&self, session: &Session, channel: u32) -> Option<u32> {
        let watched = session.spectating.terminal(channel);
        watched.or_else(|| self.terminal_for(session, channel))
    }

    /// [`State::set_driver_now`], then `terminals` again.
    pub(super) async fn set_driver(&self, terminal: u32, to: &Session) -> Result<(), String> {
        self.set_driver_now(terminal, to)?;
        self.terminals_changed().await;
        Ok(())
    }

    /// `to` drives `terminal` from now on (it has a channel for it): its output and pace move
    /// to `to`'s app, the app that drove watches it, and every app with a channel for it is told
    /// who drives (`driving`). `terminals` is the caller's to send again.
    pub(super) fn set_driver_now(&self, terminal: u32, to: &Session) -> Result<(), String> {
        let Some(channel) = self.channel_for(to, terminal) else {
            return Err(format!("terminal {terminal} is not open"));
        };
        let output = self.inputs().get(&terminal).map(|(_, o)| o.clone());
        let Some(output) = output else {
            return Err(format!("terminal {terminal} is not open"));
        };
        // The only way `drive` fails, checked before anything changes.
        if !output.has_ring() {
            return Err(format!("terminal {terminal} is not shared"));
        }
        let was = self.drives.get(terminal);
        let sessions = self.apps.all();
        let was = was.and_then(|d| sessions.iter().find(|s| Some(s.id) == d.session).cloned());
        let was = was.filter(|was| was.id != to.id);
        let watcher = was.as_ref().and_then(|was| {
            let channel = self.channel_for(was, terminal)?;
            let queued = match was.channels().maps(terminal) {
                true => was.spectating.own(channel, (terminal, output.clone())),
                false => was
                    .spectating
                    .start(channel, (terminal, Some(output.clone()))),
            };
            Some(terminal::Watcher {
                key: was.id,
                frames: was.terminal.clone(),
                channel,
                queued,
            })
        });
        to.spectating.disown(channel);
        let driver = terminal::Driver {
            key: to.id,
            frames: to.terminal.clone(),
            channel,
        };
        // It has a ring (above), and rings are never taken away. Its writer counts the replay
        // down from the first byte: registered before any is queued.
        let register = |queue| to.spectating.drive(channel, (terminal, queue));
        let _ = output.drive(driver, watcher, &register);
        let drive = self.drive_of(to);
        if let Some(listed) = self.listed().get_mut(&terminal) {
            listed.driver.clone_from(&drive.login);
            listed.driver_name.clone_from(&drive.name);
        }
        self.drives.set(terminal, drive);
        self.tell_driving(terminal);
        Ok(())
    }

    /// Tells every app with a channel for `terminal` who drives it (`driving`): only a shared
    /// service's apps may be told another drives it.
    pub(super) fn tell_driving(&self, terminal: u32) {
        if self.drives.get(terminal).is_none() || !self.shared_now() {
            return;
        }
        for session in self.apps.all() {
            self.tell_driving_to(&session, terminal);
        }
    }

    /// Tells `session`, when it has a channel for `terminal`, who drives it (`driving`): the
    /// terminal's id, the driver, whether it is this app, and the PTY's size.
    pub(super) fn tell_driving_to(&self, session: &Session, terminal: u32) {
        let (Some(drive), Some(channel)) = (
            self.drives.get(terminal),
            self.channel_for(session, terminal),
        ) else {
            return;
        };
        let size = self
            .listed()
            .get(&terminal)
            .map_or((80, 24), |t| (t.cols, t.rows));
        let driving = Control::Driving {
            terminal,
            driver: drive.login,
            driver_name: drive.name,
            you: drive.session == Some(session.id),
            cols: size.0,
            rows: size.1,
        };
        self.reply(session, channel, &driving);
    }

    /// `session`'s `resync`: its mentions (29.17), the owner's notes (36.12), who drives each shared
    /// terminal it has a channel for (29.14b), and the prompts open in them (38.11), so a reloaded
    /// page knows them again.
    pub(super) fn resynced(&self, session: &Session) {
        self.welcome_mentions(session);
        self.welcome_notes(session);
        self.tell_all_driving(session);
        #[cfg(unix)]
        self.prompts_to(session);
    }

    /// Tells `session` who drives each terminal it has a channel for, while the service is
    /// shared.
    fn tell_all_driving(&self, session: &Session) {
        // Only a shared service's terminals have more than their own app.
        if !self.shared_now() {
            return;
        }
        let terminals: Vec<u32> = self.listed().keys().copied().collect();
        for terminal in terminals {
            self.tell_driving_to(session, terminal);
        }
    }

    /// `terminal` goes back to its opener's app when it is connected (else nobody drives it
    /// until an app of the opener's attaches it again): its driver gave it back, stopped
    /// watching it or may no longer see it.
    pub(super) async fn give_back(&self, terminal: u32) {
        self.give_back_now(terminal);
        self.terminals_changed().await;
    }

    /// [`State::give_back`], `terminals` being the caller's to send again.
    pub(super) fn give_back_now(&self, terminal: u32) {
        let sessions = self.apps.all();
        let opener = sessions.iter().find(|s| s.channels().maps(terminal));
        let given = opener.is_some_and(|opener| self.set_driver_now(terminal, opener).is_ok());
        if !given {
            self.undrive(terminal);
        }
    }

    /// `session`'s `watch_terminal` on its `channel` ([`State::watch_terminal`]); then it is told
    /// who drives it, or drives it again ([`State::watching_started`]).
    pub(super) async fn watch(
        &self,
        session: &Session,
        channel: u32,
        (terminal, from): (u32, u64),
    ) {
        self.watch_terminal(session, channel, (terminal, from));
        self.watching_started(session, (channel, terminal)).await;
    }

    /// `session`'s `close_terminal` on its `channel`: on a watch's, it only stops watching
    /// ([`State::unwatch`]); else its terminal ends ([`State::close`]).
    pub(super) async fn close_terminal(self: &Arc<Self>, session: &Session, channel: u32) {
        let ends = !session.spectating.watches(channel);
        // Nothing for a channel it does not watch.
        self.unwatch(session, channel).await;
        self.close_if(session, channel, ends);
    }

    /// [`State::close`] of `session`'s `channel`, when `ends`.
    fn close_if(self: &Arc<Self>, session: &Session, channel: u32, ends: bool) {
        if ends {
            self.close(session, channel);
        }
    }

    /// `terminal` leaves the shared scope (29.14b): a teammate driving it, connected or
    /// dropped (neither the owner nor its opener), drives it no more.
    pub(super) fn give_back_guest(&self, terminal: u32) {
        let Some(drive) = self.drives.get(terminal) else {
            return;
        };
        if drive.guest && !self.opener_drives(terminal, &drive) {
            self.give_back_now(terminal);
            if !self.shared_now() {
                self.tell_driver(terminal);
            }
        }
    }

    /// Tells the app driving `terminal` that it drives it, even when the service is no longer
    /// shared, when [`State::tell_driving`] tells no one: sharing turned off gave it back
    /// (32.19).
    fn tell_driver(&self, terminal: u32) {
        let driver = self.drives.get(terminal).and_then(|drive| drive.session);
        let sessions = self.apps.all();
        if let Some(session) = sessions.iter().find(|s| Some(s.id) == driver) {
            self.tell_driving_to(session, terminal);
        }
    }

    /// `session` stops watching its `channel`'s terminal; one it drove goes back to its opener.
    pub(super) async fn unwatch(&self, session: &Session, channel: u32) {
        let terminal = session.spectating.terminal(channel);
        let drove = terminal.filter(|t| {
            self.drives
                .get(*t)
                .is_some_and(|d| d.session == Some(session.id))
        });
        self.unwatch_terminal(session, channel);
        if let Some(terminal) = drove {
            self.give_back(terminal).await;
        }
    }

    /// Nobody connected drives `terminal`: its output only fills its ring (its PTY no longer
    /// waits for an app) until its opener's app takes it again.
    fn undrive(&self, terminal: u32) {
        let Some(drive) = self.drives.get(terminal) else {
            return;
        };
        let sessions = self.apps.all();
        if let Some(driver) = sessions.iter().find(|s| Some(s.id) == drive.session) {
            let output = self.inputs().get(&terminal).map(|(_, o)| o.clone());
            if let Some(output) = output {
                output.detach(&driver.terminal);
            }
        }
        let listed = self.listed().get(&terminal).cloned();
        if let Some(listed) = listed {
            let opener = Drive {
                session: None,
                login: listed.opener,
                name: listed.opener_name,
                app_id: None,
                guest: self.drives.opener_guest(terminal),
            };
            self.drives.set(terminal, opener);
        }
    }

    /// The Sharing list changed (29.14b): every terminal a teammate drives, connected or
    /// dropped, whose login is no longer a listed Collaborator goes back to its opener.
    #[cfg(unix)]
    pub(super) fn drives_listed(&self, collaborators: &std::collections::HashSet<String>) {
        let all: Vec<(u32, Drive)> = lock(&self.drives.drives).clone().into_iter().collect();
        for (terminal, drive) in all {
            let theirs = self.opener_drives(terminal, &drive);
            if drive.guest && !theirs && !collaborators.contains(&drive.login) {
                self.give_back_now(terminal);
            }
        }
    }

    /// `session`'s `hand_over {to, app}` on its `channel`: the Collaborator `to` (their app
    /// `app`, when they have two) watching the terminal drives it from now on. Only its driver
    /// hands it over.
    pub(super) async fn hand_over(
        &self,
        session: &Session,
        channel: u32,
        (to, app): (String, Option<String>),
    ) {
        let refused = |message: String| self.reply(session, channel, &Control::Error { message });
        let open = |t: &u32| self.inputs().contains_key(t);
        let Some(terminal) = self.terminal_typed(session, channel).filter(open) else {
            return refused(format!("terminal {channel} is not open"));
        };
        if !self.drives(session, terminal) {
            return refused(format!("only its driver hands terminal {terminal} over"));
        }
        let sessions = self.apps.all();
        let collaborator = |s: &&Arc<Session>| {
            let guest = s.who.as_ref();
            guest.is_some_and(|g| g.name == to && g.role == ShareRole::Collaborator)
        };
        let watching = |s: &&Arc<Session>| s.spectating.channel_of(terminal).is_some();
        let named = |s: &&Arc<Session>| app.is_none() || s.app_id == app;
        let found: Vec<&Arc<Session>> = (sessions.iter())
            .filter(collaborator)
            .filter(watching)
            .filter(named)
            .collect();
        match found.as_slice() {
            [] => refused(format!(
                "{to} is no Collaborator watching terminal {terminal}"
            )),
            [one] => {
                if let Err(message) = self.set_driver_now(terminal, one) {
                    return refused(message);
                }
                self.handed_to(terminal, one);
                self.terminals_changed().await;
            }
            _ => refused(format!(
                "{to} watches terminal {terminal} in more than one app: name it"
            )),
        }
    }

    /// `terminal` was just handed to `to`: when `to` is gone meanwhile (its session ended, or it
    /// stopped watching, as it was handed over), it goes back to its opener, so no app that is
    /// gone drives it and its PTY never waits for one.
    pub(super) fn handed_to(&self, terminal: u32, to: &Session) {
        let here = self.apps.all().iter().any(|s| s.id == to.id);
        if !here || to.spectating.channel_of(terminal).is_none() {
            self.give_back_now(terminal);
        }
    }

    /// `session`'s `take_back` on its `channel`: its opener or the owner drives the terminal
    /// from now on; its driver gives it back to its opener.
    pub(super) async fn take_back(&self, session: &Session, channel: u32) {
        let refused = |message: String| self.reply(session, channel, &Control::Error { message });
        let open = |t: &u32| self.inputs().contains_key(t);
        let Some(terminal) = self.terminal_typed(session, channel).filter(open) else {
            return refused(format!("terminal {channel} is not open"));
        };
        let opener = session.channels().maps(terminal);
        if self.drives(session, terminal) {
            if !opener {
                self.give_back(terminal).await;
            }
            return;
        }
        if !opener && !session.owner() {
            let message =
                format!("only its driver, its opener or the owner takes terminal {terminal} back");
            return refused(message);
        }
        if let Err(message) = self.set_driver(terminal, session).await {
            refused(message);
        }
    }

    /// `session`'s `ask_to_drive` on the channel it watches the terminal on: its driver's app is
    /// told (`drive_asked`), at most once per [`ASK_EVERY`] from one person for one terminal.
    pub(super) fn ask_to_drive(&self, session: &Session, channel: u32) {
        let refused = |message: String| self.reply(session, channel, &Control::Error { message });
        let Some(terminal) = session.spectating.terminal(channel) else {
            return refused(format!("terminal {channel} is not watched"));
        };
        if self.drives(session, terminal) {
            return;
        }
        let Some(drive) = self.drives.get(terminal) else {
            return;
        };
        let sessions = self.apps.all();
        let Some(driver) = sessions.iter().find(|s| Some(s.id) == drive.session) else {
            return refused(format!("nobody drives terminal {terminal} now"));
        };
        let login = self.login_of(session);
        if !self.drives.ask(terminal, &login, Instant::now()) {
            return refused(format!("you asked to drive terminal {terminal} already"));
        }
        if let Some(on) = self.channel_for(driver, terminal) {
            let asked = Control::DriveAsked {
                terminal,
                by: login,
                by_name: self.name_of(session),
                app: session.app_id.clone(),
            };
            self.reply(driver, on, &asked);
        }
    }

    /// `session` ended: the terminals it drove go back to their openers (a teammate's, or one
    /// the owner's app no longer has), except a teammate's that dropped (`dropped`): the same app
    /// back drives them again; its asks are dropped; its own terminals it only watched are
    /// unwatched.
    pub(super) async fn drives_end(&self, session: &Session, dropped: bool) {
        for (channel, terminal) in session.spectating.owned() {
            session.spectating.disown(channel);
            if let Some((_, output)) = self.inputs().get(&terminal) {
                output.unwatch(session.id);
            }
        }
        let others = self.apps.all();
        let login = self.login_of(session);
        if !others
            .iter()
            // The same person: a teammate's other app, or another of the owner's.
            .any(|s| {
                s.id != session.id
                    && s.who.is_some() == session.who.is_some()
                    && self.login_of(s) == login
            })
        {
            // Their asks go: each driver is told again, so its "asks to drive" clears.
            for terminal in self.drives.left(&login) {
                self.tell_driving(terminal);
            }
        }
        for terminal in self.drives.driven_by(session.id) {
            // Its own: nobody drives it until an app of its opener's attaches it again.
            if session.channels().maps(terminal) {
                self.drives.orphan(terminal, session.id);
                continue;
            }
            match dropped && !session.owner() {
                true => self.undrive_keeping(terminal, session),
                false => self.give_back(terminal).await,
            }
        }
    }

    /// A teammate's app that drove `terminal` dropped: nobody drives it until the same app is
    /// back (by login and `app_id`), or it goes back to its opener.
    fn undrive_keeping(&self, terminal: u32, session: &Session) {
        let output = self.inputs().get(&terminal).map(|(_, o)| o.clone());
        if let Some(output) = output {
            output.detach(&session.terminal);
        }
        self.drives.orphan(terminal, session.id);
    }

    /// An app of the opener's attaching `terminal` again on its `channel` (26.16) while another
    /// connected app drives it: it watches it there, from offset `from`, as its own terminal,
    /// and is told who drives. False when no other connected app drives it.
    pub(super) fn attach_watching(
        &self,
        session: &Session,
        (channel, terminal): (u32, u32),
        output: &terminal::Output,
        from: u64,
    ) -> bool {
        let Some(drive) = self.drives.get(terminal) else {
            return false;
        };
        let connected = self.apps.all().iter().any(|s| Some(s.id) == drive.session);
        if drive.session == Some(session.id) || !connected {
            return false;
        }
        session.channels().map(channel, terminal);
        let queued = session.spectating.own(channel, (terminal, output.clone()));
        let watcher = terminal::Watcher {
            key: session.id,
            frames: session.terminal.clone(),
            channel,
            queued,
        };
        let _ = output.watch(watcher, from);
        self.tell_driving_to(session, terminal);
        true
    }

    /// `session` attached `terminal` again, nobody else driving it: it drives it.
    pub(super) fn reattached(&self, terminal: u32, session: &Session) {
        if self
            .drives
            .get(terminal)
            .is_some_and(|d| d.session != Some(session.id))
        {
            self.opened_by(terminal, session);
            self.tell_driving(terminal);
        }
    }

    /// `session` watches `terminal` now (it was told who drives it at its `terminal_opened`):
    /// it drives it again when it is the app that drove it before it dropped
    /// ([`State::drives_again`]).
    pub(super) async fn watching_started(
        &self,
        session: &Session,
        (channel, terminal): (u32, u32),
    ) {
        if self.drives_again(session, (channel, terminal)) {
            let _ = self.set_driver(terminal, session).await;
        }
    }

    /// Whether `session`, whose watch of `terminal` on `channel` took, is the app that drove it
    /// before it dropped (the same login and `app_id`, a Collaborator or the owner's), nobody
    /// connected driving it now.
    fn drives_again(&self, session: &Session, (channel, terminal): (u32, u32)) -> bool {
        let took = session.spectating.terminal(channel) == Some(terminal);
        let drive = self.drives.get(terminal).filter(|_| took);
        let Some(drive) = drive else {
            return false;
        };
        let connected = self.apps.all().iter().any(|s| Some(s.id) == drive.session);
        // Only an app that may drive: a teammate demoted to Viewer meanwhile never does again.
        let may = session
            .who
            .as_ref()
            .is_none_or(|g| g.role == ShareRole::Collaborator);
        may && !connected
            && drive.guest == session.who.is_some()
            && drive.login == self.login_of(session)
            && drive.app_id.is_some()
            && drive.app_id == session.app_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_person_asks_to_drive_one_terminal_once_per_ten_seconds() {
        let drives = Drives::default();
        let now = Instant::now();
        assert!(drives.ask(5, "bob", now));
        assert!(!drives.ask(5, "bob", now + ASK_EVERY - Duration::from_millis(1)));
        // Another terminal, or another person: theirs to ask.
        assert!(drives.ask(6, "bob", now) && drives.ask(5, "carol", now));
        // Ten seconds on, again.
        assert!(drives.ask(5, "bob", now + ASK_EVERY));
        let mut left = drives.left("bob");
        left.sort_unstable();
        assert_eq!(left, [5, 6]);
        // A driver set or a terminal forgotten drops that terminal's asks only; someone leaving,
        // their own only.
        let drive = Drive {
            session: Some(1),
            login: "alice".into(),
            name: "Alice".into(),
            app_id: None,
            guest: false,
        };
        for terminal in [5, 6] {
            assert!(drives.ask(terminal, "erin", now));
        }
        drives.set(5, drive);
        assert!(drives.ask(5, "erin", now) && !drives.ask(6, "erin", now));
        drives.forget(6);
        assert!(drives.ask(6, "erin", now) && !drives.ask(5, "erin", now));
        assert!(drives.ask(5, "dave", now));
        assert_eq!(drives.left("dave"), [5]);
        assert!(!drives.ask(5, "erin", now));
        // Nothing to orphan of a terminal nobody drives.
        drives.orphan(7, 1);
        assert!(drives.get(7).is_none());
        assert_eq!(ASK_EVERY, Duration::from_secs(10));
    }

    /// A session of `who` (none: the owner's) on `state`, of the app `app`.
    #[cfg(unix)]
    fn seat(state: &State, who: Option<&str>, app: &str) -> Arc<Session> {
        let (control, _) = tokio::sync::mpsc::unbounded_channel();
        let (terminal, _) = tokio::sync::mpsc::unbounded_channel();
        let who = who.map(|name| hive_protocol::Guest {
            name: name.into(),
            display: name.into(),
            role: ShareRole::Collaborator,
        });
        let link = (Some(app.to_owned()), None);
        let session = Session::new(state.session_id(), who, link, None, control, terminal);
        Arc::new(session)
    }

    /// The terminal `id`, opened by "alice".
    #[cfg(unix)]
    fn listed(state: &State, id: u32) {
        let terminal = hive_protocol::multiplayer::SharedTerminal {
            id,
            opener: "alice".into(),
            opener_name: "alice".into(),
            driver: "alice".into(),
            driver_name: "alice".into(),
            cwd: "/r".into(),
            worktree: Some("/r".into()),
            cols: 80,
            rows: 24,
            account: String::new(),
        };
        state.listed().insert(id, terminal);
    }

    #[cfg(unix)]
    #[test]
    fn a_teammate_with_the_owners_login_is_never_taken_for_the_owner_as_a_driver() {
        use super::super::share::testing::shared_by;
        let tmp = tempfile::tempdir().unwrap();
        // The owner "alice", and a teammate logged in as "alice" too.
        let state = shared_by(tmp.path(), "alice", "alice");
        let owner = seat(&state, None, "same");
        let twin = seat(&state, Some("alice"), "same");
        let twins = |state: &State| Drive {
            session: Some(twin.id),
            ..state.drive_of(&twin)
        };
        // The owner's terminal driven by the teammate: not its opener's, so it goes back when
        // it leaves the shared scope, and when the teammate is no Collaborator any more.
        listed(&state, 5);
        state.opened_by(5, &owner);
        state.drives.set(5, twins(&state));
        state.give_back_guest(5);
        let back = state.drives.get(5).unwrap();
        assert_eq!((back.login.as_str(), back.guest), ("alice", false));
        state.drives.set(5, twins(&state));
        state.drives_listed(&std::collections::HashSet::new());
        assert!(!state.drives.get(5).unwrap().guest);
        // The teammate's own terminal stays theirs; given back, it is theirs again, as a
        // teammate's.
        listed(&state, 6);
        state.opened_by(6, &twin);
        state.give_back_guest(6);
        state.drives_listed(&std::collections::HashSet::new());
        let kept = state.drives.get(6).unwrap();
        assert_eq!((kept.session, kept.guest), (Some(twin.id), true));
        state.give_back_now(6);
        let back = state.drives.get(6).unwrap();
        assert_eq!((back.session, back.guest), (None, true));
        // The owner's drive, dropped: the teammate's app of the same id never drives it again.
        state.opened_by(5, &owner);
        state.drives.orphan(5, owner.id);
        twin.spectating.start(3, (5, None));
        assert!(!state.drives_again(&twin, (3, 5)));
        owner.spectating.start(3, (5, None));
        assert!(state.drives_again(&owner, (3, 5)));
    }
}

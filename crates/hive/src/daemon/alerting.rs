//! Each session's own alerts of an agent (29.16, D29.6, `docs/spike/multiplayer.md` §7): an
//! agent's `agent_state` and `background_finished` go to every session that gets its terminal's
//! messages, each with its own `pending`, `notify` and `alert` ([`alerts::targets`]).
//!
//! Only the sessions the agent is sent to are given to `targets` (its terminal's own, those
//! watching it, an owner's for a terminal no session has): they are the ones that may see it, so
//! following someone or "every shared agent" never reaches an agent of a space not shared with
//! that session. A session that is not a recipient gets the state with no alert (`pending`,
//! `notify` false and `alert` null: no tone, no notification, no bell count, #5), and no
//! `background_finished` at all (it is only an alert; the state lists the command).

use std::collections::HashSet;
use std::sync::Arc;

use hive_protocol::{BackgroundAlert, Control, ListedAgent};

use super::{Session, State};
use crate::alerts::{self, Alarm, Alerted, Person};
use crate::reminders::Mark;
use crate::states::Agent;

/// The id `hive agents` is counted by among the sessions: no session has it.
const CLI: u64 = u64::MAX;

impl State {
    /// The apps whose focused window has the terminal `channel` (the service's id) in view, by
    /// their key ([`State::app_key`]).
    pub(super) fn watchers(&self, channel: u32) -> HashSet<String> {
        let sessions = self.apps.all();
        let watching = sessions
            .iter()
            .filter(|s| channel != 0 && s.watched() == channel);
        watching.map(|s| self.app_key(s)).collect()
    }

    /// Forgets what the apps of people no longer on the Sharing list saw (its sessions are
    /// closed): an agent remembers only the owner's and the listed people's.
    pub(super) async fn forget_unlisted(&self) {
        let listed = |login: &str| self.on_list(login);
        self.reminders.forget_people(&listed);
        let owner = self.owner_login();
        let keep = |key: &str| {
            let login = key.split('\n').next().unwrap_or_default();
            login == owner || self.on_list(login)
        };
        for agent in self.agents.lock().await.values_mut() {
            agent.forget_seen(&keep);
            agent.forget_people(&listed);
        }
    }

    /// The login of who drives the terminal `terminal` (29.14b's drive: its opener until it is
    /// handed over); the owner's while no connected app drives it (`Drive.session` none), so
    /// the owner's sessions get its alerts; else as listed, `None` when no terminal of that id
    /// is open.
    /// With whether it is a teammate's (29.18: a teammate named as the owner is never taken
    /// for them), when the drive says; `None` when only the terminals list names them.
    fn driver_of(&self, terminal: u32) -> Option<(String, Option<bool>)> {
        match self.drives.get(terminal) {
            Some(drive) if drive.session.is_some() => Some((drive.login, Some(drive.guest))),
            Some(_) => Some((self.owner_author().login, Some(false))),
            None => (self.listed().get(&terminal)).map(|t| (t.driver.clone(), None)),
        }
    }

    /// The sessions that get the messages of `agent`'s terminal: the only ones it alerts.
    pub(super) fn sent_to(&self, agent: &Agent, sessions: &[Arc<Session>]) -> Vec<Arc<Session>> {
        let taken = self.held_terminals(sessions);
        let gets = |s: &&Arc<Session>| s.channel_for(agent.channel, &taken).is_some();
        sessions.iter().filter(gets).cloned().collect()
    }

    /// What each of `sessions` (those `agent` is sent to), then `hive agents` when `cli`, is
    /// alerted of a change `alarm` says ([`alerts::targets`]), in their order.
    fn alerted(
        &self,
        agent: &Agent,
        alarm: Alarm,
        sessions: &[Arc<Session>],
        cli: bool,
    ) -> Vec<Alerted> {
        // One login for the owner, as the terminals list (`login_of`) and presence name them.
        let owner = self.owner_author().login;
        let driver = self.driver_of(agent.channel);
        // The owner's alone (36.15): a teammate's session is alerted as ever.
        let silence = self.silence_of(agent.project.as_deref());
        let followed: Vec<Option<String>> = sessions.iter().map(|s| self.follows(s.id)).collect();
        let keys: Vec<String> = sessions.iter().map(|s| self.app_key(s)).collect();
        let mut each: Vec<alerts::Session<'_, u64>> = (sessions.iter().zip(&followed).zip(&keys))
            .map(|((s, followed), key)| alerts::Session {
                id: s.id,
                person: s
                    .who
                    .as_ref()
                    .map_or(Person::Owner, |g| Person::Guest(&g.name)),
                following: followed.as_deref().map(|login| Person::of(login, &owner)),
                every: s.every(),
                seen: agent.seen_by(key),
                watched: agent.watchers.contains(key),
                mark: agent.marks().get(&s.person()).copied(),
                silence: silence.filter(|_| s.owner()),
            })
            .collect();
        // `hive agents` runs on the owner's socket: the owner, looking at nothing.
        each.extend(cli.then_some(alerts::Session {
            id: CLI,
            person: Person::Owner,
            following: None,
            every: false,
            seen: false,
            watched: false,
            mark: None,
            silence: None,
        }));
        let driver = driver
            .as_ref()
            .map(|(login, guest)| driver_person(login, *guest, &owner));
        let alerted = alerts::targets(alarm, driver, &each);
        alerted.into_iter().map(|(_, alerted)| alerted).collect()
    }

    /// Sends `message`, one of `agent`'s (`agent_state`, `background_finished`), to every
    /// session that gets its terminal's messages (or only to the session `only`), each with its
    /// own alerts.
    pub(super) fn agent_out(&self, agent: &Agent, message: &Control, only: Option<u64>) {
        let to = |session: &Session| only.is_none_or(|id| id == session.id);
        self.agent_to(agent, message, &to, false);
    }

    /// [`State::agent_out`] to the sessions `to` takes. `reminds`: `message` is a reminder that
    /// came (36.9), which alerts them whoever drives the agent.
    pub(super) fn agent_to(
        &self,
        agent: &Agent,
        message: &Control,
        to: &dyn Fn(&Session) -> bool,
        reminds: bool,
    ) {
        let sessions = self.apps.all();
        let scope = self.scope(&sessions);
        let taken = self.held_terminals(&sessions);
        let sent = self.sent_to(agent, &sessions);
        let alarm = Alarm {
            reminds,
            ..alarm(message)
        };
        let alerted = self.alerted(agent, alarm, &sent, false);
        for (session, mut alerted) in sent.iter().zip(alerted).filter(|(s, _)| to(s)) {
            // A reminder alerts someone who may still not read what it asks.
            let told = alerted.recipient;
            if reminds {
                alerted.recipient = true;
                alerted.notify = !agent.watchers.contains(&self.app_key(session));
            }
            if let Some(shown) = as_alerted(message, alerted, told) {
                session.deliver(agent.channel, &shown, (scope.as_ref(), &taken));
            }
        }
    }

    /// Sends every live agent's state again, without an alert, to the session `only` or to
    /// every session: what it is alerted of changed (its `alert_for`, whom it follows, a session
    /// that left).
    pub(super) async fn realert(&self, only: Option<u64>) {
        let agents = self.agents.lock().await;
        for (id, agent) in agents.iter() {
            self.agent_out(agent, &agent.message(id), only);
        }
    }

    /// Every live agent of `agents` for `hive agents` ([`State::listed_agent`]).
    pub(super) fn listed_agents(
        &self,
        agents: &std::collections::HashMap<String, Agent>,
    ) -> Vec<ListedAgent> {
        let listed = |(id, agent): (&String, &Agent)| self.listed_agent(id, agent);
        agents.iter().map(listed).collect()
    }

    /// `session`'s `view` (29.15's presence): when whom it follows changed, it is sent the
    /// agents again with its alerts.
    pub(super) async fn viewed(&self, session: &Session, viewed: super::presence::Viewed) {
        if self.presence_view(session, viewed) {
            self.realert(Some(session.id)).await;
        }
    }

    /// `session`'s `alert_for {every}`: when it changed, it is sent the agents again with its
    /// alerts.
    pub(super) async fn alert_for(&self, session: &Session, every: bool) {
        if session.alert_for(every) {
            self.realert(Some(session.id)).await;
        }
    }

    /// A session left: whom the others are alerted for may have changed (its person drove, or
    /// was followed), and what the people no longer on the Sharing list saw is forgotten.
    pub(super) async fn alerts_after_leaving(&self) {
        self.forget_unlisted().await;
        self.realert(None).await;
    }

    /// The agent `id` for `hive agents` (28.10), on the owner's socket: pending only when the
    /// owner is one of its recipients (29.16), as themself or through one of their apps, and no
    /// app of the owner's saw it (a teammate's view never makes it seen for the owner); or as
    /// the owner asked (36.9).
    pub(super) fn listed_agent(&self, id: &str, agent: &Agent) -> ListedAgent {
        let mut listed = agent.listed(id);
        let sessions = self.apps.all();
        let sent = self.sent_to(agent, &sessions);
        let alerted = self.alerted(agent, Alarm::default(), &sent, true);
        let owners = (sent.iter().map(|s| s.owner())).chain([true]);
        let to_owner = owners.zip(&alerted).any(|(owner, a)| owner && a.recipient);
        let mine = format!("{}\n", self.owner_login());
        let seen = agent.seen_where(&|key| key.starts_with(&mine));
        listed.pending = match agent.marks().get(&None) {
            Some(Mark::Kept | Mark::Due) => true,
            Some(Mark::Remind { .. }) => false,
            None => listed.state.pending() && to_owner && !seen,
        };
        listed
    }
}

/// What a change of `message` asks of its recipients: its state needs the user (an
/// `agent_state`), or it alerts (one with an `alert`, a failed background command).
fn alarm(message: &Control) -> Alarm {
    match message {
        Control::AgentState { state, alert, .. } => Alarm {
            pending: state.pending(),
            alert: alert.is_some(),
            action: state.asks_action(),
            ..Alarm::default()
        },
        Control::BackgroundFinished { alert, .. } => Alarm {
            alert: *alert == BackgroundAlert::Failed,
            ..Alarm::default()
        },
        _ => Alarm::default(),
    }
}

/// `message` as one session is sent it, `alerted` as it is, with what the agent asks only when
/// `told` (36.10: a command may hold a secret, so only its recipients are); `None`: not sent to it.
fn as_alerted(message: &Control, alerted: Alerted, told: bool) -> Option<Control> {
    let mut message = message.clone();
    match &mut message {
        Control::AgentState {
            pending,
            notify,
            alert,
            kept,
            remind_at,
            asks,
            asks_since_ms,
            quiet,
            ..
        } => {
            *asks = asks.take().filter(|_| told);
            *asks_since_ms = asks_since_ms.filter(|_| told);
            // Reminded of later (36.9), its state alerts nobody meanwhile.
            let now = alerted.remind_at.is_none();
            *pending = alerted.pending;
            *notify = alerted.notify && now;
            *alert = alert.filter(|_| alerted.recipient && now);
            *kept = alerted.kept;
            *remind_at = alerted.remind_at;
            *quiet = alerted.quiet;
        }
        Control::BackgroundFinished { notify, quiet, .. } => {
            if !alerted.recipient {
                return None;
            }
            *notify = alerted.notify;
            *quiet = alerted.quiet;
        }
        _ => {}
    }
    Some(message)
}

/// A driver as [`alerts`] knows them: a teammate or the owner as the drive says, else by login.
fn driver_person<'a>(login: &'a str, guest: Option<bool>, owner: &'a str) -> Person<'a> {
    match guest {
        Some(true) => Person::Guest(login),
        Some(false) => Person::Owner,
        None => Person::of(login, owner),
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

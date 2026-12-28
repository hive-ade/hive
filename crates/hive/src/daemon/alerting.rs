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
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Instant;

use hive_protocol::{AgentState, BackgroundAlert, Control, ListedAgent, Stop};

use super::{Session, State};
use crate::alerts::{self, Alarm, Alerted, Person};
use crate::bursts::{Bursts, Cause};
use crate::reminders::{Mark, Who};
use crate::rules::Rule;
use crate::states::Agent;

/// The id `hive agents` is counted by among the sessions: no session has it.
const CLI: u64 = u64::MAX;

/// An alert of an agent stopped by a cause that stops others too (36.11).
#[derive(Clone, Copy)]
struct Stopping {
    /// Its turn just failed; else it is told to wait for you later, still stopped (Claude Code's
    /// idle notice).
    now: bool,
    /// When, by the wall clock (ms since the epoch).
    at: u64,
}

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
        self.bursts().forget_people(&listed);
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

    /// The sessions that get the messages of `agent`'s terminal: the only ones it alerts; none
    /// while that terminal, closed, is held for its Undo (36.20).
    pub(super) fn sent_to(&self, agent: &Agent, sessions: &[Arc<Session>]) -> Vec<Arc<Session>> {
        let taken = self.held_terminals(sessions);
        let held = self.holds.has(agent.channel);
        let gets = |s: &&Arc<Session>| !held && s.channel_for(agent.channel, &taken).is_some();
        sessions.iter().filter(gets).cloned().collect()
    }

    /// What each of `sessions` (those `agent` is sent to), then `hive agents` when `cli`, is
    /// alerted of a change `alarm` says ([`alerts::targets`]), in their order; `stopping`, when it
    /// alerts of a stop (36.11).
    fn alerted(
        &self,
        agent: &Agent,
        alarm: Alarm,
        sessions: &[Arc<Session>],
        cli: bool,
        stopping: Option<Stopping>,
    ) -> Vec<Alerted> {
        // One login for the owner, as the terminals list (`login_of`) and presence name them.
        let owner = self.owner_author().login;
        let driver = self.driver_of(agent.channel);
        // The owner's alone (36.15): a teammate's session is alerted as ever.
        let silence = self.silence_of(agent.project.as_deref());
        let followed: Vec<Option<String>> = sessions.iter().map(|s| self.follows(s.id)).collect();
        let keys: Vec<String> = sessions.iter().map(|s| self.app_key(s)).collect();
        // An app another of its burst alerted; the idle notices of a group say nothing new to it.
        let told = |s: &Session, app: &str| {
            let group = stopping.zip(agent.group(&s.person()));
            group.is_some_and(|(stop, group)| match stop.now {
                true => group.told(app, agent.channel, stop.at),
                false => group.known(app),
            })
        };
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
                told: told(s, key),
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
            silence,
            told: false,
        }));
        let driver = driver
            .as_ref()
            .map(|(login, guest)| driver_person(login, *guest, &owner));
        let alerted = alerts::targets(alarm, driver, &each);
        alerted.into_iter().map(|(_, alerted)| alerted).collect()
    }

    fn bursts(&self) -> MutexGuard<'_, Bursts> {
        self.bursts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `agent` changed, as `message` says: sent to every session. When it stopped for a cause that
    /// stops others too (36.11), it joins first the group of each person it alerts, the owner's
    /// with no app connected too; not one of a closed terminal held for its Undo (36.20). Called
    /// with the agents lock held, so two never both begin one.
    pub(super) fn agent_changed(&self, agent: &mut Agent, message: &Control) {
        let stop = stopping(agent, message).filter(|stop| stop.now);
        if let Some(stop) = stop.filter(|_| !self.holds.has(agent.channel)) {
            self.join_groups(agent, alarm(message), stop.at);
        }
        self.agent_out(agent, message, None);
    }

    /// `agent`, stopped as `alarm` says, joins the group of each person it alerts at `at`.
    fn join_groups(&self, agent: &mut Agent, alarm: Alarm, at: u64) {
        if let Some(cause) = agent.cause() {
            let sent = self.sent_to(agent, &self.apps.all());
            let alerted = self.alerted(agent, alarm, &sent, true, None);
            let people = sent.iter().map(|s| s.person()).chain([None]);
            let people: HashSet<Who> = (people.zip(alerted))
                .filter_map(|(who, alerted)| alerted.joins.then_some(who))
                .collect();
            let mut bursts = self.bursts();
            let group = |who: Who| {
                let group = bursts.join(who.clone(), &cause, agent.channel, at);
                (who, group)
            };
            let groups = people.into_iter().map(group).collect();
            agent.grouped(groups);
        }
    }

    /// `agent`'s closed terminal was taken back (36.20): it is in its groups again, or joins them
    /// at `now_ms` when it stopped meanwhile, a quiet stop: with no alert, and heard when it stops
    /// again.
    pub(super) fn regroup(&self, id: &str, agent: &mut Agent, now_ms: u64) {
        if agent.back_in_groups() {
            let alarm = Alarm {
                alert: true,
                ..alarm(&agent.message(id))
            };
            self.join_groups(agent, alarm, now_ms);
            for session in self.sent_to(agent, &self.apps.all()) {
                if let Some(group) = agent.group(&session.person()) {
                    group.sent(self.app_key(&session), agent.channel, false, now_ms);
                }
            }
        }
    }

    /// Why `agent` stopped, for `session`, one of its recipients (36.11): with the account's name
    /// for the owner alone, when there are several.
    fn stop_for(&self, agent: &Agent, session: &Session) -> Option<Stop> {
        let group = agent.group(&session.person())?.id;
        let Cause { account, reason } = agent.cause()?;
        let named = session.owner() && !self.settings.account_dirs().is_empty();
        let account = named.then(|| self.settings.account_name(account.as_deref()));
        Some(Stop {
            reason,
            group,
            account,
        })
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
        // A reminder that came is no stop.
        let stopping = stopping(agent, message).filter(|_| !reminds);
        let alerted = self.alerted(agent, alarm, &sent, false, stopping);
        for (session, mut alerted) in sent.iter().zip(alerted).filter(|(s, _)| to(s)) {
            // A reminder alerts someone who may still not read what it asks.
            let told = alerted.recipient;
            if reminds {
                alerted.recipient = true;
                alerted.notify = !agent.watchers.contains(&self.app_key(session));
            }
            let group = agent.group(&session.person()).filter(|_| alerted.joins);
            if let Some((stop, group)) = stopping.zip(group) {
                let app = self.app_key(session);
                group.sent(app, agent.channel, alerted.notify, stop.at);
            }
            let stop = self.stop_for(agent, session).filter(|_| told);
            if let Some(shown) = as_alerted(message, alerted, told, stop) {
                session.deliver(agent.channel, &shown, (scope.as_ref(), &taken));
            }
        }
    }

    /// Tells the owner's apps that the agent `id` met `rule`, one of their own (37.9), whoever
    /// drives it: with what the rule asks for, held back as any other alert is (a silenced space,
    /// the agent in view), or when too many rules alerted just now. Never a teammate, nor the
    /// agent of a closed terminal held for its Undo (36.20).
    pub(super) fn rule_alert(&self, id: &str, agent: &Agent, rule: Rule, now: Instant) {
        let sessions = self.apps.all();
        let taken = self.held_terminals(&sessions);
        let scope = self.scope(&sessions);
        let mut sent = self.sent_to(agent, &sessions);
        sent.retain(|session| session.owner());
        // No action is asked of the user, whatever else their silence lets through.
        let silence = self.silence_of(agent.project.as_deref());
        let quiet = alerts::held_back(Alarm::default(), silence, false);
        let watched = |session: &Session| agent.watchers.contains(&self.app_key(session));
        // Only what some app will play or show uses up what may be loud.
        let asks = (sent.iter()).any(|session| rule.tone || rule.notify && !watched(session));
        let mut latest = self.loud.lock().unwrap_or_else(PoisonError::into_inner);
        let loud = asks && !quiet && latest.take(now);
        drop(latest);
        for session in sent {
            let message = Control::RuleAlert {
                id: id.to_owned(),
                rule: rule.name.clone(),
                tone: loud && rule.tone,
                notify: loud && rule.notify && !watched(&session),
            };
            session.deliver(agent.channel, &message, (scope.as_ref(), &taken));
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

    /// Every live agent of `agents` for `hive agents` ([`State::listed_agent`]), but those of a
    /// closed terminal held for its Undo (36.20).
    pub(super) fn listed_agents(
        &self,
        agents: &std::collections::HashMap<String, Agent>,
    ) -> Vec<ListedAgent> {
        let listed = |(id, agent): (&String, &Agent)| self.listed_agent(id, agent);
        let shown = agents.iter().filter(|(_, a)| !self.holds.has(a.channel));
        shown.map(listed).collect()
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
        let alerted = self.alerted(agent, Alarm::default(), &sent, true, None);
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

/// Whether `message`, `agent`'s, alerts of a stop, and which.
fn stopping(agent: &Agent, message: &Control) -> Option<Stopping> {
    let Control::AgentState {
        alert: Some(_),
        state,
        since_ms,
        ..
    } = message
    else {
        return None;
    };
    agent.cause().map(|_| Stopping {
        now: *state == AgentState::Error,
        at: *since_ms,
    })
}

/// `message` as one session is sent it, `alerted` as it is, with what the agent asks only when
/// `told` (36.10: a command may hold a secret, so only its recipients are) and why it stopped
/// (`why`, 36.11); `None`: not sent to it.
fn as_alerted(
    message: &Control,
    alerted: Alerted,
    told: bool,
    why: Option<Stop>,
) -> Option<Control> {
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
            stop,
            ..
        } => {
            *stop = why;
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

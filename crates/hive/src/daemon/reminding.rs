//! An agent kept pending, or reminded of later (36.9): each person's own, as what they saw is
//! (29.16). The agent holds the marks (`states::Agent`), [`crate::reminders`] keeps them across a
//! restart, and [`super::alerting`] sends each session what its person's say.

use std::collections::{HashMap, HashSet};

use hive_protocol::AgentMark;

use super::{Session, State};
use crate::reminders::{self, Marks, Who};
use crate::states::Agent;

impl State {
    /// `session`'s person asks for `mark` of the agent `id` at `now_ms`: each of their apps is
    /// sent the agent again. An error for an agent the session is not sent (as for one that does
    /// not run), one at work, a time no reminder may have, or too many marks.
    pub(super) async fn mark_agent(
        &self,
        session: &Session,
        id: &str,
        mark: AgentMark,
        now_ms: u64,
    ) -> Result<(), String> {
        let mark = reminders::asked(mark, now_ms)?;
        let mut agents = self.agents.lock().await;
        let sessions = self.apps.all();
        let sent = |agent: &Agent| {
            let sent = self.sent_to(agent, &sessions);
            sent.iter().any(|s| s.id == session.id)
        };
        let agent = (agents.get_mut(id))
            .filter(|agent| sent(agent))
            .ok_or("That agent is no longer running")?;
        let who = session.person();
        if mark.is_some() {
            if !agent.rests() {
                return Err("That agent is at work: it does not wait for you".to_owned());
            }
            self.reminders.room(id, &who)?;
        }
        if agent.mark(who.clone(), mark) {
            self.keep_marks(id, agent);
            self.agent_to(agent, &agent.message(id), &|s| s.person() == who, false);
        }
        Ok(())
    }

    /// Alerts a person whose reminder of one of `agents` came by `now_ms`, as of a new pending
    /// agent. One reminder a tick: many due at once ("tomorrow") never pass what an app takes
    /// of a remote host's notifications (26.19). One whose person has no app here to alert waits
    /// for it.
    pub(super) fn remind(&self, agents: &mut HashMap<String, Agent>, now_ms: u64) {
        let sessions = self.apps.all();
        for (id, agent) in agents.iter_mut() {
            // What a state changed by the tick itself ended.
            self.keep_marks(id, agent);
            if agent.marks().is_empty() {
                continue;
            }
            let sent = self.sent_to(agent, &sessions);
            let reached = sent.iter().map(|s| s.person()).collect();
            let viewing = self.viewing(agent.channel);
            if let Some(who) = agent.remind(now_ms, &reached, &viewing) {
                self.keep_marks(id, agent);
                self.agent_to(agent, &agent.reminder(id), &|s| s.person() == who, true);
                return;
            }
        }
    }

    /// The people with the terminal `channel` (the service's id) in view of a focused window.
    pub(super) fn viewing(&self, channel: u32) -> HashSet<Who> {
        let sessions = self.apps.all();
        let viewing = sessions
            .iter()
            .filter(|s| channel != 0 && s.watched() == channel);
        viewing.map(|s| s.person()).collect()
    }

    /// Keeps the marks the agent `id` has now, when they changed.
    pub(super) fn keep_marks(&self, id: &str, agent: &Agent) {
        self.reminders
            .keep(id, agent.marks(), crate::hook::now_ms());
    }

    /// The session `id` ended, and its marks with it.
    pub(super) fn forget_marks(&self, id: &str) {
        self.reminders
            .keep(id, &Marks::new(), crate::hook::now_ms());
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

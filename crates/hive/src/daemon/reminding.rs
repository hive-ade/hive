//! An agent kept pending, or reminded of later (36.9): each person's own, as what they saw is
//! (29.16). The agent holds the marks (`states::Agent`), [`crate::reminders`] keeps them across a
//! restart, and [`super::alerting`] sends each session what its person's say.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use hive_protocol::AgentMark;

use super::{Session, State};
use crate::reminders::{self, CHANGES_MOST, CHANGES_WINDOW, Marks, Who};
use crate::sessions::valid_id;
use crate::states::Agent;

impl State {
    /// `session`'s person asks for `mark` of the agent `id` at `now_ms`: each of their apps is
    /// sent the agent again. An error for an agent the session is not sent (as for one that does
    /// not run), one at work, a time no reminder may have, too many marks, or a teammate's
    /// changes too fast.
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
            // Kept in a file with a cap: one id as long as it would stop everyone's marks.
            if !valid_id(id) {
                return Err("That agent's session id is not one of Claude's".to_owned());
            }
            if !agent.rests() {
                return Err("That agent is at work: it does not wait for you".to_owned());
            }
            self.reminders.room(id, &who)?;
        }
        if agent.marks().get(&who) == mark.as_ref() {
            return Ok(());
        }
        if !self.reminders.may_change(&who, Instant::now()) {
            return Err(format!(
                "You kept agents pending or set reminders {CHANGES_MOST} times in the last {} \
                 seconds; wait a little",
                CHANGES_WINDOW.as_secs()
            ));
        }
        agent.mark(who.clone(), mark);
        self.keep_marks(id, agent);
        self.agent_to(agent, &agent.message(id), &|s| s.person() == who, false);
        Ok(())
    }

    /// Alerts each person whose reminder of one of `agents` came by `now_ms`, as of a new pending
    /// agent. One a person a tick, the oldest first: many due at once ("tomorrow") never pass
    /// what an app takes of a remote host's notifications (26.19), and nobody's hold back
    /// another's. One whose person has no app here to alert waits for it.
    pub(super) fn remind(&self, agents: &mut HashMap<String, Agent>, now_ms: u64) {
        let sessions = self.apps.all();
        let mut came: Vec<(Who, u64, String)> = Vec::new();
        for (id, agent) in agents.iter() {
            // What a state changed by the tick itself ended.
            self.keep_marks(id, agent);
            for (who, at_ms) in agent.due(now_ms) {
                let sent = self.sent_to(agent, &sessions);
                if sent.iter().any(|s| s.person() == *who) {
                    came.push((who.clone(), at_ms, id.clone()));
                }
            }
        }
        // By person, then the oldest: the first of each.
        came.sort();
        came.dedup_by(|next, first| next.0 == first.0);
        for (id, agent) in agents.iter_mut() {
            for (who, _, _) in came.iter().filter(|(_, _, of)| of == id) {
                agent.remind(who, &self.viewing(agent.channel));
                self.keep_marks(id, agent);
                self.agent_to(agent, &agent.reminder(id), &|s| s.person() == *who, true);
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

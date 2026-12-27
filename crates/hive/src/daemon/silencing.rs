//! A space the owner silenced (36.15): theirs alone, on the service it is a space of (a remote
//! host's own service keeps its own). [`crate::silences`] keeps them, [`crate::alerts`] says what
//! they hold back; here the app's requests are answered, and each message of an alert is made
//! `quiet` for the owner's sessions.

use std::borrow::Cow;

use hive_protocol::multiplayer::Mention;
use hive_protocol::{Control, Silence};

use super::{Session, State};
use crate::hook::now_ms;
use crate::silences;

impl State {
    /// The owner, by their app `session`, silences the space `id` at `now_ms`, or (none) lets
    /// it alert again: every app of theirs is told, and sent the agents again, with nothing of
    /// what was held back; only `session` when it is so already. An error for a space that is
    /// not there, or a time no silence may have.
    pub(super) async fn silence_space(
        &self,
        session: &Session,
        id: &str,
        silence: Option<Silence>,
        now_ms: u64,
    ) -> Result<(), String> {
        let silence = silence.map(|s| silences::asked(s, now_ms)).transpose()?;
        let _sending = self.silences_sent.lock().await;
        let spaces = self.projects.space_choices();
        if !spaces.iter().any(|space| space.id == id) {
            return Err("That space is no longer there".to_owned());
        }
        if self.silences.set(id, silence) {
            self.silences_changed().await;
            // One with a time to end at needs the tick.
            self.tick.notify_one();
        } else {
            self.reply(session, 0, &self.silences_message());
        }
        Ok(())
    }

    /// The tick at `now_ms`: a silence whose time came is over, without a word of what it held
    /// back.
    pub(super) async fn end_silences(&self, now_ms: u64) {
        let _sending = self.silences_sent.lock().await;
        if self.silences.end(now_ms) {
            self.silences_changed().await;
        }
    }

    /// The silences of the spaces that are gone go with them.
    pub(super) async fn forget_silences(&self) {
        let _sending = self.silences_sent.lock().await;
        let spaces = self.projects.space_choices();
        let exists = |id: &str| spaces.iter().any(|space| space.id == id);
        if self.silences.forget(exists) {
            self.silences_changed().await;
        }
    }

    /// The owner's silences to `session`, listing its projects anew, when there are some.
    pub(super) async fn welcome_silences(&self, session: &Session) {
        let _sending = self.silences_sent.lock().await;
        let spaces = self.silences.all(now_ms());
        if session.owner() && !spaces.is_empty() {
            self.reply(session, 0, &Control::Silences { spaces });
        }
    }

    fn silences_message(&self) -> Control {
        let spaces = self.silences.all(now_ms());
        Control::Silences { spaces }
    }

    /// The silences changed: the owner's apps get them (`roles::audience`: no teammate does),
    /// and the agents again, without an alert. Called with `silences_sent` held.
    async fn silences_changed(&self) {
        self.to_app(0, &self.silences_message()).await;
        let agents = self.agents.lock().await;
        for (id, agent) in agents.iter() {
            self.agent_to(agent, &agent.message(id), &|s| s.owner(), false);
        }
    }

    /// How the space of the project `project` is silenced now, if it is; an agent of no
    /// followed project never is.
    pub(super) fn silence_of(&self, project: Option<&str>) -> Option<Silence> {
        let mut silenced = self.silences.all(now_ms());
        // Most often none is: nothing is looked up.
        let project = project.filter(|_| !silenced.is_empty())?;
        // A group's folder may be read.
        let space = tokio::task::block_in_place(|| self.projects.space_of(project))?;
        silenced.remove(&space)
    }

    /// The worktrees of the spaces silenced now, by path.
    fn silenced_worktrees(&self) -> Vec<String> {
        let silenced: Vec<String> = self.silences.all(now_ms()).into_keys().collect();
        // Most often none is: nothing is listed, which may ask git.
        if silenced.is_empty() {
            return Vec::new();
        }
        tokio::task::block_in_place(|| self.projects.worktrees_in(&silenced))
    }

    /// Sends the terminal `channel`'s own alert (17.25: a long command's end, a program's
    /// notification) to every session, held back from the owner's in a silenced space. No agent
    /// of its asks for anything here, so "except" lets none through.
    pub(super) fn terminal_alert(&self, channel: u32, message: &Control) {
        let worktree = (self.listed().get(&channel)).and_then(|t| t.worktree.clone());
        let silenced = worktree.is_some_and(|path| self.silenced_worktrees().contains(&path));
        let sessions = self.apps.all();
        let scope = self.scope(&sessions);
        let taken = self.held_terminals(&sessions);
        for session in &sessions {
            let message = match silenced && session.owner() {
                true => Cow::Owned(hushed(message)),
                false => Cow::Borrowed(message),
            };
            session.deliver(channel, &message, (scope.as_ref(), &taken));
        }
    }

    /// `items`, `session`'s person's mentions (29.17), each unread one `quiet` for the owner
    /// when its worktree is in a silenced space.
    pub(super) fn hushed_mentions(
        &self,
        session: &Session,
        mut items: Vec<Mention>,
    ) -> Vec<Mention> {
        if !session.owner() || items.iter().all(|m| m.read) {
            return items;
        }
        let silenced = self.silenced_worktrees();
        for item in items.iter_mut().filter(|m| !m.read) {
            item.quiet = silenced.contains(&item.worktree);
        }
        items
    }
}

/// A terminal's own alert, held back: its inbox item alone.
fn hushed(message: &Control) -> Control {
    let mut message = message.clone();
    if let Control::TerminalNotification { notify, .. } = &mut message {
        *notify = false;
    }
    if let Control::CommandFinished { quiet, .. } | Control::TerminalNotification { quiet, .. } =
        &mut message
    {
        *quiet = true;
    }
    message
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

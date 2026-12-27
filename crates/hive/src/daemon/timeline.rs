//! The timeline an app of the owner's shows (37.8, [`crate::timeline`]): answered when it asks,
//! then sent on the agents' tick when it changed, until it is closed. Nothing runs meanwhile, so
//! nothing outlives the session.

use std::collections::HashMap;

use hive_protocol::{Control, Timeline};

use super::{Session, State};
use crate::spans::Spans;
use crate::states::Agent;
use crate::timeline::timeline;

/// The agent, and which of its turns, an app shows, as it was last sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shown {
    id: String,
    turn: Option<u64>,
    sent: Timeline,
}

impl Shown {
    fn message(&self) -> Control {
        Control::Timeline {
            id: self.id.clone(),
            timeline: self.sent.clone(),
        }
    }

    /// The new message, when `record` changed since the last: what only grew with the time did
    /// not, so it is read again as of then.
    fn next(&mut self, record: &Spans, at_ms: u64) -> Option<Control> {
        if timeline(record, self.turn, self.sent.at_ms) == self.sent {
            return None;
        }
        self.sent = timeline(record, self.turn, at_ms);
        Some(self.message())
    }
}

impl State {
    /// Answers `watch_timeline`; an agent that is no more has none, and is not watched.
    pub(super) async fn watch_timeline(&self, session: &Session, id: String, turn: Option<u64>) {
        let agents = self.agents.lock().await;
        let agent = agents.get(&id);
        let none = Spans::default();
        let record = agent.map_or(&none, Agent::spans);
        let sent = timeline(record, turn, crate::hook::now_ms());
        let shown = Shown { id, turn, sent };
        self.reply(session, 0, &shown.message());
        // Under the agents lock: no tick comes between the answer and what it changes from.
        *session.timeline() = agent.is_some().then_some(shown);
    }

    /// Sends each app the timeline it shows, if it changed; `agents`' tick, at `at_ms`.
    pub(super) fn send_timelines(&self, agents: &HashMap<String, Agent>, at_ms: u64) {
        for session in self.apps.all() {
            let mut shown = session.timeline();
            let Some(of) = shown.as_mut() else { continue };
            // An agent that ended took its record with it: the app keeps what it shows.
            let Some(agent) = agents.get(&of.id) else {
                *shown = None;
                continue;
            };
            let message = of.next(agent.spans(), at_ms);
            drop(shown);
            if let Some(message) = message {
                self.reply(&session, 0, &message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use hive_protocol::Frame;
    use serde_json::json;
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::super::{app, test_app, test_state};
    use super::*;
    use crate::adapter::{Adapter, ClaudeCode};

    /// A timeline: whose, its turns' numbers, and the one shown with its calls.
    type Got = (String, Vec<u64>, Option<(u64, u32)>);

    /// The timelines `queue` got.
    fn got(queue: &mut UnboundedReceiver<Frame>) -> Vec<Got> {
        let mut got = Vec::new();
        while let Ok(frame) = queue.try_recv() {
            if let Ok(Control::Timeline { id, timeline }) = frame.to_control() {
                let turns = timeline.turns.iter().map(|turn| turn.n).collect();
                let calls = |lanes: &[hive_protocol::Lane]| lanes.iter().map(|l| l.calls).sum();
                let shown = timeline.shown.map(|shown| (shown.n, calls(&shown.lanes)));
                got.push((id, turns, shown));
            }
        }
        got
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_app_gets_the_timeline_it_asked_for_again_only_when_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (session, mut queue, _terminal) = test_app(&state, None);
        let (_other, mut others, _their_terminal) = test_app(&state, None);
        let start = Instant::now();
        state
            .agents
            .lock()
            .await
            .insert("s".into(), Agent::new(1, start, 0));
        let hook = async |ns: u64, name: &str| {
            let call =
                json!({"session_id": "s", "tool_name": "Bash", "tool_use_id": ns.to_string()});
            let event = ClaudeCode.translate(name, Some("1".into()), call);
            let mut agents = state.agents.lock().await;
            let agent = agents.get_mut("s").unwrap();
            agent.apply("s", &event, ns, start, &|_| None);
        };
        let ask = async |request: &Control| {
            let frame = Frame::control(0, request);
            assert_eq!(app::app_frame(&state, &session, frame).await, None);
        };
        let watch = |turn| Control::WatchTimeline {
            id: "s".into(),
            turn,
        };
        let quiet = HashMap::new();
        let mut now = start;
        let mut tick = async || {
            now += Duration::from_secs(1);
            state.tick_agents(&quiet, now).await;
        };
        let told = |turns: &[u64], shown| vec![("s".to_owned(), turns.to_vec(), shown)];
        // Nothing until it asks.
        hook(1, "UserPromptSubmit").await;
        tick().await;
        assert_eq!(got(&mut queue), []);
        ask(&watch(None)).await;
        assert_eq!(got(&mut queue), told(&[1], Some((1, 0))));
        // Time alone changes nothing; a call does, once.
        tick().await;
        assert_eq!(got(&mut queue), []);
        hook(2, "PreToolUse").await;
        tick().await;
        tick().await;
        assert_eq!(got(&mut queue), told(&[1], Some((1, 1))));
        // The newest is shown, whichever it is; one chosen stays.
        hook(3, "Stop").await;
        hook(4, "UserPromptSubmit").await;
        tick().await;
        assert_eq!(got(&mut queue), told(&[3, 1], Some((3, 0))));
        ask(&watch(Some(1))).await;
        hook(5, "PreToolUse").await;
        tick().await;
        let first = told(&[3, 1], Some((1, 1)));
        assert_eq!(got(&mut queue), [first.clone(), first].concat());
        // Closed, or with the page that showed it gone: no more.
        ask(&Control::UnwatchTimeline).await;
        hook(6, "PreToolUse").await;
        tick().await;
        assert_eq!(got(&mut queue), []);
        ask(&watch(None)).await;
        assert_eq!(got(&mut queue).len(), 1);
        ask(&Control::Resync).await;
        hook(7, "PreToolUse").await;
        tick().await;
        assert_eq!(got(&mut queue), []);
        // The agent ended: no more either, and one asked for then has nothing.
        ask(&watch(None)).await;
        assert_eq!(got(&mut queue).len(), 1);
        state.agents.lock().await.remove("s");
        tick().await;
        assert_eq!(got(&mut queue), []);
        assert_eq!(*session.timeline(), None);
        ask(&watch(None)).await;
        assert_eq!(got(&mut queue), told(&[], None));
        assert_eq!(*session.timeline(), None);
        // Never to another app.
        assert_eq!(got(&mut others), []);
    }
}

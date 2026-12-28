//! The timeline an app of the owner's shows (37.8, [`crate::timeline`]): answered when it asks,
//! then sent on the agents' tick when it changed, and a last time before its agent goes, until it
//! is closed. Nothing runs meanwhile, so nothing outlives the session. Each is whole, and up to
//! about a megabyte: while one waits to be written none is queued behind it, so an app that stops
//! reading costs one, and gets the latest once it reads again.

use std::collections::HashMap;

use hive_protocol::{Control, Frame, Timeline};

use super::{Session, State};
use crate::spans::Spans;
use crate::states::Agent;
use crate::timeline::timeline;

/// The agent, and which of its turns, an app shows, as it was last sent; `None`: not yet.
#[derive(Debug, PartialEq, Eq)]
struct Shown {
    id: String,
    turn: Option<u64>,
    sent: Option<Timeline>,
}

/// The timeline a session's app shows, if it does.
#[derive(Default)]
pub(super) struct View {
    shown: Option<Shown>,
    /// The last one queued for it, whose bytes the queue shares until they are written.
    queued: Option<Frame>,
}

impl View {
    /// No more to this app, until it asks again.
    pub(super) fn close(&mut self) {
        self.shown = None;
    }

    /// The next one to queue at `at_ms`, when what the app shows changed since the last: what only
    /// grew with the time did not, so it is read again as of then.
    fn next(&mut self, agents: &HashMap<String, Agent>, at_ms: u64) -> Option<Frame> {
        if (self.queued.as_ref()).is_some_and(|frame| !frame.payload.is_unique()) {
            return None;
        }
        self.queued = None;
        let shown = self.shown.as_mut()?;
        let none = Spans::default();
        let agent = agents.get(&shown.id);
        let of = |at_ms| timeline(agent.map_or(&none, Agent::spans), shown.turn, at_ms);
        // An agent that ended took its record with it: the app keeps what it shows.
        let same = |sent: &Timeline| agent.is_none() || of(sent.at_ms) == *sent;
        if !shown.sent.as_ref().is_some_and(same) {
            let timeline = of(at_ms);
            let id = shown.id.clone();
            shown.sent = Some(timeline.clone());
            self.queued = Some(Frame::control(0, &Control::Timeline { id, timeline }));
        }
        if agent.is_none() {
            self.shown = None;
        }
        self.queued.clone()
    }
}

impl State {
    /// Answers `watch_timeline`; an agent that is no more has none, and is not watched.
    pub(super) async fn watch_timeline(&self, session: &Session, id: String, turn: Option<u64>) {
        let agents = self.agents.lock().await;
        let sent = None;
        session.timeline().shown = Some(Shown { id, turn, sent });
        send(session, &agents, crate::hook::now_ms());
    }

    /// Sends each app the timeline it shows, if it changed: on the `agents`' tick, at `at_ms`, and
    /// before one of them goes.
    pub(super) fn send_timelines(&self, agents: &HashMap<String, Agent>, at_ms: u64) {
        for session in self.apps.all() {
            send(&session, agents, at_ms);
        }
    }
}

/// Sends `session`'s app, which is the owner's (`roles`), the timeline it shows, if it changed.
fn send(session: &Session, agents: &HashMap<String, Agent>, at_ms: u64) {
    let next = session.timeline().next(agents, at_ms);
    if let Some(frame) = next {
        session.frame(frame);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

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
        let first = told(&[3, 1], Some((1, 1)));
        ask(&watch(Some(1))).await;
        assert_eq!(got(&mut queue), first);
        hook(5, "PreToolUse").await;
        tick().await;
        assert_eq!(got(&mut queue), first);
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
        let kept = state.agents.lock().await.remove("s").unwrap();
        tick().await;
        assert_eq!(got(&mut queue), []);
        assert_eq!(session.timeline().shown, None);
        ask(&watch(None)).await;
        assert_eq!(got(&mut queue), told(&[], None));
        assert_eq!(session.timeline().shown, None);
        state.agents.lock().await.insert("s".into(), kept);
        // While one waits to be written none is queued behind it, asked for or not; then the
        // latest is.
        ask(&watch(None)).await;
        for ns in [8, 9] {
            hook(ns, "PreToolUse").await;
            tick().await;
        }
        ask(&watch(Some(1))).await;
        assert_eq!(got(&mut queue), told(&[3, 1], Some((3, 3))));
        tick().await;
        assert_eq!(got(&mut queue), told(&[3, 1], Some((1, 1))));
        tick().await;
        assert_eq!(got(&mut queue), []);
        // An agent that ends is told a last time, before it goes.
        ask(&watch(None)).await;
        got(&mut queue);
        let end = json!({"session_id": "s", "tool_name": "Bash", "tool_use_id": "last"});
        for (ns, name) in [(10, "PreToolUse"), (11, "SessionEnd")] {
            let event = ClaudeCode.translate(name, Some("1".into()), end.clone());
            state.saw(&event, ns).await;
        }
        let mut last = Vec::new();
        while let Ok(frame) = queue.try_recv() {
            match frame.to_control() {
                Ok(Control::Timeline { timeline, .. }) => last.push(timeline.shown.map(|of| of.n)),
                Ok(Control::AgentRemoved { .. }) => last.push(None),
                _ => {}
            }
        }
        assert_eq!(last, [Some(3), None]);
        // Never to another app.
        assert_eq!(got(&mut others), []);
    }
}

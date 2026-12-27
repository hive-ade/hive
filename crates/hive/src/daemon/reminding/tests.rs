//! Agents kept pending and reminded of, in-process: the owner's app and bob's, seated on one
//! shared service, both sent the owner's agent `s` of the terminal 8 (bob watches it), with the
//! time given.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use hive_protocol::{AgentMark, Alert, Control, Frame, Guest, ListedAgent, ShareRole, Sharing};
use tokio::sync::mpsc;

use super::super::share::testing::*;
use super::super::*;
use crate::adapter::{Adapter, ClaudeCode};
use crate::reminders::{CHANGES_MOST, Mark, Marks};
use crate::states::Agent;

/// Now, on the wall clock the service was started with.
fn now() -> u64 {
    crate::hook::now_ms()
}

const HOUR: u64 = 3600 * 1000;

struct App {
    session: Arc<Session>,
    sent: mpsc::UnboundedReceiver<Frame>,
}

/// What one `agent_state` says to its app.
#[derive(Debug, PartialEq)]
struct Said {
    pending: bool,
    alert: Option<Alert>,
    notify: bool,
    kept: bool,
    remind_at: Option<u64>,
}

const PENDING: Said = Said {
    pending: true,
    alert: None,
    notify: false,
    kept: false,
    remind_at: None,
};
const SEEN: Said = Said {
    pending: false,
    ..PENDING
};
const KEPT: Said = Said {
    kept: true,
    ..PENDING
};
fn reminded(at_ms: u64) -> Said {
    Said {
        remind_at: Some(at_ms),
        ..SEEN
    }
}

impl App {
    /// The agents' states it was sent since the last look.
    fn said(&mut self) -> Vec<Said> {
        let mut out = Vec::new();
        while let Ok(frame) = self.sent.try_recv() {
            if let Control::AgentState {
                pending,
                alert,
                notify,
                kept,
                remind_at,
                ..
            } = frame.to_control().unwrap()
            {
                out.push(Said {
                    pending,
                    alert,
                    notify,
                    kept,
                    remind_at,
                });
            }
        }
        out
    }

    /// The errors it was sent.
    fn errors(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(frame) = self.sent.try_recv() {
            if let Control::Error { message } = frame.to_control().unwrap() {
                out.push(message);
            }
        }
        out
    }
}

fn seat(state: &Arc<State>, who: Option<&str>, app: &str) -> App {
    let (control, sent) = mpsc::unbounded_channel();
    let (terminal, _) = mpsc::unbounded_channel();
    let who = who.map(|name| Guest {
        name: name.into(),
        display: name.into(),
        role: ShareRole::Viewer,
    });
    let link = (Some(app.to_owned()), None);
    let session = Session::new(state.session_id(), who, link, None, control, terminal);
    let session = Arc::new(session);
    state.apps.lock().push(session.clone());
    state.presence_join(&session);
    App { session, sent }
}

/// The owner's service, shared with bob, with the agent `s` waiting for you in terminal 8.
async fn service(dir: &std::path::Path) -> (Arc<State>, App, App) {
    let state = shared_by(dir, "alice", "bob");
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(sharing).unwrap();
    let owner = seat(&state, None, "desk");
    let bob = seat(&state, Some("bob"), "b1");
    owner.session.channels().map(1, 8);
    bob.session.spectating.start(2, (8, None));
    let mut agent = Agent::working(8, Instant::now());
    event(&mut agent, "Stop");
    state.agents.lock().await.insert("s".into(), agent);
    (state, owner, bob)
}

fn hook(name: &str) -> hive_protocol::AgentEvent {
    let payload = serde_json::json!({"session_id": "s", "tool_name": "Bash"});
    ClaudeCode.translate(name, Some("8".into()), payload)
}

fn event(agent: &mut Agent, name: &str) {
    agent.apply("s", &hook(name), 1, Instant::now(), &|_| None);
}

async fn ask(state: &Arc<State>, app: &App, mark: AgentMark) {
    ask_of(state, app, "s", mark).await;
}

async fn ask_of(state: &Arc<State>, app: &App, id: &str, mark: AgentMark) {
    let id = id.to_owned();
    let asked = Frame::control(0, &Control::MarkAgent { id, mark });
    super::super::app::app_frame(state, &app.session, asked).await;
}

/// `app` has terminal 8 in view of its focused window, or no more.
async fn look(state: &Arc<State>, app: &App, at: bool) {
    app.session.watch(if at { 8 } else { 0 });
    state.view().await;
}

/// The service's tick at `now_ms`.
async fn tick(state: &State, now_ms: u64) {
    state.remind(&mut *state.agents.lock().await, now_ms);
}

async fn listed(state: &State) -> ListedAgent {
    state.listed_agent("s", &state.agents.lock().await["s"])
}

/// The marks a service started now on the same folder would have.
fn on_disk(dir: &std::path::Path) -> Marks {
    crate::reminders::Reminders::load(dir.join("reminders.json"), now()).of("s")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_seen_agent_kept_pending_counts_again_until_its_state_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob) = service(tmp.path()).await;
    look(&state, &owner, true).await;
    look(&state, &bob, true).await;
    owner.said();
    bob.said();
    assert!(!listed(&state).await.pending);
    ask(&state, &owner, AgentMark::Keep).await;
    assert_eq!(owner.said(), [KEPT]);
    // Bob's own is as it was, and he is sent nothing.
    assert_eq!(bob.said(), []);
    assert!(listed(&state).await.pending);
    // Asked again, nothing changes; looked at again, it still counts.
    ask(&state, &owner, AgentMark::Keep).await;
    assert_eq!(owner.said(), []);
    look(&state, &owner, false).await;
    look(&state, &owner, true).await;
    state.realert(None).await;
    assert_eq!(owner.said(), [KEPT]);
    assert_eq!(bob.said(), [SEEN]);
    // Not alerted for the owner's agents, bob keeps it all the same.
    ask(&state, &bob, AgentMark::Keep).await;
    assert_eq!(bob.said(), [KEPT]);
    assert_eq!(on_disk(tmp.path()).len(), 2);
    // Back to work: both are gone.
    state.saw(&hook("UserPromptSubmit"), 2).await;
    assert_eq!(owner.said(), [SEEN]);
    assert_eq!(bob.said(), [SEEN]);
    assert_eq!(on_disk(tmp.path()), Marks::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_leaves_the_count_and_alerts_its_person_only_when_it_is_due() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob) = service(tmp.path()).await;
    let at_ms = now() + HOUR;
    ask(&state, &owner, AgentMark::Remind { at_ms }).await;
    assert_eq!(owner.said(), [reminded(at_ms)]);
    assert_eq!(bob.said(), []);
    assert!(!listed(&state).await.pending);
    let marks = Marks::from([(None, Mark::Remind { at_ms })]);
    assert_eq!(on_disk(tmp.path()), marks);
    // A quiet change meanwhile alerts them of nothing; looking at it does not end it.
    look(&state, &owner, true).await;
    look(&state, &owner, false).await;
    assert_eq!(owner.said(), [reminded(at_ms)]);
    assert_eq!(bob.said(), [SEEN]);
    tick(&state, at_ms - 1).await;
    assert_eq!(owner.said(), []);
    tick(&state, at_ms).await;
    let came = Said {
        alert: Some(Alert::Waiting),
        notify: true,
        ..PENDING
    };
    assert_eq!(owner.said(), [came]);
    assert_eq!(bob.said(), []);
    assert!(listed(&state).await.pending);
    assert_eq!(on_disk(tmp.path()), Marks::from([(None, Mark::Due)]));
    // Once.
    tick(&state, at_ms + HOUR).await;
    assert_eq!(owner.said(), []);
    // Looked at, it is seen, as a new pending agent.
    look(&state, &owner, true).await;
    assert_eq!(owner.said(), [SEEN]);
    assert_eq!(on_disk(tmp.path()), Marks::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_that_comes_in_view_is_seen_and_shows_no_notification() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob) = service(tmp.path()).await;
    // Bob, who is not alerted for the owner's agents, asked for his own.
    for app in [&owner, &bob] {
        look(&state, app, true).await;
        let at_ms = now() + HOUR;
        ask(&state, app, AgentMark::Remind { at_ms }).await;
    }
    look(&state, &bob, false).await;
    owner.said();
    bob.said();
    let later = now() + 2 * HOUR;
    tick(&state, later).await;
    let seen = Said {
        alert: Some(Alert::Waiting),
        ..SEEN
    };
    assert_eq!(owner.said(), [seen]);
    // His own on the same tick, not in his view.
    let came = Said {
        alert: Some(Alert::Waiting),
        notify: true,
        ..PENDING
    };
    assert_eq!(bob.said(), [came]);
    tick(&state, later).await;
    assert_eq!(owner.said(), []);
    assert_eq!(bob.said(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_person_is_told_one_a_tick_the_oldest_first_and_none_holds_back_another() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob) = service(tmp.path()).await;
    let ids = ["s", "t", "u", "v"];
    for id in &ids[1..] {
        let mut agent = Agent::working(8, Instant::now());
        event(&mut agent, "Stop");
        state.agents.lock().await.insert((*id).to_owned(), agent);
    }
    let start = now() + HOUR;
    // The owner's come in the order u, s, v.
    for (id, at_ms) in [("s", start + 2), ("u", start + 1), ("v", start + 3)] {
        ask_of(&state, &owner, id, AgentMark::Remind { at_ms }).await;
    }
    let mut told = Vec::new();
    for turn in 0..4 {
        // Before each tick bob marks every agent again, due before any of the owner's.
        for id in ids {
            let mark = Mark::Remind { at_ms: start };
            let mut agents = state.agents.lock().await;
            (agents.get_mut(id).unwrap()).mark(Some("bob".into()), Some(mark));
        }
        owner.said();
        bob.said();
        tick(&state, start + HOUR).await;
        assert_eq!(bob.said().len(), 1, "{turn}");
        assert_eq!(owner.said().len(), usize::from(turn < 3), "{turn}");
        let agents = state.agents.lock().await;
        let came = |id: &&str| agents[*id].marks().get(&None) == Some(&Mark::Due);
        told.push(ids.into_iter().filter(came).collect::<Vec<_>>());
    }
    let all = vec!["s", "u", "v"];
    assert_eq!(told, [vec!["u"], vec!["s", "u"], all.clone(), all]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_changes_marks_so_many_times_a_minute_and_the_owner_is_not_counted() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob) = service(tmp.path()).await;
    let turns = [AgentMark::Keep, AgentMark::Clear];
    for mark in turns.into_iter().cycle().take(CHANGES_MOST) {
        ask(&state, &bob, mark).await;
        // Again, it changes nothing and is not counted.
        ask(&state, &bob, mark).await;
        ask(&state, &owner, mark).await;
    }
    assert_eq!(bob.said().len(), CHANGES_MOST);
    ask(&state, &bob, AgentMark::Keep).await;
    let errors = bob.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("60 seconds"),
        "{errors:?}"
    );
    assert_eq!(on_disk(tmp.path()), Marks::new());
    owner.said();
    ask(&state, &owner, AgentMark::Keep).await;
    assert_eq!(owner.said(), [KEPT]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_with_an_overlong_id_never_keeps_anothers_mark_off_the_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, mut bob) = service(tmp.path()).await;
    // Past the file's cap by itself.
    let long = "x".repeat(300 << 10);
    let mut agent = Agent::working(8, Instant::now());
    event(&mut agent, "Stop");
    state.agents.lock().await.insert(long.clone(), agent);
    ask_of(&state, &bob, &long, AgentMark::Keep).await;
    let errors = bob.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("session id"),
        "{errors:?}"
    );
    ask_of(&state, &bob, &long, AgentMark::Clear).await;
    assert_eq!(bob.errors(), [""; 0]);
    ask(&state, &owner, AgentMark::Keep).await;
    assert_eq!(on_disk(tmp.path()), Marks::from([(None, Mark::Kept)]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_taken_off_the_list_while_offline_leaves_no_reminder() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, bob) = service(tmp.path()).await;
    let at_ms = now() + HOUR;
    ask(&state, &bob, AgentMark::Remind { at_ms }).await;
    ask(&state, &owner, AgentMark::Keep).await;
    state.apps.remove(&bob.session);
    let sharing = Sharing::default();
    let set = Frame::control(0, &Control::SetSharing { sharing });
    super::super::app::app_frame(&state, &owner.session, set).await;
    let mine = Marks::from([(None, Mark::Kept)]);
    assert_eq!(*state.agents.lock().await["s"].marks(), mine);
    tick(&state, now()).await;
    assert_eq!(on_disk(tmp.path()), mine);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_during_a_reminder_alerts_and_ends_it_and_an_idle_notice_does_not() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, _bob) = service(tmp.path()).await;
    // Failed, so an idle notice changes its state.
    state.saw(&hook("StopFailure"), 2).await;
    let at_ms = now() + HOUR;
    ask(&state, &owner, AgentMark::Remind { at_ms }).await;
    owner.said();
    let payload = serde_json::json!({"session_id": "s", "notification_type": "idle_prompt"});
    let idle = ClaudeCode.translate("Notification", Some("8".into()), payload);
    state.saw(&idle, 3).await;
    assert_eq!(owner.said(), [reminded(at_ms)]);
    state.saw(&hook("PermissionRequest"), 4).await;
    let asks = Said {
        alert: Some(Alert::Action),
        notify: true,
        ..PENDING
    };
    assert_eq!(owner.said(), [asks]);
    assert_eq!(on_disk(tmp.path()), Marks::new());
    tick(&state, at_ms).await;
    assert_eq!(owner.said(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_reminder_leaves_the_agent_as_it_was() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, _bob) = service(tmp.path()).await;
    let at_ms = now() + HOUR;
    ask(&state, &owner, AgentMark::Remind { at_ms }).await;
    ask(&state, &owner, AgentMark::Clear).await;
    assert_eq!(owner.said(), [reminded(at_ms), PENDING]);
    tick(&state, at_ms).await;
    assert_eq!(owner.said(), []);
    assert_eq!(on_disk(tmp.path()), Marks::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_ends_with_its_session_and_a_tick_keeps_what_it_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, _bob) = service(tmp.path()).await;
    let at_ms = now() + HOUR;
    ask(&state, &owner, AgentMark::Remind { at_ms }).await;
    assert_eq!(on_disk(tmp.path()).len(), 1);
    // Ended by the tick itself, as an interrupt it read would.
    (state.agents.lock().await.get_mut("s").unwrap()).mark(None, None);
    tick(&state, now()).await;
    assert_eq!(on_disk(tmp.path()), Marks::new());
    ask(&state, &owner, AgentMark::Remind { at_ms }).await;
    state.saw(&hook("SessionEnd"), 5).await;
    assert_eq!(on_disk(tmp.path()), Marks::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_waits_for_its_persons_app_and_goes_with_them_off_the_list() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, bob) = service(tmp.path()).await;
    let at_ms = now() + HOUR;
    ask(&state, &bob, AgentMark::Remind { at_ms }).await;
    ask(&state, &owner, AgentMark::Keep).await;
    owner.said();
    state.apps.remove(&bob.session);
    tick(&state, at_ms).await;
    assert_eq!(owner.said(), []);
    let mark = Mark::Remind { at_ms };
    let both = Marks::from([(None, Mark::Kept), (Some("bob".into()), mark)]);
    assert_eq!(on_disk(tmp.path()), both);
    // Back, he is told.
    let mut bob = seat(&state, Some("bob"), "b2");
    bob.session.spectating.start(2, (8, None));
    tick(&state, at_ms).await;
    assert_eq!(bob.said().len(), 1);
    // Off the list, his marks go, the owner's stay.
    state.apps.remove(&bob.session);
    state.share.store.set(on(vec![])).unwrap();
    state.alerts_after_leaving().await;
    let mine = Marks::from([(None, Mark::Kept)]);
    assert_eq!(*state.agents.lock().await["s"].marks(), mine);
    assert_eq!(on_disk(tmp.path()), mine);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mark_that_cannot_be_is_an_error_to_the_app_that_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob) = service(tmp.path()).await;
    let refused = |errors: Vec<String>, why: &str| {
        assert!(errors.len() == 1 && errors[0].contains(why), "{errors:?}");
    };
    ask(&state, &owner, AgentMark::Remind { at_ms: 1 }).await;
    refused(owner.errors(), "passed");
    ask_of(&state, &owner, "unknown", AgentMark::Keep).await;
    refused(owner.errors(), "no longer running");
    // One bob is not sent is as one that does not run.
    bob.session.spectating.stop(2);
    ask(&state, &bob, AgentMark::Keep).await;
    refused(bob.errors(), "no longer running");
    // Too many.
    let kept = Marks::from([(None, Mark::Kept)]);
    for i in 0..crate::reminders::PER_PERSON {
        state.reminders.keep(&format!("other-{i}"), &kept, now());
    }
    ask(&state, &owner, AgentMark::Keep).await;
    refused(owner.errors(), "Too many");
    state.reminders.keep("other-0", &Marks::new(), now());
    state.saw(&hook("UserPromptSubmit"), 2).await;
    owner.said();
    ask(&state, &owner, AgentMark::Keep).await;
    refused(owner.errors(), "at work");
    // Nothing to clear is no error.
    ask(&state, &owner, AgentMark::Clear).await;
    assert_eq!(owner.errors(), [""; 0]);
    let marks = state.agents.lock().await["s"].marks().clone();
    assert_eq!(marks, Marks::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_terminal_in_a_focused_window_is_in_view() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, bob) = service(tmp.path()).await;
    assert_eq!(state.viewing(8), HashSet::new());
    // Channel 0 is no terminal, and what an app that views nothing says.
    assert_eq!(state.viewing(0), HashSet::new());
    bob.session.watch(8);
    assert_eq!(state.viewing(8), HashSet::from([Some("bob".to_owned())]));
    owner.session.watch(9);
    assert_eq!(state.viewing(9), HashSet::from([None]));
}

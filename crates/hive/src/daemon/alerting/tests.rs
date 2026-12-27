//! Each session's own alerts, in-process (29.16): the owner's app and two teammates' (bob a
//! Collaborator, carol a Viewer) seated on one shared service, with no sockets or PTYs: the
//! terminals are listed and mapped by hand, as their sessions would have them.

use std::collections::HashSet;
use std::time::Instant;

use hive_protocol::multiplayer::{Following, SharedTerminal};
use hive_protocol::{
    AgentState, Alert, BackgroundAlert, BackgroundKind, BackgroundStatus, Control, Frame, Guest,
    ShareRole, Sharing, Silence, Stop, StopReason,
};
use tokio::sync::mpsc;

use super::super::presence::Viewed;
use super::super::share::testing::*;
use super::super::*;
use super::{alarm, as_alerted};
use crate::adapter::{Adapter, ClaudeCode};
use crate::states::Agent;

/// One app's session and what it is sent.
struct App {
    session: Arc<Session>,
    sent: mpsc::UnboundedReceiver<Frame>,
}

impl App {
    /// The agent messages it was sent since the last look: by channel, `pending`, `notify`, and
    /// whether it alerts; a `background_finished` as (channel, false, notify, true).
    fn alerts(&mut self) -> Vec<(u32, bool, bool, bool)> {
        let mut out = Vec::new();
        while let Ok(frame) = self.sent.try_recv() {
            match frame.to_control().unwrap() {
                Control::AgentState {
                    pending,
                    notify,
                    alert,
                    ..
                } => out.push((frame.channel, pending, notify, alert.is_some())),
                Control::BackgroundFinished { notify, .. } => {
                    out.push((frame.channel, false, notify, true));
                }
                _ => {}
            }
        }
        out
    }
}

/// A session seated on `state`: the owner's (`who` none) or a teammate's, of the app `app`.
fn seat(state: &Arc<State>, who: Option<(&str, ShareRole)>, app: &str) -> App {
    let (control, sent) = mpsc::unbounded_channel();
    let (terminal, _) = mpsc::unbounded_channel();
    let who = who.map(|(name, role)| Guest {
        name: name.into(),
        display: name.into(),
        role,
    });
    let link = (Some(app.to_owned()), None);
    let session = Session::new(state.session_id(), who, link, None, control, terminal);
    let session = Arc::new(session);
    state.apps.lock().push(session.clone());
    state.presence_join(&session);
    App { session, sent }
}

/// The terminal `id`, driven by `driver` (a login).
fn listed(state: &State, id: u32, driver: &str) {
    let terminal = SharedTerminal {
        id,
        opener: driver.into(),
        opener_name: driver.into(),
        driver: driver.into(),
        driver_name: driver.into(),
        cwd: "/r".into(),
        worktree: Some("/r".into()),
        cols: 80,
        rows: 24,
        account: String::new(),
    };
    state.listed().insert(id, terminal);
}

/// `app` follows (`Some(login, app)`) or follows nobody: whether that changed.
fn follow(state: &State, app: &App, whom: Option<(&str, &str)>) -> bool {
    let following = whom.map(|(name, app)| Following {
        name: name.into(),
        app: app.into(),
    });
    let viewed = Viewed {
        terminal: None,
        worktree: None,
        tab: None,
        line: None,
        focused: true,
        following,
    };
    state.presence_view(&app.session, viewed)
}

/// The owner's login as a terminal's driver (`login_of`): "alice", whoever runs the tests.
fn me(state: &State) -> String {
    state.owner_author().login
}

/// A shared service, owner "alice", sharing the default space with bob (Collaborator) and
/// carol (Viewer); the owner's app, bob's and carol's seated.
fn service(dir: &std::path::Path) -> (Arc<State>, App, App, App) {
    let state = shared_by(dir, "alice", "bob");
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![
            person("bob", ShareRole::Collaborator),
            person("carol", ShareRole::Viewer),
        ])
    };
    state.share.store.set(sharing).unwrap();
    let owner = seat(&state, None, "desk");
    let bob = seat(&state, Some(("bob", ShareRole::Collaborator)), "b1");
    let carol = seat(&state, Some(("carol", ShareRole::Viewer)), "c1");
    (state, owner, bob, carol)
}

/// An agent of the terminal `channel` that just finished its turn: its `agent_state` alerts
/// and is pending.
fn finished(channel: u32) -> (Agent, Control) {
    let now = Instant::now();
    let mut agent = Agent::working(channel, now);
    let stop = ClaudeCode.translate("Stop", Some(channel.to_string()), serde_json::json!({}));
    let state = agent.apply("s", &stop, 1, now, &|_| None).unwrap();
    let Control::AgentState {
        state: shown,
        alert,
        ..
    } = &state
    else {
        panic!("{state:?}")
    };
    assert_eq!(
        (*shown, *alert),
        (AgentState::WaitingYou, Some(Alert::Finished))
    );
    (agent, state)
}

const ALERTED: (bool, bool, bool) = (true, true, true);
const QUIET: (bool, bool, bool) = (false, false, false);

/// What `app` got: one message, on `channel`, as (pending, notify, alert).
fn got(app: &mut App, channel: u32) -> Vec<(bool, bool, bool)> {
    let alerts = app.alerts();
    assert!(alerts.iter().all(|a| a.0 == channel), "{alerts:?}");
    alerts.into_iter().map(|a| (a.1, a.2, a.3)).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_alerts_its_driver_and_whoever_follows_the_driver_or_wants_every_one() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, mut carol) = service(tmp.path());
    // Bob's terminal 7 (his channel 2); carol watches it on 3, the owner on 4.
    listed(&state, 7, "bob");
    bob.session.channels().map(2, 7);
    carol.session.spectating.start(3, (7, None));
    owner.session.spectating.start(4, (7, None));
    let (agent, message) = finished(7);
    state.agent_out(&agent, &message, None);
    // Bob drives it; the others keep the state, with no alert.
    assert_eq!(got(&mut bob, 2), [ALERTED]);
    assert_eq!(got(&mut carol, 3), [QUIET]);
    assert_eq!(got(&mut owner, 4), [QUIET]);
    // Carol follows bob's app: alerted as he is.
    assert!(follow(&state, &carol, Some(("bob", "b1"))));
    assert!(!follow(&state, &carol, Some(("bob", "b1"))), "unchanged");
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut carol, 3), [ALERTED]);
    assert_eq!(got(&mut owner, 4), [QUIET]);
    bob.alerts();
    // The owner wants every shared agent.
    assert!(owner.session.alert_for(true));
    assert!(!owner.session.alert_for(true), "unchanged");
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut owner, 4), [ALERTED]);
    assert_eq!(got(&mut bob, 2), [ALERTED]);
    carol.alerts();
    // Carol follows nobody, the owner alerted for its own again: only bob.
    assert!(follow(&state, &carol, None));
    owner.session.alert_for(false);
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut bob, 2), [ALERTED]);
    assert_eq!(got(&mut carol, 3), [QUIET]);
    assert_eq!(got(&mut owner, 4), [QUIET]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_not_connected_hands_the_alerts_to_the_owner() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, mut carol) = service(tmp.path());
    // Driven by dave, who is not connected (29.14b's hand over): the owner's, and the owner's
    // followers'.
    listed(&state, 7, "dave");
    owner.session.channels().map(1, 7);
    bob.session.spectating.start(2, (7, None));
    carol.session.spectating.start(3, (7, None));
    assert!(follow(&state, &carol, Some(("alice", "desk"))));
    let (agent, message) = finished(7);
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut owner, 1), [ALERTED]);
    assert_eq!(got(&mut bob, 2), [QUIET]);
    assert_eq!(got(&mut carol, 3), [ALERTED]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_with_no_terminal_listed_alerts_the_owner_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, mut carol) = service(tmp.path());
    // A terminal no session has (kept, not attached yet): the owner's by its id.
    bob.session.alert_for(true);
    let (agent, message) = finished(9);
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut owner, 9), [ALERTED]);
    assert_eq!(bob.alerts(), []);
    assert_eq!(carol.alerts(), []);
    // Watched by bob, who wants every agent: still the owner's only.
    bob.session.spectating.start(5, (9, None));
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut owner, 9), [ALERTED]);
    assert_eq!(got(&mut bob, 5), [QUIET]);
}

#[tokio::test(flavor = "multi_thread")]
async fn following_or_every_agent_never_sends_an_agent_a_session_may_not_see() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, mut carol) = service(tmp.path());
    // The owner's terminal 8, in a space not shared: no teammate has or watches it. Carol
    // follows the owner and wants every agent; bob wants every agent.
    listed(&state, 8, &me(&state));
    owner.session.channels().map(1, 8);
    assert!(follow(&state, &carol, Some(("alice", "desk"))));
    carol.session.alert_for(true);
    bob.session.alert_for(true);
    let (agent, message) = finished(8);
    state.agent_out(&agent, &message, None);
    state.realert(None).await;
    assert_eq!(got(&mut owner, 1), [ALERTED]);
    assert_eq!(bob.alerts(), []);
    assert_eq!(carol.alerts(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_session_sees_and_watches_the_agent_for_itself() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _carol) = service(tmp.path());
    // The owner's terminal 8 (its own on 1), bob watching it, both alerted for every agent.
    listed(&state, 8, &me(&state));
    owner.session.channels().map(1, 8);
    bob.session.spectating.start(2, (8, None));
    bob.session.alert_for(true);
    let (mut agent, message) = finished(8);
    // In bob's view: seen by bob only, and a notification for the owner only.
    agent.watch("s", HashSet::from([state.app_key(&bob.session)]));
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut owner, 1), [ALERTED]);
    assert_eq!(got(&mut bob, 2), [(false, false, true)]);
    // Its state again later (a resync, no alert): pending for the owner, not for bob.
    state.agent_out(&agent, &agent.message("s"), Some(owner.session.id));
    assert_eq!(got(&mut owner, 1), [(true, false, false)]);
    assert_eq!(bob.alerts(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_background_command_alerts_only_the_recipients() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _carol) = service(tmp.path());
    listed(&state, 7, "bob");
    bob.session.channels().map(2, 7);
    owner.session.spectating.start(4, (7, None));
    let (mut agent, _) = finished(7);
    let failed = Control::BackgroundFinished {
        agent: "s".into(),
        id: "b1".into(),
        kind: BackgroundKind::Shell,
        command: "make".into(),
        description: None,
        by: None,
        status: BackgroundStatus::Failed,
        exit: Some(2),
        secs: 1,
        alert: BackgroundAlert::Failed,
        notify: true,
        quiet: false,
    };
    state.agent_out(&agent, &failed, None);
    assert_eq!(bob.alerts(), [(2, false, true, true)]);
    // Not a recipient: nothing (the state lists the command).
    assert_eq!(owner.alerts(), []);
    // In bob's view: in his inbox, no notification.
    agent.viewed_by(HashSet::from([state.app_key(&bob.session)]));
    state.agent_out(&agent, &failed, None);
    assert_eq!(bob.alerts(), [(2, false, false, true)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn alert_for_and_a_new_follow_send_the_agents_again_to_that_app() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, mut carol) = service(tmp.path());
    listed(&state, 7, "bob");
    bob.session.channels().map(2, 7);
    owner.session.spectating.start(4, (7, None));
    carol.session.spectating.start(3, (7, None));
    let (agent, _) = finished(7);
    state.agents.lock().await.insert("s".into(), agent);
    let frame = |message: &Control| Frame::control(0, message);
    let every = |every| frame(&Control::AlertFor { every });
    // Every agent: the owner's app is sent the agents again, pending now; once only.
    super::super::app::app_frame(&state, &owner.session, every(true)).await;
    assert_eq!(got(&mut owner, 4), [(true, false, false)]);
    super::super::app::app_frame(&state, &owner.session, every(true)).await;
    assert_eq!(owner.alerts(), []);
    assert_eq!(bob.alerts(), []);
    // Carol follows bob: hers again, pending.
    let following = Some(Following {
        name: "bob".into(),
        app: "b1".into(),
    });
    let view = Control::View {
        terminal: None,
        focused: true,
        visible: true,
        worktree: None,
        tab: None,
        line: None,
        following,
    };
    super::super::app::app_frame(&state, &carol.session, frame(&view)).await;
    assert_eq!(got(&mut carol, 3), [(true, false, false)]);
    super::super::app::app_frame(&state, &carol.session, frame(&view)).await;
    assert_eq!(carol.alerts(), []);
    // Bob's session gone: everyone is sent them again (bob's terminal is the owner's to
    // alert now).
    state.unseat(&bob.session, app::Ended::Dropped).await;
    assert_eq!(got(&mut owner, 4), [(true, false, false)]);
    assert_eq!(got(&mut carol, 3), [(false, false, false)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn hive_agents_lists_an_agent_pending_only_when_it_alerts_the_owner() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, bob, _carol) = service(tmp.path());
    listed(&state, 7, "bob");
    bob.session.channels().map(2, 7);
    let (agent, _) = finished(7);
    assert!(!state.listed_agent("s", &agent).pending, "bob's");
    owner.session.alert_for(true);
    assert!(
        !state.listed_agent("s", &agent).pending,
        "not sent to the owner's app"
    );
    owner.session.spectating.start(4, (7, None));
    assert!(state.listed_agent("s", &agent).pending, "every agent");
    // The owner's own, and one with no terminal listed.
    let (mine, _) = finished(9);
    assert!(state.listed_agent("s", &mine).pending);
}

/// What an agent asks permission for (36.10): its command may hold a secret.
const SECRET: &str = "deploy --token MARKER";

/// An agent of the terminal `channel` that asks for [`SECRET`], and the message that said it.
fn asking(channel: u32) -> (Agent, Control) {
    let now = Instant::now();
    let mut agent = Agent::working(channel, now);
    let call = serde_json::json!({
        "tool_name": "Bash", "tool_input": {"command": SECRET, "description": "Deploy"},
    });
    let ask = ClaudeCode.translate("PermissionRequest", Some(channel.to_string()), call);
    let state = agent.apply("s", &ask, 1, now, &|_| None).unwrap();
    (agent, state)
}

/// The agent's states `app` was sent since the last look, as they crossed the socket.
fn raw(app: &mut App) -> String {
    let mut out = String::new();
    while let Ok(frame) = app.sent.try_recv() {
        if let Control::AgentState { .. } = frame.to_control().unwrap() {
            out += std::str::from_utf8(&frame.payload).unwrap();
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_agents_recipients_are_told_what_it_asks() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, mut carol) = service(tmp.path());
    // Bob drives it; the owner and carol only watch.
    listed(&state, 7, "bob");
    bob.session.channels().map(2, 7);
    carol.session.spectating.start(3, (7, None));
    owner.session.spectating.start(4, (7, None));
    let (agent, message) = asking(7);
    state.agent_out(&agent, &message, None);
    let told = format!("\"asks\":\"{SECRET}\"");
    assert!(raw(&mut bob).contains(&told));
    for app in [&mut owner, &mut carol] {
        let sent = raw(app);
        assert!(sent.contains("waiting_permission"), "{sent}");
        assert!(!sent.contains("asks") && !sent.contains("MARKER"), "{sent}");
    }
    // Alerted for it from now on, carol is told; no more once she stops following bob.
    assert!(follow(&state, &carol, Some(("bob", "b1"))));
    state.agent_out(&agent, &agent.message("s"), None);
    assert!(raw(&mut carol).contains(&told));
    assert!(follow(&state, &carol, None));
    state.agent_out(&agent, &agent.message("s"), None);
    let sent = raw(&mut carol);
    assert!(!sent.is_empty() && !sent.contains("MARKER"), "{sent}");
    // `hive agents` names what it does, never what it asks.
    let listed = serde_json::to_string(&state.listed_agent("s", &agent)).unwrap();
    assert!(
        listed.contains("Deploy") && !listed.contains("MARKER"),
        "{listed}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_tells_who_is_no_recipient_that_it_waits_never_what_it_asks() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _carol) = service(tmp.path());
    listed(&state, 7, "bob");
    bob.session.channels().map(2, 7);
    owner.session.spectating.start(4, (7, None));
    let (agent, _) = asking(7);
    state.agent_to(&agent, &agent.reminder("s"), &|_| true, true);
    let sent = raw(&mut owner);
    assert!(sent.contains("\"alert\":\"action\""), "{sent}");
    assert!(!sent.contains("asks") && !sent.contains("MARKER"), "{sent}");
    assert!(raw(&mut bob).contains(SECRET));
}

#[test]
fn only_an_agents_state_and_background_commands_alert() {
    assert_eq!(
        alarm(&Control::AgentRemoved { id: "s".into() }),
        Default::default()
    );
    let removed = Control::AgentRemoved { id: "s".into() };
    let none = crate::alerts::Alerted {
        recipient: false,
        pending: false,
        notify: false,
        kept: false,
        remind_at: None,
        quiet: false,
        joins: false,
    };
    assert_eq!(as_alerted(&removed, none, false, None), Some(removed));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_app_back_under_a_new_session_still_saw_the_agent() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, _bob, _carol) = service(tmp.path());
    listed(&state, 8, &me(&state));
    owner.session.channels().map(1, 8);
    let (mut agent, _) = finished(8);
    agent.watch("s", HashSet::from([state.app_key(&owner.session)]));
    // The owner's app "desk" drops and comes back: a new session, the same app.
    state.apps.lock().retain(|s| s.id != owner.session.id);
    let mut again = seat(&state, None, "desk");
    assert_ne!(again.session.id, owner.session.id);
    again.session.channels().map(1, 8);
    state.agent_out(&agent, &agent.message("s"), None);
    assert_eq!(got(&mut again, 1), [(false, false, false)]);
    assert!(
        !state.listed_agent("s", &agent).pending,
        "seen by the owner's app"
    );
    // Another app of the owner's never saw it.
    let mut laptop = seat(&state, None, "laptop");
    laptop.session.spectating.start(2, (8, None));
    state.agent_out(&agent, &agent.message("s"), Some(laptop.session.id));
    assert_eq!(got(&mut laptop, 2), [(true, false, false)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_look_never_makes_an_agent_seen_for_the_owner() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, bob, carol) = service(tmp.path());
    listed(&state, 8, &me(&state));
    owner.session.channels().map(1, 8);
    bob.session.spectating.start(2, (8, None));
    let (mut agent, _) = finished(8);
    agent.watch("s", HashSet::from([state.app_key(&bob.session)]));
    assert!(state.listed_agent("s", &agent).pending);
    // Carol's and the owner's apps see it too.
    let (carols, owners) = (state.app_key(&carol.session), state.app_key(&owner.session));
    agent.watch("s", HashSet::from([carols.clone(), owners.clone()]));
    // Bob is taken off the Sharing list: what his app saw is forgotten.
    state.agents.lock().await.insert("s".into(), agent);
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("carol", ShareRole::Viewer)])
    };
    state.share.store.set(sharing).unwrap();
    state.forget_unlisted().await;
    let agents = state.agents.lock().await;
    assert!(!agents["s"].seen_by(&state.app_key(&bob.session)));
    // Carol's and the owner's marks stay.
    assert!(agents["s"].seen_by(&carols) && agents["s"].seen_by(&owners));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_named_as_the_tests_user_is_not_the_owner() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared_by(tmp.path(), "alice", "bob");
    // Whoever runs the tests ($USER) joins as a teammate: the owner is the OS login, "alice".
    let login = crate::comments::author().login;
    assert_ne!(login, "alice");
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person(&login, ShareRole::Collaborator)])
    };
    state.share.store.set(sharing).unwrap();
    let mut owner = seat(&state, None, "desk");
    let mut guest = seat(&state, Some((&login, ShareRole::Collaborator)), "g1");
    // Its terminal: its alerts, not the owner's.
    listed(&state, 7, &login);
    guest.session.channels().map(2, 7);
    owner.session.spectating.start(4, (7, None));
    let (agent, message) = finished(7);
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut guest, 2), [ALERTED]);
    assert_eq!(got(&mut owner, 4), [QUIET]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_handed_over_alerts_its_new_driver_and_the_owner_once_he_dropped() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _carol) = service(tmp.path());
    // The owner's terminal 7 (her channel 1), bob watching it on 2, handed over to him.
    listed(&state, 7, &me(&state));
    owner.session.channels().map(1, 7);
    bob.session.spectating.start(2, (7, None));
    state.opened_by(7, &owner.session);
    state.opened_by(7, &bob.session);
    let (agent, message) = finished(7);
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut bob, 2), [ALERTED]);
    assert_eq!(got(&mut owner, 1), [QUIET]);
    // His app dropped: nobody connected drives it, so the owner is alerted.
    state.drives_end(&bob.session, true).await;
    assert_eq!(state.drives.get(7).map(|d| d.session), Some(None));
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut owner, 1), [ALERTED]);
    assert_eq!(got(&mut bob, 2), [QUIET]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_with_the_owners_login_driving_is_alerted_as_the_teammate() {
    let tmp = tempfile::tempdir().unwrap();
    // A teammate logged in as "alice" too (a directory-backed host): never taken for the owner.
    let state = shared_by(tmp.path(), "alice", "alice");
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("alice", ShareRole::Collaborator)])
    };
    state.share.store.set(sharing).unwrap();
    let mut owner = seat(&state, None, "desk");
    let mut twin = seat(&state, Some(("alice", ShareRole::Collaborator)), "t1");
    // The teammate's terminal, the owner watching it: the teammate's alert, not the owner's.
    listed(&state, 7, "alice");
    twin.session.channels().map(2, 7);
    owner.session.spectating.start(4, (7, None));
    state.opened_by(7, &twin.session);
    let (agent, message) = finished(7);
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut twin, 2), [ALERTED]);
    assert_eq!(got(&mut owner, 4), [QUIET]);
    // An owner's terminal the teammate watches: the owner's.
    listed(&state, 8, "alice");
    owner.session.channels().map(5, 8);
    twin.session.spectating.start(3, (8, None));
    state.opened_by(8, &owner.session);
    let (agent, message) = finished(8);
    state.agent_out(&agent, &message, None);
    assert_eq!(got(&mut owner, 5), [ALERTED]);
    assert_eq!(got(&mut twin, 3), [QUIET]);
}

/// A moment (ms since the epoch), given by hand: no test here reads a clock or waits.
const AT: u64 = 1_000_000;

/// The agents of a service that stop, each known by its terminal's channel.
struct Stops {
    state: Arc<State>,
    agents: std::collections::BTreeMap<u32, Agent>,
}

impl Stops {
    /// The agent of the terminal `channel`, at work on the account `dir`.
    fn works(&mut self, channel: u32, dir: Option<&str>) {
        let mut agent = Agent::working(channel, Instant::now());
        agent.claude_dir = dir.map(str::to_owned);
        self.agents.insert(channel, agent);
    }

    /// The hook `name` with `extra` of the agent of `channel`, at `at` on the wall clock.
    fn hook(&mut self, channel: u32, at: u64, name: &str, extra: serde_json::Value) {
        let agent = self.agents.get_mut(&channel).unwrap();
        let event = ClaudeCode.translate(name, Some(channel.to_string()), extra);
        let now = Instant::now();
        agent.clock(now, at);
        let changed = agent.apply(&channel.to_string(), &event, at, now, &|_| None);
        self.state.agent_changed(agent, &changed.unwrap());
    }

    /// The turn of the agent of `channel` fails with `error`, at `at`.
    fn fails(&mut self, channel: u32, at: u64, error: &str) {
        let error = serde_json::json!({ "error": error });
        self.hook(channel, at, "StopFailure", error);
    }

    /// It works again.
    fn answered(&mut self, channel: u32, at: u64) {
        self.hook(channel, at, "UserPromptSubmit", serde_json::json!({}));
    }

    /// Claude Code's notice that it is idle.
    fn idle(&mut self, channel: u32, at: u64) {
        let kind = serde_json::json!({"notification_type": "idle_prompt"});
        self.hook(channel, at, "Notification", kind);
    }
}

/// How an alert reached an app: `Loud` with a tone and a notification, `Quiet` the bell's item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Heard {
    Loud,
    Quiet,
}
use Heard::{Loud, Quiet};

/// The alerts `app` was sent since the last look: the agent, how, and its group. All pending.
fn heard(app: &mut App) -> Vec<(u32, Heard, Option<u64>)> {
    let mut out = Vec::new();
    while let Ok(frame) = app.sent.try_recv() {
        if let Control::AgentState {
            id,
            pending,
            alert: Some(_),
            notify,
            quiet,
            stop,
            ..
        } = frame.to_control().unwrap()
        {
            assert!(pending && notify != quiet, "{id}");
            let how = if quiet { Quiet } else { Loud };
            out.push((id.parse().unwrap(), how, stop.map(|stop| stop.group)));
        }
    }
    out
}

/// [`service`], every terminal of 1 to 4 the owner's own.
fn stops(dir: &std::path::Path) -> (Stops, App, App, App) {
    let (state, owner, bob, carol) = service(dir);
    let mut stops = Stops {
        state,
        agents: Default::default(),
    };
    for channel in 1..=4 {
        listed(&stops.state, channel, &me(&stops.state));
        owner.session.channels().map(channel, channel);
        stops.works(channel, None);
    }
    (stops, owner, bob, carol)
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_stopped_by_one_cause_alert_once_and_are_one_group() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    // Each within a minute of the last; the first alerts at once, before any other comes.
    stops.fails(1, AT, "rate_limit");
    assert_eq!(heard(&mut owner), [(1, Loud, Some(AT))]);
    stops.fails(2, AT + 59_999, "rate_limit");
    stops.fails(3, AT + 2 * 59_999, "rate_limit");
    assert_eq!(
        heard(&mut owner),
        [(2, Quiet, Some(AT)), (3, Quiet, Some(AT))]
    );
    // A minute after the last: another one.
    let late = AT + 2 * 59_999 + 60_000;
    stops.fails(4, late, "rate_limit");
    assert_eq!(heard(&mut owner), [(4, Loud, Some(late))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_account_or_reason_and_a_failure_of_its_own_alert_apart() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    stops.works(2, Some("/work"));
    stops.fails(1, AT, "rate_limit");
    stops.fails(2, AT, "rate_limit");
    stops.fails(3, AT, "server_error");
    // Its own request's: no group, and it alerts as ever.
    stops.fails(4, AT, "invalid_request");
    assert_eq!(
        heard(&mut owner),
        [
            (1, Loud, Some(AT)),
            (2, Loud, Some(AT + 1)),
            (3, Loud, Some(AT + 2)),
            (4, Loud, None)
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_a_permission_a_finish_and_a_reminder_alert_inside_a_burst() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    stops.fails(1, AT, "rate_limit");
    stops.fails(2, AT, "rate_limit");
    heard(&mut owner);
    let none = serde_json::json!({});
    stops.hook(3, AT, "PermissionRequest", none.clone());
    stops.hook(4, AT, "Stop", none.clone());
    assert_eq!(heard(&mut owner), [(3, Loud, None), (4, Loud, None)]);
    let question = serde_json::json!({"tool_name": "AskUserQuestion"});
    stops.answered(2, AT);
    stops.hook(2, AT, "PreToolUse", question);
    assert_eq!(heard(&mut owner), [(2, Loud, None)]);
    // A reminder of a stopped one comes, and says nothing of the burst.
    stops.answered(4, AT);
    stops.fails(4, AT, "rate_limit");
    assert_eq!(heard(&mut owner), [(4, Quiet, Some(AT))]);
    let agent = &stops.agents[&4];
    (stops.state).agent_to(agent, &agent.reminder("4"), &|_| true, true);
    assert_eq!(heard(&mut owner), [(4, Loud, Some(AT))]);
    stops.works(3, None);
    stops.fails(3, AT, "rate_limit");
    assert_eq!(heard(&mut owner), [(3, Quiet, Some(AT))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_works_leaves_the_group_and_one_alone_alerts_again() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    let group = |stops: &Stops, channel| {
        let agent = &stops.agents[&channel];
        (stops.state.stop_for(agent, &owner_of(&stops.state))).map(|stop| stop.group)
    };
    // Alone, it fails again: as ever, and another group.
    stops.fails(1, AT, "server_error");
    stops.answered(1, AT + 1);
    assert_eq!(group(&stops, 1), None);
    stops.fails(1, AT + 2, "server_error");
    let again = Some(AT + 2);
    assert_eq!(heard(&mut owner), [(1, Loud, Some(AT)), (1, Loud, again)]);
    stops.fails(2, AT + 3, "server_error");
    assert_eq!(group(&stops, 2), again);
    stops.answered(2, AT + 4);
    assert_eq!((group(&stops, 1), group(&stops, 2)), (again, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_sent_back_to_work_that_stops_again_alerts_and_all_tried_again_alert_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    let group = Some(AT);
    for channel in 1..=3 {
        stops.fails(channel, AT, "rate_limit");
    }
    assert_eq!(
        heard(&mut owner),
        [(1, Loud, group), (2, Quiet, group), (3, Quiet, group)]
    );
    // The quiet 2 alone is tried again, twice: heard each time.
    for at in [AT + 10, AT + 20] {
        stops.answered(2, at);
        stops.fails(2, at + 1, "rate_limit");
        assert_eq!(heard(&mut owner), [(2, Loud, group)]);
    }
    // All of them, one after the other while some are still stopped: one sound.
    for channel in 1..=3 {
        stops.answered(channel, AT + 30);
        stops.fails(channel, AT + 31, "rate_limit");
    }
    assert_eq!(
        heard(&mut owner),
        [(1, Quiet, group), (2, Loud, group), (3, Quiet, group)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_burst_is_over_once_none_of_its_agents_is_still_stopped() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    for channel in 1..=3 {
        stops.fails(channel, AT, "rate_limit");
    }
    // One answered and one closed; the third, told it is idle, is still stopped.
    stops.answered(1, AT + 1);
    stops.agents.remove(&2);
    stops.idle(3, AT + 1);
    heard(&mut owner);
    stops.fails(4, AT + 2, "rate_limit");
    assert_eq!(heard(&mut owner), [(4, Quiet, Some(AT))]);
    stops.answered(3, AT + 3);
    stops.agents.remove(&4);
    // Within the minute, the next is another's first.
    stops.fails(1, AT + 4, "rate_limit");
    assert_eq!(heard(&mut owner), [(1, Loud, Some(AT + 4))]);
}

impl Stops {
    /// The terminal `channel` is closed, and held for its Undo (36.20).
    fn closes(&mut self, channel: u32) {
        self.state.holds.keep(channel);
        self.agents.get_mut(&channel).unwrap().leave_groups();
    }

    /// It is taken back at `at`: the owner's group its agent is in then.
    fn back(&mut self, channel: u32, at: u64) -> Option<u64> {
        self.state.holds.give(channel);
        let agent = self.agents.get_mut(&channel).unwrap();
        self.state.regroup(&channel.to_string(), agent, at);
        agent.group(&None).map(|group| group.id)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_terminal_held_for_its_undo_keeps_no_group_alive_and_is_in_it_again_once_back() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    stops.fails(1, AT, "rate_limit");
    stops.fails(2, AT, "rate_limit");
    stops.closes(2);
    assert_eq!(
        stops.back(2, AT + 120_000),
        Some(AT),
        "its own, however late"
    );
    // Both closed: the burst is over, so the next stop alerts and begins another.
    stops.closes(1);
    stops.closes(2);
    heard(&mut owner);
    stops.fails(3, AT + 1, "rate_limit");
    assert_eq!(heard(&mut owner), [(3, Loud, Some(AT + 1))]);
    assert_eq!(stops.back(1, AT + 2), None, "its group is over");
    assert_eq!(heard(&mut owner), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_stops_while_held_begins_no_burst_and_joins_one_once_back() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    for channel in 1..=3 {
        stops.closes(channel);
    }
    stops.fails(1, AT, "rate_limit");
    stops.fails(2, AT, "its own fault");
    assert_eq!(heard(&mut owner), []);
    // It was no part of a burst: the next one is the first.
    stops.fails(4, AT + 1, "rate_limit");
    assert_eq!(heard(&mut owner), [(4, Loud, Some(AT + 1))]);
    assert_eq!(stops.back(1, AT + 2), Some(AT + 1));
    // One that failed for a reason of its own, and one that did not stop.
    assert_eq!(stops.back(2, AT + 2), None);
    assert_eq!(stops.back(3, AT + 2), None);
    assert_eq!(heard(&mut owner), []);
    // Its stop was a quiet one of the burst: sent back to work, it is heard when it stops again.
    stops.answered(1, AT + 3);
    stops.fails(1, AT + 4, "rate_limit");
    assert_eq!(heard(&mut owner), [(1, Loud, Some(AT + 1))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_joins_a_group_once_back_alerts_no_app_and_stands_for_no_other() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    stops.closes(1);
    stops.fails(1, AT, "rate_limit");
    stops.fails(2, AT, "rate_limit");
    assert_eq!(heard(&mut owner), [(2, Loud, Some(AT))]);
    // Connected since: alerted of none of them, the one taken back included.
    let mut laptop = seat(&stops.state, None, "laptop");
    laptop.session.alert_for(true);
    for channel in 1..=3 {
        laptop.session.spectating.start(channel, (channel, None));
    }
    assert_eq!(stops.back(1, AT + 1), Some(AT));
    stops.fails(3, AT + 2, "rate_limit");
    assert_eq!(heard(&mut owner), [(3, Quiet, Some(AT))]);
    assert_eq!(heard(&mut laptop), [(3, Loud, Some(AT))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_burst_alerts_again_ten_minutes_after_the_last_sound() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    stops.fails(1, AT, "rate_limit");
    // An agent of another terminal each time, 50 s after the last: 12 are 10 minutes.
    let mut how = Vec::new();
    for n in 1..=13 {
        listed(&stops.state, 100 + n, &me(&stops.state));
        owner.session.channels().map(100 + n, 100 + n);
        stops.works(100 + n, None);
        stops.fails(100 + n, AT + u64::from(n) * 50_000, "rate_limit");
        how.extend(heard(&mut owner).into_iter().map(|(_, how, group)| {
            assert_eq!(group, Some(AT));
            how
        }));
    }
    let mut want = [Quiet; 14];
    (want[0], want[12]) = (Loud, Loud);
    assert_eq!(how, want);
}

/// The owner's first session.
fn owner_of(state: &State) -> Arc<Session> {
    state.apps.all().into_iter().find(|s| s.owner()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_idle_notices_of_a_group_say_nothing_new_and_one_alone_says_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    stops.fails(1, AT, "rate_limit");
    stops.fails(2, AT + 1, "rate_limit");
    stops.fails(3, AT + 1, "billing_error");
    heard(&mut owner);
    let later = AT + 70_000;
    for channel in 1..=3 {
        stops.idle(channel, later);
    }
    let alone = Some(AT + 1);
    assert_eq!(
        heard(&mut owner),
        [(1, Quiet, Some(AT)), (2, Quiet, Some(AT)), (3, Loud, alone)]
    );
    // Neither begins a burst of its own.
    stops.fails(4, later, "rate_limit");
    assert_eq!(heard(&mut owner), [(4, Loud, Some(later))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_connected_after_the_stops_hears_the_first_idle_notice() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    for channel in 1..=3 {
        stops.fails(channel, AT, "rate_limit");
    }
    heard(&mut owner);
    let mut laptop = seat(&stops.state, None, "laptop");
    laptop.session.alert_for(true);
    for channel in 1..=3 {
        laptop.session.spectating.start(channel, (channel, None));
    }
    for channel in 1..=3 {
        stops.idle(channel, AT + 60_000);
    }
    let how = |app: &mut App| heard(app).iter().map(|h| h.1).collect::<Vec<_>>();
    assert_eq!(how(&mut owner), [Quiet; 3]);
    assert_eq!(how(&mut laptop), [Loud, Quiet, Quiet]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_burst_is_each_persons_and_each_apps_own() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, mut bob, mut carol) = stops(tmp.path());
    // Terminal 1 is bob's alone, 2 the owner's and bob is alerted for it; 3 the owner's alone.
    listed(&stops.state, 1, "bob");
    owner.session.channels().unmap(1);
    bob.session.channels().map(5, 1);
    bob.session.spectating.start(6, (2, None));
    bob.session.alert_for(true);
    stops.fails(1, AT, "rate_limit");
    assert_eq!(heard(&mut bob), [(1, Loud, Some(AT))]);
    stops.fails(2, AT, "rate_limit");
    // Bob's second is quiet for him, and the owner's first is not.
    assert_eq!(heard(&mut bob), [(2, Quiet, Some(AT))]);
    assert_eq!(heard(&mut owner), [(2, Loud, Some(AT))]);
    // Another app of the owner's, connected since: its first alert, in the group it is in.
    let mut laptop = seat(&stops.state, None, "laptop");
    laptop.session.spectating.start(7, (3, None));
    laptop.session.alert_for(true);
    stops.fails(3, AT, "rate_limit");
    assert_eq!(heard(&mut owner), [(3, Quiet, Some(AT))]);
    assert_eq!(heard(&mut laptop), [(3, Loud, Some(AT))]);
    assert_eq!((heard(&mut bob), heard(&mut carol)), (vec![], vec![]));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_in_view_does_not_take_the_notification_of_the_others() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    let desk = HashSet::from([stops.state.app_key(&owner.session)]);
    (stops.agents.get_mut(&1).unwrap()).viewed_by(desk.clone());
    let said = |app: &mut App| {
        let mut out = Vec::new();
        while let Ok(frame) = app.sent.try_recv() {
            if let Control::AgentState { notify, quiet, .. } = frame.to_control().unwrap() {
                out.push((notify, quiet));
            }
        }
        out
    };
    stops.fails(1, AT, "rate_limit");
    assert_eq!(said(&mut owner), [(false, false)]);
    stops.fails(2, AT, "rate_limit");
    assert_eq!(said(&mut owner), [(true, false)]);
    // Once it was shown, one in view is quiet too.
    (stops.agents.get_mut(&3).unwrap()).viewed_by(desk);
    stops.fails(3, AT, "rate_limit");
    assert_eq!(said(&mut owner), [(false, true)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silenced_space_begins_and_joins_no_burst() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, mut bob, _carol) = stops(tmp.path());
    let project = repo(tmp.path(), "shared");
    stops.state.projects.add(&project).unwrap();
    // The agents 1 and 3 are of the silenced space, which bob is told of 1 of.
    for channel in [1, 3] {
        stops.agents.get_mut(&channel).unwrap().project = Some(project.clone());
    }
    bob.session.spectating.start(6, (1, None));
    bob.session.alert_for(true);
    silenced(&stops, &owner).await;
    stops.fails(1, AT, "rate_limit");
    assert_eq!(heard(&mut owner), [(1, Quiet, None)]);
    assert_eq!(heard(&mut bob), [(1, Loud, Some(AT))]);
    // The first out of it alerts; one in it does not lengthen that burst.
    stops.fails(2, AT, "rate_limit");
    stops.fails(3, AT + 59_999, "rate_limit");
    stops.fails(4, AT + 60_000, "rate_limit");
    assert_eq!(
        heard(&mut owner),
        [
            (2, Loud, Some(AT)),
            (3, Quiet, None),
            (4, Loud, Some(AT + 60_000))
        ]
    );
}

/// The owner silences the default space, every alert of it.
async fn silenced(stops: &Stops, owner: &App) {
    let space = crate::spaces::DEFAULT_ID;
    let all = Silence {
        until_ms: None,
        except_actions: false,
    };
    let at = crate::hook::now_ms();
    let set = (stops.state).silence_space(&owner.session, space, Some(all), at);
    set.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_group_says_nothing_of_the_owners() {
    // What bob is sent of the agent 2's stop, the only one he is told of.
    let told = |hidden: bool, silence: bool| async move {
        let tmp = tempfile::tempdir().unwrap();
        let (mut stops, mut owner, mut bob, _carol) = stops(tmp.path());
        let project = repo(tmp.path(), "shared");
        stops.state.projects.add(&project).unwrap();
        stops.agents.get_mut(&2).unwrap().project = Some(project);
        bob.session.spectating.start(6, (2, None));
        bob.session.alert_for(true);
        if silence {
            silenced(&stops, &owner).await;
        }
        if hidden {
            stops.fails(1, AT, "rate_limit");
            assert_eq!(heard(&mut owner), [(1, Loud, Some(AT))]);
        }
        stops.fails(2, AT, "rate_limit");
        let joined = [(2, if hidden { Quiet } else { Loud }, Some(AT))];
        let plain = [(2, Quiet, None)];
        assert_eq!(heard(&mut owner), if silence { plain } else { joined });
        raw(&mut bob)
    };
    let alone = told(false, false).await;
    assert!(alone.contains(&format!("\"group\":{AT}")), "{alone}");
    assert_eq!(told(true, false).await, alone);
    assert_eq!(told(false, true).await, alone);
    assert_eq!(told(true, true).await, alone);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_group_formed_with_no_app_connected_is_there_for_the_next_one() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, owner, _bob, _carol) = stops(tmp.path());
    stops.state.apps.lock().clear();
    stops.fails(1, AT, "rate_limit");
    stops.fails(2, AT + 1, "rate_limit");
    drop(owner);
    let mut again = seat(&stops.state, None, "desk");
    let mut told = Vec::new();
    for (channel, agent) in stops.agents.iter().filter(|(c, _)| **c < 3) {
        let message = agent.message(&channel.to_string());
        stops.state.agent_out(agent, &message, None);
    }
    while let Ok(frame) = again.sent.try_recv() {
        if let Control::AgentState {
            alert, quiet, stop, ..
        } = frame.to_control().unwrap()
        {
            told.push((alert, quiet, stop.unwrap().group));
        }
    }
    assert_eq!(told, [(None, false, AT), (None, false, AT)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_owner_is_told_the_accounts_name_and_only_with_several() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, _owner, bob, _carol) = stops(tmp.path());
    bob.session.spectating.start(6, (2, None));
    bob.session.alert_for(true);
    let why = |stops: &Stops, session: &Session| stops.state.stop_for(&stops.agents[&2], session);
    let owner = owner_of(&stops.state);
    let stop = |account: Option<&str>| {
        Some(Stop {
            reason: StopReason::RateLimit,
            group: AT,
            account: account.map(str::to_owned),
        })
    };
    let work = crate::paths::canonical(tmp.path()).unwrap().join("work");
    std::fs::create_dir(&work).unwrap();
    let work = work.display().to_string();
    stops.fails(2, AT, "rate_limit");
    assert_eq!(why(&stops, &owner), stop(None));
    let mut settings = stops.state.settings.get().0;
    settings.claude.accounts = vec![hive_protocol::Account {
        name: "Work".into(),
        config_dir: work.clone(),
        hive_folder: false,
    }];
    stops.state.settings.set(settings).unwrap();
    assert_eq!(why(&stops, &owner), stop(Some("Default")));
    stops.works(2, Some(&work));
    stops.fails(2, AT, "rate_limit");
    assert_eq!(why(&stops, &owner).unwrap().account.unwrap(), "Work");
    let his = why(&stops, &bob.session).unwrap();
    assert_eq!((his.reason, his.account), (StopReason::RateLimit, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_agents_recipients_are_told_why_it_stopped() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, mut bob, _carol) = stops(tmp.path());
    bob.session.spectating.start(6, (2, None));
    stops.fails(2, AT, "rate_limit");
    assert!(raw(&mut owner).contains("rate_limit"));
    let sent = raw(&mut bob);
    assert!(
        sent.contains("\"error\"") && !sent.contains("stop"),
        "{sent}"
    );
}

/// The alerts of the user's own rules (37.9) `app` was sent since the last look: the channel, the
/// agent, the rule, its tone and its notification.
fn ruled(app: &mut App) -> Vec<(u32, String, String, bool, bool)> {
    let mut out = Vec::new();
    while let Ok(frame) = app.sent.try_recv() {
        if let Control::RuleAlert {
            id,
            rule,
            tone,
            notify,
        } = frame.to_control().unwrap()
        {
            out.push((frame.channel, id, rule, tone, notify));
        }
    }
    out
}

/// A rule named "R" that asks for a `tone` and a notification (`notify`).
fn asks_for(tone: bool, notify: bool) -> crate::rules::Rule {
    let rule = serde_json::json!({"name": "R", "when": "stuck", "tone": tone, "notify": notify});
    let rules = hive_protocol::AlertRules(serde_json::json!([rule]));
    crate::rules::active(&rules, None).remove(0)
}

fn told(channel: u32, tone: bool, notify: bool) -> (u32, String, String, bool, bool) {
    (channel, "s".into(), "R".into(), tone, notify)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_alerts_the_owners_apps_alone_whoever_drives_the_agent() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, mut carol) = service(tmp.path());
    // Bob's terminal, which the owner watches and carol, who asked for every alert.
    listed(&state, 7, "bob");
    bob.session.channels().map(2, 7);
    carol.session.spectating.start(3, (7, None));
    carol.session.alert_for(true);
    owner.session.spectating.start(4, (7, None));
    let agent = Agent::working(7, Instant::now());
    let now = Instant::now();
    for (tone, notify) in [(true, true), (true, false), (false, true), (false, false)] {
        state.rule_alert("s", &agent, asks_for(tone, notify), now);
        assert_eq!(ruled(&mut owner), [told(4, tone, notify)]);
    }
    assert_eq!((ruled(&mut bob), ruled(&mut carol)), (vec![], vec![]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_notifies_the_apps_where_its_agent_is_not_in_view() {
    let tmp = tempfile::tempdir().unwrap();
    let (stops, mut owner, _bob, _carol) = stops(tmp.path());
    let mut laptop = seat(&stops.state, None, "laptop");
    laptop.session.spectating.start(9, (1, None));
    let mut agent = Agent::working(1, Instant::now());
    agent.viewed_by(HashSet::from([stops.state.app_key(&owner.session)]));
    let now = Instant::now();
    (stops.state).rule_alert("s", &agent, asks_for(true, true), now);
    assert_eq!(ruled(&mut owner), [told(1, true, false)]);
    assert_eq!(ruled(&mut laptop), [told(9, true, true)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_in_a_silenced_space_is_a_row_of_the_bell_and_a_held_terminals_none() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut stops, mut owner, _bob, _carol) = stops(tmp.path());
    let project = repo(tmp.path(), "shared");
    stops.state.projects.add(&project).unwrap();
    stops.agents.get_mut(&1).unwrap().project = Some(project);
    listed(&stops.state, 5, &me(&stops.state));
    owner.session.channels().map(5, 5);
    stops.works(5, None);
    let owners = HashSet::from([stops.state.app_key(&owner.session)]);
    stops.agents.get_mut(&5).unwrap().viewed_by(owners);
    let now = Instant::now();
    let alert = |stops: &Stops, channel, rule| {
        let agent = &stops.agents[&channel];
        stops.state.rule_alert("s", agent, rule, now);
    };
    // Not even one that lets the agents' questions through: a rule asks nothing of the user.
    for except_actions in [false, true] {
        let silence = Silence {
            until_ms: None,
            except_actions,
        };
        let space = crate::spaces::DEFAULT_ID;
        let at = crate::hook::now_ms();
        let set = (stops.state).silence_space(&owner.session, space, Some(silence), at);
        set.await.unwrap();
        alert(&stops, 1, asks_for(true, true));
        assert_eq!(ruled(&mut owner), [told(1, false, false)]);
    }
    // Neither these nor a rule that asks for nothing uses up what may be heard in a minute.
    stops.state.holds.keep(2);
    for _ in 0..crate::rules::LOUD {
        alert(&stops, 1, asks_for(true, true));
        alert(&stops, 2, asks_for(true, true));
        alert(&stops, 3, asks_for(false, false));
        // In view wherever it could be shown.
        alert(&stops, 5, asks_for(false, true));
    }
    let heard = ruled(&mut owner);
    assert_eq!(heard.len(), 3 * crate::rules::LOUD);
    assert!(heard.iter().all(|a| a.0 != 2 && !a.3 && !a.4), "{heard:?}");
    // What may: that many, then rows alone until a minute has gone.
    for _ in 0..crate::rules::LOUD {
        alert(&stops, 3, asks_for(false, true));
        assert_eq!(ruled(&mut owner), [told(3, false, true)]);
    }
    alert(&stops, 4, asks_for(true, true));
    assert_eq!(ruled(&mut owner), [told(4, false, false)]);
    let later = now + crate::rules::AGAIN;
    (stops.state).rule_alert("s", &stops.agents[&4], asks_for(true, true), later);
    assert_eq!(ruled(&mut owner), [told(4, true, true)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_about_an_agent_that_looks_stuck_alerts_on_the_tick_that_finds_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, _bob, _carol) = service(tmp.path());
    let mut settings = hive_protocol::Settings::default();
    settings.agents.long_command_mins = 5;
    settings.agents.alert_rules = hive_protocol::AlertRules(serde_json::json!([
        {"name": "R", "when": "stuck", "tone": true},
        {"name": "Off", "when": "stuck", "on": false},
    ]));
    state.settings.set(settings).unwrap();
    listed(&state, 1, &me(&state));
    owner.session.channels().map(1, 1);
    let start = Instant::now();
    let call = serde_json::json!({"session_id": "s", "tool_name": "Bash"});
    let call = ClaudeCode.translate("PreToolUse", Some("1".into()), call);
    let mut agent = Agent::new(1, start, 0);
    agent.apply("s", &call, 1, start, &|_| None);
    state.agents.lock().await.insert("s".into(), agent);
    let none = std::collections::HashMap::new();
    let mut heard = Vec::new();
    for secs in [299, 300, 600] {
        let now = start + std::time::Duration::from_secs(secs);
        state.tick_agents(&none, now).await;
        heard.push(ruled(&mut owner));
    }
    assert_eq!(heard, [vec![], vec![told(1, true, false)], vec![]]);
}

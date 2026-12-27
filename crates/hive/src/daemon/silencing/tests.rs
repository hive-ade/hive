//! A space silenced by its owner, in-process: the owner's app and bob's, seated on one shared
//! service, both sent what happens in the terminal 8 (bob watches it), whose agent runs in the
//! repository `shared` of the default space.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use hive_protocol::{
    AgentMark, Alert, BackgroundAlert, Control, Frame, Guest, ShareRole, Sharing, Silence, SpaceEnv,
};
use tokio::sync::mpsc;

use super::super::share::testing::*;
use super::super::*;
use crate::adapter::{Adapter, ClaudeCode};
use crate::osc;
use crate::spaces::DEFAULT_ID;
use crate::states::Agent;

const HOUR: u64 = 3600 * 1000;

/// Until it is turned on again, what asks for an action let through.
const ON: Silence = Silence {
    until_ms: None,
    except_actions: true,
};
/// The same, with nothing let through.
const ALL: Silence = Silence {
    except_actions: false,
    ..ON
};

struct App {
    session: Arc<Session>,
    sent: mpsc::UnboundedReceiver<Frame>,
}

impl App {
    /// Everything it was sent since the last look.
    fn got(&mut self) -> Vec<Control> {
        std::iter::from_fn(|| self.sent.try_recv().ok())
            .map(|frame| frame.to_control().unwrap())
            .collect()
    }

    /// What the agents' states it was sent say.
    fn said(&mut self) -> Vec<Said> {
        let said = |message| match message {
            Control::AgentState {
                pending,
                alert,
                notify,
                quiet,
                ..
            } => Some((pending, alert, notify, quiet)),
            _ => None,
        };
        self.got().into_iter().filter_map(said).collect()
    }
}

/// An `agent_state`'s `pending`, `alert`, `notify` and `quiet`.
type Said = (bool, Option<Alert>, bool, bool);

fn seat(state: &Arc<State>, who: Option<&str>) -> App {
    let (control, sent) = mpsc::unbounded_channel();
    let (terminal, _) = mpsc::unbounded_channel();
    let who = who.map(|name| Guest {
        name: name.into(),
        display: name.into(),
        role: ShareRole::Viewer,
    });
    let link = (Some("app".to_owned()), None);
    let session = Session::new(state.session_id(), who, link, None, control, terminal);
    let session = Arc::new(session);
    state.apps.lock().push(session.clone());
    state.presence_join(&session);
    App { session, sent }
}

/// The owner's service, shared with bob, who is alerted for every agent; the agent `s` is at
/// work in terminal 8, in the repository given.
async fn service(dir: &std::path::Path) -> (Arc<State>, App, App, String) {
    let state = shared_by(dir, "alice", "bob");
    let shared = repo(dir, "shared");
    state.projects.add(&shared).unwrap();
    let sharing = Sharing {
        spaces: vec![DEFAULT_ID.into()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(sharing).unwrap();
    let owner = seat(&state, None);
    let bob = seat(&state, Some("bob"));
    owner.session.channels().map(1, 8);
    bob.session.spectating.start(2, (8, None));
    bob.session.alert_for(true);
    list(&state, Some(&shared));
    works(&state, "s", Some(&shared)).await;
    (state, owner, bob, shared)
}

/// The owner's terminal 8, in `worktree`.
fn list(state: &State, worktree: Option<&str>) {
    let terminal = hive_protocol::multiplayer::SharedTerminal {
        id: 8,
        opener: "alice".into(),
        opener_name: "alice".into(),
        driver: "alice".into(),
        driver_name: "alice".into(),
        cwd: "/r".into(),
        worktree: worktree.map(str::to_owned),
        cols: 80,
        rows: 24,
        account: String::new(),
    };
    state.listed().insert(8, terminal);
}

/// The agent `id` starts its turn in terminal 8, in the project `project`.
async fn works(state: &State, id: &str, project: Option<&str>) {
    let mut agent = Agent::working(8, Instant::now());
    agent.project = project.map(str::to_owned);
    state.agents.lock().await.insert(id.into(), agent);
}

fn hook(id: &str, name: &str) -> hive_protocol::AgentEvent {
    let payload = serde_json::json!({"session_id": id, "tool_name": "Bash"});
    ClaudeCode.translate(name, Some("8".into()), payload)
}

/// What the owner's and bob's apps are told of the agent `id` at each of the hooks `names`.
async fn told(
    state: &Arc<State>,
    apps: (&mut App, &mut App),
    id: &str,
    names: &[&str],
) -> (Vec<Said>, Vec<Said>) {
    apps.0.got();
    apps.1.got();
    // Each sent after the one before it.
    static SENT: AtomicU64 = AtomicU64::new(1);
    for name in names {
        let sent = SENT.fetch_add(1, Ordering::Relaxed);
        state.saw(&hook(id, name), sent).await;
    }
    (apps.0.said(), apps.1.said())
}

async fn ask(state: &Arc<State>, app: &App, message: Control) {
    super::super::app::app_frame(state, &app.session, Frame::control(0, &message)).await;
}

async fn silence(state: &Arc<State>, app: &App, silence: impl Into<Option<Silence>>) {
    let (id, silence) = (DEFAULT_ID.to_owned(), silence.into());
    ask(state, app, Control::SilenceSpace { id, silence }).await;
}

/// The `silences` of the default space only, as `silence`.
fn silenced(silence: impl Into<Option<Silence>>) -> Control {
    let spaces = silence.into().map(|s| (DEFAULT_ID.to_owned(), s));
    Control::Silences {
        spaces: spaces.into_iter().collect(),
    }
}

const FINISHED: Said = (true, Some(Alert::Finished), true, false);
const ASKS: Said = (true, Some(Alert::Action), true, false);

#[tokio::test(flavor = "multi_thread")]
async fn a_silence_holds_back_a_finish_and_lets_a_dialog_or_an_error_through_for_the_owner_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _) = service(tmp.path()).await;
    silence(&state, &owner, ON).await;
    let got = owner.got();
    assert_eq!(got[0], silenced(ON));
    let again = |m: &Control| matches!(m, Control::AgentState { alert: None, .. });
    assert!(got.len() == 2 && again(&got[1]), "{got:?}");
    // Bob is told nothing of it.
    assert_eq!(bob.got(), []);
    let apps = (&mut owner, &mut bob);
    let (hers, his) = told(&state, apps, "s", &["Stop"]).await;
    // Pending as ever: the bell's count, the Dock badge, the tray and F8 are as they were.
    assert_eq!(hers, [(true, Some(Alert::Finished), false, true)]);
    assert_eq!(his, [FINISHED]);
    let listed = state.listed_agent("s", &state.agents.lock().await["s"]);
    assert!(listed.pending);
    for asks in ["PermissionRequest", "StopFailure"] {
        let apps = (&mut owner, &mut bob);
        let (hers, his) = told(&state, apps, "s", &["UserPromptSubmit", asks]).await;
        assert_eq!((hers[1], his[1]), (ASKS, ASKS), "{asks}");
    }
    // "Still alert for permissions and errors" unticked.
    silence(&state, &owner, ALL).await;
    let names = ["UserPromptSubmit", "PermissionRequest"];
    let (hers, his) = told(&state, (&mut owner, &mut bob), "s", &names).await;
    assert_eq!(hers[1], (true, Some(Alert::Action), false, true));
    assert_eq!(his[1], ASKS);
    // Turned on again: nothing of what was held back comes, and the next one alerts.
    silence(&state, &owner, None).await;
    let got = owner.got();
    assert_eq!(got[0], silenced(None));
    assert!(got.len() == 2 && again(&got[1]), "{got:?}");
    let names = ["UserPromptSubmit", "Stop"];
    let (hers, _) = told(&state, (&mut owner, &mut bob), "s", &names).await;
    assert_eq!(hers[1], FINISHED);
    // Turned on twice changes nothing: only the app that asked is answered.
    let mut laptop = seat(&state, None);
    silence(&state, &owner, None).await;
    assert_eq!((owner.got(), laptop.got()), (vec![silenced(None)], vec![]));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_agents_of_the_silenced_space_are_quiet() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, shared) = service(tmp.path()).await;
    let name = |name: &str| (name.to_owned(), SpaceEnv::default());
    let (made, env) = name("Work");
    ask(&state, &owner, Control::CreateSpace { name: made, env }).await;
    let other = repo(tmp.path(), "other");
    state.projects.add(&other).unwrap();
    assert_eq!(state.projects.space_of(&shared).unwrap(), DEFAULT_ID);
    silence(&state, &owner, ALL).await;
    let quiet = (true, Some(Alert::Finished), false, true);
    let nowhere = tmp.path().join("nowhere").display().to_string();
    for (id, project, want) in [
        ("a", Some(shared.as_str()), quiet),
        ("b", Some(other.as_str()), FINISHED),
        ("c", None, FINISHED),
        ("d", Some(nowhere.as_str()), FINISHED),
    ] {
        works(&state, id, project).await;
        let (hers, his) = told(&state, (&mut owner, &mut bob), id, &["Stop"]).await;
        assert_eq!((hers, his), (vec![want], vec![FINISHED]), "{id}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_that_comes_alerts_in_a_silenced_space() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _) = service(tmp.path()).await;
    silence(&state, &owner, ALL).await;
    told(&state, (&mut owner, &mut bob), "s", &["Stop"]).await;
    let at_ms = crate::hook::now_ms() + HOUR;
    let (id, mark) = ("s".to_owned(), AgentMark::Remind { at_ms });
    ask(&state, &owner, Control::MarkAgent { id, mark }).await;
    owner.got();
    state.remind(&mut *state.agents.lock().await, at_ms);
    assert_eq!(owner.said(), [(true, Some(Alert::Waiting), true, false)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silence_ends_at_its_time_without_a_word_of_what_it_held_back() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _) = service(tmp.path()).await;
    let until_ms = crate::hook::now_ms() + HOUR;
    let hour = Silence {
        until_ms: Some(until_ms),
        ..ON
    };
    assert!(!state.ticking().await);
    silence(&state, &owner, hour).await;
    assert!(state.ticking().await, "it has a time to end at");
    told(&state, (&mut owner, &mut bob), "s", &["Stop"]).await;
    state.end_silences(until_ms - 1).await;
    assert_eq!((owner.got(), bob.got()), (vec![], vec![]));
    state.end_silences(until_ms).await;
    let got = owner.got();
    assert_eq!(got[0], silenced(None));
    let pending = |m: &Control| {
        matches!(
            m,
            Control::AgentState {
                pending: true,
                alert: None,
                ..
            }
        )
    };
    assert!(got.len() == 2 && pending(&got[1]), "{got:?}");
    assert_eq!(bob.got(), []);
    assert!(!state.ticking().await);
    // One whose time has passed holds nothing back, before any tick.
    let past = crate::hook::now_ms() - HOUR;
    let over = Silence {
        until_ms: Some(past + 1),
        ..ON
    };
    let set = state
        .silence_space(&owner.session, DEFAULT_ID, Some(over), past)
        .await;
    assert_eq!(set, Ok(()));
    let names = ["UserPromptSubmit", "Stop"];
    let (hers, _) = told(&state, (&mut owner, &mut bob), "s", &names).await;
    assert_eq!(hers[1], FINISHED);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silence_no_space_may_have_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, bob, _) = service(tmp.path()).await;
    let now = crate::hook::now_ms();
    let at = |until_ms| Silence {
        until_ms: Some(until_ms),
        ..ON
    };
    let to = |id: &str, silence| Control::SilenceSpace {
        id: id.into(),
        silence,
    };
    for (request, why) in [
        (to(DEFAULT_ID, Some(at(now - 1))), "passed"),
        (to(DEFAULT_ID, Some(at(now + 8 * 24 * HOUR))), "7 days"),
        (to("gone", Some(ON)), "no longer there"),
        (to("gone", None), "no longer there"),
    ] {
        ask(&state, &owner, request).await;
        let got = owner.got();
        let refused = |m: &[Control]| matches!(m, [Control::SpaceFailed { message }] if message.contains(why));
        assert!(refused(&got), "{got:?}");
    }
    assert!(state.silences.all(now).is_empty());
    drop(bob);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_app_of_the_owners_is_told_and_a_teammates_never() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _) = service(tmp.path()).await;
    let is = |m: &Control| matches!(m, Control::Silences { .. });
    ask(&state, &owner, Control::ListProjects).await;
    assert!(!owner.got().iter().any(is), "none to tell of");
    silence(&state, &owner, ON).await;
    owner.got();
    let mut laptop = seat(&state, None);
    ask(&state, &laptop, Control::ListProjects).await;
    let got = laptop.got();
    assert!(matches!(got[0], Control::Spaces { .. }), "{got:?}");
    assert_eq!(got[1], silenced(ON));
    ask(&state, &bob, Control::ListProjects).await;
    state.welcome_silences(&bob.session).await;
    let got = bob.got();
    assert!(matches!(got[0], Control::Spaces { .. }), "{got:?}");
    assert!(!got.iter().any(is), "{got:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_service_keeps_the_silences_of_the_spaces_it_has() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, bob, _) = service(tmp.path()).await;
    silence(&state, &owner, ON).await;
    drop((state, owner, bob));
    let file = tmp.path().join("silences.json");
    let kept = std::fs::read_to_string(&file).unwrap();
    let gone = kept.replacen(
        '{',
        r#"{"gone":{"until_ms":null,"except_actions":true},"#,
        1,
    );
    std::fs::write(&file, gone).unwrap();
    let state = super::super::test_state(tmp.path());
    let kept = Control::Silences {
        spaces: state.silences.all(crate::hook::now_ms()),
    };
    assert_eq!(kept, silenced(ON));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_spaces_silence_goes_before_another_may_get_its_id() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, _bob, _) = service(tmp.path()).await;
    silence(&state, &owner, ON).await;
    let (name, env) = ("Work".to_owned(), SpaceEnv::default());
    ask(&state, &owner, Control::CreateSpace { name, env }).await;
    let id = state.projects.current_space();
    let (space, set) = (id.clone(), Some(ALL));
    let request = Control::SilenceSpace {
        id: space,
        silence: set,
    };
    ask(&state, &owner, request).await;
    assert_eq!(state.silences.all(0).len(), 2);
    owner.got();
    ask(&state, &owner, Control::DeleteSpace { id }).await;
    let got = owner.got();
    let told = got.iter().position(|m| *m == silenced(ON));
    let spaces = (got.iter()).position(|m| matches!(m, Control::Spaces { .. }));
    assert!(told.is_some() && told < spaces, "{got:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_background_command_in_a_silenced_space_is_an_inbox_item_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _) = service(tmp.path()).await;
    silence(&state, &owner, ON).await;
    owner.got();
    bob.got();
    let failed = |notify, quiet| Control::BackgroundFinished {
        agent: "s".into(),
        id: "b".into(),
        kind: hive_protocol::BackgroundKind::Shell,
        command: "make".into(),
        description: None,
        by: None,
        status: hive_protocol::BackgroundStatus::Failed,
        exit: Some(2),
        secs: 1,
        alert: BackgroundAlert::Failed,
        notify,
        quiet,
    };
    state.agent_out(&state.agents.lock().await["s"], &failed(true, false), None);
    assert_eq!(owner.got(), [failed(false, true)]);
    assert_eq!(bob.got(), [failed(true, false)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminals_own_alerts_are_held_back_in_a_silenced_space() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, _) = service(tmp.path()).await;
    let ended = |quiet| Control::CommandFinished {
        exit: Some(1),
        secs: 90,
        quiet,
    };
    let note = |notify, quiet| Control::TerminalNotification {
        title: "make".into(),
        body: "done".into(),
        notify,
        quiet,
    };
    let send = |state: &State| {
        let took = Duration::from_secs(90);
        let exit = Some(1);
        state.terminal_alert(8, &osc::Alert::Finished { exit, took }, false);
        let (title, body) = ("make".to_owned(), "done".to_owned());
        state.terminal_alert(8, &osc::Alert::Notification { title, body }, false);
    };
    let loud = [ended(false), note(true, false)];
    // A teammate's copy never notifies (29.13b), and says nothing of a silence.
    let his = [ended(false), note(false, false)];
    send(&state);
    assert_eq!((owner.got(), bob.got()), (loud.to_vec(), his.to_vec()));
    silence(&state, &owner, ON).await;
    owner.got();
    bob.got();
    send(&state);
    let quiet = vec![ended(true), note(false, true)];
    assert_eq!((owner.got(), bob.got()), (quiet, his.to_vec()));
    // A terminal outside every project, or one no longer listed.
    list(&state, None);
    send(&state);
    assert_eq!(owner.got(), loud);
    state.listed().clear();
    send(&state);
    assert_eq!(owner.got(), loud);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mention_in_a_silenced_space_is_quiet_for_the_owner() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, owner, bob, shared) = service(tmp.path()).await;
    let mention = |worktree: &str, read| hive_protocol::multiplayer::Mention {
        id: "1".into(),
        worktree: worktree.into(),
        comment: 1,
        file: "a".into(),
        line: 1,
        by: "bob".into(),
        ms: 1,
        read,
        quiet: false,
    };
    let items = || {
        vec![
            mention(&shared, false),
            mention(&shared, true),
            mention("/elsewhere", false),
        ]
    };
    let quiet = |app: &App| {
        let hushed = state.hushed_mentions(&app.session, items());
        hushed.iter().map(|m| m.quiet).collect::<Vec<_>>()
    };
    assert_eq!(quiet(&owner), [false; 3]);
    silence(&state, &owner, ON).await;
    assert_eq!(quiet(&owner), [true, false, false]);
    assert_eq!(quiet(&bob), [false; 3]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owners_new_mention_in_a_silenced_space_is_sent_quiet() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, mut bob, shared) = service(tmp.path()).await;
    silence(&state, &owner, ON).await;
    owner.got();
    let comment = crate::mentions::Commented {
        worktree: &shared,
        id: 1,
        file: "a",
        line: 1,
        by: "carol",
        ms: 1,
    };
    let people = ["alice".to_owned(), "bob".to_owned()];
    let told = state.mentions.set(&comment, &people).unwrap();
    state.send_mentions(&told);
    let sent = |login: &str, quiet| {
        let mut items = state.mentions.list(login);
        items[0].quiet = quiet;
        [Control::Mentions { items }]
    };
    assert_eq!(owner.got(), sent("alice", true));
    assert_eq!(bob.got(), sent("bob", false));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_told_of_the_silences_waits_for_the_change_being_told() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut owner, _bob, _) = service(tmp.path()).await;
    silence(&state, &owner, ON).await;
    owner.got();
    let sending = state.silences_sent.lock().await;
    waits(state.silence_space(&owner.session, DEFAULT_ID, Some(ALL), 0)).await;
    waits(state.silence_space(&owner.session, DEFAULT_ID, None, 0)).await;
    waits(state.end_silences(u64::MAX)).await;
    waits(state.forget_silences()).await;
    waits(state.welcome_silences(&owner.session)).await;
    assert_eq!(owner.got(), []);
    drop(sending);
    state.welcome_silences(&owner.session).await;
    assert_eq!(owner.got(), [silenced(ON)]);
}

/// `told` does not come to its end while the test holds the turn.
async fn waits(told: impl std::future::Future) {
    let shortly = std::time::Duration::from_millis(50);
    assert!(tokio::time::timeout(shortly, told).await.is_err());
}

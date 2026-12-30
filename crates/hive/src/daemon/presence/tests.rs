//! Presence over real sockets (29.15): an owner's app and a teammate's on one shared service,
//! in-process ([`super::super::share::testing`]); the room's timing is `crate::presence`'s, on
//! a fake clock.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use hive_protocol::multiplayer::{Following, PresencePerson, ViewTab};
use hive_protocol::{Control, Frame, FrameCodec, ShareRole, Sharing};
use tokio::net::UnixStream;
use tokio_util::codec::{FramedRead, FramedWrite};

use super::super::share::testing::*;
use super::super::*;

/// A git repository `name` in `dir`, by its resolved path.
fn repo(dir: &std::path::Path, name: &str) -> String {
    let root = crate::paths::canonical(dir).unwrap().join(name);
    std::fs::create_dir(&root).unwrap();
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["init", "-q", "-b", "main"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());
    root.display().to_string()
}

/// A shared service whose `default` space (shared, with bob a Viewer) holds `shared`, and a
/// space of the owner's own holds `own`.
fn service(dir: &std::path::Path) -> (Arc<State>, String, String) {
    let state = shared_by(dir, "alice", "bob");
    let shared_repo = repo(dir, "shared");
    state.projects.add(&shared_repo).unwrap();
    let env = hive_protocol::SpaceEnv::default();
    state
        .projects
        .change_spaces(|s| s.create("Own", env))
        .unwrap();
    let own = repo(dir, "own");
    state.projects.add(&own).unwrap();
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(sharing).unwrap();
    state.apply_sharing();
    (state, shared_repo, own)
}

/// The owner's app, through its own socket (a pair), its `hello` sent.
async fn owner(state: &Arc<State>) -> Client {
    let (theirs, ours) = UnixStream::pair().unwrap();
    let (gone, _gone_rx) = tokio::sync::mpsc::channel(1);
    tokio::spawn(crate::daemon::app::connection(
        ours,
        None,
        state.clone(),
        gone,
    ));
    let (read, write) = theirs.into_split();
    let mut owner = (
        FramedRead::new(read, FrameCodec),
        FramedWrite::new(write, FrameCodec),
    );
    owner.1.send(Frame::control(0, &app())).await.unwrap();
    owner
}

/// The next message `client` gets of the kind `pick` takes, the others skipped; at most 5 s.
async fn next_of<T>(client: &mut Client, pick: impl Fn(Control) -> Option<T>) -> T {
    let wait = async {
        loop {
            let frame = client.0.next().await.unwrap().unwrap();
            if let Some(found) = pick(frame.to_control().unwrap()) {
                return found;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap()
}

fn people(message: Control) -> Option<Vec<PresencePerson>> {
    match message {
        Control::Presence { people } => Some(people),
        _ => None,
    }
}

/// The last `presence` `client` gets once `ready` holds of one: what it then gets for 400 ms
/// more (more than a throttle's gap) is the last.
async fn settled(
    client: &mut Client,
    ready: impl Fn(&[PresencePerson]) -> bool,
) -> Vec<PresencePerson> {
    let mut last = next_of(client, people).await;
    while !ready(&last) {
        last = next_of(client, people).await;
    }
    loop {
        let more = tokio::time::timeout(Duration::from_millis(400), client.0.next()).await;
        let Ok(Some(Ok(frame))) = more else {
            return last;
        };
        if let Ok(Control::Presence { people }) = frame.to_control() {
            last = people;
        }
    }
}

fn view(worktree: Option<&str>, tab: Option<ViewTab>, line: Option<u32>) -> Control {
    Control::View {
        terminal: None,
        focused: true,
        visible: true,
        worktree: worktree.map(str::to_owned),
        tab,
        line,
        following: None,
    }
}

fn file(path: &str) -> Option<ViewTab> {
    Some(ViewTab::File { path: path.into() })
}

/// The id of the owner's session.
fn owners(state: &State) -> u64 {
    let sessions = state.apps.all();
    sessions.iter().find(|s| s.owner()).unwrap().id
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_and_a_teammate_see_where_each_other_is_in_the_shared_spaces_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = service(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    let mut alice = owner(&state).await;
    // Each sees the other, nowhere yet; nobody sees themself.
    let seen = settled(&mut alice, |p| !p.is_empty()).await;
    assert_eq!(seen.len(), 1);
    let them = &seen[0];
    let bob_app = them.app.clone();
    assert_eq!((them.name.as_str(), them.display.as_str()), ("bob", "bob"));
    assert_eq!(them.color, crate::presence::color("bob"));
    assert!(bob_app.starts_with('#'), "{bob_app}");
    assert_eq!((them.worktree.as_ref(), them.focused), (None, false));
    let seen = settled(&mut bob, |p| !p.is_empty()).await;
    let alice_name = state.share.owner().to_owned();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].name, alice_name);
    assert_eq!(seen[0].display, alice_name);
    // Bob in a file of the shared worktree: alice sees it, line and all.
    let at = view(Some(&shared_repo), file("src/a.rs"), Some(12));
    bob.1.send(Frame::control(0, &at)).await.unwrap();
    let named = |p: &[PresencePerson]| p.first().is_some_and(|p| p.line == Some(12));
    let seen = settled(&mut alice, named).await;
    assert_eq!(seen[0].worktree.as_deref(), Some(shared_repo.as_str()));
    assert_eq!(seen[0].tab, file("src/a.rs"));
    assert!(seen[0].focused);
    // Alice in her own space: bob sees her focused, and nowhere.
    let private = view(Some(&own), Some(ViewTab::Terminal { id: None }), None);
    alice.1.send(Frame::control(0, &private)).await.unwrap();
    let seen = settled(&mut bob, |p| p.first().is_some_and(|p| p.focused)).await;
    assert_eq!(
        (&seen[0].worktree, &seen[0].tab, seen[0].line),
        (&None, &None, None)
    );
    // The shared repository gone from what the apps were sent: bob's place is named no more.
    let removed = Control::ProjectRemoved {
        id: shared_repo.clone(),
    };
    state.to_app(0, &removed).await;
    let seen = settled(&mut alice, |p| {
        p.first().is_some_and(|p| p.worktree.is_none())
    })
    .await;
    assert_eq!((&seen[0].tab, seen[0].line), (&None, None));
    // Alice's own space shared too: named at once, from her last view.
    let both = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into(), space(&state, "Own")],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(both).unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    // Bob was closed (the shared spaces changed, as a takeover closes): gone, not dropped.
    let seen = settled(&mut alice, <[PresencePerson]>::is_empty).await;
    assert!(seen.is_empty(), "{seen:?}");
    let (mut bob, _) = hello(&state, app()).await;
    let seen = settled(&mut bob, |p| p.iter().any(|p| p.worktree.is_some())).await;
    assert_eq!(seen[0].worktree.as_deref(), Some(own.as_str()));
    assert_eq!(seen[0].tab, Some(ViewTab::Terminal { id: None }));
    state.end_sharing();
}

fn space(state: &State, name: &str) -> String {
    let choices = state.projects.space_choices();
    choices.into_iter().find(|s| s.name == name).unwrap().id
}

#[tokio::test(flavor = "multi_thread")]
async fn a_view_is_checked_and_whom_it_follows_kept_never_sent() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _) = service(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    let mut alice = owner(&state).await;
    let seen = settled(&mut alice, |p| !p.is_empty()).await;
    let bob_app = seen[0].app.clone();
    // A tab that names a path out of its worktree (or a file name a repository may hold, a
    // newline, a bidi): no tab and no line; the rest of the view counts, silently.
    for bad in ["../etc/passwd", "a\nb", "a\u{202e}b"] {
        let out = view(Some(&shared_repo), file(bad), Some(7));
        bob.1.send(Frame::control(0, &out)).await.unwrap();
        let seen = settled(&mut alice, |p| p.first().is_some_and(|p| p.focused)).await;
        assert_eq!(seen[0].worktree.as_deref(), Some(shared_repo.as_str()));
        assert_eq!((&seen[0].tab, seen[0].line), (&None, None), "{bad:?}");
        // Back unfocused for the next one, so a change shows.
        let away = Control::View {
            terminal: None,
            focused: false,
            visible: true,
            worktree: None,
            tab: None,
            line: None,
            following: None,
        };
        bob.1.send(Frame::control(0, &away)).await.unwrap();
        settled(&mut alice, |p| p.first().is_some_and(|p| !p.focused)).await;
    }
    let quiet = tokio::time::timeout(Duration::from_millis(300), async {
        next_of(&mut bob, |m| {
            matches!(m, Control::Error { .. }).then_some(())
        })
        .await
    });
    assert!(quiet.await.is_err());
    // Alice follows bob's app: kept, and sent to nobody.
    let follow = |name: &str, app: &str| Control::View {
        terminal: None,
        focused: true,
        visible: true,
        worktree: None,
        tab: None,
        line: None,
        following: Some(Following {
            name: name.into(),
            app: app.into(),
        }),
    };
    alice
        .1
        .send(Frame::control(0, &follow("bob", &bob_app)))
        .await
        .unwrap();
    let focused = settled(&mut bob, |p| p.first().is_some_and(|p| p.focused)).await;
    assert_eq!(focused.len(), 1);
    let alice_id = owners(&state);
    let kept = state.presence.room().following(alice_id).cloned();
    assert_eq!(kept.map(|f| f.app), Some(bob_app.clone()));
    // Someone not connected, another app of bob's, or herself: nobody.
    let alice_name = state.share.owner().to_owned();
    let alice_app = format!("#{alice_id}");
    for (name, app) in [("carol", "x"), ("bob", "#999"), (&*alice_name, &*alice_app)] {
        alice
            .1
            .send(Frame::control(0, &follow(name, app)))
            .await
            .unwrap();
        let gone = || state.presence.room().following(alice_id).is_none();
        let wait = async {
            while !gone() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), wait)
            .await
            .unwrap();
        // Followed again for the next.
        alice
            .1
            .send(Frame::control(0, &follow("bob", &bob_app)))
            .await
            .unwrap();
        let back = || state.presence.room().following(alice_id).is_some();
        let wait = async {
            while !back() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), wait)
            .await
            .unwrap();
    }
    // Only the owner and the people on the Sharing list may be followed.
    assert!(state.on_list("alice"));
    assert!(state.on_list("bob"));
    assert!(!state.on_list("carol"));
    assert!(!state.on_list(""));
    // Bob follows alice, the owner: kept too.
    let sessions = state.apps.all();
    let bob_id = sessions.iter().find(|s| !s.owner()).unwrap().id;
    bob.1
        .send(Frame::control(0, &follow("alice", &alice_app)))
        .await
        .unwrap();
    let kept = || state.presence.room().following(bob_id).is_some();
    let wait = async {
        while !kept() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap();
    // Bob off the Sharing list: his app is closed, and followed no more.
    state.share.store.set(on(Vec::new())).unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    let gone = || state.presence.room().following(alice_id).is_none();
    let wait = async {
        while !gone() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap();
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_alone_is_sent_an_empty_list_at_once_so_it_forgets_who_was_there() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _, _) = service(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    assert_eq!(next_of(&mut bob, people).await, []);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_s_views_past_twenty_a_second_are_dropped_silently() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _) = service(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    let mut alice = owner(&state).await;
    settled(&mut alice, |p| !p.is_empty()).await;
    for line in 1..=30 {
        let at = view(Some(&shared_repo), file("a.rs"), Some(line));
        bob.1.send(Frame::control(0, &at)).await.unwrap();
    }
    let seen = settled(&mut alice, |p| {
        p.first().is_some_and(|p| p.line == Some(20))
    })
    .await;
    assert_eq!(seen[0].line, Some(20));
    // Nothing told him: his next message is his own request's answer.
    bob.1
        .send(Frame::control(0, &Control::ListProjects))
        .await
        .unwrap();
    let answer = next_of(&mut bob, |m| match m {
        Control::Presence { .. } => None,
        other => Some(other),
    });
    assert!(matches!(answer.await, Control::Spaces { .. }));
    // The owner's own views are never counted.
    for line in 1..=30 {
        let at = view(Some(&shared_repo), file("b.rs"), Some(line));
        alice.1.send(Frame::control(0, &at)).await.unwrap();
    }
    let seen = settled(&mut bob, |p| p.first().is_some_and(|p| p.line == Some(30))).await;
    assert_eq!(seen[0].tab, file("b.rs"));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_teammate_reconnects_one_that_says_bye_is_gone_and_sharing_off_empties_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _, _) = service(tmp.path());
    let (bob, _) = hello(&state, app()).await;
    let mut alice = owner(&state).await;
    settled(&mut alice, |p| !p.is_empty()).await;
    drop(bob);
    let seen = settled(&mut alice, |p| p.first().is_some_and(|p| p.reconnecting)).await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].name, "bob");
    // Another app of his says goodbye: gone at once, the dropped one still waits.
    let (mut desk, _) = hello(&state, app()).await;
    let here = settled(&mut alice, |p| p.iter().any(|p| !p.reconnecting)).await;
    // While one of his apps is connected, the dropped one is not named.
    assert_eq!(here.len(), 1, "{here:?}");
    let bye = Control::Bye { end: false };
    desk.1.send(Frame::control(0, &bye)).await.unwrap();
    let seen = settled(&mut alice, |p| p.iter().all(|p| p.reconnecting)).await;
    assert_eq!(seen.len(), 1);
    assert_ne!(seen[0].app, here[0].app);
    // Sharing off: an empty list.
    let off = Sharing {
        on: false,
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(off).unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    let seen = settled(&mut alice, <[PresencePerson]>::is_empty).await;
    assert!(seen.is_empty());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unshared_service_sends_no_presence() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    let own = repo(tmp.path(), "own");
    state.projects.add(&own).unwrap();
    let mut alice = owner(&state).await;
    let at = view(Some(&own), file("a.rs"), Some(1));
    alice.1.send(Frame::control(0, &at)).await.unwrap();
    let quiet = tokio::time::timeout(Duration::from_millis(500), async {
        next_of(&mut alice, people).await
    });
    assert!(quiet.await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_app_that_joins_while_lists_go_out_is_never_taken_for_one_closed() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let tmp = tempfile::tempdir().unwrap();
    let (state, _, _) = service(tmp.path());
    // Lists going out all the while, on other threads: a join lands between a sender's look at
    // the sessions and its look at the room, unless both are under one lock.
    let stop = Arc::new(AtomicBool::new(false));
    let senders: Vec<_> = (0..3)
        .map(|_| {
            let (state, stop) = (state.clone(), stop.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    state.send_presence();
                }
            })
        })
        .collect();
    let mut joined = Vec::new();
    for _ in 0..200 {
        // As a connection joins: in the sessions, then in the room.
        let (session, _, _) = super::super::test_app(&state, None);
        state.presence_join(&session);
        joined.push(session);
        tokio::task::yield_now().await;
    }
    stop.store(true, Ordering::Relaxed);
    for sender in senders {
        sender.join().unwrap();
    }
    // Every one of them is still in the room: its views are taken.
    let now = std::time::Instant::now();
    for session in &joined {
        assert!(
            state.presence.room().take(session.id, now),
            "{}",
            session.id
        );
    }
    state.end_sharing();
}

#[tokio::test]
async fn the_presence_task_wakes_and_ends_with_its_service() {
    let presence = super::Presence::default();
    let wake = presence.wake.clone();
    // As `tick` waits with nothing due.
    let waiting = tokio::spawn(async move { wake.notified().await });
    tokio::task::yield_now().await;
    drop(presence);
    let woken = tokio::time::timeout(Duration::from_secs(5), waiting).await;
    assert!(matches!(woken, Ok(Ok(()))), "{woken:?}");
    // The task itself: woken, it finds no service and returns.
    let gone = std::sync::Weak::<State>::new();
    let ended =
        tokio::time::timeout(Duration::from_secs(5), super::tick(gone, Arc::default())).await;
    assert!(ended.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_tab_is_named_by_the_shared_terminal_it_shows_never_by_the_app() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = service(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    let mut alice = owner(&state).await;
    settled(&mut bob, |p| !p.is_empty()).await;
    // Alice's app shows her terminal 5 on its channel 1, in the shared scope.
    let sessions = state.apps.all();
    let hers = sessions.iter().find(|s| s.owner()).unwrap();
    hers.channels().map(1, 5);
    let listed = hive_protocol::multiplayer::SharedTerminal {
        id: 5,
        opener: "alice".into(),
        opener_name: "Alice".into(),
        driver: "alice".into(),
        driver_name: "Alice".into(),
        cwd: shared_repo.clone(),
        worktree: Some(shared_repo.clone()),
        cols: 80,
        rows: 24,
        account: "Default".into(),
    };
    state.listed().insert(5, listed);
    state.in_scope().insert(5);
    let shows = |terminal, id| Control::View {
        terminal,
        focused: true,
        visible: true,
        worktree: Some(shared_repo.clone()),
        tab: Some(ViewTab::Terminal { id }),
        line: None,
        following: None,
    };
    let named = |id| {
        move |p: &[PresencePerson]| {
            p.first()
                .is_some_and(|p| p.tab == Some(ViewTab::Terminal { id }))
        }
    };
    // Whatever id the app says, it is named by the one its channel shows.
    alice
        .1
        .send(Frame::control(0, &shows(Some(1), Some(77))))
        .await
        .unwrap();
    settled(&mut bob, named(Some(5))).await;
    // A channel that shows no terminal of hers: no id.
    let other = shows(Some(2), Some(5));
    alice.1.send(Frame::control(0, &other)).await.unwrap();
    let seen = settled(&mut bob, named(None)).await;
    assert_eq!(seen[0].tab, Some(ViewTab::Terminal { id: None }));
    drop(alice);
    state.end_sharing();
}

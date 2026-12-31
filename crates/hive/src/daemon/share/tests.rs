use super::testing::*;
use super::*;
use hive_protocol::{DiffBase, Guest, Person, ShareRole};
use std::os::unix::fs::MetadataExt;
use tokio::io::AsyncWriteExt;

/// Waits until `ready`, at most 5 s.
async fn wait_until(ready: impl Fn() -> bool) {
    let wait = async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap();
}

fn refusal(message: &str) -> Control {
    Control::Error {
        message: message.into(),
    }
}

/// Connects to the shared socket without a word.
async fn silent(state: &State) -> Client {
    let stream = UnixStream::connect(socket(state)).await.unwrap();
    let (read, write) = stream.into_split();
    (
        FramedRead::new(read, FrameCodec),
        FramedWrite::new(write, FrameCodec),
    )
}

/// The current opening of the socket.
fn generation(state: &State) -> u64 {
    lock(&state.share.open).as_ref().unwrap().generation
}

/// The connection closes with nothing more sent: its next read ends.
async fn closed_at_once(client: &mut Client) {
    let next = tokio::time::timeout(Duration::from_secs(5), client.0.next()).await;
    assert!(next.unwrap().is_none());
}

/// A welcomed connection closes: its reads end, after at most what it was sent before (the
/// shared spaces, statuses, refusals).
async fn closed(client: &mut Client) {
    let ended = async {
        for _ in 0..16 {
            if client.0.next().await.is_none() {
                return true;
            }
        }
        false
    };
    let ended = tokio::time::timeout(Duration::from_secs(5), ended).await;
    assert!(ended.unwrap(), "still open");
}

/// What `client` gets within `wait` but `presence` (29.15's, tested in `daemon::presence`):
/// `Err` when nothing else came, as a timeout is.
async fn quiet_for(client: &mut Client, wait: Duration) -> Result<String, ()> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let Ok(next) = tokio::time::timeout_at(deadline, client.0.next()).await else {
            return Err(());
        };
        let control = next
            .as_ref()
            .map(|frame| frame.as_ref().map(Frame::to_control));
        if !matches!(control, Some(Ok(Ok(Control::Presence { .. })))) {
            return Ok(format!("{next:?}"));
        }
    }
}

/// The next message `client` gets, at most 5 s from now, past any `presence` (29.15's, tested
/// in `daemon::presence`: it comes whenever another app joins, leaves or moves).
async fn next(client: &mut Client) -> Control {
    loop {
        let next = tokio::time::timeout(Duration::from_secs(5), client.0.next()).await;
        let message = next.unwrap().unwrap().unwrap().to_control().unwrap();
        if !matches!(message, Control::Presence { .. }) {
            return message;
        }
    }
}

/// What a teammate's session is sent once welcomed, with no space shared: no spaces, no
/// projects.
async fn nothing_shared(client: &mut Client) {
    let spaces = Control::Spaces {
        spaces: vec![],
        current: String::new(),
    };
    assert_eq!(next(client).await, spaces);
    let projects = Control::Projects { projects: vec![] };
    assert_eq!(next(client).await, projects);
}

#[tokio::test]
async fn a_sharing_file_ignored_is_sharings_error() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("sharing.json"), "{").unwrap();
    let state = shared(tmp.path(), &[(me(), "alice")]);
    let message = serde_json::to_value(state.sharing_message()).unwrap();
    let error = message["error"].as_str().unwrap();
    assert!(error.ends_with("): sharing is off"), "{error}");
}

#[tokio::test]
async fn a_service_that_cannot_be_shared_says_why_and_saves_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let state = super::super::test_state(tmp.path());
    let Control::Sharing {
        unavailable,
        sharing,
        error,
        ..
    } = state.sharing_message()
    else {
        panic!()
    };
    assert_eq!(unavailable.as_deref(), Some(UNAVAILABLE));
    assert_eq!((sharing, error), (Sharing::default(), None));
    let reply = state.set_sharing(on(vec![]));
    assert_eq!(
        reply,
        Control::SharingFailed {
            message: UNAVAILABLE.into()
        }
    );
    assert!(!tmp.path().join("sharing.json").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn sharing_opens_the_group_socket_and_a_teammate_on_the_list_is_welcomed() {
    let tmp = tempfile::tempdir().unwrap();
    // This process's user stands for bob, a teammate; the owner is too (same uid).
    let state = shared(tmp.path(), &[(me(), "bob"), (3000, "carol")]);
    // A check that fails saves nothing.
    let bad = Sharing {
        group: "wheel".into(),
        ..on(vec![])
    };
    assert_eq!(
        state.set_sharing(bad),
        Control::SharingFailed {
            message: "You are not in the group \"wheel\"".into()
        }
    );
    // The list is saved without the check's owner rule: bob is the test's own user.
    let mut bob = person("bob", ShareRole::Collaborator);
    bob.display = "Bob".into();
    state.share.store.set(on(vec![bob])).unwrap();
    state.apply_sharing();
    let Control::Sharing {
        owner,
        groups,
        unavailable,
        error,
        ..
    } = state.sharing_message()
    else {
        panic!()
    };
    assert_eq!((owner.as_str(), unavailable, error), ("bob", None, None));
    assert!(state.shared());
    assert_eq!(groups, ["team", "crew", "gone"]);
    let dir = sharing::dir(&state.share.root, me());
    assert_eq!(std::fs::metadata(&dir).unwrap().mode() & 0o777, 0o710);
    // Welcomed as who the kernel says, never as anything the app says.
    let (mut client, answer) = hello(&state, app()).await;
    let you = Guest {
        name: "bob".into(),
        display: "Bob".into(),
        role: ShareRole::Collaborator,
    };
    let welcome = Control::Welcome {
        version: VERSION.into(),
        distro: None,
        warning: None,
        you: Some(you),
        shared: true,
    };
    assert_eq!(answer, welcome);
    nothing_shared(&mut client).await;
    // What its role allows is served (29.13b): nothing shared, nothing listed. The owner's
    // alone is refused before any work, the connection held.
    let list = Frame::control(0, &Control::ListProjects);
    client.1.send(list).await.unwrap();
    nothing_shared(&mut client).await;
    client
        .1
        .send(Frame::control(0, &Control::GetSharing))
        .await
        .unwrap();
    let refused = Control::NotAllowed {
        request: "get_sharing".into(),
    };
    assert_eq!(next(&mut client).await, refused);
    // A second app of bob's is seated too; a third is refused.
    let (second, answer) = hello(&state, app()).await;
    assert!(matches!(answer, Control::Welcome { .. }));
    let (_third, answer) = hello(&state, app()).await;
    let busy = "you are connected to bob's Hive from 2 apps already";
    assert_eq!(
        answer,
        Control::Busy {
            message: busy.into()
        }
    );
    // A seat is given back when its app goes.
    drop(second);
    wait_until(|| lock(&state.share.guests).len() == 1).await;
    let (_again, answer) = hello(&state, app()).await;
    assert!(matches!(answer, Control::Welcome { .. }));
    // A list that still has bob in his role (alone now) keeps his connection; another role
    // closes it (29.13a: what he may do changed), and he joins again in it.
    let again = on(vec![person("bob", ShareRole::Collaborator)]);
    state.share.store.set(again).unwrap();
    state.apply_sharing();
    let quiet = quiet_for(&mut client, Duration::from_millis(200)).await;
    assert!(quiet.is_err(), "still connected: {quiet:?}");
    let viewer = on(vec![person("bob", ShareRole::Viewer)]);
    state.share.store.set(viewer).unwrap();
    state.apply_sharing();
    closed(&mut client).await;
    let (mut client, answer) = hello(&state, app()).await;
    let Control::Welcome { you, .. } = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(you.unwrap().role, ShareRole::Viewer);
    // The owner's own connections are told the service is shared.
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
    let next = tokio::time::timeout(Duration::from_secs(5), owner.0.next()).await;
    let welcome = next.unwrap().unwrap().unwrap().to_control().unwrap();
    assert!(
        matches!(
            welcome,
            Control::Welcome {
                shared: true,
                you: None,
                ..
            }
        ),
        "{welcome:?}"
    );
    drop(owner);
    // Another group: a new socket, and every teammate's connection to the old one closes.
    let crew = Sharing {
        group: "crew".into(),
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(crew).unwrap();
    state.apply_sharing();
    closed(&mut client).await;
    let (mut client, answer) = hello(&state, app()).await;
    assert!(matches!(answer, Control::Welcome { .. }), "{answer:?}");
    // Removing bob from the list closes his connections at once.
    state.share.store.set(on(vec![])).unwrap();
    state.apply_sharing();
    closed(&mut client).await;
    wait_until(|| lock(&state.share.guests).is_empty()).await;
    // Turning sharing off removes the socket and its folder, its group kept or not.
    let off = Sharing {
        on: false,
        ..on(vec![])
    };
    state.share.store.set(off).unwrap();
    state.apply_sharing();
    assert!(!dir.exists());
    state.share.store.set(Sharing::default()).unwrap();
    state.apply_sharing();
    assert!(!dir.exists());
    assert!(!state.shared());
}

#[tokio::test(flavor = "multi_thread")]
async fn anyone_not_on_the_list_a_hook_or_another_version_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "alice")]);
    let reply = state.set_sharing(on(vec![]));
    assert!(matches!(reply, Control::Sharing { .. }), "{reply:?}");
    // The owner's own user is not on the list (it cannot be): refused like a stranger.
    settled(&state).await;
    let (_, answer) = hello(&state, app()).await;
    assert_eq!(answer, refusal("alice is not on alice's Sharing list"));
    // A teammate's hook, or an app of another version.
    state
        .share
        .store
        .set(on(vec![person("alice", ShareRole::Viewer)]))
        .unwrap();
    // Saved but not applied yet: busy, tried again later (29.14a, not before its floor).
    let (_, answer) = hello(&state, app()).await;
    let applying = Control::Busy {
        message: "alice's Hive is applying its Sharing list; trying again".into(),
    };
    assert_eq!(answer, applying);
    state.apply_sharing();
    settled(&state).await;
    let (_, answer) = hello(&state, Control::hello(Role::Hook, VERSION)).await;
    assert_eq!(
        answer,
        refusal("hook events come only through the owner's own socket")
    );
    settled(&state).await;
    let (_, answer) = hello(&state, Control::hello(Role::App, "0.0.1")).await;
    let mismatch = Control::VersionMismatch {
        protocol: PROTOCOL_VERSION,
        version: VERSION.into(),
        terminals: None,
    };
    assert_eq!(answer, mismatch);
    // Something else than a hello.
    settled(&state).await;
    let (_, answer) = hello(&state, Control::ListProjects).await;
    assert_eq!(answer, refusal("expected a hello message"));
    // No name for the uid.
    let other = tmp.path().join("n");
    std::fs::create_dir(&other).unwrap();
    let nameless = shared(&other, &[]);
    nameless.share.store.set(on(vec![])).unwrap();
    nameless.apply_sharing();
    let (_c, answer) = hello(&nameless, app()).await;
    let who = format!("this user is not on uid {}'s Sharing list", me());
    assert_eq!(answer, refusal(&who));
    nameless.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_not_listed_is_refused_before_anything_of_it_is_read() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "alice")]);
    state.share.store.set(on(vec![])).unwrap();
    state.apply_sharing();
    // It says nothing: it is refused at once, not after the hello's wait.
    let mut client = silent(&state).await;
    let next = tokio::time::timeout(Duration::from_secs(2), client.0.next()).await;
    let answer = next.unwrap().unwrap().unwrap().to_control().unwrap();
    assert_eq!(answer, refusal("alice is not on alice's Sharing list"));
    closed_at_once(&mut client).await;
    // Its refusals are logged once a minute at most.
    assert!(!state.share.log_now(format!("uid {}", me()), Instant::now()));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hello_too_large_is_never_read_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    state
        .share
        .store
        .set(on(vec![person("bob", ShareRole::Viewer)]))
        .unwrap();
    state.apply_sharing();
    // A real hello padded with spaces to `len` bytes.
    let padded = |len: usize| {
        let mut text = Frame::control(0, &app()).payload.to_vec();
        assert!(text.len() < HELLO_LIMIT / 8);
        text.resize(len, b' ');
        Frame {
            kind: hive_protocol::FrameType::Control,
            channel: 0,
            payload: text.into(),
        }
    };
    let answer = |frame: Frame| {
        let state = state.clone();
        async move {
            let mut client = silent(&state).await;
            let _ = client.1.send(frame).await;
            let next = tokio::time::timeout(Duration::from_secs(5), client.0.next()).await;
            next.unwrap().unwrap().unwrap().to_control().unwrap()
        }
    };
    // At the limit it is read; past it, never, even a control frame.
    let welcome = answer(padded(HELLO_LIMIT)).await;
    assert!(matches!(welcome, Control::Welcome { .. }), "{welcome:?}");
    let refused = answer(padded(HELLO_LIMIT + 1)).await;
    assert_eq!(refused, refusal("expected a hello message"));
    // Nor a frame of another kind.
    let terminal = Frame::terminal(0, Frame::control(0, &app()).payload);
    assert_eq!(answer(terminal).await, refusal("expected a hello message"));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn connections_waiting_for_their_hello_are_bounded() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    state
        .share
        .store
        .set(on(vec![person("bob", ShareRole::Viewer)]))
        .unwrap();
    state.apply_sharing();
    let mut waiting = Vec::new();
    for _ in 0..PENDING_PER_UID {
        waiting.push(silent(&state).await);
    }
    wait_until(|| lock(&state.share.pending).get(&me()) == Some(&PENDING_PER_UID)).await;
    // One more of the same uid is closed at once, with nothing read or said.
    let mut over = silent(&state).await;
    closed_at_once(&mut over).await;
    // Once one of them goes, its place is free again.
    drop(waiting.pop());
    wait_until(|| lock(&state.share.pending).get(&me()) == Some(&(PENDING_PER_UID - 1))).await;
    let (_c, answer) = hello(&state, app()).await;
    assert!(matches!(answer, Control::Welcome { .. }), "{answer:?}");
    drop(waiting);
    wait_until(|| lock(&state.share.pending).is_empty()).await;
    state.end_sharing();
}

#[test]
fn the_pending_bound_counts_every_uid_and_each_one() {
    let tmp = tempfile::tempdir().unwrap();
    let share = Share::new(
        Store::load(tmp.path().join("sharing.json")),
        Arc::new(sharing::Fake {
            users: vec![],
            groups: vec![],
        }),
        tmp.path().into(),
        true,
    );
    assert_eq!((PENDING, PENDING_PER_UID), (12, 3));
    let mine: Vec<_> = (0..PENDING_PER_UID)
        .map(|_| share.admit(1).unwrap())
        .collect();
    assert!(share.admit(1).is_none());
    let others: Vec<_> = (2..)
        .take(PENDING - PENDING_PER_UID)
        .map(|uid| share.admit(uid).unwrap())
        .collect();
    assert!(share.admit(99).is_none());
    drop(mine);
    assert_eq!(lock(&share.pending).get(&1), None);
    assert!(share.admit(1).is_some());
    drop(others);
    assert!(lock(&share.pending).is_empty());
    // Logged once a minute per uid.
    let now = Instant::now();
    let uid = |n: u32| format!("uid {n}");
    assert!(share.log_now(uid(7), now));
    assert!(!share.log_now(uid(7), now + Duration::from_secs(59)));
    assert!(share.log_now(uid(8), now));
    assert!(share.log_now(uid(7), now + LOG_EVERY));
    // Owner name unknown: its uid stands for it.
    assert_eq!(
        share.owner,
        format!("uid {}", nix::unistd::getuid().as_raw())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_made_before_its_socket_was_closed_is_never_seated() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    let bob = on(vec![person("bob", ShareRole::Viewer)]);
    state.share.store.set(bob.clone()).unwrap();
    state.apply_sharing();
    let old = generation(&state);
    let mut client = silent(&state).await;
    wait_until(|| lock(&state.share.pending).get(&me()) == Some(&1)).await;
    // Its socket is closed and opened again (another group, bob still listed) before its
    // hello: whenever its name is looked up, its opening is no longer the current one.
    let crew = Sharing {
        group: "crew".into(),
        ..bob
    };
    state.share.store.set(crew).unwrap();
    state.apply_sharing();
    assert_ne!(generation(&state), old);
    let _ = client.1.send(Frame::control(0, &app())).await;
    let next = tokio::time::timeout(Duration::from_secs(5), client.0.next()).await;
    let answer = next.unwrap().unwrap().unwrap().to_control().unwrap();
    assert_eq!(answer, refusal("bob's Hive is no longer shared"));
    assert!(lock(&state.share.guests).is_empty());
    // The same, step by step: an old opening is never listed nor seated; the current one is.
    let share = &state.share;
    let gone = Err(Unlisted::Refused(
        "bob's Hive is no longer shared".to_owned(),
    ));
    assert_eq!(share.listed(Some("bob"), old), gone);
    let Outcome::Refused(why) = seat(&state, Some("bob"), old, Some(app())) else {
        panic!("an old opening seats no one")
    };
    assert_eq!(Err(Unlisted::Refused(why)), gone);
    assert_eq!(
        share
            .listed(Some("bob"), generation(&state))
            .map(|g| g.name),
        Ok("bob".into())
    );
    assert!(matches!(
        seat(&state, Some("bob"), generation(&state), Some(app())),
        Outcome::Seated(..)
    ));
    // Off: no opening at all.
    state.share.store.set(Sharing::default()).unwrap();
    state.apply_sharing();
    assert_eq!(share.listed(Some("bob"), old), gone);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn at_most_eight_teammates_are_connected_and_the_end_closes_them_all() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    state
        .share
        .store
        .set(on(vec![person("bob", ShareRole::Viewer)]))
        .unwrap();
    state.apply_sharing();
    // Seats of others, as if connected.
    for n in 0..GUESTS as u64 {
        lock(&state.share.guests).push(Seat {
            id: 100 + n,
            login: format!("p{n}"),
            role: ShareRole::Viewer,
            spaces: Vec::new(),
            app_id: None,
            generation: generation(&state),
            close: Arc::default(),
        });
    }
    let (_c, answer) = hello(&state, app()).await;
    let busy = "bob's Hive has 8 teammates connected already";
    assert_eq!(
        answer,
        Control::Busy {
            message: busy.into()
        }
    );
    lock(&state.share.guests).clear();
    let (mut client, answer) = hello(&state, app()).await;
    assert!(matches!(answer, Control::Welcome { .. }));
    state.end_sharing();
    closed(&mut client).await;
    assert!(!socket(&state).exists());
    // Ending twice does nothing more.
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_planted_folder_or_a_group_left_is_sharings_error_and_it_is_tried_again() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "alice")]);
    // Planted: a link in the folder's place.
    let dir = sharing::dir(&state.share.root, me());
    std::os::unix::fs::symlink(tmp.path(), &dir).unwrap();
    state.share.store.set(on(vec![])).unwrap();
    state.apply_sharing();
    let Control::Sharing { error, .. } = state.sharing_message() else {
        panic!()
    };
    assert!(error.unwrap().contains("someone else made it first"));
    // Turning sharing off ends the error.
    state.share.store.set(Sharing::default()).unwrap();
    state.apply_sharing();
    assert_eq!(
        serde_json::to_value(state.sharing_message()).unwrap()["error"],
        serde_json::Value::Null
    );
    state.share.store.set(on(vec![])).unwrap();
    state.apply_sharing();
    // Once it is gone, the next change opens the socket.
    std::fs::remove_file(&dir).unwrap();
    state.apply_sharing();
    let Control::Sharing { error, .. } = state.sharing_message() else {
        panic!()
    };
    assert_eq!(error, None);
    assert!(socket(&state).exists());
    // Another group: the socket is opened again for it; a group the owner left fails.
    let gone = Sharing {
        group: "gone".into(),
        ..on(vec![])
    };
    state.share.store.set(gone).unwrap();
    state.apply_sharing();
    let Control::Sharing { error, .. } = state.sharing_message() else {
        panic!()
    };
    // `gone`, a group this user is not in, cannot be given to the folder.
    assert!(error.is_some());
    let left = Sharing {
        group: "left".into(),
        ..on(vec![])
    };
    state.share.store.set(left).unwrap();
    state.apply_sharing();
    let Control::Sharing { error, .. } = state.sharing_message() else {
        panic!()
    };
    assert_eq!(
        error.as_deref(),
        Some("you are no longer in the group \"left\"")
    );
    // A failed save says why.
    std::fs::remove_file(tmp.path().join("sharing.json")).unwrap();
    std::fs::create_dir(tmp.path().join("sharing.json")).unwrap();
    let reply = state.set_sharing(on(vec![]));
    let Control::SharingFailed { message } = reply else {
        panic!("{reply:?}")
    };
    assert!(
        message.starts_with("Cannot save the Sharing settings: "),
        "{message}"
    );
    state.end_sharing();
}

#[tokio::test]
async fn a_failed_accept_is_tried_again_after_a_pause() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "alice")]);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = calls.clone();
    let accept: Accept = Box::new(move || {
        let n = counted.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if n == 0 {
                Err(std::io::Error::other("too many open files"))
            } else {
                std::future::pending().await
            }
        })
    });
    let task = tokio::spawn(accept_guests(accept, state, 0));
    wait_until(|| calls.load(Ordering::SeqCst) == 2).await;
    task.abort();
}

#[tokio::test]
async fn the_spaces_are_offered_by_id_and_name() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "alice")]);
    let choices = state.projects.space_choices();
    let Control::Spaces { spaces, .. } = state.projects.spaces_message() else {
        panic!()
    };
    let expected: Vec<(String, String)> = spaces.into_iter().map(|s| (s.id, s.name)).collect();
    let got: Vec<(String, String)> = choices.into_iter().map(|s| (s.id, s.name)).collect();
    assert_eq!(got, expected);
    assert!(!got.is_empty());
}

/// A git repository `name` in `dir`, by its canonical path.
/// The owner's app, connected through its own socket (a pair): its client end, after its
/// `welcome`, `settings`, the themes and the plugins.
async fn owner(state: &Arc<State>) -> Client {
    let mut owner = raw_owner(state).await;
    assert!(matches!(
        next(&mut owner).await,
        Control::Welcome { shared: true, .. }
    ));
    assert!(matches!(next(&mut owner).await, Control::Settings { .. }));
    assert!(matches!(next(&mut owner).await, Control::Themes { .. }));
    assert!(matches!(next(&mut owner).await, Control::Theme { .. }));
    assert!(matches!(
        next(&mut owner).await,
        Control::PluginWithdrawals { .. }
    ));
    assert!(matches!(next(&mut owner).await, Control::Plugins { .. }));
    assert!(matches!(
        next(&mut owner).await,
        Control::PluginProblems { .. }
    ));
    assert!(matches!(
        next(&mut owner).await,
        Control::PluginGrammars { .. }
    ));
    assert!(matches!(next(&mut owner).await, Control::Layout { .. }));
    owner
}

/// An app of the owner's connecting through its own socket (a pair), its `hello` sent.
async fn raw_owner(state: &Arc<State>) -> Client {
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

/// The ids of `projects`.
fn ids(message: &Control) -> Vec<String> {
    let Control::Projects { projects } = message else {
        panic!("{message:?}")
    };
    projects.iter().map(|p| p.id.clone()).collect()
}

/// What a teammate's session is sent once welcomed by [`two_spaces`]: the shared space and its
/// project.
async fn nothing_but_the_shared_space(client: &mut Client) {
    assert!(matches!(next(client).await, Control::Spaces { .. }));
    assert_eq!(ids(&next(client).await).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_and_the_owner_get_their_own_replies_and_the_teammate_the_shared_spaces_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    // Only the shared space, without its environment, as his current one; only its project.
    let Control::Spaces { spaces, current } = next(&mut bob).await else {
        panic!()
    };
    let names: Vec<_> = (spaces.iter())
        .map(|s| (s.id.as_str(), s.projects.clone()))
        .collect();
    assert_eq!(names, [("default", vec![shared_repo.clone()])]);
    assert_eq!(current, "default");
    assert_eq!(
        ids(&next(&mut bob).await),
        std::slice::from_ref(&shared_repo)
    );
    // The owner's reply is the owner's: every project, bob gets none of it.
    let own_space = space_id(&state, "Own");
    let mut alice = owner(&state).await;
    let list = Frame::control(0, &Control::ListProjects);
    alice.1.send(list).await.unwrap();
    let Control::Spaces { spaces, current } = next(&mut alice).await else {
        panic!()
    };
    assert_eq!((spaces.len(), current.as_str()), (2, own_space.as_str()));
    let mut listed = ids(&next(&mut alice).await);
    listed.sort();
    let mut both = vec![shared_repo.clone(), own.clone()];
    both.sort();
    assert_eq!(listed, both);
    // A change of the spaces reaches both, bob's his way: his selected space stays his.
    let select = Control::SelectSpace {
        id: crate::spaces::DEFAULT_ID.into(),
    };
    alice.1.send(Frame::control(0, &select)).await.unwrap();
    let Control::Spaces { current, .. } = next(&mut alice).await else {
        panic!()
    };
    assert_eq!(current, "default");
    let back = Control::SelectSpace {
        id: own_space.clone(),
    };
    alice.1.send(Frame::control(0, &back)).await.unwrap();
    let Control::Spaces { current, .. } = next(&mut alice).await else {
        panic!()
    };
    assert_eq!(current, own_space);
    for _ in 0..2 {
        let Control::Spaces { spaces, current } = next(&mut bob).await else {
            panic!()
        };
        assert_eq!((spaces.len(), current.as_str()), (1, "default"));
    }
    // A status of the shared worktree reaches both; of the other, the owner only.
    let status = |path: &str| Control::WorktreeStatus {
        path: path.into(),
        status: None,
    };
    for path in [&own, &shared_repo] {
        state.to_app(0, &status(path)).await;
    }
    assert_eq!(next(&mut alice).await, status(&own));
    assert_eq!(next(&mut alice).await, status(&shared_repo));
    assert_eq!(next(&mut bob).await, status(&shared_repo));
    // His request is refused before any work, to him only; the owner's is served as before.
    let save = Control::SaveFile {
        worktree: shared_repo.clone(),
        path: "a.txt".into(),
        content: "x".into(),
        version: None,
    };
    bob.1.send(Frame::control(0, &save)).await.unwrap();
    let refused = Control::NotAllowed {
        request: "save_file".into(),
    };
    assert_eq!(next(&mut bob).await, refused);
    assert!(!std::path::Path::new(&shared_repo).join("a.txt").exists());
    alice.1.send(Frame::control(0, &save)).await.unwrap();
    assert!(matches!(next(&mut alice).await, Control::FileSaved { .. }));
    let quiet = quiet_for(&mut bob, Duration::from_millis(200)).await;
    assert!(quiet.is_err(), "{quiet:?}");
    // A second app of the owner's is seated while shared; a third is refused as before.
    let _second = owner(&state).await;
    let mut third = raw_owner(&state).await;
    assert!(matches!(next(&mut third).await, Control::Welcome { .. }));
    let refused = refusal("another app is already connected");
    assert_eq!(next(&mut third).await, refused);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_that_stops_reading_is_dropped_while_the_owner_keeps_receiving() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _) = two_spaces(tmp.path());
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    // Far more than bob may leave unread, never read by him; all of it read by the owner.
    let status = Control::WorktreeStatus {
        path: shared_repo.clone(),
        status: None,
    };
    let many = 4 * crate::daemon::session::QUEUE_FRAMES;
    let reading = tokio::spawn(async move {
        for _ in 0..many {
            let got = next(&mut alice).await;
            assert!(matches!(got, Control::WorktreeStatus { .. }), "{got:?}");
        }
        alice
    });
    for _ in 0..many {
        state.to_app(0, &status).await;
    }
    // Reading at last (within the 2 s his writer has to say why), he finds what fit, why, and
    // the end; his session is gone.
    let mut last = None;
    while let Ok(Some(Ok(frame))) = tokio::time::timeout(Duration::from_secs(5), bob.0.next()).await
    {
        last = Some(frame.to_control().unwrap());
    }
    let limit = Control::Limit {
        message: "left more than 1024 messages unread".into(),
    };
    assert_eq!(last, Some(limit));
    wait_until(|| state.apps.all().iter().all(|s| s.owner())).await;
    assert!(lock(&state.share.guests).is_empty());
    // The owner got every one, and is served on.
    let mut alice = tokio::time::timeout(Duration::from_secs(10), reading)
        .await
        .unwrap()
        .unwrap();
    let ask = Frame::control(0, &Control::GetSharing);
    alice.1.send(ask).await.unwrap();
    assert!(matches!(next(&mut alice).await, Control::Sharing { .. }));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_past_a_thousand_messages_a_second_is_told_why_and_dropped() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _, _) = two_spaces(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let (read, mut write) = bob;
    // Read as they come, so only the rate drops him.
    let reading = tokio::spawn(async move {
        let mut read = read;
        let mut got = Vec::new();
        while let Ok(Some(Ok(frame))) =
            tokio::time::timeout(Duration::from_secs(5), read.next()).await
        {
            // Past its first `presence` (29.15's).
            let message = frame.to_control().unwrap();
            if !matches!(message, Control::Presence { .. }) {
                got.push(message);
            }
        }
        got
    });
    for _ in 0..=crate::daemon::session::RATE {
        let resync = Frame::control(0, &Control::Resync);
        if write.send(resync).await.is_err() {
            break;
        }
    }
    let got = tokio::time::timeout(Duration::from_secs(10), reading)
        .await
        .unwrap()
        .unwrap();
    let limit = Control::Limit {
        message: "sent more than 1000 messages in a second".into(),
    };
    assert_eq!(got.last(), Some(&limit));
    let refused = Control::NotAllowed {
        request: "resync".into(),
    };
    assert!(got[..got.len() - 1].iter().all(|m| *m == refused));
    wait_until(|| state.apps.all().is_empty()).await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_goodbye_ends_only_their_session_and_their_launch_takes_its_own_over() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _, _) = two_spaces(tmp.path());
    let (gone, mut life) = tokio::sync::mpsc::channel(4);
    let _ = state.life.set(gone);
    let mut alice = owner(&state).await;
    let launch = |id: &str| match app() {
        Control::Hello {
            protocol,
            version,
            role,
            keep_secs,
            ..
        } => Control::Hello {
            protocol,
            version,
            role,
            keep_secs,
            app_id: Some(id.into()),
        },
        other => other,
    };
    let (mut first, _) = hello(&state, launch("laptop")).await;
    nothing_but_the_shared_space(&mut first).await;
    // The same launch again: it takes over, the old connection closes, one seat is used.
    let (mut again, answer) = hello(&state, launch("laptop")).await;
    assert!(matches!(answer, Control::Welcome { .. }));
    closed(&mut first).await;
    wait_until(|| lock(&state.share.guests).len() == 1).await;
    nothing_but_the_shared_space(&mut again).await;
    // Another launch is a second app of his; a third is refused.
    let (mut other, _) = hello(&state, launch("desktop")).await;
    nothing_but_the_shared_space(&mut other).await;
    let (_third, answer) = hello(&state, launch("tablet")).await;
    assert!(matches!(answer, Control::Busy { .. }), "{answer:?}");
    // An id too long is refused as on the owner's socket.
    let (_long, answer) = hello(&state, launch(&"x".repeat(129))).await;
    assert_eq!(answer, refusal("an app_id is at most 128 bytes"));
    // His goodbye, `end` or not, ends his session only: the service and the owner go on.
    let bye = Frame::control(0, &Control::Bye { end: true });
    again.1.send(bye).await.unwrap();
    closed(&mut again).await;
    wait_until(|| lock(&state.share.guests).len() == 1).await;
    // His terminal input is dropped, quietly; a data frame or a message a service sends is
    // unexpected.
    other.1.send(Frame::terminal(1, "ls\n")).await.unwrap();
    other.1.send(Frame::data(1, "x")).await.unwrap();
    let unexpected = refusal("unexpected message from the app");
    assert_eq!(next(&mut other).await, unexpected);
    let sent = Frame::control(0, &refusal("x"));
    other.1.send(sent).await.unwrap();
    assert_eq!(next(&mut other).await, unexpected);
    let ask = Frame::control(0, &Control::GetSharing);
    alice.1.send(ask).await.unwrap();
    assert!(matches!(next(&mut alice).await, Control::Sharing { .. }));
    assert!(life.try_recv().is_err());
    // His last app gone while the owner's is connected: the service's life goes on.
    drop(other);
    wait_until(|| lock(&state.share.guests).is_empty()).await;
    wait_until(|| state.apps.all().len() == 1).await;
    assert!(life.try_recv().is_err());
    // A teammate alone, the last session to go: the service's life hears of it (the owner's
    // app gave no `keep_secs`, so none is kept).
    drop(alice);
    wait_until(|| state.apps.all().is_empty()).await;
    let (mut last, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut last).await;
    drop(last);
    let ended = tokio::time::timeout(Duration::from_secs(5), life.recv()).await;
    assert_eq!(ended.unwrap(), Some(crate::daemon::Gone::End));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_the_shared_spaces_closes_every_teammate_who_then_sees_the_new_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _, own) = two_spaces(tmp.path());
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let sharing = Sharing {
        spaces: vec![space_id(&state, "Own")],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(sharing).unwrap();
    state.apply_sharing();
    closed(&mut bob).await;
    let (mut bob, _) = hello(&state, app()).await;
    let Control::Spaces { current, .. } = next(&mut bob).await else {
        panic!()
    };
    assert_eq!(current, space_id(&state, "Own"));
    assert_eq!(ids(&next(&mut bob).await), [own]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_shared_spaces_id_given_again_is_never_shared_unasked() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut bob) = guest_session(tmp.path(), "bob", ShareRole::Viewer, &[]).await;
    let none = Control::Spaces {
        spaces: vec![],
        current: String::new(),
    };
    assert_eq!(next(&mut bob).await, none);
    assert_eq!(ids(&next(&mut bob).await), Vec::<String>::new());
    let mut alice = owner(&state).await;
    let env = hive_protocol::SpaceEnv::default();
    let create = |name: &str| Control::CreateSpace {
        name: name.into(),
        env: env.clone(),
    };
    alice
        .1
        .send(Frame::control(0, &create("Shared")))
        .await
        .unwrap();
    assert!(matches!(next(&mut alice).await, Control::Spaces { .. }));
    assert_eq!(next(&mut bob).await, none);
    let first = space_id(&state, "Shared");
    // It is shared: bob rejoins and sees it, with its project.
    let shared = Sharing {
        spaces: vec![first.clone()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(shared).unwrap();
    state.apply_sharing();
    closed(&mut bob).await;
    let project = repo(tmp.path(), "shared");
    state.projects.add(&project).unwrap();
    let (mut bob, _) = hello(&state, app()).await;
    let Control::Spaces { spaces, .. } = next(&mut bob).await else {
        panic!()
    };
    assert_eq!(spaces[0].id, first);
    assert_eq!(ids(&next(&mut bob).await), std::slice::from_ref(&project));
    // A delete refused (it still has a project) unshares nothing: bob stays.
    let delete = Control::DeleteSpace { id: first.clone() };
    alice.1.send(Frame::control(0, &delete)).await.unwrap();
    let Control::SpaceFailed { message } = next(&mut alice).await else {
        panic!()
    };
    assert!(
        message.ends_with("only an empty space can be deleted"),
        "{message}"
    );
    assert_eq!(state.share.spaces(), std::slice::from_ref(&first));
    let quiet = quiet_for(&mut bob, Duration::from_millis(200)).await;
    assert!(quiet.is_err(), "{quiet:?}");
    // Emptied and deleted: off the Sharing list, and bob's session, which could see it, closes.
    let remove = Control::RemoveProject { id: project };
    alice.1.send(Frame::control(0, &remove)).await.unwrap();
    assert!(matches!(next(&mut alice).await, Control::Spaces { .. }));
    assert!(matches!(
        next(&mut alice).await,
        Control::ProjectRemoved { .. }
    ));
    alice.1.send(Frame::control(0, &delete)).await.unwrap();
    assert!(matches!(next(&mut alice).await, Control::Spaces { .. }));
    closed(&mut bob).await;
    assert_eq!(state.share.spaces(), Vec::<String>::new());
    // A private space made next gets an id of its own (never a deleted one's): bob sees none of
    // it.
    alice
        .1
        .send(Frame::control(0, &create("Private")))
        .await
        .unwrap();
    let Control::Spaces { current, .. } = next(&mut alice).await else {
        panic!()
    };
    assert_ne!(current, first);
    state.projects.add(&repo(tmp.path(), "private")).unwrap();
    let (mut bob, _) = hello(&state, app()).await;
    assert_eq!(next(&mut bob).await, none);
    assert_eq!(ids(&next(&mut bob).await), Vec::<String>::new());
    // An unshared space's deletion asks nothing of the Sharing list.
    alice
        .1
        .send(Frame::control(0, &create("Empty")))
        .await
        .unwrap();
    assert!(matches!(next(&mut alice).await, Control::Spaces { .. }));
    let empty = Control::DeleteSpace {
        id: space_id(&state, "Empty"),
    };
    alice.1.send(Frame::control(0, &empty)).await.unwrap();
    let Control::Spaces { spaces, .. } = next(&mut alice).await else {
        panic!()
    };
    assert!(spaces.iter().all(|s| s.name != "Empty"));
    // A shared space whose removal from the list cannot be saved is not deleted.
    alice
        .1
        .send(Frame::control(0, &create("Again")))
        .await
        .unwrap();
    assert!(matches!(next(&mut alice).await, Control::Spaces { .. }));
    let again_id = space_id(&state, "Again");
    let again = Sharing {
        spaces: vec![again_id.clone()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(again).unwrap();
    std::fs::remove_file(tmp.path().join("sharing.json")).unwrap();
    std::fs::create_dir(tmp.path().join("sharing.json")).unwrap();
    let delete_again = Control::DeleteSpace {
        id: again_id.clone(),
    };
    alice
        .1
        .send(Frame::control(0, &delete_again))
        .await
        .unwrap();
    let Control::SpaceFailed { message } = next(&mut alice).await else {
        panic!()
    };
    assert!(
        message.starts_with("Cannot take the space off the Sharing list: "),
        "{message}"
    );
    assert!(
        state
            .projects
            .space_choices()
            .iter()
            .any(|s| s.id == again_id)
    );
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn ids_of_spaces_that_are_gone_leave_the_sharing_list_before_anyone_is_seated() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    // A hand-edited list, or a spaces file restored: `space-3` names no space (yet).
    let stale = Sharing {
        spaces: vec!["space-3".into(), crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(stale).unwrap();
    // As at the service's start: dropped, and saved so.
    state.apply_sharing();
    assert_eq!(state.share.spaces(), [crate::spaces::DEFAULT_ID]);
    let saved = Store::load(tmp.path().join("sharing.json")).get();
    assert_eq!(saved.spaces, [crate::spaces::DEFAULT_ID]);
    // A space with that id coming back (an older spaces file restored) is not shared.
    plant(&state, "space-3");
    let (mut bob, _) = hello(&state, app()).await;
    let Control::Spaces { spaces, .. } = next(&mut bob).await else {
        panic!()
    };
    let ids: Vec<_> = spaces.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, [crate::spaces::DEFAULT_ID]);
    assert!(matches!(next(&mut bob).await, Control::Projects { .. }));
    // A list that cannot be saved is still cut where it is used, with a warning.
    let stale = Sharing {
        spaces: vec!["space-9".into(), crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(stale).unwrap();
    std::fs::remove_file(tmp.path().join("sharing.json")).unwrap();
    std::fs::create_dir(tmp.path().join("sharing.json")).unwrap();
    state.apply_sharing();
    // His seat was of the same set as now in use: kept; and the list in use is the cut one.
    let quiet = quiet_for(&mut bob, Duration::from_millis(200)).await;
    assert!(quiet.is_err(), "{quiet:?}");
    assert_eq!(state.share.spaces(), [crate::spaces::DEFAULT_ID]);
    plant(&state, "space-9");
    state.to_app(0, &state.projects.spaces_message()).await;
    let Control::Spaces { spaces, .. } = next(&mut bob).await else {
        panic!()
    };
    let ids: Vec<_> = spaces.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, [crate::spaces::DEFAULT_ID]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_failed_save_a_space_made_then_is_never_shared_at_the_next_start() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    // A stale id the cut list could not be saved without: the file keeps it.
    let stale = Sharing {
        spaces: vec!["space-1".into()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(stale).unwrap();
    std::fs::remove_file(tmp.path().join("sharing.json")).unwrap();
    std::fs::create_dir(tmp.path().join("sharing.json")).unwrap();
    state.apply_sharing();
    std::fs::remove_dir(tmp.path().join("sharing.json")).unwrap();
    let wide = serde_json::to_vec(&Sharing {
        spaces: vec!["space-1".into()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    });
    std::fs::write(tmp.path().join("sharing.json"), wide.unwrap()).unwrap();
    // The owner makes a space during the run: it gets an id of its own, never the stale one.
    let env = hive_protocol::SpaceEnv::default();
    state
        .projects
        .change_spaces(|s| s.create("Private", env))
        .unwrap();
    let private = space_id(&state, "Private");
    assert_ne!(private, "space-1");
    // The next start reads the wider list again and applies it: the new space is not shared.
    let reloaded = Store::load(tmp.path().join("sharing.json"));
    assert_eq!(reloaded.get().spaces, ["space-1"]);
    state.share.store.set(reloaded.get()).unwrap();
    state.apply_sharing();
    assert_eq!(state.share.spaces(), Vec::<String>::new());
    let (mut bob, _) = hello(&state, app()).await;
    let Control::Spaces { spaces, .. } = next(&mut bob).await else {
        panic!()
    };
    assert!(spaces.is_empty(), "{spaces:?}");
    state.end_sharing();
}

/// A space `id` put back in the spaces, as an older spaces file restored would.
fn plant(state: &State, id: &str) {
    let space = hive_protocol::Space {
        id: id.into(),
        name: id.into(),
        projects: vec![],
        groups: vec![],
        env: Default::default(),
    };
    let planted = |s: &mut crate::spaces::Spaces| {
        s.spaces.push(space);
        Ok(())
    };
    state.projects.change_spaces(planted).unwrap();
}

/// The id of the space named `name`.
fn space_id(state: &State, name: &str) -> String {
    let choices = state.projects.space_choices();
    choices.into_iter().find(|s| s.name == name).unwrap().id
}

#[tokio::test(flavor = "multi_thread")]
async fn a_space_shared_again_while_it_was_deleted_leaves_the_list_after_the_delete() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut bob) = guest_session(tmp.path(), "bob", ShareRole::Viewer, &[]).await;
    let env = hive_protocol::SpaceEnv::default();
    state
        .projects
        .change_spaces(|s| s.create("Shared", env))
        .unwrap();
    let id = space_id(&state, "Shared");
    let shared = Sharing {
        spaces: vec![id.clone()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(shared.clone()).unwrap();
    state.apply_sharing();
    closed(&mut bob).await;
    let (mut bob, _) = hello(&state, app()).await;
    let Control::Spaces { spaces, .. } = next(&mut bob).await else {
        panic!()
    };
    assert_eq!(spaces[0].id, id);
    // As the race leaves it: unshared, then shared again by another app, then deleted.
    state.projects.change_spaces(|s| s.delete(&id)).unwrap();
    state.share.store.set(shared).unwrap();
    state.after_space_deleted();
    assert_eq!(state.share.spaces(), Vec::<String>::new());
    closed(&mut bob).await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_peer_that_writes_after_its_refusal_still_reads_it() {
    let tmp = tempfile::tempdir().unwrap();
    // The kernel names this user `alice`, who is not on the list.
    let state = shared(tmp.path(), &[(me(), "alice")]);
    state.share.store.set(on(vec![])).unwrap();
    state.apply_sharing();
    // Refused before a byte of it is read; the joining bridge only then writes the app's
    // `hello`, and a write to a socket the service had closed fails (EPIPE), which ended the
    // bridge before it passed the refusal on. The service keeps reading (and dropping) until the
    // peer closes, so the write succeeds and the refusal is read.
    let stream = UnixStream::connect(socket(&state)).await.unwrap();
    let (read, write) = stream.into_split();
    // The refusal is there before anything is written.
    let mut reader = FramedRead::new(read, FrameCodec);
    let next = tokio::time::timeout(Duration::from_secs(5), reader.next()).await;
    let answer = next.unwrap().unwrap().unwrap().to_control().unwrap();
    assert_eq!(answer, refusal("alice is not on alice's Sharing list"));
    let mut writer = FramedWrite::new(write, FrameCodec);
    writer.send(Frame::control(0, &app())).await.unwrap();
    writer.send(Frame::data(1, vec![b'x'; 2000])).await.unwrap();
    // Then the service's end of the connection: it said all it had to.
    drop(writer);
    let end = tokio::time::timeout(Duration::from_secs(5), reader.next()).await;
    assert!(end.as_ref().unwrap().is_none(), "{end:?}");
    state.end_sharing();
}

#[tokio::test]
async fn a_refusal_reads_at_most_a_hellos_worth_and_waits_no_longer_than_its_drain() {
    let refused = refusal("no");
    // Served as a refused connection is, with a drain far longer than the test.
    let drained = |drain: Duration| {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (read, write) = ours.into_split();
        let writer = FramedWrite::new(write, FrameCodec);
        let reply = refused.clone();
        let task = tokio::spawn(async move { refuse(writer, read, &reply, drain).await });
        (theirs, task)
    };
    let long = Duration::from_secs(60);
    // Just under the limit, the peer still open: still read.
    let (mut peer, task) = drained(long);
    peer.write_all(&vec![b'x'; HELLO_LIMIT - 1]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!task.is_finished());
    // One byte more reaches the limit: closed, though the drain is far from over.
    peer.write_all(b"x").await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    // The peer closing ends it too.
    let (peer, task) = drained(long);
    drop(peer);
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    // A silent peer is read no longer than the drain.
    let (_peer, task) = drained(Duration::from_millis(50));
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn refused_connections_held_open_stay_counted_until_they_close() {
    let tmp = tempfile::tempdir().unwrap();
    // Not on the list: every connection of this uid is refused.
    let state = shared(tmp.path(), &[(me(), "alice")]);
    state.share.store.set(on(vec![])).unwrap();
    state.apply_sharing();
    let why = refusal("alice is not on alice's Sharing list");
    // Refused, and held open, saying nothing: each is counted among the refusals being read
    // (no longer among the ones waiting to be seated).
    let mut held = Vec::new();
    for _ in 0..REFUSING_PER_UID {
        let mut client = silent(&state).await;
        assert_eq!(next(&mut client).await, why);
        held.push(client);
    }
    assert_eq!(
        lock(&state.share.refusing).get(&me()),
        Some(&REFUSING_PER_UID)
    );
    assert!(lock(&state.share.pending).is_empty());
    // Past them, the next ones are told why and closed at once: the count stays bounded.
    for _ in 0..PENDING {
        let mut over = silent(&state).await;
        assert_eq!(next(&mut over).await, why);
        closed_at_once(&mut over).await;
    }
    assert_eq!(
        lock(&state.share.refusing).get(&me()),
        Some(&REFUSING_PER_UID)
    );
    // The drain ends (its wait), so does the count.
    wait_until(|| lock(&state.share.refusing).is_empty()).await;
    drop(held);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_being_read_never_take_a_listed_teammates_place() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, mut bob) = guest_session(tmp.path(), "bob", ShareRole::Viewer, &[]).await;
    nothing_shared(&mut bob).await;
    drop(bob);
    settled(&state).await;
    let share = &state.share;
    // Strangers' refusals still read, as many as their pool holds: 3 per uid, 16 in all.
    let mut held = Vec::new();
    for uid in 1..=6 {
        for _ in 0..REFUSING_PER_UID {
            held.extend(share.refusing(uid));
        }
        assert!(share.refusing(uid).is_none() || held.len() == REFUSING);
    }
    assert_eq!(held.len(), REFUSING);
    assert!(share.refusing(99).is_none());
    // A listed teammate is admitted and seated all the same.
    let (mut bob, answer) = hello(&state, app()).await;
    assert!(matches!(answer, Control::Welcome { .. }), "{answer:?}");
    nothing_shared(&mut bob).await;
    // One let go is free again.
    held.pop();
    assert!(share.refusing(99).is_some());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_space_unshared_leaves_the_other_shared_ones_shared() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    let env = hive_protocol::SpaceEnv::default();
    for name in ["A", "B"] {
        let env = env.clone();
        state
            .projects
            .change_spaces(|s| s.create(name, env))
            .unwrap();
    }
    let (a, b) = (space_id(&state, "A"), space_id(&state, "B"));
    let both = Sharing {
        spaces: vec![a.clone(), b.clone()],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(both).unwrap();
    state.unshare_space(&a).unwrap();
    assert_eq!(state.share.spaces(), [b]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_id_of_128_bytes_is_taken() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _bob) = guest_session(
        tmp.path(),
        "bob",
        ShareRole::Viewer,
        &[crate::spaces::DEFAULT_ID],
    )
    .await;
    let launch = match app() {
        Control::Hello {
            protocol,
            version,
            role,
            keep_secs,
            ..
        } => Control::Hello {
            protocol,
            version,
            role,
            keep_secs,
            app_id: Some("x".repeat(128)),
        },
        other => other,
    };
    let (_long, answer) = hello(&state, launch).await;
    assert!(matches!(answer, Control::Welcome { .. }), "{answer:?}");
    state.end_sharing();
}

/// [`two_spaces`] with bob as `bob` instead (before he joins: a change closes his session).
fn sharing_with(state: &Arc<State>, bob: Person) {
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![bob])
    };
    state.share.store.set(sharing).unwrap();
    state.apply_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn every_place_a_teammate_names_is_checked_to_be_in_a_shared_space() {
    use super::roles::Place::{Folder, In, Name, Project, Space, Token};
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    let shared = std::path::Path::new(&shared_repo);
    std::fs::create_dir(shared.join("src")).unwrap();
    std::fs::write(shared.join("src/a.txt"), "a").unwrap();
    let ok = |places: Vec<super::roles::Place>| state.in_shared(&places);
    let at = |path: &str| shared.join(path).display().to_string();
    let within = |path: &str| In(shared_repo.clone(), path.into());
    // The shared repository, a folder in it, a file there or to be made there.
    assert!(ok(vec![Folder(shared_repo.clone()), Folder(at("src"))]));
    assert!(ok(vec![
        within("src/a.txt"),
        within("src/new.txt"),
        within("new/deeper/b")
    ]));
    assert!(ok(vec![within(""), within("./src")]));
    // Another space's repository, the root, a folder that is not there, `..`, a root.
    for refused in [
        Folder(own.clone()),
        Folder("/".into()),
        Folder(at("nope")),
        within("../own/a"),
        within("src/../../own"),
        // A `..` is refused even when it would stay inside.
        within("src/../src/a.txt"),
        within("/etc/passwd"),
        In(own.clone(), "a".into()),
    ] {
        assert!(!ok(vec![refused.clone()]), "{refused:?}");
    }
    // A link out of it, to another space's repository, or to nothing, as a folder or a file.
    std::os::unix::fs::symlink(&own, shared.join("out")).unwrap();
    let nowhere = tmp.path().join("nowhere");
    std::os::unix::fs::symlink(&nowhere, shared.join("gone")).unwrap();
    for refused in [
        Folder(at("out")),
        within("out"),
        within("out/x"),
        within("gone"),
        within("gone/x"),
    ] {
        assert!(!ok(vec![refused.clone()]), "{refused:?}");
    }
    // One name, a shared project by its id, a shared space.
    assert!(ok(vec![Name("n.txt".into()), Name(".hidden".into())]));
    for name in ["a/b", "..", ".", "", "a\\b"] {
        assert!(!ok(vec![Name(name.into())]), "{name:?}");
    }
    assert!(ok(vec![Project(shared_repo.clone())]));
    assert!(!ok(vec![Project(own.clone())]));
    assert!(!ok(vec![Project("/nope".into())]));
    assert!(ok(vec![Space(crate::spaces::DEFAULT_ID.into())]));
    assert!(!ok(vec![Space(space_id(&state, "Own"))]));
    // `read_file`'s worktree by its token.
    let token = state.projects.token(&shared_repo);
    assert!(ok(vec![Token(token.clone(), "src/a.txt".into())]));
    assert!(!ok(vec![Token(token, "../own/a".into())]));
    let theirs = state.projects.token(&own);
    assert!(!ok(vec![Token(theirs, "a".into())]));
    assert!(!ok(vec![Token("nope".into(), "a".into())]));
    // Every place, all of them: one out is enough to refuse.
    assert!(!ok(vec![Folder(shared_repo.clone()), Folder(own.clone())]));
    // A repository of another space inside the shared one's folder: its own, not shared, and
    // the shared one, which would show its files (its listing, its search, its changes), is
    // refused whole while it is there.
    let inner = repo(shared, "inner");
    state.projects.add(&inner).unwrap();
    assert!(!ok(vec![Folder(inner.clone())]));
    assert!(!ok(vec![within("inner/x")]));
    assert!(!ok(vec![Folder(shared_repo.clone())]));
    assert!(!ok(vec![within("src/a.txt")]));
    // Nothing is in a shared space once none is shared.
    state
        .share
        .store
        .set(on(vec![person("bob", ShareRole::Viewer)]))
        .unwrap();
    state.apply_sharing();
    assert!(!ok(vec![Folder(shared_repo.clone())]));
    assert!(ok(Vec::new()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_is_served_what_it_may_see_and_refused_the_rest_before_any_work() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    std::fs::write(std::path::Path::new(&shared_repo).join("a.txt"), "hello\n").unwrap();
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    // A file of the shared repository: to him only.
    let open = Control::OpenFile {
        worktree: shared_repo.clone(),
        path: "a.txt".into(),
        base: DiffBase::Head,
        since_seen: false,
    };
    bob.1.send(Frame::control(0, &open)).await.unwrap();
    let Control::File { content, .. } = next(&mut bob).await else {
        panic!()
    };
    assert_eq!(content.as_deref(), Some("hello\n"));
    // A file by its absolute path (30.3, Q5: only a definition's, for the owner's app): never
    // read for a teammate, even one inside the shared repository.
    let absolute = std::path::Path::new(&shared_repo).join("a.txt");
    let open = Control::OpenFile {
        worktree: shared_repo.clone(),
        path: absolute.to_string_lossy().into_owned(),
        base: DiffBase::Head,
        since_seen: false,
    };
    bob.1.send(Frame::control(0, &open)).await.unwrap();
    let request = "open_file".to_owned();
    assert_eq!(next(&mut bob).await, Control::NotAllowed { request });
    // Every request that is the owner's alone, or a Collaborator's, refused by name; what a
    // Collaborator may change in the shared repository too.
    let save = Control::SaveFile {
        worktree: shared_repo.clone(),
        path: "b.txt".into(),
        content: "x".into(),
        version: None,
    };
    let requests = super::super::roles::tests::requests();
    let refused = (requests.into_iter())
        .filter(|(_, needs)| {
            use super::super::roles::tests::Needs;
            matches!(needs, Needs::Owner | Needs::Collaborator)
        })
        .map(|(request, _)| request)
        .chain([save]);
    for request in refused {
        bob.1.send(Frame::control(0, &request)).await.unwrap();
        let answer = next(&mut bob).await;
        let name = super::roles::name(&request);
        assert_eq!(answer, Control::NotAllowed { request: name }, "{request:?}");
    }
    assert!(!std::path::Path::new(&shared_repo).join("b.txt").exists());
    // His typing goes nowhere: a Viewer has no terminal.
    bob.1
        .send(Frame::terminal(1, b"ls\n".to_vec()))
        .await
        .unwrap();
    // The owner heard none of it.
    let quiet = quiet_for(&mut alice, Duration::from_millis(200)).await;
    assert!(quiet.is_err(), "{quiet:?}");
    let quiet = quiet_for(&mut bob, Duration::from_millis(100)).await;
    assert!(quiet.is_err(), "{quiet:?}");
    state.end_sharing();
}

/// The shared repository's `.git` reached by name, in any case, past a `..`, and through links
/// in the repository (`git` to `.git`, `config` to `.git/config`, `sub/head` to `.git/HEAD`,
/// made by [`git_links`]), whether or not the file is there.
const IN_GIT: [&str; 12] = [
    ".git",
    ".git/config",
    ".GIT/config",
    ".Git/HEAD",
    "./.git/config",
    "sub/../.git/HEAD",
    "sub/.git",
    "git",
    "git/config",
    "git/new",
    "config",
    "sub/head",
];

/// Links in `repo` into its `.git` (R32.5.3), and `sub/a.txt`; its `.git/config` holds a
/// token in a remote's URL.
fn git_links(repo: &str) {
    let repo = std::path::Path::new(repo);
    std::fs::create_dir(repo.join("sub")).unwrap();
    std::fs::write(repo.join("sub/a.txt"), "a\n").unwrap();
    std::os::unix::fs::symlink(".git", repo.join("git")).unwrap();
    std::os::unix::fs::symlink(".git/config", repo.join("config")).unwrap();
    std::os::unix::fs::symlink("../.git/HEAD", repo.join("sub/head")).unwrap();
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(repo.join(".git/config"))
        .unwrap();
    let remote = "[remote \"origin\"]\n\turl = https://alice:s3cret@example.com/r.git\n";
    std::io::Write::write_all(&mut config, remote.as_bytes()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_in_git_is_in_a_shared_space_by_its_name_or_where_a_link_leads() {
    use super::roles::Place::{In, Token};
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    git_links(&shared_repo);
    let ok = |place| state.in_shared(&[place]);
    let token = state.projects.token(&shared_repo);
    for path in IN_GIT {
        assert!(!ok(In(shared_repo.clone(), path.into())), "{path:?}");
        assert!(!ok(Token(token.clone(), path.into())), "{path:?}");
    }
    // Names that only start like it, and the files around it.
    for path in [
        "",
        "sub/a.txt",
        ".gitignore",
        ".github/ci.yml",
        "git.txt",
        "sub/.gitkeep",
    ] {
        assert!(ok(In(shared_repo.clone(), path.into())), "{path:?}");
        assert!(ok(Token(token.clone(), path.into())), "{path:?}");
    }
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_reads_nothing_in_git_and_the_owner_reads_it_as_before() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    git_links(&shared_repo);
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let token = state.projects.token(&shared_repo);
    let open = |path: &str| Control::OpenFile {
        worktree: shared_repo.clone(),
        path: path.into(),
        base: DiffBase::Head,
        since_seen: false,
    };
    let table = |path: &str| Control::OpenTable {
        worktree: shared_repo.clone(),
        path: path.into(),
    };
    let who = |path: &str| Control::WhoWrote {
        worktree: shared_repo.clone(),
        path: path.into(),
        line: 1,
        side: hive_protocol::LineSide::Worktree,
        base: DiffBase::Head,
    };
    // Every request of a Viewer's that names a file or folder in the worktree.
    let requests = |path: &str| {
        [
            open(path),
            table(path),
            who(path),
            Control::AddComment {
                path: shared_repo.clone(),
                file: path.into(),
                from: 1,
                to: 1,
                body: "x".into(),
            },
            Control::ReadFile {
                id: 1,
                token: token.clone(),
                path: path.into(),
                offset: 0,
                len: 64,
            },
            Control::ExpandIgnored {
                path: shared_repo.clone(),
                folders: vec![path.into()],
            },
        ]
    };
    for path in IN_GIT {
        for request in requests(path) {
            bob.1.send(Frame::control(0, &request)).await.unwrap();
            let name = super::roles::name(&request);
            assert_eq!(
                next(&mut bob).await,
                Control::NotAllowed { request: name },
                "{request:?}"
            );
        }
    }
    // A file of the worktree is still read for him.
    bob.1
        .send(Frame::control(0, &open("sub/a.txt")))
        .await
        .unwrap();
    let Control::File { content, .. } = next(&mut bob).await else {
        panic!()
    };
    assert_eq!(content.as_deref(), Some("a\n"));
    bob.1
        .send(Frame::control(0, &table("sub/a.txt")))
        .await
        .unwrap();
    assert!(matches!(next(&mut bob).await, Control::Table { .. }));
    bob.1
        .send(Frame::control(0, &who("sub/a.txt")))
        .await
        .unwrap();
    assert!(matches!(next(&mut bob).await, Control::LineAuthor { .. }));
    // The owner's own reads are as they were: `.git/config` is read for her.
    alice
        .1
        .send(Frame::control(0, &open(".git/config")))
        .await
        .unwrap();
    let Control::File { content, .. } = next(&mut alice).await else {
        panic!()
    };
    assert!(content.unwrap().contains("s3cret"));
    state.end_sharing();
}

/// Everything `client` gets within `wait`, as text.
async fn heard(client: &mut Client, wait: Duration) -> String {
    let deadline = tokio::time::Instant::now() + wait;
    let mut all = String::new();
    while let Ok(Some(Ok(frame))) = tokio::time::timeout_at(deadline, client.0.next()).await {
        all.push_str(&String::from_utf8_lossy(&frame.payload));
    }
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commented_file_swapped_for_a_link_into_git_is_never_quoted_and_loses_its_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    git_links(&shared_repo);
    let notes = std::path::Path::new(&shared_repo).join("notes.txt");
    let config = std::path::Path::new(&shared_repo).join(".git/config");
    // A copy of it but for its token.
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&notes, text.replace("s3cret", "nothing")).unwrap();
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    // His comment on the line above the token's: the token is in what it quotes after it.
    let line = text.lines().count() as u32 - 1;
    let add = Control::AddComment {
        path: shared_repo.clone(),
        file: "notes.txt".into(),
        from: line,
        to: line,
        body: "why?".into(),
    };
    let Control::Comments { comments, .. } = review(&mut bob, &add).await else {
        panic!()
    };
    let origin = ["[remote \"origin\"]"];
    assert_eq!(comments[0].code, origin);
    assert!(comments[0].after[0].contains("nothing"));
    // A commit pulled makes the file a link to `.git/config`: its comment is never quoted from
    // it, and keeps none of the lines it quoted before (32.19), outdated.
    std::fs::remove_file(&notes).unwrap();
    std::os::unix::fs::symlink(".git/config", &notes).unwrap();
    let id = comments[0].id;
    let list = Control::ListComments {
        path: shared_repo.clone(),
    };
    let resolve = Control::ResolveComment {
        path: shared_repo.clone(),
        id,
        resolved: true,
    };
    for request in [list.clone(), resolve] {
        let Control::Comments { comments, .. } = review(&mut bob, &request).await else {
            panic!()
        };
        let quoted = (&comments[0].code, &comments[0].before, &comments[0].after);
        assert!(quoted.0.is_empty() && quoted.1.is_empty() && quoted.2.is_empty());
        assert!(comments[0].outdated, "{request:?}");
    }
    // The file back as it was: its lines again.
    std::fs::remove_file(&notes).unwrap();
    std::fs::write(&notes, text.replace("s3cret", "nothing")).unwrap();
    let Control::Comments { comments, .. } = review(&mut bob, &list).await else {
        panic!()
    };
    assert_eq!(comments[0].code, origin);
    assert!(!comments[0].outdated);
    // Nor in anything else either got: the owner, every change (his comment, resolved).
    let hers = heard(&mut alice, Duration::from_millis(300)).await;
    assert!(hers.contains("why?") && !hers.contains("s3cret"), "{hers}");
    let his = heard(&mut bob, Duration::from_millis(100)).await;
    assert!(!his.contains("s3cret"), "{his}");
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_comment_on_a_file_in_git_goes_to_the_owner_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    git_links(&shared_repo);
    // One on `.git/config`'s token, kept from before 32.17, when its lines were read.
    let config = std::path::Path::new(&shared_repo).join(".git/config");
    let line = std::fs::read_to_string(&config).unwrap().lines().count() as u32;
    let read = |_: &str| std::fs::read(&config).map(Some);
    let author = crate::comments::Author {
        login: "alice".into(),
        name: None,
    };
    let add = crate::comments::Request::Add {
        file: ".git/config".into(),
        lines: (line, line),
        body: "a token".into(),
        author,
        ms: 1,
    };
    state
        .comments
        .handle_changed(&shared_repo, &read, add)
        .unwrap();
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let list = Control::ListComments {
        path: shared_repo.clone(),
    };
    // The owner's: read again from `.git` no more, it keeps none of the lines it quoted
    // (32.19).
    let Control::Comments { comments, .. } = review(&mut alice, &list).await else {
        panic!()
    };
    assert!(
        comments[0].code.is_empty() && comments[0].outdated,
        "{comments:?}"
    );
    let id = comments[0].id;
    // He gets none of it, as a Viewer or a Collaborator: neither listed nor changed, his
    // requests answered as for a comment that does not exist.
    hidden_from(&mut bob, &shared_repo, id).await;
    state
        .share
        .store
        .set(bob_as(ShareRole::Collaborator))
        .unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    hidden_from(&mut bob, &shared_repo, id).await;
    // Hers work.
    let Control::Comments { comments, .. } = review(&mut alice, &list).await else {
        panic!()
    };
    assert_eq!(
        (comments[0].body.as_str(), comments[0].resolved),
        ("a token", false)
    );
    let resolve = Control::ResolveComment {
        path: shared_repo.clone(),
        id,
        resolved: true,
    };
    let Control::Comments { comments, .. } = review(&mut alice, &resolve).await else {
        panic!()
    };
    assert!(comments[0].resolved);
    let delete = Control::DeleteComment {
        path: shared_repo.clone(),
        id,
    };
    let Control::Comments { comments, .. } = review(&mut alice, &delete).await else {
        panic!()
    };
    assert_eq!(comments, []);
    let heard = heard(&mut bob, Duration::from_millis(300)).await;
    assert!(
        !heard.contains("s3cret") && !heard.contains("a token"),
        "{heard}"
    );
    state.end_sharing();
}

/// A teammate's list, resolve, edit and delete of the comment `id` of the worktree `path`,
/// hidden from it: none listed, each answered as for a comment that does not exist.
async fn hidden_from(client: &mut Client, path: &str, id: u64) {
    let path = path.to_owned();
    let none = Control::Comments {
        path: path.clone(),
        comments: vec![],
    };
    let list = Control::ListComments { path: path.clone() };
    let resolve = Control::ResolveComment {
        path: path.clone(),
        id,
        resolved: true,
    };
    let delete = Control::DeleteComment {
        path: path.clone(),
        id,
    };
    for request in [list, resolve, delete] {
        assert_eq!(review(client, &request).await, none, "{request:?}");
    }
    let edit = Control::EditComment {
        path,
        id,
        body: "changed".into(),
    };
    let deleted = Control::Error {
        message: "Cannot edit the comment: it was deleted".into(),
    };
    assert_eq!(review(client, &edit).await, deleted);
}

/// Runs git in `dir` (the test's own identity, no user config).
fn git(dir: &str, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_collaborator_changes_the_shared_space_only_and_as_who_they_are() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    // The shared space's git identity, its commits' (21.5): the committer of his too.
    let alice = hive_protocol::SpaceEnv {
        git_name: Some("Alice".into()),
        git_email: Some("alice@example.com".into()),
        ..Default::default()
    };
    let default = crate::spaces::DEFAULT_ID;
    let named = state
        .projects
        .change_spaces(|s| s.update(default, "Default", alice));
    named.unwrap();
    let bob = Person {
        display: "Bob".into(),
        git_name: "Bob B".into(),
        git_email: "bob@example.com".into(),
        ..person("bob", ShareRole::Collaborator)
    };
    sharing_with(&state, bob);
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let shared = std::path::Path::new(&shared_repo);
    let save = |worktree: &str, path: &str| Control::SaveFile {
        worktree: worktree.into(),
        path: path.into(),
        content: "by bob\n".into(),
        version: None,
    };
    let ask = async |bob: &mut Client, request: &Control| {
        bob.1.send(Frame::control(0, request)).await.unwrap();
        next(bob).await
    };
    // His typing reaches a terminal of his own, by his channel; the owner's, by its id, never.
    seated(&state).await;
    let session = state.apps.all().into_iter().find(|s| !s.owner()).unwrap();
    let terminal = |id: u32| {
        let (input, typed) = crate::terminal::typing();
        let (frames, _) = tokio::sync::mpsc::unbounded_channel();
        let output = crate::terminal::Output::new(id, frames, false);
        state.inputs().insert(id, (input, output));
        typed
    };
    let (mut his, mut hers) = (terminal(7), terminal(9));
    session.channels().map(3, 7);
    for (channel, text) in [(3, "ls\n"), (9, "rm\n"), (7, "id\n")] {
        let typed = Frame::terminal(channel, text.as_bytes().to_vec());
        bob.1.send(typed).await.unwrap();
    }
    let typed = tokio::time::timeout(Duration::from_secs(5), his.recv()).await;
    let ls = matches!(typed, Ok(Some(crate::terminal::Input::Data(ref bytes))) if bytes == "ls\n");
    assert!(ls);
    // A request after them is answered after they were handled.
    let refused = ask(&mut bob, &save(&own, "c.txt")).await;
    assert!(matches!(refused, Control::NotAllowed { .. }));
    assert!(hers.try_recv().is_err() && his.try_recv().is_err());
    // A file of the shared repository is saved.
    let saved = ask(&mut bob, &save(&shared_repo, "b.txt")).await;
    assert!(matches!(saved, Control::FileSaved { .. }), "{saved:?}");
    assert_eq!(
        std::fs::read_to_string(shared.join("b.txt")).unwrap(),
        "by bob\n"
    );
    // Another space's, one through `..`, one through a link out: refused, nothing written.
    std::os::unix::fs::symlink(&own, shared.join("out")).unwrap();
    for request in [
        save(&own, "c.txt"),
        save(&shared_repo, "../own/c.txt"),
        save(&shared_repo, "out/c.txt"),
    ] {
        let refused = Control::NotAllowed {
            request: "save_file".into(),
        };
        assert_eq!(ask(&mut bob, &request).await, refused, "{request:?}");
    }
    assert!(!std::path::Path::new(&own).join("c.txt").exists());
    std::fs::remove_file(shared.join("out")).unwrap();
    // His commit is his, the committer the owner's.
    let stage = Control::StageFiles {
        worktree: shared_repo.clone(),
        paths: vec!["b.txt".into()],
        staged: true,
    };
    assert!(matches!(
        ask(&mut bob, &stage).await,
        Control::GitDone { .. }
    ));
    let commit = Control::Commit {
        worktree: shared_repo.clone(),
        message: "by bob".into(),
    };
    let done = ask(&mut bob, &commit).await;
    assert!(matches!(done, Control::GitDone { .. }), "{done:?}");
    let who = git(&shared_repo, &["log", "-1", "--format=%an <%ae> %cn <%ce>"]);
    assert_eq!(
        who.trim(),
        "Bob B <bob@example.com> Alice <alice@example.com>"
    );
    // His comment is his, whatever the app would say.
    let comment = Control::AddComment {
        path: shared_repo.clone(),
        file: "b.txt".into(),
        from: 1,
        to: 1,
        body: "mine".into(),
    };
    let Control::Comments { comments, .. } = ask(&mut bob, &comment).await else {
        panic!()
    };
    let by: Vec<_> = (comments.iter())
        .map(|c| (c.author.as_str(), c.author_name.as_deref()))
        .collect();
    assert_eq!(by, [("bob", Some("Bob"))]);
    // The shared space's branches; another's never, nor its space.
    let branches = |project: &str| Control::ListBranches {
        project: project.into(),
    };
    let listed = ask(&mut bob, &branches(&shared_repo)).await;
    assert!(matches!(listed, Control::Branches { .. }), "{listed:?}");
    let refused = Control::NotAllowed {
        request: "list_branches".into(),
    };
    assert_eq!(ask(&mut bob, &branches(&own)).await, refused);
    let own_space = space_id(&state, "Own");
    let select = |id: &str| Control::SelectSpace { id: id.into() };
    let refused = Control::NotAllowed {
        request: "select_space".into(),
    };
    assert_eq!(ask(&mut bob, &select(&own_space)).await, refused);
    // Selecting a shared one is his alone: his spaces and projects again, the owner's
    // current space unchanged. (What was read for his welcome, before the commit, is given
    // again for `HEALTH_KEPT`, 29.18: past it.)
    lock(&state.share.health).clear();
    let Control::Spaces { current, .. } = ask(&mut bob, &select(crate::spaces::DEFAULT_ID)).await
    else {
        panic!()
    };
    assert_eq!(current, crate::spaces::DEFAULT_ID);
    // With its health: his selected space's, though it is not the owner's current one.
    let listed = next(&mut bob).await;
    assert_eq!(ids(&listed), std::slice::from_ref(&shared_repo));
    let Control::Projects { projects } = listed else {
        panic!()
    };
    assert!(projects[0].worktrees[0].status.is_some(), "{projects:?}");
    let Control::Spaces { current, .. } = state.projects.spaces_message() else {
        panic!()
    };
    assert_eq!(current, own_space);
    // The sessions of his selected space, from the service's own logs (the test's: no
    // `~/.claude`, no real processes), and his own project list again.
    let sessions = ask(&mut bob, &Control::ListSessions).await;
    let listed =
        matches!(&sessions, Control::Sessions { sessions, error: None, .. } if sessions.is_empty());
    assert!(listed, "{sessions:?}");
    bob.1
        .send(Frame::control(0, &Control::ListProjects))
        .await
        .unwrap();
    nothing_but_the_shared_space(&mut bob).await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_terminals_and_commits_name_them_as_their_author() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _client) = guest_session(tmp.path(), "bob", ShareRole::Collaborator, &[]).await;
    // Its welcome is written before its session is seated: wait for the session.
    wait_until(|| state.apps.all().iter().any(|s| !s.owner())).await;
    let bob = state.apps.all().into_iter().find(|s| !s.owner()).unwrap();
    // No git name in his entry: none, the commit is the owner's.
    assert!(state.git_author(&bob).is_empty());
    let named = Person {
        git_name: "Bob B".into(),
        git_email: "bob@example.com".into(),
        ..person("bob", ShareRole::Collaborator)
    };
    state.share.store.set(on(vec![named])).unwrap();
    let author = [
        ("GIT_AUTHOR_NAME", "Bob B".to_owned()),
        ("GIT_AUTHOR_EMAIL", "bob@example.com".to_owned()),
    ];
    assert_eq!(state.git_author(&bob), author);
    let (owner, _, _) = super::super::test_app(&state, None);
    assert!(state.git_author(&owner).is_empty());
    state.end_sharing();
}

/// The next message `rx` (a session's control queue) gets, at most 5 s from now.
async fn queued(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Frame>) -> (u32, Control) {
    let next = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await;
    let frame = next.unwrap().unwrap();
    (frame.channel, frame.to_control().unwrap())
}

/// git in `dir`, with an identity of its own.
fn commit(dir: &str, message: &str) {
    git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            message,
        ],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_sessions_are_its_selected_spaces_never_the_owners_current_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    let default = Some(crate::spaces::DEFAULT_ID);
    let (bob, mut bob_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, default);
    let (alice, mut alice_rx, _) = super::super::test_app(&state, None);
    // What each is answered from: the projects its sessions list is of (D29.9).
    let listed = |projects: &[hive_protocol::Project], _: &crate::sessions::Sessions, _| {
        let ids: Vec<_> = projects.iter().map(|p| p.id.clone()).collect();
        Control::Error {
            message: ids.join(","),
        }
    };
    state.sessions(&bob, listed);
    state.sessions(&alice, listed);
    let error = |message: &str| Control::Error {
        message: message.into(),
    };
    assert_eq!(queued(&mut bob_rx).await, (0, error(&shared_repo)));
    assert_eq!(queued(&mut alice_rx).await, (0, error(&own)));
    // A project is in its own space only.
    let theirs = state.projects.followed(&own).unwrap();
    assert!(state.projects.in_space(&theirs, &space_id(&state, "Own")));
    assert!(!state.projects.in_space(&theirs, crate::spaces::DEFAULT_ID));
    assert!(!state.projects.in_space(&theirs, "gone"));
    assert!(state.projects.of_space("gone").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_reload_projects_and_space_are_its_own_sessions_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (bob, mut bob_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    let (_alice, mut alice_rx, _) = super::super::test_app(&state, None);
    // An agent in a terminal of his, and one in the owner's.
    bob.channels().map(1, 7);
    let mut agents = state.agents.lock().await;
    let mut his = crate::states::Agent::new(7, Instant::now(), 0);
    his.title = Some("claude-3".into());
    let cold = hive_protocol::PromptCache {
        expires_at: None,
        recache_tokens: Some(45_000),
    };
    his.cache = Some(cold);
    agents.insert("his".into(), his);
    agents.insert(
        "hers".into(),
        crate::states::Agent::new(3, Instant::now(), 0),
    );
    drop(agents);
    let ask = |request: &Control| (0, request.clone());
    // His reload: his own agent, on his channel; nothing to the owner, no usage.
    serve(&state, &bob, ask(&Control::Resync)).await;
    let (channel, detected) = queued(&mut bob_rx).await;
    assert!(matches!(detected, Control::AgentDetected { ref id, .. } if id == "his"));
    assert_eq!(channel, 1);
    assert!(matches!(
        queued(&mut bob_rx).await,
        (1, Control::AgentState { .. })
    ));
    let (_, title) = queued(&mut bob_rx).await;
    assert!(matches!(title, Control::AgentTitle { .. }), "{title:?}");
    let cache = Control::AgentCache {
        id: "his".into(),
        cache: Some(cold),
    };
    assert_eq!(queued(&mut bob_rx).await, (1, cache));
    assert!(bob_rx.try_recv().is_err());
    assert!(alice_rx.try_recv().is_err());
    // His projects as at his welcome: the shared space's, and nothing of the owner's lists
    // started again for him (the sessions list he has is still his: the owner's own ask resets
    // its app's).
    let sessions = Control::Sessions {
        sessions: Vec::new(),
        error: None,
        truncated: false,
    };
    *bob.listed() = Some(sessions.clone());
    serve(&state, &bob, ask(&Control::ListProjects)).await;
    assert!(matches!(
        queued(&mut bob_rx).await,
        (0, Control::Spaces { .. })
    ));
    let (_, listed) = queued(&mut bob_rx).await;
    assert_eq!(ids(&listed), std::slice::from_ref(&shared_repo));
    assert_eq!(*bob.listed(), Some(sessions.clone()));
    assert!(alice_rx.try_recv().is_err());
    // His select: his own, among the shared spaces; the owner's stays.
    let default = crate::spaces::DEFAULT_ID;
    let own_space = space_id(&state, "Own");
    serve(
        &state,
        &bob,
        ask(&Control::SelectSpace { id: default.into() }),
    )
    .await;
    let (_, spaces) = queued(&mut bob_rx).await;
    assert!(matches!(spaces, Control::Spaces { ref current, .. } if current == default));
    assert!(matches!(
        queued(&mut bob_rx).await,
        (0, Control::Projects { .. })
    ));
    let Control::Spaces { current, .. } = state.projects.spaces_message() else {
        panic!()
    };
    assert_eq!(current, own_space);
    assert!(alice_rx.try_recv().is_err());
    // The owner's own ask starts its app's lists again.
    let (owner, mut owner_rx, _) = super::super::test_app(&state, None);
    *owner.listed() = Some(sessions);
    let list = Frame::control(0, &Control::ListProjects);
    super::super::app::app_frame(&state, &owner, list).await;
    assert!(matches!(
        queued(&mut owner_rx).await,
        (0, Control::Spaces { .. })
    ));
    assert!(owner.listed().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_requests_at_work_are_bounded_and_end_with_its_session() {
    let tmp = tempfile::tempdir().unwrap();
    let default = crate::spaces::DEFAULT_ID;
    let (state, mut client) = guest_session(tmp.path(), "bob", ShareRole::Viewer, &[default]).await;
    assert!(matches!(next(&mut client).await, Control::Spaces { .. }));
    assert!(matches!(next(&mut client).await, Control::Projects { .. }));
    // Its welcome is written before its session is seated: wait for the session.
    wait_until(|| state.apps.all().iter().any(|s| !s.owner())).await;
    let bob = state.apps.all().into_iter().find(|s| !s.owner()).unwrap();
    // As many requests at work as it may have: the next is answered `busy`, before any work.
    let mut held = Vec::new();
    for _ in 0..super::super::session::IN_FLIGHT {
        assert!(bob.begin());
        held.push(bob.spawn(std::future::pending()));
    }
    let list = Frame::control(0, &Control::ListSessions);
    client.1.send(list).await.unwrap();
    let busy = format!(
        "your app asked for more than {} things at once",
        super::super::session::IN_FLIGHT
    );
    assert_eq!(next(&mut client).await, Control::Busy { message: busy });
    // Its session ends: so does its work.
    drop(client);
    for task in held {
        let ended = tokio::time::timeout(Duration::from_secs(5), task).await;
        assert!(ended.unwrap().unwrap_err().is_cancelled());
    }
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_requests_reading_git_are_at_most_two_at_work_across_their_apps() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (first, _first_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    let (second, _second_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    let git = |path: &str| Control::ListChanges {
        path: path.into(),
        base: DiffBase::Head,
    };
    // One of his apps' request reading git is at work, and the other's: the budget is his.
    assert_eq!(served_as(&state, &first, &git(&shared_repo)), None);
    let first_task = first.spawn(std::future::pending());
    assert_eq!(served_as(&state, &second, &git(&shared_repo)), None);
    let second_task = second.spawn(std::future::pending());
    let busy = Control::Busy {
        message: "you have 2 requests reading git at work already".into(),
    };
    for request in [
        git(&shared_repo),
        Control::MarkSeen {
            path: shared_repo.clone(),
            base: DiffBase::Head,
            files: vec!["a".into(); 5000],
            seen: true,
            shown: None,
        },
        Control::ListCommits {
            path: shared_repo.clone(),
        },
    ] {
        assert_eq!(served_as(&state, &first, &request), Some(busy.clone()));
    }
    // Refused, it holds no place of its app's: anything else is served.
    assert_eq!(served_as(&state, &first, &Control::ListSessions), None);
    first.done();
    // One ends: the next is taken; another person's budget is their own.
    first_task.abort();
    let _ = first_task.await;
    assert_eq!(served_as(&state, &second, &git(&shared_repo)), None);
    second.done();
    assert!(state.share.git_place("carol").is_some());
    second_task.abort();
    let _ = second_task.await;
    // Only the people with some at work are kept.
    let place = state.share.git_place("dave");
    assert!(place.is_some());
    drop(place);
    let _ = state.share.git_place("erin");
    assert_eq!(lock(&state.share.git).len(), 1);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blame_or_a_watch_starting_holds_its_place_in_the_git_budget_until_it_is_done() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    commit(&shared_repo, "one");
    let (first, mut first_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    let (second, mut second_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    // Each was sent the shared project.
    let projects = Control::Projects {
        projects: state.projects.list(),
    };
    for (session, rx) in [(&first, &mut first_rx), (&second, &mut second_rx)] {
        session.reply(0, &projects, state.scope_if(true).as_ref());
        queued(rx).await;
    }
    let who = Control::WhoWrote {
        worktree: shared_repo.clone(),
        path: "a.txt".into(),
        line: 1,
        side: hive_protocol::LineSide::Worktree,
        base: DiffBase::Head,
    };
    let watch = Control::WatchWorktree {
        path: shared_repo.clone(),
        base: DiffBase::Head,
    };
    let busy = Control::Busy {
        message: "you have 2 requests reading git at work already".into(),
    };
    let changes = Control::ListChanges {
        path: shared_repo.clone(),
        base: DiffBase::Head,
    };
    // While the agents are locked, the blame and the watch's first listing wait at work, each
    // in the task that holds its places (never a task of its own, which would hold none).
    let agents = state.agents.lock().await;
    assert_eq!(served_as(&state, &first, &who), None);
    serve(&state, &first, (0, who.clone())).await;
    assert_eq!(served_as(&state, &second, &watch), None);
    serve(&state, &second, (0, watch.clone())).await;
    for session in [&first, &second] {
        assert_eq!(served_as(&state, session, &changes), Some(busy.clone()));
    }
    drop(agents);
    // Done: answered, and their places back.
    while !matches!(queued(&mut first_rx).await.1, Control::LineAuthor { .. }) {}
    while !matches!(queued(&mut second_rx).await.1, Control::Changes { .. }) {}
    wait_until(|| {
        let place = state.share.git_place("bob");
        let other = state.share.git_place("bob");
        place.is_some() && other.is_some()
    })
    .await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_github_budget_is_theirs_across_sessions_and_reconnects() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _shared_repo, _own) = two_spaces(tmp.path());
    let viewer = ShareRole::Viewer;
    let (one, _, _) = super::super::test_guest(&state, viewer, None);
    let (two, _, _) = super::super::test_guest(&state, viewer, None);
    let open = |project: &str| Control::OpenPull {
        project: project.into(),
        number: 1,
    };
    let busy = Some(Control::Busy {
        message: format!("you asked GitHub for something less than {GH_EVERY:?} ago"),
    });
    // `gh` runs once for bob; any other GitHub request of his, of any kind or project, from
    // any of his apps, waits: nothing runs.
    assert_eq!(served_as(&state, &one, &open("/r")), None);
    one.done();
    let runs = Control::ListRuns {
        project: "/x".into(),
        branch: None,
        force: true,
    };
    for (session, request) in [(&one, open("/r")), (&two, open("/x")), (&two, runs)] {
        assert_eq!(served_as(&state, session, &request), busy, "{request:?}");
    }
    // Back after a drop, a new session: still his budget.
    assert!(
        state
            .unseat(&one, super::super::app::Ended::Dropped)
            .await
            .is_none()
    );
    let (again, _, _) = super::super::test_guest(&state, viewer, None);
    assert_eq!(served_as(&state, &again, &open("/r")), busy);
    // Nothing of GitHub's waits; his place is held until given back.
    assert_eq!(served_as(&state, &again, &Control::ListSessions), None);
    again.done();
    assert!(!asks_github(&Control::ListSessions));
    // The budget, by time: once per person every `GH_EVERY`.
    let now = Instant::now();
    assert!(state.share.github_due("carol", now));
    let soon = now + GH_EVERY - Duration::from_millis(1);
    assert!(!state.share.github_due("carol", soon));
    assert!(state.share.github_due("dave", soon));
    assert!(state.share.github_due("carol", now + GH_EVERY));
    // A place, too: at most `IN_FLIGHT` at once.
    let (control, _queued) = tokio::sync::mpsc::unbounded_channel();
    let (terminal, _) = tokio::sync::mpsc::unbounded_channel();
    let who = Some(Guest {
        name: "erin".into(),
        display: "Erin".into(),
        role: viewer,
    });
    let erin = Session::new(99, who, (None, None), None, control, terminal).bounded(1);
    assert_eq!(served_as(&state, &erin, &Control::ListSessions), None);
    let refused = served_as(&state, &erin, &Control::ListSessions);
    assert!(matches!(refused, Some(Control::Busy { .. })), "{refused:?}");
    state.end_sharing();
}

/// 38.10: the details go out while GitHub is still asked for the review threads, and what is kept
/// for the next teammate holds both.
#[tokio::test(flavor = "multi_thread")]
async fn a_pull_requests_details_never_wait_for_its_threads_and_both_are_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    git(
        &shared_repo,
        &["remote", "add", "origin", "https://github.com/o/r.git"],
    );
    // A `gh` whose threads wait for `release` (at most 30 s).
    let bin = tmp.path().join("gh-bin");
    std::fs::create_dir(&bin).unwrap();
    let dir = tmp.path().display();
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/gh");
    let script = format!(
        "#!/bin/sh\necho \"$1 $2\" >> '{dir}/gh.log'\ncase \"$1 $2\" in\n\
         'pr view') cat '{fixtures}/pr-view.json' ;;\n\
         'api graphql') i=0; while [ ! -f '{dir}/release' ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done\n\
         cat '{fixtures}/pr-threads.json' ;;\nesac\n"
    );
    crate::program::write_program(&bin.join("gh"), script);
    let mut path = std::ffi::OsString::from(&bin);
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let said = true;
    (state.user_path).send_replace(Some(crate::wrapper::UserPath { path, said }));
    let (bob, mut bob_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    let projects = Control::Projects {
        projects: state.projects.list(),
    };
    bob.reply(0, &projects, state.scope_if(true).as_ref());
    queued(&mut bob_rx).await;
    let open = Control::OpenPull {
        project: shared_repo.clone(),
        number: 7,
    };
    serve(&state, &bob, (0, open.clone())).await;
    let details = queued(&mut bob_rx).await.1;
    assert!(
        matches!(
            &details,
            Control::Pull {
                pull: Some(_),
                error: None,
                ..
            }
        ),
        "{details:?}"
    );
    // GitHub has not answered for the threads yet.
    assert!(bob_rx.try_recv().is_err());
    std::fs::write(tmp.path().join("release"), "").unwrap();
    let found = queued(&mut bob_rx).await.1;
    let Control::PullThreads {
        threads,
        error: None,
        ..
    } = &found
    else {
        panic!("{found:?}")
    };
    assert_eq!(threads.len(), 4);

    // Again: both, as they were kept, and `gh` is not run.
    let log = || std::fs::read_to_string(tmp.path().join("gh.log")).unwrap();
    assert_eq!(log(), "pr view\napi graphql\n");
    serve(&state, &bob, (0, open)).await;
    assert_eq!(queued(&mut bob_rx).await.1, details);
    assert_eq!(queued(&mut bob_rx).await.1, found);
    assert_eq!(log(), "pr view\napi graphql\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_pull_request_run_or_log_is_answered_to_a_teammate_from_the_last_fetch() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (bob, mut bob_rx, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    // He was sent the shared project.
    bob.reply(
        0,
        &Control::Projects {
            projects: state.projects.list(),
        },
        state.scope_if(true).as_ref(),
    );
    queued(&mut bob_rx).await;
    let open = Control::OpenPull {
        project: shared_repo.clone(),
        number: 4,
    };
    let fetched = Control::Pull {
        project: shared_repo.clone(),
        number: 4,
        pull: None,
        error: Some("fetched".into()),
    };
    let key = open_key(&open).unwrap();
    state.keep_opened(None, std::slice::from_ref(&fetched));
    assert!(state.share.answered(&key, Instant::now()).is_none());
    state.keep_opened(Some(key.clone()), std::slice::from_ref(&fetched));
    // Kept: no budget is used, and no `gh` runs (this test has none to run).
    assert_eq!(served_as(&state, &bob, &open), None);
    bob.done();
    assert_eq!(served_as(&state, &bob, &open), None);
    bob.done();
    serve(&state, &bob, (0, open.clone())).await;
    assert_eq!(queued(&mut bob_rx).await, (0, fetched.clone()));
    // Each open by its kind, project and number; kept for the lists' interval only.
    let run = Control::OpenRun {
        project: shared_repo.clone(),
        run: 4,
    };
    let job = Control::OpenJobLog {
        project: shared_repo.clone(),
        job: 4,
    };
    let at = |kind, n| Some((kind, shared_repo.clone(), n));
    assert_eq!(open_key(&open), at("pull", 4));
    assert_eq!(open_key(&run), at("run", 4));
    assert_eq!(open_key(&job), at("job", 4));
    assert_eq!(open_key(&Control::ListSessions), None);
    // Answered until exactly `GH_KEPT` after the fetch, then not; dropped then too.
    let now = Instant::now();
    state
        .share
        .keep_answers(key.clone(), vec![fetched.clone()], now);
    let just = now + GH_KEPT - Duration::from_millis(1);
    assert_eq!(
        state.share.answered(&key, just),
        Some(vec![fetched.clone()])
    );
    assert!(state.share.answered(&key, now + GH_KEPT).is_none());
    let other = ("run", "/r".to_owned(), 1);
    state.share.keep_answers(other.clone(), Vec::new(), just);
    assert!(state.share.answered(&key, now).is_some());
    state.share.keep_answers(other, Vec::new(), now + GH_KEPT);
    assert!(state.share.answered(&key, now).is_none());
    state
        .share
        .keep_answers(key.clone(), vec![fetched.clone()], now);
    assert_eq!(state.share.answered(&key, now), Some(vec![fetched.clone()]));
    // At most `ANSWERS` kept (two are now: this one and the run's): at the cap all stay, one
    // past it the oldest goes.
    let others = ANSWERS as u64 - 2;
    for n in 0..others {
        let other = ("job", "/r".to_owned(), n);
        let later = now + Duration::from_millis(n + 1);
        state.share.keep_answers(other, Vec::new(), later);
    }
    assert!(state.share.answered(&key, now).is_some());
    let last = ("job", "/r".to_owned(), others);
    state
        .share
        .keep_answers(last, Vec::new(), now + Duration::from_millis(others + 1));
    assert!(state.share.answered(&key, now).is_none());
    assert!(
        state
            .share
            .answered(&("job", "/r".to_owned(), 0), now)
            .is_some()
    );
    // At most `ANSWER_BYTES` kept in all (29.18): four answers of nearly 4 MiB fit, a fifth
    // takes the oldest's place, and one larger than the whole cap is not kept at all.
    let heavy = |n: usize| {
        vec![Control::Pull {
            project: "/r".into(),
            number: 1,
            pull: None,
            error: Some("e".repeat(n)),
        }]
    };
    lock(&state.share.answers).clear();
    let big = (ANSWER_BYTES / 4) - 1024;
    let later = now + Duration::from_secs(1);
    for n in 0..5u64 {
        let at = later + Duration::from_millis(n);
        state
            .share
            .keep_answers(("pull", "/big".into(), n), heavy(big), at);
    }
    let kept = |n: u64| (state.share.answered(&("pull", "/big".into(), n), later)).is_some();
    assert_eq!(
        (0..5).map(kept).collect::<Vec<_>>(),
        [false, true, true, true, true]
    );
    assert!(lock(&state.share.answers).len() <= ANSWERS);
    let huge = ("pull", "/huge".to_owned(), 0);
    let at = later + Duration::from_secs(1);
    (state.share).keep_answers(huge.clone(), heavy(ANSWER_BYTES), at);
    assert!(state.share.answered(&huge, at).is_none());
    // ...and takes none of the others' places.
    assert_eq!((1..5).map(kept).collect::<Vec<_>>(), [true; 4]);
    // One of exactly the cap is kept, alone.
    let exact = heavy(ANSWER_BYTES - answer_bytes(&heavy(0)));
    assert_eq!(answer_bytes(&exact), ANSWER_BYTES);
    let whole = ("pull", "/whole".to_owned(), 0);
    (state.share).keep_answers(whole.clone(), exact, at);
    assert!(state.share.answered(&whole, at).is_some());
    assert_eq!(lock(&state.share.answers).len(), 1);
    assert_eq!(
        answer_bytes(&heavy(10)),
        serde_json::to_vec(&heavy(10)).unwrap().len()
    );
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_pull_request_list_raises_no_offer_of_the_owners() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    commit(&shared_repo, "a");
    let linked = tmp.path().join("linked");
    git(
        &shared_repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "fix",
            &linked.display().to_string(),
        ],
    );
    // Listed afresh, as the registry watch would.
    state.projects.forget();
    let project = state.projects.followed(&shared_repo).unwrap();
    let worktree = project
        .worktrees
        .iter()
        .find(|w| !w.main)
        .unwrap()
        .id
        .clone();
    let merged = hive_protocol::PullSummary {
        number: 4,
        title: "T".into(),
        url: String::new(),
        state: hive_protocol::PullState::Merged,
        branch: "fix".into(),
        base: "main".into(),
        author: "me".into(),
        review: None,
        checks: None,
        updated_at: String::new(),
        fork: false,
        worktree: Some(worktree),
    };
    let pulls = Control::Pulls {
        project: shared_repo.clone(),
        repo: Some(hive_protocol::PullRepo {
            name: "o/r".into(),
            url: String::new(),
            merge_methods: Vec::new(),
            default_merge: None,
        }),
        mine: vec![merged],
        review: Vec::new(),
        fetched_ms: 1,
        error: None,
        no_remote: false,
    };
    let (bob, _, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    let (alice, _, _) = super::super::test_app(&state, None);
    // His raises none and uses none up: the owner's then still gets it.
    assert!(
        state
            .offers_for(&bob, std::slice::from_ref(&pulls))
            .is_empty()
    );
    let offered = state.offers_for(&alice, std::slice::from_ref(&pulls));
    assert!(
        matches!(offered[..], [Control::PullEnded { number: 4, .. }]),
        "{offered:?}"
    );
    // A list is never forced past its interval for him.
    let forced = |force| Control::ListPulls {
        project: "/r".into(),
        force,
    };
    assert_eq!(super::super::unforced(forced(true)), forced(false));
    let runs = |force| Control::ListRuns {
        project: "/r".into(),
        branch: Some("main".into()),
        force,
    };
    assert_eq!(super::super::unforced(runs(true)), runs(false));
    assert_eq!(
        super::super::unforced(Control::ListSessions),
        Control::ListSessions
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_collaborators_merge_brought_back_is_theirs_and_committed_by_the_space() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    commit(&shared_repo, "first");
    let alice = hive_protocol::SpaceEnv {
        git_name: Some("Alice".into()),
        git_email: Some("alice@example.com".into()),
        ..Default::default()
    };
    let default = crate::spaces::DEFAULT_ID;
    let named = state
        .projects
        .change_spaces(|s| s.update(default, "Default", alice));
    named.unwrap();
    let bob = Person {
        git_name: "Bob B".into(),
        git_email: "bob@example.com".into(),
        ..person("bob", ShareRole::Collaborator)
    };
    sharing_with(&state, bob);
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let ask = async |bob: &mut Client, request: &Control| {
        bob.1.send(Frame::control(0, request)).await.unwrap();
        next(bob).await
    };
    let review = Control::CreateReview {
        path: shared_repo.clone(),
    };
    let Control::WorktreeCreated { path: review, .. } = ask(&mut bob, &review).await else {
        panic!()
    };
    // A commit on each side: bringing it back is a merge.
    commit(&review, "reviewed");
    commit(&shared_repo, "meanwhile");
    let plan = Control::PlanBringBack {
        path: review.clone(),
    };
    let Control::BringBackPlan {
        plan: Some(plan), ..
    } = ask(&mut bob, &plan).await
    else {
        panic!()
    };
    let back = Control::BringBack {
        path: review.clone(),
        into: plan.into,
        base: plan.base,
        tip: plan.tip,
    };
    let brought = ask(&mut bob, &back).await;
    let merged = matches!(
        brought,
        Control::BroughtBack {
            fast_forward: false,
            ..
        }
    );
    assert!(merged, "{brought:?}");
    let who = git(&shared_repo, &["log", "-1", "--format=%an <%ae> %cn <%ce>"]);
    assert_eq!(
        who.trim(),
        "Bob B <bob@example.com> Alice <alice@example.com>"
    );
    state.end_sharing();
}

/// The next frame `client` gets but presence (29.15), which is sent when due: before, between
/// or after a watched terminal's frames.
async fn next_watched(client: &mut Client) -> Frame {
    loop {
        let frame = next_frame(client).await;
        let presence = frame.channel == 0
            && frame.kind == FrameType::Control
            && matches!(frame.to_control(), Ok(Control::Presence { .. }));
        if !presence {
            return frame;
        }
    }
}

/// The next frame `client` gets, at most 5 s from now.
async fn next_frame(client: &mut Client) -> Frame {
    let next = tokio::time::timeout(Duration::from_secs(5), client.0.next()).await;
    next.unwrap().unwrap().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_watches_a_shared_terminal_read_only_and_it_stays_the_owners() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    sharing_with(&state, person("bob", ShareRole::Collaborator));
    let (alice, _alice_rx, _) = super::super::test_app(&state, None);
    let (mut typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    let _theirs = fake_terminal(&state, &alice, (6, 2), &own);
    state.rescope(true);
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    // The terminals of the shared space only.
    let Control::Terminals { terminals } = next(&mut bob).await else {
        panic!()
    };
    let ids: Vec<u32> = terminals.iter().map(|t| t.id).collect();
    assert_eq!(ids, [5]);
    // He watches it on a channel of his: told it is open there, then its output.
    let watch = |terminal| Control::WatchTerminal { terminal, from: 0 };
    bob.1.send(Frame::control(3, &watch(5))).await.unwrap();
    // Past presence (29.15).
    let opened = next_watched(&mut bob).await;
    let account = "Default".to_owned();
    let worktree = Some(shared_repo.clone());
    let expected = Control::TerminalOpened { worktree, account };
    assert_eq!(
        (opened.channel, opened.to_control().unwrap()),
        (3, expected)
    );
    // Then who drives it (29.14b): alice, not this app.
    let driving = next_watched(&mut bob).await;
    let driving = (driving.channel, driving.to_control().unwrap());
    let owner = state.owner_author().login;
    let alice_drives = Control::Driving {
        terminal: 5,
        driver: owner.clone(),
        driver_name: owner,
        you: false,
        cols: 80,
        rows: 24,
    };
    assert_eq!(driving, (3, alice_drives));
    assert!(output.send(b"hello").await);
    let shown = next_watched(&mut bob).await;
    assert_eq!((shown.channel, &shown.payload[..]), (3, &b"hello"[..]));
    // His typing, resize and close never reach it: it is alice's to drive.
    bob.1
        .send(Frame::terminal(3, b"rm -rf\r".to_vec()))
        .await
        .unwrap();
    let resize = Control::Resize { cols: 10, rows: 5 };
    bob.1.send(Frame::control(3, &resize)).await.unwrap();
    bob.1
        .send(Frame::control(3, &Control::CloseTerminal))
        .await
        .unwrap();
    bob.1
        .send(Frame::control(3, &Control::Ack { bytes: 5 }))
        .await
        .unwrap();
    // Another space's terminal, or one not open: refused before any work.
    for terminal in [6, 99] {
        bob.1
            .send(Frame::control(4, &watch(terminal)))
            .await
            .unwrap();
        let refused = Control::NotAllowed {
            request: "watch_terminal".into(),
        };
        assert_eq!(next(&mut bob).await, refused);
    }
    assert!(typed.try_recv().is_err());
    assert_eq!(state.listed()[&5].cols, 80);
    // Stopped watching: nothing more of it.
    bob.1
        .send(Frame::control(3, &Control::UnwatchTerminal))
        .await
        .unwrap();
    // Answered after what came before it: frames are handled in order.
    bob.1
        .send(Frame::control(0, &Control::ListProjects))
        .await
        .unwrap();
    nothing_but_the_shared_space(&mut bob).await;
    assert!(output.send(b"more").await);
    // Nothing but presence, which is sent when due.
    let quiet = quiet_for(&mut bob, Duration::from_millis(200)).await;
    assert!(quiet.is_err(), "{quiet:?}");
    // Watching again, then gone: the terminal stays alice's, running, hers to type in.
    bob.1.send(Frame::control(3, &watch(5))).await.unwrap();
    // Its `terminal_opened`, past presence.
    let opened = next_watched(&mut bob).await;
    let opened = (opened.channel, opened.to_control().unwrap());
    assert!(
        matches!(opened, (3, Control::TerminalOpened { .. })),
        "{opened:?}"
    );
    // Then who drives it (29.14b).
    let driving = next_watched(&mut bob).await;
    let driving = (driving.channel, driving.to_control().unwrap());
    let owner = state.owner_author().login;
    let alice_drives = Control::Driving {
        terminal: 5,
        driver: owner.clone(),
        driver_name: owner,
        you: false,
        cols: 80,
        rows: 24,
    };
    assert_eq!(driving, (3, alice_drives));
    drop(bob);
    wait_until(|| state.apps.all().len() == 1).await;
    assert!(!state.foreign().contains(&5));
    state.input(&alice, 1, crate::terminal::Input::Data("ls\r".into()));
    let typed = typed.try_recv();
    assert!(matches!(typed, Ok(crate::terminal::Input::Data(ref bytes)) if bytes == "ls\r"));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watch_is_refused_on_a_channel_in_use_for_a_terminal_of_ones_own_or_without_a_ring() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut alice_rx, _) = super::super::test_app(&state, None);
    let (second, mut second_rx, _) = super::super::test_app(&state, None);
    let _hers = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    let (_typed, plain) = fake_terminal(&state, &second, (7, 2), &shared_repo);
    let error = |message: &str| Control::Error {
        message: message.into(),
    };
    let refusal = async |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Frame>| {
        let frame = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await;
        let frame = frame.unwrap().unwrap();
        (frame.channel, frame.to_control().unwrap())
    };
    state.watch_terminal(&alice, 0, (7, 0));
    let at_zero = (0, error("terminal channels start at 1"));
    assert_eq!(refusal(&mut alice_rx).await, at_zero);
    state.watch_terminal(&alice, 1, (7, 0));
    assert_eq!(
        refusal(&mut alice_rx).await,
        (1, error("terminal 1 is already open"))
    );
    state.watch_terminal(&alice, 3, (5, 0));
    assert_eq!(
        refusal(&mut alice_rx).await,
        (3, error("terminal 5 is yours already"))
    );
    state.watch_terminal(&second, 3, (7, 0));
    let yours = (3, error("terminal 7 is yours already"));
    assert_eq!(refusal(&mut second_rx).await, yours);
    state.watch_terminal(&alice, 3, (99, 0));
    assert_eq!(
        refusal(&mut alice_rx).await,
        (3, error("terminal 99 is not open"))
    );
    // One with no ring (opened before sharing, with no keep time): until sharing gives it one.
    let output = crate::terminal::Output::new(2, second.terminal.clone(), false);
    let (input, _) = crate::terminal::typing();
    state.inputs().insert(7, (input, output));
    state.watch_terminal(&alice, 3, (7, 0));
    assert_eq!(
        refusal(&mut alice_rx).await,
        (3, error("terminal 7 is not shared"))
    );
    assert!(!alice.spectating.watches(3) && !alice.channels().maps(7));
    state.ring_all();
    state.watch_terminal(&alice, 3, (7, 0));
    assert!(matches!(
        refusal(&mut alice_rx).await,
        (3, Control::TerminalOpened { .. })
    ));
    assert!(alice.spectating.watches(3));
    // Unwatching what it does not watch does nothing.
    state.unwatch_terminal(&alice, 9);
    assert!(alice.spectating.watches(3));
    drop(plain);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_driver_resizing_its_terminal_tells_every_app_and_a_watcher_never_does() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let mut alice = owner(&state).await;
    let session = state.apps.all().into_iter().next().unwrap();
    let (mut typed, _output) = fake_terminal(&state, &session, (5, 1), &shared_repo);
    // Her other app is told of it; hers, of none of its own.
    let mut other = owner(&state).await;
    let size = |message: Control| match message {
        Control::Terminals { terminals } => {
            terminals.iter().map(|t| (t.id, t.cols, t.rows)).collect()
        }
        _ => Vec::new(),
    };
    assert_eq!(size(next(&mut other).await), [(5, 80, 24)]);
    let resize = |cols, rows| Frame::control(1, &Control::Resize { cols, rows });
    alice.1.send(resize(100, 30)).await.unwrap();
    assert_eq!(size(next(&mut other).await), [(5, 100, 30)]);
    assert!(matches!(
        typed.recv().await,
        Some(crate::terminal::Input::Resize {
            cols: 100,
            rows: 30
        })
    ));
    // The same size again changes nothing to tell.
    alice.1.send(resize(100, 30)).await.unwrap();
    alice
        .1
        .send(Frame::control(0, &Control::GetSharing))
        .await
        .unwrap();
    assert!(matches!(next(&mut alice).await, Control::Sharing { .. }));
    // Of a terminal it does not have: nothing.
    alice
        .1
        .send(Frame::control(9, &Control::Resize { cols: 1, rows: 1 }))
        .await
        .unwrap();
    state.listed().remove(&5);
    alice.1.send(resize(90, 20)).await.unwrap();
    alice
        .1
        .send(Frame::control(0, &Control::GetSharing))
        .await
        .unwrap();
    assert!(matches!(next(&mut alice).await, Control::Sharing { .. }));
    // Sharing off: told there are none, so no list goes stale; once, not again.
    let fake = fake_terminal(&state, &session, (6, 2), &shared_repo);
    state.terminals_changed().await;
    assert_eq!(size(next(&mut other).await), [(6, 80, 24)]);
    let off = Sharing {
        on: false,
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(off).unwrap();
    state.apply_sharing();
    state.terminals_changed().await;
    state.terminals_changed().await;
    let none = Control::Terminals { terminals: vec![] };
    assert_eq!(next(&mut other).await, none);
    drop(fake);
    alice
        .1
        .send(Frame::control(0, &Control::GetSharing))
        .await
        .unwrap();
    assert!(matches!(next(&mut alice).await, Control::Sharing { .. }));
    state.end_sharing();
}

/// What `rx` holds now: its controls, and its terminal output joined.
fn drained_frames(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<Frame>,
) -> (Vec<(u32, Control)>, Vec<u8>) {
    let (mut controls, mut bytes) = (Vec::new(), Vec::new());
    while let Ok(frame) = rx.try_recv() {
        match frame.kind {
            hive_protocol::FrameType::Terminal => bytes.extend_from_slice(&frame.payload),
            _ => controls.push((frame.channel, frame.to_control().unwrap())),
        }
    }
    (controls, bytes)
}

/// The Sharing list with `spaces` shared and bob a Viewer.
fn shared_spaces(spaces: &[&str]) -> Sharing {
    Sharing {
        spaces: spaces.iter().map(|s| (*s).to_owned()).collect(),
        ..on(vec![person("bob", ShareRole::Viewer)])
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_entering_the_shared_scope_is_floored_and_one_leaving_it_is_unwatched() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    let (alice, _, _) = super::super::test_app(&state, None);
    // A terminal in the other space's repository, which prints before that space is shared.
    let (_typed, output) = fake_terminal(&state, &alice, (5, 1), &own);
    state.rescope(true);
    let (bob, mut to_bob, mut bob_out) = super::super::test_guest(&state, ShareRole::Viewer, None);
    bob.sent_worktree(&own);
    // Not in the shared scope: never his to watch, by guessing its id or otherwise.
    state.watch_terminal(&bob, 3, (5, 0));
    let unknown = Control::Error {
        message: "terminal 5 is not open".into(),
    };
    assert_eq!(drained_frames(&mut to_bob).0, [(3, unknown)]);
    assert!(output.send(b"before").await);
    output.ack(u32::MAX);
    // Its space shared: it enters the scope, floored there; one listed whose PTY is gone yet
    // enters it too.
    let mut gone = state.listed().get(&5).cloned().unwrap();
    gone.id = 8;
    state.listed().insert(8, gone);
    let own_space = space_id(&state, "Own");
    let both = shared_spaces(&[crate::spaces::DEFAULT_ID, &own_space]);
    state.share.store.set(both).unwrap();
    state.apply_sharing();
    assert!(state.in_scope().contains(&8));
    assert!(output.send(b"after").await);
    // Never to a teammate not sent its worktree.
    let (carol, mut to_carol, _) = super::super::test_guest(&state, ShareRole::Viewer, None);
    state.watch_terminal(&carol, 3, (5, 0));
    let unknown = Control::Error {
        message: "terminal 5 is not open".into(),
    };
    assert_eq!(drained_frames(&mut to_carol).0, [(3, unknown)]);
    state.watch_terminal(&bob, 3, (5, 0));
    assert!(matches!(
        drained_frames(&mut to_bob).0[..],
        [
            (3, Control::TerminalOpened { .. }),
            (3, Control::Driving { you: false, .. })
        ]
    ));
    assert_eq!(drained_frames(&mut bob_out).1, b"after");
    // The same spaces in another order: nothing floored, nothing unwatched.
    let reordered = shared_spaces(&[&own_space, crate::spaces::DEFAULT_ID]);
    state.share.store.set(reordered).unwrap();
    state.apply_sharing();
    assert!(output.send(b"more").await);
    bob.spectating.written(3, 5);
    state.ack(&bob, 3, 5);
    assert_eq!(drained_frames(&mut bob_out).1, b"more");
    assert!(drained_frames(&mut to_bob).0.is_empty());
    // Unshared again: it leaves the scope, and his watch ends there, told so.
    let first = shared_spaces(&[crate::spaces::DEFAULT_ID]);
    state.share.store.set(first).unwrap();
    state.apply_sharing();
    let ended = Control::TerminalExited { code: None };
    assert_eq!(drained_frames(&mut to_bob).0, [(3, ended)]);
    assert!(!bob.spectating.watches(3));
    // Carol watched nothing: nothing is ended of hers.
    assert!(drained_frames(&mut to_carol).0.is_empty());
    let _ = shared_repo;
    state.end_sharing();
}

/// A shareable service whose owner is `alice` (this user, renamed: the fake's users name it
/// `bob` too), its `default` space holding the repository `shared`, shared with bob (this user)
/// as a Viewer (carol is a user of the host too); the repository with the files `a.txt` and
/// `b.txt`.
fn alice_and_bob(dir: &std::path::Path) -> (Arc<State>, String) {
    let state = shared(dir, &[(me(), "bob"), (me() + 1, "carol")]);
    let mut state = Arc::into_inner(state).unwrap();
    state.share.owner = "alice".into();
    let state = Arc::new(state);
    let shared_repo = repo(dir, "shared");
    state.projects.add(&shared_repo).unwrap();
    std::fs::write(std::path::Path::new(&shared_repo).join("base"), "base\n").unwrap();
    git(&shared_repo, &["add", "base"]);
    let me = [
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-qm",
        "base",
    ];
    git(&shared_repo, &me);
    for name in ["a.txt", "b.txt"] {
        std::fs::write(std::path::Path::new(&shared_repo).join(name), "hello\n").unwrap();
    }
    sharing_with(&state, person("bob", ShareRole::Viewer));
    (state, shared_repo)
}

/// The next message `client` gets that `wanted` takes, the others skipped (statuses, the other
/// sessions' changes), among the next [`SKIPPED`] at most (each within `next`'s 5 s).
async fn until(client: &mut Client, wanted: impl Fn(&Control) -> bool) -> Control {
    for _ in 0..SKIPPED {
        let message = next(client).await;
        if wanted(&message) {
            return message;
        }
    }
    panic!("none wanted among the next {SKIPPED} messages")
}

/// The most messages [`until`] reads.
const SKIPPED: usize = 256;

/// A `changes`, a `comments` or an `error`: the answer to a seen mark or a comment.
fn reviewed(message: &Control) -> bool {
    matches!(
        message,
        Control::Changes { .. } | Control::Comments { .. } | Control::Error { .. }
    )
}

/// Sends `request` and waits for its answer, a [`reviewed`] one.
async fn review(client: &mut Client, request: &Control) -> Control {
    client.1.send(Frame::control(0, request)).await.unwrap();
    until(client, reviewed).await
}

/// Each file's own mark, and the others' counts, of a `changes`.
fn marks(changes: &Control) -> (Vec<Option<hive_protocol::SeenMark>>, Vec<(String, u32)>) {
    let Control::Changes { files, seen_by, .. } = changes else {
        panic!("{changes:?}")
    };
    let own = files.iter().map(|f| f.seen).collect();
    let by = seen_by.iter().map(|s| (s.name.clone(), s.count)).collect();
    (own, by)
}

/// Each comment's id, author, body and what the app it was sent to may do to it.
fn rights(comments: &Control) -> Vec<(u64, String, String, bool, bool)> {
    let Control::Comments { comments, .. } = comments else {
        panic!("{comments:?}")
    };
    (comments.iter())
        .map(|c| {
            let (id, author, body) = (c.id, c.author.clone(), c.body.clone());
            (id, author, body, c.can_edit, c.can_delete)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn each_person_marks_seen_for_themselves_and_sees_the_others_counts() {
    use hive_protocol::SeenMark::Seen as Marked;
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let mark = |files: &[&str]| Control::MarkSeen {
        path: shared_repo.clone(),
        base: DiffBase::Head,
        files: files.iter().map(|f| (*f).to_owned()).collect(),
        seen: true,
        shown: None,
    };
    let list = Control::ListChanges {
        path: shared_repo.clone(),
        base: DiffBase::Head,
    };
    // A Viewer marks his own: his marks, no one else's counted yet.
    let his = review(&mut bob, &mark(&["a.txt"])).await;
    assert_eq!(marks(&his), (vec![Some(Marked), None], vec![]));
    // The owner's own are none of his, and she sees his count.
    let hers = review(&mut alice, &list).await;
    assert_eq!(marks(&hers), (vec![None, None], vec![("bob".into(), 1)]));
    let hers = review(&mut alice, &mark(&["a.txt", "b.txt"])).await;
    let both = vec![Some(Marked), Some(Marked)];
    assert_eq!(marks(&hers), (both, vec![("bob".into(), 1)]));
    let his = review(&mut bob, &list).await;
    let counted = vec![("alice".into(), 2)];
    assert_eq!(marks(&his), (vec![Some(Marked), None], counted));
    // Changed since: the owner alone is offered the text she saw (37.12).
    std::fs::write(std::path::Path::new(&shared_repo).join("a.txt"), "later\n").unwrap();
    let offered = |changes: &Control| match changes {
        Control::Changes { files, .. } => files.iter().filter(|f| f.since_seen).count(),
        other => panic!("{other:?}"),
    };
    assert_eq!(offered(&review(&mut alice, &list).await), 1);
    assert_eq!(offered(&review(&mut bob, &list).await), 0);
    let open = Control::OpenFile {
        worktree: shared_repo.clone(),
        path: "a.txt".into(),
        base: DiffBase::Head,
        since_seen: true,
    };
    for (client, since) in [(&mut alice, true), (&mut bob, false)] {
        client.1.send(Frame::control(0, &open)).await.unwrap();
        let file = until(client, |m| matches!(m, Control::File { .. })).await;
        let Control::File {
            base, since_seen, ..
        } = file
        else {
            panic!("{file:?}")
        };
        // Asked by him, it is the diff's base, as if not asked.
        assert_eq!(since_seen, since.then_some(true), "{base:?}");
        assert_eq!(base.is_some(), since, "{base:?}");
    }
    // Someone no longer on the list is not counted, and their marks go.
    let seen_json = || std::fs::read_to_string(tmp.path().join("seen.json")).unwrap();
    assert!(seen_json().contains("\"bob\""), "{}", seen_json());
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("carol", ShareRole::Viewer)])
    };
    let answer = tokio::task::block_in_place(|| state.set_sharing(sharing));
    assert!(matches!(answer, Control::Sharing { .. }), "{answer:?}");
    assert!(!seen_json().contains("\"bob\""), "{}", seen_json());
    let hers = review(&mut alice, &list).await;
    assert_eq!(marks(&hers).1, vec![]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn sharing_turned_on_rings_running_terminals_and_floors_them_and_so_does_someone_added() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    // Sharing off, with a kept terminal that printed and one with no ring.
    let off = Sharing {
        on: false,
        ..shared_spaces(&[crate::spaces::DEFAULT_ID])
    };
    state.share.store.set(off).unwrap();
    state.apply_sharing();
    let (alice, _, _) = super::super::test_app(&state, None);
    let (_kept_typed, kept) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    let plain = crate::terminal::Output::new(2, alice.terminal.clone(), false);
    let (input, _plain_typed) = crate::terminal::typing();
    state.inputs().insert(6, (input, plain.clone()));
    assert!(kept.send(b"private").await);
    kept.ack(u32::MAX);
    assert!(!plain.has_ring());
    // On: the plain one gets a ring, and no teammate reads what the kept one printed.
    state
        .share
        .store
        .set(shared_spaces(&[crate::spaces::DEFAULT_ID]))
        .unwrap();
    state.apply_sharing();
    assert!(plain.has_ring());
    let (bob, _, mut bob_out) = super::super::test_guest(&state, ShareRole::Viewer, None);
    bob.sent_worktree(&shared_repo);
    assert!(kept.send(b"shared").await);
    kept.ack(u32::MAX);
    state.watch_terminal(&bob, 3, (5, 0));
    assert_eq!(drained_frames(&mut bob_out).1, b"shared");
    // Someone added to the list never reads what was printed before.
    assert!(kept.send(b"old").await);
    kept.ack(u32::MAX);
    let more = Sharing {
        people: vec![
            person("bob", ShareRole::Viewer),
            person("carol", ShareRole::Viewer),
        ],
        ..shared_spaces(&[crate::spaces::DEFAULT_ID])
    };
    state.share.store.set(more).unwrap();
    state.apply_sharing();
    state.unwatch_terminal(&bob, 3);
    bob.spectating.written(3, 6);
    state.watch_terminal(&bob, 4, (5, 0));
    assert!(drained_frames(&mut bob_out).1.is_empty());
    // Someone removed floors nothing more.
    assert!(kept.send(b"new").await);
    kept.ack(u32::MAX);
    state
        .share
        .store
        .set(shared_spaces(&[crate::spaces::DEFAULT_ID]))
        .unwrap();
    state.apply_sharing();
    assert_eq!(drained_frames(&mut bob_out).1, b"new");
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_whose_watch_output_is_still_queued_is_no_other_terminals() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _, _) = super::super::test_app(&state, None);
    let (_one_typed, one) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    let _two = fake_terminal(&state, &alice, (7, 2), &shared_repo);
    state.rescope(true);
    let (bob, mut to_bob, mut bob_out) =
        super::super::test_guest(&state, ShareRole::Collaborator, None);
    bob.sent_worktree(&shared_repo);
    assert!(one.send(b"queued").await);
    state.watch_terminal(&bob, 1, (5, 0));
    assert_eq!(drained_frames(&mut bob_out).1, b"queued");
    state.unwatch_terminal(&bob, 1);
    drained_frames(&mut to_bob);
    // Unwatched, its output still queued: no other watch, terminal or attach takes it.
    state.watch_terminal(&bob, 1, (7, 0));
    let open = Control::Error {
        message: "terminal 1 is already open".into(),
    };
    assert_eq!(drained_frames(&mut to_bob).0, [(1, open)]);
    let none = std::collections::HashSet::new();
    assert_eq!(
        state.new_terminal(&bob, 1, &none),
        Err("terminal 1 is already open".into())
    );
    state.attach(&bob, 1, 0).await;
    let not_kept = Control::Error {
        message: "terminal 1 is not kept".into(),
    };
    assert_eq!(drained_frames(&mut to_bob).0, [(1, not_kept)]);
    // Written out: the channel is free again, and its new watch counts from nothing.
    bob.spectating.written(1, 6);
    state.watch_terminal(&bob, 1, (7, 0));
    assert!(matches!(
        drained_frames(&mut to_bob).0[..],
        [
            (1, Control::TerminalOpened { .. }),
            (1, Control::Driving { you: false, .. })
        ]
    ));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watcher_that_stops_reading_never_stalls_the_terminal_and_is_reset_when_it_reads_again() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _alice_rx, _alice_out) = super::super::test_app(&state, None);
    let (_typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    assert!(matches!(next(&mut bob).await, Control::Terminals { .. }));
    let watch = Control::WatchTerminal {
        terminal: 5,
        from: 0,
    };
    bob.1.send(Frame::control(3, &watch)).await.unwrap();
    // Its `terminal_opened`, past presence.
    let opened = next_watched(&mut bob).await;
    let opened = (opened.channel, opened.to_control().unwrap());
    assert!(
        matches!(opened, (3, Control::TerminalOpened { .. })),
        "{opened:?}"
    );
    // Then who drives it (29.14b).
    let driving = next_watched(&mut bob).await;
    let driving = (driving.channel, driving.to_control().unwrap());
    let owner = state.owner_author().login;
    let alice_drives = Control::Driving {
        terminal: 5,
        driver: owner.clone(),
        driver_name: owner,
        you: false,
        cols: 80,
        rows: 24,
    };
    assert_eq!(driving, (3, alice_drives));
    // His watch is registered once he is sent output: `driving` is queued before it is, so
    // output printed in between would reset him at once, to the window the ring ended on then.
    // A first chunk, read and not acknowledged, comes before the rest.
    let chunk = vec![b'x'; 64 * 1024];
    assert!(output.send(&chunk).await);
    output.queue().written(usize::MAX);
    output.ack(u32::MAX);
    let first = tokio::time::timeout(Duration::from_secs(5), async {
        let mut got = 0;
        while got < chunk.len() {
            let frame = next_watched(&mut bob).await;
            assert_eq!((frame.kind, frame.channel), (FrameType::Terminal, 3));
            got += frame.payload.len();
        }
    });
    assert!(first.await.is_ok(), "never sent the first chunk");
    // He reads nothing more while the terminal prints three rings' worth: it never waits on him.
    let printed = tokio::time::timeout(Duration::from_secs(10), async {
        for _ in 1..48 {
            assert!(output.send(&chunk).await);
            // Alice's app keeps up: its writer wrote it all, and her screen shows it.
            output.queue().written(usize::MAX);
            output.ack(u32::MAX);
        }
    });
    assert!(printed.await.is_ok(), "the terminal waited on its watcher");
    // He reads again, acknowledging: left behind, he is reset to the last window.
    let reset = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let frame = next_frame(&mut bob).await;
            match frame.kind {
                FrameType::Terminal => {
                    let bytes = u32::try_from(frame.payload.len()).unwrap();
                    let ack = Frame::control(3, &Control::Ack { bytes });
                    bob.1.send(ack).await.unwrap();
                }
                _ => {
                    if let Ok(Control::TerminalReset { offset }) = frame.to_control() {
                        return offset;
                    }
                }
            }
        }
    });
    let offset = reset.await.expect("never reset");
    // The last window of what the ring holds, as the service has it.
    let end = output.kept(crate::ring::Ring::end).unwrap();
    assert_eq!(end, 48 * 64 * 1024);
    assert_eq!(offset, end - crate::fanout::WINDOW as u64);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watchers_close_on_its_watch_channel_only_stops_watching() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _, _) = super::super::test_app(&state, None);
    let (_typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let role = ShareRole::Collaborator;
    let (bob, mut to_bob, mut bob_out) = super::super::test_guest(&state, role, None);
    bob.sent_worktree(&shared_repo);
    state.watch_terminal(&bob, 3, (5, 0));
    assert!(matches!(
        drained_frames(&mut to_bob).0[..],
        [
            (3, Control::TerminalOpened { .. }),
            (3, Control::Driving { you: false, .. })
        ]
    ));
    state.close(&bob, 3);
    // Unwatched: nothing more reaches him, and the terminal is still hers, running.
    assert!(!bob.spectating.watches(3));
    assert!(output.send(b"after").await);
    assert!(drained_frames(&mut bob_out).1.is_empty());
    assert!(state.inputs().contains_key(&5));
    assert!(alice.channels().maps(5));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_short_burst_reaches_a_watcher_that_never_acknowledged_anything() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _alice_rx, _alice_out) = super::super::test_app(&state, None);
    let (_typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    assert!(matches!(next(&mut bob).await, Control::Terminals { .. }));
    let watch = Control::WatchTerminal {
        terminal: 5,
        from: 0,
    };
    bob.1.send(Frame::control(3, &watch)).await.unwrap();
    // Its `terminal_opened`, past presence.
    let opened = next_watched(&mut bob).await;
    let opened = (opened.channel, opened.to_control().unwrap());
    assert!(
        matches!(opened, (3, Control::TerminalOpened { .. })),
        "{opened:?}"
    );
    // Then who drives it (29.14b).
    let driving = next_watched(&mut bob).await;
    let driving = (driving.channel, driving.to_control().unwrap());
    let owner = state.owner_author().login;
    let alice_drives = Control::Driving {
        terminal: 5,
        driver: owner.clone(),
        driver_name: owner,
        you: false,
        cols: 80,
        rows: 24,
    };
    assert_eq!(driving, (3, alice_drives));
    // A first chunk, then a prompt and a question a moment apart; he acknowledges none of it.
    let mut seen = Vec::new();
    for chunk in [&b"ls\r\n"[..], b"$ ", b"Allow? [y/n]"] {
        assert!(output.send(chunk).await);
        output.ack(u32::MAX);
        let shown = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = next_watched(&mut bob).await;
                assert_eq!((frame.kind, frame.channel), (FrameType::Terminal, 3));
                seen.extend_from_slice(&frame.payload);
                if seen.ends_with(chunk) {
                    return;
                }
            }
        });
        assert!(shown.await.is_ok(), "held back: {seen:?}");
    }
    assert_eq!(seen, b"ls\r\n$ Allow? [y/n]");
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn comments_are_their_authors_to_edit_and_the_owners_to_delete_at_30_a_minute() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let add = |body: &str| Control::AddComment {
        path: shared_repo.clone(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: body.into(),
    };
    let edit = |id, body: &str| Control::EditComment {
        path: shared_repo.clone(),
        id,
        body: body.into(),
    };
    let delete = |id| Control::DeleteComment {
        path: shared_repo.clone(),
        id,
    };
    let row = |id, author: &str, body: &str, edit, delete| {
        (id, author.to_owned(), body.to_owned(), edit, delete)
    };
    // The owner's comment: hers to edit and delete; not his.
    let hers = review(&mut alice, &add("by alice")).await;
    assert_eq!(rights(&hers), [row(1, "alice", "by alice", true, true)]);
    let sent = until(&mut bob, reviewed).await;
    assert_eq!(rights(&sent), [row(1, "alice", "by alice", false, false)]);
    // His: his to edit and delete; the owner's to delete only.
    let his = review(&mut bob, &add("by bob")).await;
    assert_eq!(rights(&his)[1], row(2, "bob", "by bob", true, true));
    let sent = until(&mut alice, reviewed).await;
    assert_eq!(rights(&sent)[1], row(2, "bob", "by bob", false, true));
    // He may neither edit nor delete hers; he edits his own.
    let refused = review(&mut bob, &edit(1, "mine now")).await;
    assert_eq!(
        refused,
        refusal("Cannot edit the comment: only its author may edit it")
    );
    let refused = review(&mut bob, &delete(1)).await;
    assert_eq!(
        refused,
        refusal("Cannot delete the comment: only its author or the owner may delete it")
    );
    let edited = review(&mut bob, &edit(2, "by bob, edited")).await;
    assert_eq!(
        rights(&edited)[1],
        row(2, "bob", "by bob, edited", true, true)
    );
    // Nor she his text; she deletes his comment.
    let sent = until(&mut alice, |m| matches!(m, Control::Comments { .. })).await;
    assert_eq!(
        rights(&sent),
        [
            row(1, "alice", "by alice", true, true),
            row(2, "bob", "by bob, edited", false, true)
        ]
    );
    let refused = review(&mut alice, &edit(2, "by alice")).await;
    assert_eq!(
        refused,
        refusal("Cannot edit the comment: only its author may edit it")
    );
    let left = review(&mut alice, &delete(2)).await;
    assert_eq!(rights(&left), [row(1, "alice", "by alice", true, true)]);
    // He wrote 3 (an add and two edits, one refused) of his 30 a minute: 27 more, then each add
    // or edit is refused with the comment's own failure, his session kept.
    let _ = until(&mut bob, |m| matches!(m, Control::Comments { .. })).await;
    for n in 0..27 {
        let added = review(&mut bob, &add(&format!("{n}"))).await;
        assert!(matches!(added, Control::Comments { .. }), "{n}: {added:?}");
    }
    let refused = review(&mut bob, &add("one more")).await;
    assert_eq!(refused, past_the_cap("add"));
    let refused = review(&mut bob, &edit(3, "again")).await;
    assert_eq!(refused, past_the_cap("edit"));
    let listed = review(
        &mut bob,
        &Control::ListComments {
            path: shared_repo.clone(),
        },
    )
    .await;
    assert_eq!(rights(&listed).len(), 28);
    // The owner is not capped.
    let hers = until(&mut alice, |m| match m {
        Control::Comments { comments, .. } => comments.len() == 28,
        _ => false,
    })
    .await;
    assert_eq!(rights(&hers).len(), 28);
    // She writes more than 30 in the minute, every one kept.
    for n in 0..COMMENTS_MOST + 1 {
        let more = review(&mut alice, &add(&format!("still mine {n}"))).await;
        assert_eq!(rights(&more).len(), 29 + n, "{more:?}");
    }
    let listed = review(
        &mut alice,
        &Control::ListComments {
            path: shared_repo.clone(),
        },
    )
    .await;
    let hers = rights(&listed);
    assert_eq!(hers.len(), 28 + COMMENTS_MOST + 1);
    let mine = |c: &&(u64, String, String, bool, bool)| c.1 == "alice";
    assert_eq!(hers.iter().filter(mine).count(), 1 + COMMENTS_MOST + 1);
    state.end_sharing();
}

#[test]
fn a_teammates_comments_are_counted_in_a_sliding_minute_across_their_apps() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    let at = Instant::now();
    let later = |secs| at + Duration::from_secs(secs);
    for _ in 0..COMMENTS_MOST - 1 {
        assert!(state.share.comment_due("bob", at));
    }
    assert!(state.share.comment_due("bob", later(30)));
    assert!(!state.share.comment_due("bob", later(30)));
    // Another person's are their own.
    assert!(state.share.comment_due("carol", later(30)));
    // A minute after the first ones, they leave the window; the one at 30 s stays.
    for _ in 0..COMMENTS_MOST - 1 {
        assert!(state.share.comment_due("bob", later(60)));
    }
    assert!(!state.share.comment_due("bob", later(60)));
    assert!(!state.share.comment_due("bob", later(89)));
    assert!(state.share.comment_due("bob", later(90)));
    // Only those within the window are kept: carol's are gone.
    assert!(!lock(&state.share.written).contains_key("carol"));
}

/// The refusal of a teammate's comment request past the cap, `what` it would have done.
fn past_the_cap(what: &str) -> Control {
    refusal(&format!(
        "Cannot {what} the comment: you wrote or changed comments {COMMENTS_MOST} times in the last {} seconds; wait a little",
        COMMENTS_WINDOW.as_secs()
    ))
}

#[test]
fn a_teammates_resolves_and_deletes_count_against_the_comment_cap_unless_given_back() {
    use crate::comments::{Asking, Author, Request};
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    let share = &state.share;
    let at = Instant::now();
    let later = |secs| at + Duration::from_secs(secs);
    let by = Asking {
        login: "bob".into(),
        owner: false,
        also: None,
    };
    let resolve = |resolved| Request::Resolve {
        id: 1,
        resolved,
        by: by.clone(),
    };
    let delete = Request::Delete {
        id: 1,
        by: by.clone(),
    };
    // The owner's are never counted; nor, here, a list or an add (counted before it runs).
    for request in [resolve(true), resolve(false), delete.clone()] {
        assert_eq!(share.count_change(None, &request, at), Ok(None));
    }
    let add = Request::Add {
        file: "a.txt".into(),
        lines: (1, 1),
        body: "hi".into(),
        author: Author {
            login: "bob".into(),
            name: None,
        },
        ms: 1,
    };
    for request in [Request::List, add] {
        assert_eq!(share.count_change(Some("bob"), &request, at), Ok(None));
    }
    assert!(!lock(&share.written).contains_key("bob"));
    // His resolves, reopens and deletes, with his adds and edits: 30 a minute.
    let mut counted = Vec::new();
    for n in 0..COMMENTS_MOST - 1 {
        let request = [resolve(true), resolve(false), delete.clone()][n % 3].clone();
        let change = share.count_change(Some("bob"), &request, at).unwrap();
        counted.push(change.unwrap());
    }
    assert!(share.comment_due("bob", later(30)));
    for (request, what) in [
        (resolve(true), "resolve"),
        (resolve(false), "reopen"),
        (delete.clone(), "delete"),
    ] {
        let refused = share.count_change(Some("bob"), &request, later(30));
        assert_eq!(refused.map_err(|m| refusal(&m)), Err(past_the_cap(what)));
    }
    assert!(!share.comment_due("bob", later(30)));
    // One that changed nothing is given back: room for one more at once.
    share.uncount(counted.pop().unwrap());
    let change = share.count_change(Some("bob"), &resolve(true), later(30));
    assert!(change.unwrap().is_some());
    assert!(share.count_change(Some("bob"), &delete, later(30)).is_err());
    // A minute after the first ones, they leave the window; the two at 30 s stay.
    for _ in 0..COMMENTS_MOST - 2 {
        let change = share.count_change(Some("bob"), &delete, later(60));
        assert!(change.unwrap().is_some());
    }
    let refused = share.count_change(Some("bob"), &delete, later(60));
    assert_eq!(
        refused.map_err(|m| refusal(&m)),
        Err(past_the_cap("delete"))
    );
    // Given back, a change takes out its own time, not another one.
    let first = share.count_change(Some("carol"), &delete, at).unwrap();
    let second = share.count_change(Some("carol"), &delete, later(30));
    share.uncount(second.unwrap().unwrap());
    for _ in 0..COMMENTS_MOST {
        assert!(share.comment_due("carol", later(60)));
    }
    assert!(!share.comment_due("carol", later(60)));
    // One whose time already left the window gives back nothing; the last one given back
    // leaves no one.
    share.uncount(first.unwrap());
    assert!(!share.comment_due("carol", later(60)));
    let dave = share.count_change(Some("dave"), &delete, at).unwrap();
    share.uncount(dave.unwrap());
    assert!(!lock(&share.written).contains_key("dave"));
    // One given back after its person's times all left the window (a change at work for more
    // than a minute) gives back nothing, and counts no one.
    let erin = share.count_change(Some("erin"), &delete, at).unwrap();
    assert!(share.comment_due("frank", later(60)));
    assert!(!lock(&share.written).contains_key("erin"));
    share.uncount(erin.unwrap());
    assert!(!lock(&share.written).contains_key("erin"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewers_changing_resolves_and_deletes_are_capped_and_the_owners_are_not() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let add = Control::AddComment {
        path: shared_repo.clone(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: "by alice".into(),
    };
    assert!(matches!(
        review(&mut alice, &add).await,
        Control::Comments { .. }
    ));
    let _ = until(&mut bob, |m| matches!(m, Control::Comments { .. })).await;
    let resolve = |id, resolved| Control::ResolveComment {
        path: shared_repo.clone(),
        id,
        resolved,
    };
    let delete = |id| Control::DeleteComment {
        path: shared_repo.clone(),
        id,
    };
    // What changes nothing is his alone and never counted, however often: an unknown comment,
    // a reopen of an open one, a delete of hers (refused).
    for _ in 0..COMMENTS_MOST {
        for request in [resolve(9, true), delete(9), resolve(1, false)] {
            let answer = review(&mut bob, &request).await;
            assert_eq!(rights(&answer).len(), 1, "{request:?}");
        }
        let refused = review(&mut bob, &delete(1)).await;
        assert_eq!(
            refused,
            refusal("Cannot delete the comment: only its author or the owner may delete it")
        );
    }
    assert_eq!(
        quiet_for(&mut alice, Duration::from_millis(200)).await,
        Err(())
    );
    // Each of his 30 resolves and reopens goes to her.
    for n in 0..COMMENTS_MOST {
        let resolved = n.is_multiple_of(2);
        let Control::Comments { comments, .. } = review(&mut bob, &resolve(1, resolved)).await
        else {
            panic!("{n}")
        };
        assert_eq!(comments[0].resolved, resolved);
        let Control::Comments { comments, .. } = next(&mut alice).await else {
            panic!("{n}")
        };
        assert_eq!(comments[0].resolved, resolved);
    }
    // The next is refused with the cap's message, and nothing goes to her.
    let refused = review(&mut bob, &resolve(1, true)).await;
    assert_eq!(refused, past_the_cap("resolve"));
    assert_eq!(
        quiet_for(&mut alice, Duration::from_millis(300)).await,
        Err(())
    );
    // The owner is not capped (D29.10: per teammate).
    for n in 0..COMMENTS_MOST + 1 {
        let resolved = n.is_multiple_of(2);
        let Control::Comments { comments, .. } = review(&mut alice, &resolve(1, resolved)).await
        else {
            panic!("{n}")
        };
        assert_eq!(comments[0].resolved, resolved);
    }
    let Control::Comments { comments, .. } = review(&mut alice, &delete(1)).await else {
        panic!()
    };
    assert_eq!(comments, []);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewers_burst_of_resolves_on_a_long_list_reaches_the_owner_at_most_30_times() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    // About 1 MiB of comments, hers: 64 of 4,000 four-byte characters.
    let read = |file: &str| std::fs::read(std::path::Path::new(&shared_repo).join(file)).map(Some);
    for n in 0..64 {
        let add = crate::comments::Request::Add {
            file: "a.txt".into(),
            lines: (1, 1),
            body: format!("{n:02} {}", "\u{1F41D}".repeat(4000 - 3)),
            author: crate::comments::Author {
                login: "alice".into(),
                name: None,
            },
            ms: 1,
        };
        state
            .comments
            .handle_changed(&shared_repo, &read, add)
            .unwrap();
    }
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    // She reads all the while: the lists she is sent, until as many as his changes counted
    // (known once his burst is answered) and a quiet moment.
    let (counted, mut changes) = tokio::sync::oneshot::channel::<usize>();
    let read = tokio::spawn(async move {
        let (mut sizes, mut most) = (Vec::new(), None);
        loop {
            let wait = match most.is_some_and(|most| sizes.len() >= most) {
                false => Duration::from_secs(30),
                true => Duration::from_millis(500),
            };
            tokio::select! {
                changed = &mut changes, if most.is_none() => most = Some(changed.unwrap()),
                frame = tokio::time::timeout(wait, alice.0.next()) => {
                    let Ok(frame) = frame else { break };
                    let frame = frame.unwrap().unwrap();
                    if matches!(frame.to_control(), Ok(Control::Comments { .. })) {
                        sizes.push(frame.payload.len());
                    }
                }
            }
        }
        (sizes, alice)
    });
    // He keeps 16 resolves and reopens at work, 200 in all.
    let resolve = |n: usize| Control::ResolveComment {
        path: shared_repo.clone(),
        id: 1,
        resolved: n.is_multiple_of(2),
    };
    for n in 0..IN_FLIGHT {
        bob.1.send(Frame::control(0, &resolve(n))).await.unwrap();
    }
    let (mut sent, mut answered) = (IN_FLIGHT, 0);
    let past = [past_the_cap("resolve"), past_the_cap("reopen")];
    while answered < 200 {
        match next(&mut bob).await {
            Control::Comments { .. } | Control::Busy { .. } => {}
            Control::Error { message } => {
                assert!(past.contains(&refusal(&message)), "{message}");
            }
            _ => continue,
        }
        answered += 1;
        if sent < 200 {
            bob.1.send(Frame::control(0, &resolve(sent))).await.unwrap();
            sent += 1;
        }
    }
    // His changes the cap counted: at most 30 (and the first resolve that ran changed the
    // list), but not always 30 (32.8i2): of his 200, one answered busy (16 at work) or that
    // changed nothing (two at work at once that asked the same) is spent, and one refused
    // while a counted request still at work was to change nothing would have fit.
    let changed = lock(&state.share.written).get("bob").map_or(0, Vec::len);
    assert!((1..=COMMENTS_MOST).contains(&changed), "{changed}");
    counted.send(changed).unwrap();
    // She got a list of about 1 MB for each, not 200 (or as many as 16 at work let through);
    // the rest of his were refused past the cap, or changed nothing and were his alone. The
    // 30 can still come within a second (a release build sends them in under 0.1 s): more
    // than a remote app takes a second (16 MiB); that part of R32.5.4 waits for the human
    // (32.8i's note).
    let (sizes, mut alice) = read.await.unwrap();
    assert_eq!(sizes.len(), changed);
    assert!(sizes.iter().all(|size| *size > 1_000_000), "{sizes:?}");
    // Her link is up and served; she is not capped.
    let resolve = resolve(0);
    let Control::Comments { comments, .. } = review(&mut alice, &resolve).await else {
        panic!()
    };
    assert_eq!(comments.len(), 64);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_whose_marks_cannot_be_dropped_still_leaves_the_list() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _repo) = alice_and_bob(tmp.path());
    // The marks file cannot be written: a folder stands where it would be.
    std::fs::create_dir(tmp.path().join("seen.json")).unwrap();
    assert!(state.seen.forget_guest("bob").is_err());
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![])
    };
    let answer = tokio::task::block_in_place(|| state.set_sharing(sharing));
    let Control::Sharing { sharing, .. } = answer else {
        panic!("{answer:?}")
    };
    assert!(sharing.people.is_empty());
    assert!(state.share.store.guest("bob").is_none());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_comment_request_that_changes_nothing_is_answered_to_its_asker_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let unknown = Control::DeleteComment {
        path: shared_repo.clone(),
        id: 9,
    };
    let answer = review(&mut bob, &unknown).await;
    assert_eq!(rights(&answer), []);
    let quiet = quiet_for(&mut alice, Duration::from_millis(200)).await;
    assert!(quiet.is_err(), "{quiet:?}");
    // A change goes to everyone.
    let add = Control::AddComment {
        path: shared_repo.clone(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: "by bob".into(),
    };
    assert_eq!(rights(&review(&mut bob, &add).await).len(), 1);
    assert_eq!(rights(&until(&mut alice, reviewed).await).len(), 1);
    state.end_sharing();
}

/// The items of the next `mentions` `client` gets: each mention's comment, author, place and
/// whether it was read.
async fn mentions_of(client: &mut Client) -> Vec<(u64, String, String, u32, bool)> {
    let message = until(client, |m| matches!(m, Control::Mentions { .. })).await;
    let Control::Mentions { items } = message else {
        unreachable!()
    };
    (items.into_iter())
        .map(|m| (m.comment, m.by, m.file, m.line, m.read))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mention_reaches_its_person_live_and_at_welcome_and_follows_the_comment() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let add = |body: &str| Control::AddComment {
        path: shared_repo.clone(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: body.into(),
    };
    let edit = |id, body: &str| Control::EditComment {
        path: shared_repo.clone(),
        id,
        body: body.into(),
    };
    let alices = |line| (1, "alice".to_owned(), "a.txt".to_owned(), line, false);
    // Alice names bob: his apps are told; she is not (no one named her).
    review(&mut alice, &add("@bob, a look?")).await;
    assert_eq!(mentions_of(&mut bob).await, [alices(1)]);
    // He names her back; naming himself is nothing.
    review(&mut bob, &add("@alice yes, @bob here")).await;
    let hers = mentions_of(&mut alice).await;
    assert_eq!(hers, [(2, "bob".to_owned(), "a.txt".to_owned(), 1, false)]);
    // Read: his apps are told so.
    let id = state.mentions.list("bob")[0].id.clone();
    bob.1
        .send(Frame::control(0, &Control::ReadMention { id: id.clone() }))
        .await
        .unwrap();
    let read = mentions_of(&mut bob).await;
    assert_eq!(read, [(1, "alice".to_owned(), "a.txt".to_owned(), 1, true)]);
    // An edit that no longer names him takes it away; one naming him again gives a new one.
    review(&mut alice, &edit(1, "no one")).await;
    assert_eq!(mentions_of(&mut bob).await, []);
    review(&mut alice, &edit(1, "@bob again")).await;
    assert_eq!(mentions_of(&mut bob).await, [alices(1)]);
    // A second app of his is sent them right after its welcome, after the shared space.
    let (mut second, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut second).await;
    assert_eq!(mentions_of(&mut second).await, [alices(1)]);
    // The comment deleted, its mention goes.
    let delete = Control::DeleteComment {
        path: shared_repo.clone(),
        id: 1,
    };
    review(&mut alice, &delete).await;
    assert_eq!(mentions_of(&mut bob).await, []);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn mentions_are_of_shared_spaces_and_listed_people_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    // Only a shared space's comments mention anyone: the owner and the people on the list.
    let elsewhere = crate::paths::canonical(tmp.path())
        .unwrap()
        .display()
        .to_string();
    assert_eq!(state.mentionable(&elsewhere), None);
    let people = state.mentionable(&shared_repo).unwrap();
    let alice = ("alice".to_owned(), String::new());
    assert_eq!(people, [("bob".to_owned(), String::new()), alice]);
    let named = |id| crate::mentions::Commented {
        worktree: &shared_repo,
        id,
        file: "a.txt",
        line: 1,
        by: "alice",
        ms: 1,
    };
    let bob = ["bob".to_owned()];
    state.mentions.set(&named(1), &bob).unwrap();
    // The space shared no more: the mention goes.
    let sharing = |spaces: Vec<String>, people| Sharing {
        spaces,
        ..on(people)
    };
    let viewer = |login| person(login, ShareRole::Viewer);
    let unshared = sharing(vec![], vec![viewer("bob")]);
    tokio::task::block_in_place(|| state.set_sharing(unshared));
    assert!(state.mentions.list("bob").is_empty());
    // Bob taken off the list: his go.
    let shared = vec![crate::spaces::DEFAULT_ID.to_owned()];
    tokio::task::block_in_place(|| state.set_sharing(sharing(shared.clone(), vec![viewer("bob")])));
    state.mentions.set(&named(1), &bob).unwrap();
    let carol = sharing(shared.clone(), vec![viewer("carol")]);
    tokio::task::block_in_place(|| state.set_sharing(carol));
    assert!(state.mentions.list("bob").is_empty());
    // The worktree forgotten: its mentions go.
    state
        .mentions
        .set(&named(2), &["carol".to_owned()])
        .unwrap();
    state.forget_comments(std::slice::from_ref(&shared_repo));
    assert!(state.mentions.list("carol").is_empty());
    state.end_sharing();
}

/// `client` gets nothing within 200 ms, but `presence` (29.15's).
async fn nothing_more(client: &mut Client) {
    let next = quiet_for(client, Duration::from_millis(200)).await;
    assert!(next.is_err(), "{next:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn mentions_that_cannot_be_saved_change_nothing_and_a_read_of_none_says_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    // Kept before he connects, so his welcome lists it: set after, it would race the welcome's
    // read of his mentions (sent after the shared space), and a late one would be sent him.
    state
        .mentions
        .set(&named_by(&shared_repo, 1), &["bob".to_owned()])
        .unwrap();
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    // The last of his welcome: nothing more of it can come after.
    let unread = (1, "alice".to_owned(), "a.txt".to_owned(), 1, false);
    assert_eq!(mentions_of(&mut bob).await, [unread]);
    let id = state.mentions.list("bob")[0].id.clone();
    let read = |id: &str| Frame::control(0, &Control::ReadMention { id: id.into() });
    // Not one of his: nothing.
    bob.1.send(read("99")).await.unwrap();
    nothing_more(&mut bob).await;
    // The file cannot be written: a folder stands where it would be. Nothing changes.
    let file = tmp.path().join("mentions.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    bob.1.send(read(&id)).await.unwrap();
    nothing_more(&mut bob).await;
    assert!(!state.mentions.list("bob")[0].read);
    let add = Control::AddComment {
        path: shared_repo.clone(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: "@alice see".into(),
    };
    review(&mut bob, &add).await;
    assert!(state.mentions.list("alice").is_empty());
    tokio::task::block_in_place(|| state.forget_people(&["bob".to_owned()]));
    assert_eq!(state.mentions.list("bob").len(), 1);
    // Once it can be written again, his go.
    std::fs::remove_dir(&file).unwrap();
    tokio::task::block_in_place(|| state.forget_people(&["bob".to_owned()]));
    assert!(state.mentions.list("bob").is_empty());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn mentions_are_kept_with_the_comment_and_only_a_shared_spaces_reach_a_teammate() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    // An unshared space's repository of alice's.
    let env = hive_protocol::SpaceEnv::default();
    state
        .projects
        .change_spaces(|s| s.create("Own", env))
        .unwrap();
    let own = repo(tmp.path(), "own");
    std::fs::write(std::path::Path::new(&own).join("a.txt"), "hello\n").unwrap();
    state.projects.add(&own).unwrap();
    let mut alice = owner(&state).await;
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    let add = |path: &str, body: &str| Control::AddComment {
        path: path.into(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: body.into(),
    };
    // Kept with the comment, before its answer: no later request can come between.
    review(&mut bob, &add(&shared_repo, "@alice see")).await;
    assert_eq!(state.mentions.list("alice").len(), 1);
    assert_eq!(mentions_of(&mut alice).await.len(), 1);
    // In the unshared repository, naming bob mentions no one, and nothing is sent.
    review(&mut alice, &add(&own, "@bob see")).await;
    assert!(state.mentions.list("bob").is_empty());
    nothing_more(&mut bob).await;
    // Bob reading alice's mention by its id: nothing, for anyone.
    let hers = state.mentions.list("alice")[0].id.clone();
    let read = Control::ReadMention { id: hers };
    bob.1.send(Frame::control(0, &read)).await.unwrap();
    nothing_more(&mut bob).await;
    nothing_more(&mut alice).await;
    assert!(!state.mentions.list("alice")[0].read);
    // Even one kept of an unshared worktree (a race with an unsharing) never reaches him.
    let named = |worktree, id| crate::mentions::Commented {
        worktree,
        id,
        file: "a.txt",
        line: 1,
        by: "alice",
        ms: 1,
    };
    let bobs = ["bob".to_owned()];
    state.mentions.set(&named(&own, 9), &bobs).unwrap();
    state.mentions.set(&named(&shared_repo, 8), &bobs).unwrap();
    let (mut second, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut second).await;
    let sent = mentions_of(&mut second).await;
    assert_eq!(
        sent,
        [(8, "alice".to_owned(), "a.txt".to_owned(), 1, false)]
    );
    // The owner's own are all hers, wherever they are.
    let hers = ["alice".to_owned()];
    state.mentions.set(&named(&own, 7), &hers).unwrap();
    let mut alice2 = owner(&state).await;
    let all = mentions_of(&mut alice2).await;
    assert_eq!(all.iter().map(|m| m.0).collect::<Vec<_>>(), [1, 7]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_removed_takes_its_mentions_and_a_restart_keeps_the_others() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    for (name, branch) in [("linked", "fix"), ("kept", "keep")] {
        let at = tmp.path().join(name).display().to_string();
        git(&shared_repo, &["worktree", "add", "-q", "-b", branch, &at]);
    }
    // Listed again, as the watch of its repository would.
    state.projects.forget();
    let project = state.projects.followed(&shared_repo).unwrap();
    let linked = |name: &str| {
        let found = project.worktrees.iter().find(|w| w.path.ends_with(name));
        found.unwrap().path.clone()
    };
    let (path, kept) = (linked("/linked"), linked("/kept"));
    for at in [&path, &kept] {
        std::fs::write(std::path::Path::new(at).join("a.txt"), "hello\n").unwrap();
    }
    let mut alice = owner(&state).await;
    let add = |path: &str| Control::AddComment {
        path: path.into(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: "@bob see".into(),
    };
    review(&mut alice, &add(&path)).await;
    review(&mut alice, &add(&shared_repo)).await;
    review(&mut alice, &add(&kept)).await;
    assert_eq!(state.mentions.list("bob").len(), 3);
    let remove = Control::RemoveWorktree {
        path: path.clone(),
        force: true,
    };
    alice.1.send(Frame::control(0, &remove)).await.unwrap();
    until(&mut alice, |m| matches!(m, Control::WorktreeRemoved { .. })).await;
    let left: Vec<String> = (state.mentions.list("bob").into_iter())
        .map(|m| m.worktree)
        .collect();
    assert_eq!(left, [shared_repo.clone(), kept.clone()]);
    // Another run of the service over the same files: the shared repository's and its linked
    // worktree's are kept.
    drop(alice);
    state.end_sharing();
    drop(state);
    std::fs::remove_dir_all(tmp.path().join("tmp")).unwrap();
    let again = shared(tmp.path(), &[(me(), "bob")]);
    let mut again = Arc::into_inner(again).unwrap();
    again.share.owner = "alice".into();
    let again = Arc::new(again);
    again.apply_sharing();
    let left: Vec<String> = (again.mentions.list("bob").into_iter())
        .map(|m| m.worktree)
        .collect();
    assert_eq!(left, [shared_repo.clone(), kept.clone()]);
    // A repository that cannot be listed for a moment keeps its mentions; a person taken off
    // the list still loses theirs.
    let git_dir = std::path::Path::new(&shared_repo).join(".git");
    let away = tmp.path().join("git-away");
    std::fs::rename(&git_dir, &away).unwrap();
    again.projects.forget();
    let listed = again.projects.list();
    assert!(listed.iter().any(|p| p.error.is_some()), "{listed:?}");
    again
        .mentions
        .set(&named_by(&kept, 9), &["carol".to_owned()])
        .unwrap();
    again.apply_sharing();
    assert_eq!(again.mentions.list("bob").len(), 2);
    assert!(again.mentions.list("carol").is_empty());
    std::fs::rename(&away, &git_dir).unwrap();
    again.end_sharing();
}

/// A mention of the comment `id` of `worktree`, by alice.
fn named_by(worktree: &str, id: u64) -> crate::mentions::Commented<'_> {
    crate::mentions::Commented {
        worktree,
        id,
        file: "a.txt",
        line: 1,
        by: "alice",
        ms: 1,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reloaded_ui_gets_its_mentions_again_on_resync() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    // Kept before they connect, so each welcome lists them and is read whole first: set after,
    // a late welcome could send them, and its frame be taken for the resync's answer.
    for login in ["alice", "bob"] {
        let id = if login == "alice" { 1 } else { 2 };
        state
            .mentions
            .set(&named_by(&shared_repo, id), &[login.to_owned()])
            .unwrap();
    }
    let hers = [(1, "alice".to_owned(), "a.txt".to_owned(), 1, false)];
    let his = [(2, "alice".to_owned(), "a.txt".to_owned(), 1, false)];
    let mut alice = owner(&state).await;
    assert_eq!(mentions_of(&mut alice).await, hers);
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    assert_eq!(mentions_of(&mut bob).await, his);
    // A reload replays the welcome (the app clears its list) then asks again: each is sent its own.
    let resync = Frame::control(0, &Control::Resync);
    alice.1.send(resync.clone()).await.unwrap();
    assert_eq!(mentions_of(&mut alice).await, hers);
    bob.1.send(resync).await.unwrap();
    assert_eq!(mentions_of(&mut bob).await, his);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_the_sharing_list_keeps_the_owners_and_the_listed_peoples_mentions() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo) = alice_and_bob(tmp.path());
    let named = |id| crate::mentions::Commented {
        worktree: &shared_repo,
        id,
        file: "a.txt",
        line: 1,
        by: "bob",
        ms: 1,
    };
    for (id, login) in [(1, "alice"), (2, "bob"), (3, "carol")] {
        state.mentions.set(&named(id), &[login.to_owned()]).unwrap();
    }
    // The list as it was: the owner's and bob's stay, carol (not on it) loses hers.
    tokio::task::block_in_place(|| state.apply_sharing());
    let counts = ["alice", "bob", "carol"].map(|login| state.mentions.list(login).len());
    assert_eq!(counts, [1, 1, 0]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owners_init_git_of_a_project_that_is_no_folder_one_is_answered_with_why() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let mut alice = owner(&state).await;
    let init = Control::InitGit {
        id: shared_repo.clone(),
    };
    alice.1.send(Frame::control(0, &init)).await.unwrap();
    let refused = Control::Error {
        message: format!("{shared_repo} is not a folder project"),
    };
    while next(&mut alice).await != refused {}
    state.end_sharing();
}

/// The changes count of the first worktree of `projects`' only project.
fn changes_shown(message: &Control) -> Option<u64> {
    let Control::Projects { projects } = message else {
        panic!("{message:?}")
    };
    let [project] = projects.as_slice() else {
        panic!("{projects:?}")
    };
    project.worktrees[0].status.as_ref().map(|s| s.changes)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_project_list_reads_the_health_of_its_selected_space_not_every_shared_one() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    commit(&shared_repo, "one");
    commit(&own, "one");
    // Both spaces shared; he joins on the first, `default`.
    let both = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into(), space_id(&state, "Own")],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(both).unwrap();
    state.apply_sharing();
    let (mut bob, _) = hello(&state, app()).await;
    assert!(matches!(next(&mut bob).await, Control::Spaces { .. }));
    assert!(matches!(next(&mut bob).await, Control::Projects { .. }));
    let read: Vec<String> = lock(&state.share.health).keys().cloned().collect();
    assert_eq!(read, std::slice::from_ref(&shared_repo));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_project_lists_read_the_health_of_its_space_only_and_at_most_once_in_a_while() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, own) = two_spaces(tmp.path());
    commit(&shared_repo, "one");
    commit(&own, "one");
    let (mut bob, _) = hello(&state, app()).await;
    assert!(matches!(next(&mut bob).await, Control::Spaces { .. }));
    assert_eq!(changes_shown(&next(&mut bob).await), Some(0));
    // Only his space's worktree was read: never the owner's current space's (29.18).
    let read: Vec<String> = lock(&state.share.health).keys().cloned().collect();
    assert_eq!(read, std::slice::from_ref(&shared_repo));
    // Asked again and again within `HEALTH_KEPT`: what was read then, no git run.
    std::fs::write(std::path::Path::new(&shared_repo).join("new.txt"), "x\n").unwrap();
    for _ in 0..3 {
        bob.1
            .send(Frame::control(0, &Control::ListProjects))
            .await
            .unwrap();
        assert!(matches!(next(&mut bob).await, Control::Spaces { .. }));
        assert_eq!(changes_shown(&next(&mut bob).await), Some(0));
    }
    // A status sent to the apps meanwhile is what his list gives from then on; the owner's
    // other worktrees' are not kept.
    for path in [&shared_repo, &own] {
        let status = Control::WorktreeStatus {
            path: path.clone(),
            status: None,
        };
        state.to_app(0, &status).await;
    }
    bob.1
        .send(Frame::control(0, &Control::ListProjects))
        .await
        .unwrap();
    while !matches!(next(&mut bob).await, Control::Spaces { .. }) {}
    assert_eq!(changes_shown(&next(&mut bob).await), None);
    assert_eq!(lock(&state.share.health).len(), 1);
    // Past it, read again; and only what was read within it is kept.
    let mut projects = state.projects.list();
    projects.retain(|p| p.id == shared_repo);
    let later = Instant::now() + HEALTH_KEPT;
    state.share.health(projects.iter_mut().collect(), later);
    let fresh = Control::Projects {
        projects: projects.clone(),
    };
    assert_eq!(changes_shown(&fresh), Some(1));
    let just = later + HEALTH_KEPT - Duration::from_millis(1);
    state.share.health(Vec::new(), just);
    assert_eq!(lock(&state.share.health).len(), 1);
    state.share.health(Vec::new(), later + HEALTH_KEPT);
    assert!(lock(&state.share.health).is_empty());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_with_health_notes_its_statuses_as_sent_only_when_every_app_gets_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _shared_repo, own) = two_spaces(tmp.path());
    commit(&own, "one");
    let status = |reply: &Control| {
        let Control::Projects { projects } = reply else {
            panic!("{reply:?}")
        };
        let own = projects.iter().find(|p| p.id == own).unwrap();
        own.worktrees[0].status.clone()
    };
    // The owner's current space's project gets its status; noted as sent only for every app.
    for all in [false, true] {
        let mut reply = Control::Projects {
            projects: state.projects.list(),
        };
        state.with_health(&mut reply, all);
        let filled = status(&reply);
        assert!(filled.is_some());
        assert_eq!(state.sent().changed(&own, &filled), !all, "{all}");
    }
    state.end_sharing();
}

/// What `typed` holds now.
fn typed_now(typed: &mut crate::terminal::Typed) -> Vec<String> {
    let mut all = Vec::new();
    while let Ok(input) = typed.try_recv() {
        all.push(match input {
            crate::terminal::Input::Data(data) => String::from_utf8_lossy(&data).into_owned(),
            crate::terminal::Input::Resize { cols, rows } => format!("{cols}x{rows}"),
        });
    }
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn input_its_program_does_not_read_is_refused_past_one_frame_whoever_drives() {
    use crate::terminal::{INPUT_CAP, INPUT_REFUSED, Input};
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let (mut typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let (bob, mut to_bob, _bob_out) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    // The program reads nothing: the owner's typing goes up to one frame, and nothing typed or a
    // resize adds nothing to what is held...
    state.input(&alice, 1, Input::Data(vec![b'x'; INPUT_CAP].into()));
    state.input(&alice, 1, Input::Data("".into()));
    state.resize(&alice, 1, (90, 20)).await;
    assert!(drained_frames(&mut to_alice).0.is_empty());
    // ...and past it is refused, her app told on that terminal's channel.
    state.input(&alice, 1, Input::Data("z".into()));
    let refused = Control::Error {
        message: INPUT_REFUSED.into(),
    };
    assert_eq!(drained_frames(&mut to_alice).0, [(1, refused.clone())]);
    // A teammate allowed to type in it, driving it now, is refused the same.
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    drained_frames(&mut to_bob);
    state.input(&bob, 3, Input::Data("rm -rf /".into()));
    assert_eq!(drained_frames(&mut to_bob).0, [(3, refused)]);
    // His app paces its output now (32.8p): what his writer writes of it is counted down.
    assert!(output.send(b"more").await);
    assert_eq!(output.queue().queued(), 4);
    bob.spectating.written(3, 4);
    assert_eq!(output.queue().queued(), 0);
    // The service holds what was taken, one frame, and nothing else.
    let mut queued = Vec::new();
    while let Ok(input) = typed.try_recv() {
        if let Input::Data(bytes) = input {
            queued.extend_from_slice(&bytes);
        }
    }
    assert_eq!(queued.len(), INPUT_CAP);
    assert!(queued.iter().all(|&b| b == b'x'));
    state.end_sharing();
}

/// The `driving` (who, and whether it is this app) among `controls`, on `channel`.
fn driving_on(controls: &[(u32, Control)], channel: u32) -> Vec<(String, bool)> {
    let on = controls.iter().filter(|(c, _)| *c == channel);
    on.filter_map(|(_, m)| match m {
        Control::Driving { driver, you, .. } => Some((driver.clone(), *you)),
        _ => None,
    })
    .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_driver_hands_a_terminal_over_and_its_driver_opener_or_owner_takes_it_back() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, mut alice_out) = super::super::test_app(&state, None);
    let (mut typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let (bob, mut to_bob, mut bob_out) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    let alice_login = state.owner_author().login;
    // Bob watches it: told alice drives; his keys and size never reach it.
    state.watch(&bob, 3, (5, 0)).await;
    let told = drained_frames(&mut to_bob).0;
    assert_eq!(driving_on(&told, 3), [(alice_login.clone(), false)]);
    state.input(&bob, 3, crate::terminal::Input::Data("rm -rf /".into()));
    state.resize(&bob, 3, (10, 5)).await;
    assert!(typed_now(&mut typed).is_empty());
    // Only alice's driver hands it over, and only to a Collaborator watching it.
    state.hand_over(&bob, 3, ("bob".into(), None)).await;
    let refused = Control::Error {
        message: "only its driver hands terminal 5 over".into(),
    };
    assert_eq!(drained_frames(&mut to_bob).0, [(3, refused)]);
    state.hand_over(&alice, 1, ("carol".into(), None)).await;
    let nobody = Control::Error {
        message: "carol is no Collaborator watching terminal 5".into(),
    };
    assert!(drained_frames(&mut to_alice).0.contains(&(1, nobody)));
    // He asks; alice's app is told, once within 10 s.
    state.ask_to_drive(&bob, 3);
    state.ask_to_drive(&bob, 3);
    let asked = Control::DriveAsked {
        terminal: 5,
        by: "bob".into(),
        by_name: "Bob".into(),
        app: None,
    };
    assert_eq!(drained_frames(&mut to_alice).0, [(1, asked)]);
    let again = Control::Error {
        message: "you asked to drive terminal 5 already".into(),
    };
    assert_eq!(drained_frames(&mut to_bob).0, [(3, again)]);
    // Handed over: he drives, at his size once he says it, and his app paces it; alice watches.
    assert!(output.send(b"before").await);
    output.ack(u32::MAX);
    drained_frames(&mut alice_out);
    drained_frames(&mut bob_out);
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    assert_eq!(
        driving_on(&drained_frames(&mut to_bob).0, 3),
        [("bob".into(), true)]
    );
    let alice_told = drained_frames(&mut to_alice).0;
    assert_eq!(driving_on(&alice_told, 1), [("bob".into(), false)]);
    assert_eq!(state.listed()[&5].driver_name, "Bob");
    state.input(&alice, 1, crate::terminal::Input::Data("mine".into()));
    state.input(&bob, 3, crate::terminal::Input::Data("ls\r".into()));
    state.resize(&bob, 3, (100, 30)).await;
    assert_eq!(typed_now(&mut typed), ["ls\r", "100x30"]);
    // Alice, watching her own terminal, is told its size is his now; he, who said it, is not.
    let sized = driving_on(&drained_frames(&mut to_alice).0, 1);
    assert_eq!(sized, [("bob".into(), false)]);
    assert!(driving_on(&drained_frames(&mut to_bob).0, 3).is_empty());
    assert!(output.send(b"after").await);
    assert_eq!(drained_frames(&mut bob_out).1, b"after");
    assert_eq!(drained_frames(&mut alice_out).1, b"after");
    // Alice, its opener, takes it back at once.
    state.take_back(&alice, 1).await;
    // Hers again, she no longer only watches it.
    assert!(alice.spectating.owned().is_empty());
    assert_eq!(
        driving_on(&drained_frames(&mut to_alice).0, 1),
        [(alice_login.clone(), true)]
    );
    state.input(&bob, 3, crate::terminal::Input::Data("x".into()));
    state.input(&alice, 1, crate::terminal::Input::Data("y".into()));
    assert_eq!(typed_now(&mut typed), ["y"]);
    // Handed over again, its driver gives it back; then, handed over, his unwatch does.
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    state.take_back(&bob, 3).await;
    assert!(state.drives(&alice, 5));
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    state.unwatch(&bob, 3).await;
    assert!(state.drives(&alice, 5));
    // A Viewer may not take it back, nor anyone neither driving, opening it nor the owner.
    let viewer = ShareRole::Viewer;
    let (carol, mut to_carol, _) = super::super::test_guest(&state, viewer, None);
    carol.sent_worktree(&shared_repo);
    state.watch(&carol, 4, (5, 0)).await;
    drained_frames(&mut to_carol);
    state.take_back(&carol, 4).await;
    let not_hers = Control::Error {
        message: "only its driver, its opener or the owner takes terminal 5 back".into(),
    };
    assert_eq!(drained_frames(&mut to_carol).0, [(4, not_hers)]);
    state.end_sharing();
}

/// `work` on a thread of its own, in this runtime: its answer, sent when it is done. A hang
/// fails the test that waits for it ([`answer_in_time`]), its thread left behind, instead of
/// hanging the suite.
fn on_a_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> std::sync::mpsc::Receiver<T> {
    let (answer, answered) = std::sync::mpsc::channel();
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let _entered = runtime.enter();
        let _ = answer.send(work());
    });
    answered
}

/// What [`on_a_thread`]'s work answered, within 5 s.
fn answer_in_time<T: std::fmt::Debug>(answered: &std::sync::mpsc::Receiver<T>) -> T {
    let answer = tokio::task::block_in_place(|| answered.recv_timeout(Duration::from_secs(5)));
    answer.expect("answered in time")
}

/// The group of the open shared socket.
fn open_group(state: &State) -> Option<String> {
    let open = lock(&state.share.open);
    open.as_ref().map(|open| open.group.clone())
}

/// R32.5.5 (32.14): a new group with the space a teammate drives a handed-over terminal in
/// unshared, in one save, gives it back to its opener, who is told so, and opens the socket for
/// the new group, in time: it never locks the shared socket's state again on the thread that
/// holds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_group_unsharing_the_space_a_teammate_drives_in_gives_the_terminal_back_in_time() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared_by(tmp.path(), "alice", "bob");
    let shared_repo = repo(tmp.path(), "shared");
    state.projects.add(&shared_repo).unwrap();
    let collaborator = ShareRole::Collaborator;
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("bob", collaborator)])
    };
    state.share.store.set(sharing).unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let (_typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (bob, _to_bob, _bob_out) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    assert!(state.drives(&bob, 5));
    drained_frames(&mut to_alice);
    // The group `crew` and no space, in one save.
    let regroup = Sharing {
        group: "crew".into(),
        ..on(vec![person("bob", collaborator)])
    };
    let applying = state.clone();
    let reply = answer_in_time(&on_a_thread(move || applying.set_sharing(regroup)));
    assert!(matches!(reply, Control::Sharing { .. }), "{reply:?}");
    // Back to alice, its opener, and her app is told; the socket is open for `crew`.
    assert!(state.drives(&alice, 5));
    assert!(!state.drives(&bob, 5));
    let owner = state.owner_author().login;
    let told = driving_on(&drained_frames(&mut to_alice).0, 1);
    assert!(told.contains(&(owner, true)), "{told:?}");
    assert_eq!(open_group(&state).as_deref(), Some("crew"));
    state.end_sharing();
}

/// 32.19: sharing turned off entirely while a teammate drives a handed-over terminal gives it
/// back to its opener, who is told it drives again, as a group change tells it.
#[tokio::test(flavor = "multi_thread")]
async fn sharing_turned_off_tells_the_opener_it_drives_again() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared_by(tmp.path(), "alice", "bob");
    let shared_repo = repo(tmp.path(), "shared");
    state.projects.add(&shared_repo).unwrap();
    let collaborator = ShareRole::Collaborator;
    state.share.store.set(bob_as(collaborator)).unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let (_typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (bob, _to_bob, _bob_out) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    assert!(state.drives(&bob, 5));
    drained_frames(&mut to_alice);
    let off = Sharing {
        on: false,
        ..bob_as(collaborator)
    };
    let applying = state.clone();
    let reply = answer_in_time(&on_a_thread(move || applying.set_sharing(off)));
    assert!(matches!(reply, Control::Sharing { .. }), "{reply:?}");
    assert!(!state.shared());
    assert!(state.drives(&alice, 5));
    let owner = state.owner_author().login;
    let told = driving_on(&drained_frames(&mut to_alice).0, 1);
    assert_eq!(told, [(owner, true)]);
    state.end_sharing();
}

/// The host's users as [`fake`]'s, whose group lookup, once armed, waits until let go: an
/// apply held between the old socket's close and the new one's opening.
struct Gated {
    fake: sharing::Fake,
    armed: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}

impl Gated {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            fake: fake(&[(me(), "bob")]),
            armed: Mutex::default(),
        })
    }

    /// The next lookup waits: told when it is reached, and what lets it go.
    fn arm(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (reached, reaching) = std::sync::mpsc::channel();
        let (go, going) = std::sync::mpsc::channel();
        *lock(&self.armed) = Some((reached, going));
        (reaching, go)
    }
}

impl Users for Gated {
    fn name(&self, uid: u32) -> Option<String> {
        self.fake.name(uid)
    }
    fn uid(&self, name: &str) -> Option<u32> {
        self.fake.uid(name)
    }
    fn groups(&self) -> Vec<(u32, String)> {
        let armed = lock(&self.armed).take();
        if let Some((reached, going)) = armed {
            let _ = reached.send(());
            let _ = going.recv_timeout(Duration::from_secs(10));
        }
        self.fake.groups()
    }
}

/// A service in `dir` whose users are `gated`, shared with bob, a Collaborator, for the group
/// `team`, no space shared.
fn gated_share(dir: &std::path::Path, gated: &Arc<Gated>) -> Arc<State> {
    let state = shared_with(dir, gated.clone());
    let sharing = on(vec![person("bob", ShareRole::Collaborator)]);
    state.share.store.set(sharing).unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    state
}

/// The group in the Sharing settings is now `group`, applied on a thread of its own.
fn regroup(state: &Arc<State>, group: &str) -> std::sync::mpsc::Receiver<()> {
    let sharing = Sharing {
        group: group.into(),
        ..state.share.store.get()
    };
    state.share.store.set(sharing).unwrap();
    let applying = state.clone();
    on_a_thread(move || applying.apply_sharing())
}

/// 32.14: while the group changes, from the old socket's close to the new one's opening, the
/// service is shared, as when its callers waited for the new socket: a terminal opened then
/// can be watched.
#[tokio::test(flavor = "multi_thread")]
async fn while_the_group_changes_the_service_is_shared_and_a_terminal_opened_then_rings() {
    let tmp = tempfile::tempdir().unwrap();
    let gated = Gated::new();
    let state = gated_share(tmp.path(), &gated);
    let shared_repo = repo(tmp.path(), "shared");
    state.projects.add(&shared_repo).unwrap();
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (reached, go) = gated.arm();
    let applied = regroup(&state, "crew");
    answer_in_time(&reached);
    assert_eq!(open_group(&state), None);
    assert!(state.shared());
    state.open(&alice, 4, &shared_repo, (80, 24), None).await;
    let rings: Vec<bool> = (state.inputs().values())
        .map(|(_, output)| output.has_ring())
        .collect();
    assert_eq!(rings, [true]);
    go.send(()).unwrap();
    answer_in_time(&applied);
    assert_eq!(open_group(&state).as_deref(), Some("crew"));
    assert!(state.shared());
    state.close_terminal(&alice, 4).await;
    // A group this process is not in: nothing opens, and the service is not shared.
    answer_in_time(&regroup(&state, "gone"));
    assert_eq!(open_group(&state), None);
    assert!(!state.shared());
    state.end_sharing();
}

/// 32.14: another apply, and the end of sharing, wait for a group change under way: one new
/// opening only, and the end closes the one it opened.
#[tokio::test(flavor = "multi_thread")]
async fn an_apply_and_the_end_of_sharing_wait_for_a_group_change_under_way() {
    let tmp = tempfile::tempdir().unwrap();
    let gated = Gated::new();
    let state = gated_share(tmp.path(), &gated);
    let openings = || state.share.generation.load(Ordering::SeqCst);
    let before = openings();
    let (reached, go) = gated.arm();
    let first = regroup(&state, "crew");
    answer_in_time(&reached);
    let applying = state.clone();
    let second = on_a_thread(move || applying.apply_sharing());
    // Time for it to reach the lock: never a failure when it is late.
    tokio::time::sleep(Duration::from_millis(100)).await;
    go.send(()).unwrap();
    answer_in_time(&first);
    answer_in_time(&second);
    assert_eq!(openings(), before + 1);
    assert_eq!(open_group(&state).as_deref(), Some("crew"));
    // The end while the group changes again: nothing left open.
    let (reached, go) = gated.arm();
    let applied = regroup(&state, "team");
    answer_in_time(&reached);
    let ending = state.clone();
    let ended = on_a_thread(move || ending.end_sharing());
    tokio::time::sleep(Duration::from_millis(100)).await;
    go.send(()).unwrap();
    answer_in_time(&applied);
    answer_in_time(&ended);
    assert_eq!(open_group(&state), None);
    assert!(!socket(&state).exists());
}

/// 32.14: a service changing between two groups it can share with is shared to anyone who asks
/// meanwhile, however the asking falls between the old socket's close and the new one's
/// opening (one apply after another while another thread asks again and again).
#[tokio::test(flavor = "multi_thread")]
async fn a_service_moving_between_two_groups_is_never_seen_unshared() {
    let tmp = tempfile::tempdir().unwrap();
    let state = shared(tmp.path(), &[(me(), "bob")]);
    state.share.store.set(on(vec![])).unwrap();
    tokio::task::block_in_place(|| state.apply_sharing());
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (asking, stop) = (state.clone(), done.clone());
    // Bounded by its asks too, should the applies never end.
    let unshared = on_a_thread(move || {
        let mut unshared = 0_u32;
        for _ in 0..50_000_000_u32 {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            unshared += u32::from(!asking.shared());
        }
        unshared
    });
    for group in ["crew", "team"].iter().cycle().take(400) {
        let sharing = Sharing {
            group: (*group).into(),
            ..on(vec![])
        };
        state.share.store.set(sharing).unwrap();
        tokio::task::block_in_place(|| state.apply_sharing());
    }
    done.store(true, Ordering::SeqCst);
    let unshared = tokio::task::block_in_place(|| unshared.recv_timeout(Duration::from_secs(30)));
    assert_eq!(unshared, Ok(0));
    assert_eq!(open_group(&state).as_deref(), Some("team"));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_driver_that_drops_drives_again_from_the_same_app_and_one_that_leaves_gives_it_back()
 {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (mut typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let app_id = Some("bobs-mac".to_owned());
    let (bob, _to_bob, _) =
        super::super::test_guest_app(&state, ShareRole::Collaborator, (None, app_id.clone()));
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // Dropped: nobody drives it; the same app back watching it drives it again.
    state.unseat(&bob, super::super::app::Ended::Dropped).await;
    assert!(!state.drives(&alice, 5));
    let (again, _to_again, _) =
        super::super::test_guest_app(&state, ShareRole::Collaborator, (None, app_id));
    again.sent_worktree(&shared_repo);
    state.watch(&again, 3, (5, 0)).await;
    assert!(state.drives(&again, 5));
    state.input(&again, 3, crate::terminal::Input::Data("back".into()));
    assert_eq!(typed_now(&mut typed), ["back"]);
    // Gone for good (a goodbye): back to its opener.
    state
        .unseat(&again, super::super::app::Ended::Bye { end: false })
        .await;
    assert!(state.drives(&alice, 5));
    state.end_sharing();
}

/// The Sharing list with bob as `role`, the default space shared.
fn bob_as(role: ShareRole) -> Sharing {
    Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![person("bob", role)])
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_drives_a_terminal_its_opener_left_not_even_the_first_session_of_all() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    // Bob's app is the service's first session (its id 0).
    let collaborator = ShareRole::Collaborator;
    let (bob, mut to_bob, _) = super::super::test_guest_app(&state, collaborator, (None, None));
    assert_eq!(bob.id, 0);
    bob.sent_worktree(&shared_repo);
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (mut typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // Alice's app leaves; Bob stops watching: it goes back to her, who is not here, so nobody
    // drives it, not Bob, whose session id is 0.
    state
        .unseat(&alice, super::super::app::Ended::Bye { end: false })
        .await;
    state.unwatch(&bob, 3).await;
    assert_eq!(state.drives.get(5).map(|d| d.session), Some(None));
    state.watch(&bob, 3, (5, 0)).await;
    drained_frames(&mut to_bob);
    assert!(!state.drives(&bob, 5));
    state.input(&bob, 3, crate::terminal::Input::Data("x".into()));
    assert!(typed_now(&mut typed).is_empty());
    state.ask_to_drive(&bob, 3);
    let nobody = Control::Error {
        message: "nobody drives terminal 5 now".into(),
    };
    assert_eq!(drained_frames(&mut to_bob).0, [(3, nobody)]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_demoted_to_viewer_drives_nothing_dropped_or_connected() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    state
        .share
        .store
        .set(bob_as(ShareRole::Collaborator))
        .unwrap();
    state.apply_sharing();
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (_typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let app_id = Some("bobs-mac".to_owned());
    let collaborator = ShareRole::Collaborator;
    let (bob, _, _) = super::super::test_guest_app(&state, collaborator, (None, app_id.clone()));
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // Dropped, then made a Viewer: it goes back to alice; back as a Viewer, he drives nothing.
    state.unseat(&bob, super::super::app::Ended::Dropped).await;
    state.share.store.set(bob_as(ShareRole::Viewer)).unwrap();
    state.apply_sharing();
    assert!(state.drives(&alice, 5));
    let viewer = ShareRole::Viewer;
    let (back, _, _) = super::super::test_guest_app(&state, viewer, (None, app_id.clone()));
    back.sent_worktree(&shared_repo);
    state.watch(&back, 3, (5, 0)).await;
    assert!(!state.drives(&back, 5) && state.drives(&alice, 5));
    // Even if his drive was kept, back as a Viewer he would not take it.
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    assert!(state.drives(&alice, 5));
    // A connected Collaborator driving, made a Viewer: back to alice at once.
    state
        .share
        .store
        .set(bob_as(ShareRole::Collaborator))
        .unwrap();
    state.apply_sharing();
    let (carl, _, _) = super::super::test_guest_app(&state, collaborator, (None, None));
    carl.sent_worktree(&shared_repo);
    state.watch(&carl, 4, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    assert!(state.drives(&carl, 5));
    state.share.store.set(bob_as(ShareRole::Viewer)).unwrap();
    state.apply_sharing();
    assert!(state.drives(&alice, 5));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_drivers_size_is_kept_within_what_a_page_shows() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (mut typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (bob, _, _) = super::super::test_guest(&state, ShareRole::Collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // Each taken by the PTY before the next (only the last size not applied yet is kept, 32.8p).
    state.resize(&bob, 3, (0, 0)).await;
    assert_eq!(typed_now(&mut typed), ["2x1"]);
    state.resize(&bob, 3, (65535, 65535)).await;
    assert_eq!(typed_now(&mut typed), ["1000x500"]);
    let size = state.listed().get(&5).map(|t| (t.cols, t.rows));
    assert_eq!(size, Some((1000, 500)));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_owners_app_attaching_a_terminal_a_teammate_drives_watches_it_and_unsharing_gives_it_back()
 {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (mut typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (bob, _, mut bob_out) = super::super::test_guest(&state, ShareRole::Collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // Her app leaves, another of hers attaches it (by its id, as `terminals_kept` lists it): Bob
    // still drives, it watches.
    state
        .unseat(&alice, super::super::app::Ended::Bye { end: false })
        .await;
    let (again, mut to_again, mut again_out) = super::super::test_app(&state, None);
    state.attach(&again, 5, 0).await;
    let told = drained_frames(&mut to_again).0;
    assert_eq!(driving_on(&told, 5), [("bob".into(), false)]);
    state.input(&again, 5, crate::terminal::Input::Data("hers".into()));
    assert!(typed_now(&mut typed).is_empty());
    drained_frames(&mut bob_out);
    drained_frames(&mut again_out);
    assert!(output.send(b"both").await);
    assert_eq!(drained_frames(&mut bob_out).1, b"both");
    assert_eq!(drained_frames(&mut again_out).1, b"both");
    // Its space unshared: Bob no longer sees it, and it goes back to her app.
    let off = Sharing {
        spaces: vec![],
        ..on(vec![person("bob", ShareRole::Viewer)])
    };
    state.share.store.set(off).unwrap();
    state.apply_sharing();
    assert!(state.drives(&again, 5));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hand_over_to_someone_watching_in_two_apps_names_which() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let mac = Some("mac".to_owned());
    let (one, _, _) = super::super::test_guest_app(&state, collaborator, (None, mac.clone()));
    let (two, _, _) = super::super::test_guest_app(&state, collaborator, (None, Some("pc".into())));
    for (session, channel) in [(&one, 3), (&two, 4)] {
        session.sent_worktree(&shared_repo);
        state.watch(session, channel, (5, 0)).await;
    }
    drained_frames(&mut to_alice);
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    let which = Control::Error {
        message: "bob watches terminal 5 in more than one app: name it".into(),
    };
    assert_eq!(drained_frames(&mut to_alice).0, [(1, which)]);
    state.hand_over(&alice, 1, ("bob".into(), mac)).await;
    assert!(state.drives(&one, 5) && !state.drives(&two, 5));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_handed_to_an_app_gone_meanwhile_goes_back_to_its_opener() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (mut typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (bob, _, _) = super::super::test_guest(&state, ShareRole::Collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    // Still here and watching: he keeps it.
    state.set_driver_now(5, &bob).unwrap();
    state.handed_to(5, &bob);
    assert!(state.drives(&bob, 5));
    // His watch gone as it was handed over: back to alice.
    state.unwatch_terminal(&bob, 3);
    state.handed_to(5, &bob);
    assert!(state.drives(&alice, 5));
    // His session gone: the same.
    state.watch(&bob, 4, (5, 0)).await;
    state.set_driver_now(5, &bob).unwrap();
    state.apps.remove(&bob);
    state.handed_to(5, &bob);
    assert!(state.drives(&alice, 5));
    state.input(&bob, 4, crate::terminal::Input::Data("late".into()));
    assert!(typed_now(&mut typed).is_empty());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_apps_driving_requests_reach_the_service_as_frames_and_are_answered() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, _shared_repo, _own) = two_spaces(tmp.path());
    let (owner, mut owner_rx, _) = super::super::test_app(&state, None);
    let over = Control::HandOver {
        to: "bob".into(),
        app: None,
    };
    for (request, why) in [
        (over, "terminal 10 is not open"),
        (Control::TakeBack, "terminal 10 is not open"),
        (Control::AskToDrive, "terminal 10 is not watched"),
    ] {
        super::super::app::app_frame(&state, &owner, Frame::control(10, &request)).await;
        let refused = Control::Error {
            message: why.into(),
        };
        assert_eq!(drained_frames(&mut owner_rx).0, [(10, refused)]);
    }
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_takeover_keeps_a_teammates_drive_and_unsharing_takes_a_dropped_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    state
        .share
        .store
        .set(bob_as(ShareRole::Collaborator))
        .unwrap();
    state.apply_sharing();
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let app_id = Some("bobs-mac".to_owned());
    let collaborator = ShareRole::Collaborator;
    let (bob, mut to_bob, _) =
        super::super::test_guest_app(&state, collaborator, (None, app_id.clone()));
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // A resync tells him again who drives it: a reloaded page knows.
    drained_frames(&mut to_bob);
    state.resynced(&bob);
    assert_eq!(
        driving_on(&drained_frames(&mut to_bob).0, 3),
        [("bob".into(), true)]
    );
    // Taken over by the same app (a silent drop come back): kept, by nobody connected.
    state.unseat(&bob, super::super::app::Ended::Replaced).await;
    let kept = state.drives.get(5).unwrap();
    assert_eq!((kept.session, kept.login.as_str()), (None, "bob"));
    let (back, _, _) = super::super::test_guest_app(&state, collaborator, (None, app_id.clone()));
    back.sent_worktree(&shared_repo);
    state.watch(&back, 3, (5, 0)).await;
    assert!(state.drives(&back, 5));
    // Dropped, then its space unshared: back to alice, never to be his again.
    state.unseat(&back, super::super::app::Ended::Dropped).await;
    let off = Sharing {
        spaces: vec![],
        ..bob_as(ShareRole::Collaborator)
    };
    state.share.store.set(off).unwrap();
    state.apply_sharing();
    assert!(state.drives(&alice, 5));
    drained_frames(&mut to_alice);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ask_names_the_app_asking_and_its_driver_is_told_once_the_asker_left() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let (bob, _, _) = super::super::test_guest_app(&state, collaborator, (None, Some("pc".into())));
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    drained_frames(&mut to_alice);
    state.ask_to_drive(&bob, 3);
    let asked = Control::DriveAsked {
        terminal: 5,
        by: "bob".into(),
        by_name: "Bob".into(),
        app: Some("pc".into()),
    };
    assert_eq!(drained_frames(&mut to_alice).0, [(1, asked)]);
    // He leaves: alice is told who drives again, so her "asks to drive" goes.
    state
        .unseat(&bob, super::super::app::Ended::Bye { end: false })
        .await;
    let owner = state.owner_author().login;
    assert_eq!(
        driving_on(&drained_frames(&mut to_alice).0, 1),
        [(owner, true)]
    );
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn drivings_edges_answer_nothing_wrong_and_change_nothing_they_should_not() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let (mut _typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let (bob, mut to_bob, _) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    // Driving to an app with no channel for it, or a terminal not open or with no ring: refused.
    let (carl, mut to_carl, _) = super::super::test_app(&state, None);
    assert!(state.set_driver_now(5, &carl).is_err());
    alice.channels().map(9, 99);
    assert!(state.set_driver_now(99, &alice).is_err());
    let plain = crate::terminal::Output::new(8, alice.terminal.clone(), false);
    let (input, _plain_typed) = crate::terminal::typing();
    state.inputs().insert(8, (input, plain));
    alice.channels().map(8, 8);
    assert!(state.set_driver_now(8, &alice).is_err());
    // One with no listing still changes driver; with nobody driving, nothing to tell.
    drained_frames(&mut to_alice);
    state.tell_driving(77);
    state.give_back_now(77);
    assert!(state.drives.get(77).is_none());
    assert!(drained_frames(&mut to_alice).0.is_empty());
    // Its opener taking back what it drives already: nothing; its owner's other app with no
    // channel for it: refused.
    drained_frames(&mut to_alice);
    state.take_back(&alice, 1).await;
    assert!(drained_frames(&mut to_alice).0.is_empty());
    state.take_back(&carl, 5).await;
    let none = Control::Error {
        message: "terminal 5 is not open".into(),
    };
    assert_eq!(drained_frames(&mut to_carl).0, [(5, none)]);
    // Bob watches; drives; his own ask is nothing; with no driver known, nothing either.
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    drained_frames(&mut to_bob);
    state.ask_to_drive(&bob, 3);
    assert!(drained_frames(&mut to_bob).0.is_empty());
    // A driver connected with no channel for it hears no ask.
    state.opened_by(5, &carl);
    state.ask_to_drive(&bob, 3);
    state.drives.forget(5);
    state.ask_to_drive(&bob, 3);
    assert!(drained_frames(&mut to_bob).0.is_empty());
    // A watch of a terminal with no driver known: told nothing, drives nothing.
    state.unwatch(&bob, 3).await;
    state.watch(&bob, 3, (5, 0)).await;
    assert!(!state.drives(&bob, 5));
    // A close on its watch's channel never reaches it (`terminal_for` of a watched channel).
    state.close(&bob, 3);
    state.resize(&bob, 30, (90, 20)).await;
    assert!(typed_now(&mut _typed).is_empty());
    assert_eq!(
        state.listed().get(&5).map(|t| (t.cols, t.rows)),
        Some((80, 24))
    );
    // It only stopped his watch.
    assert!(!bob.spectating.watches(3) && state.inputs().contains_key(&5));
    // Carl, the owner's app that never had it, was told nothing of it.
    assert!(driving_on(&drained_frames(&mut to_carl).0, 5).is_empty());
    // A teammate in two apps: one leaving keeps their asks; one that drove a terminal gone
    // drops, nothing to detach.
    let (bob2, _, _) = super::super::test_guest(&state, collaborator, None);
    state.opened_by(77, &bob2);
    state.unseat(&bob2, super::super::app::Ended::Dropped).await;
    assert_eq!(state.drives.get(77).map(|d| d.session), Some(None));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_owners_app_attaching_its_terminal_nobody_drives_drives_it_and_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (_typed, _output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    // Her app leaves: nobody drives it; another of hers attaching it drives it, told so.
    state
        .unseat(&alice, super::super::app::Ended::Bye { end: false })
        .await;
    assert_eq!(state.drives.get(5).map(|d| d.session), Some(None));
    let (again, mut to_again, _again_out) = super::super::test_app(&state, None);
    state.attach(&again, 5, 0).await;
    assert!(state.drives(&again, 5));
    let owner = state.owner_author().login;
    assert_eq!(
        driving_on(&drained_frames(&mut to_again).0, 5),
        [(owner, true)]
    );
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_opened_while_shared_tells_its_opener_its_id_and_driver() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    state.open(&alice, 4, &shared_repo, (80, 24), None).await;
    let told = drained_frames(&mut to_alice).0;
    let owner = state.owner_author().login;
    assert_eq!(driving_on(&told, 4), [(owner, true)]);
    // Its close ends it (not a watch's channel).
    state.close_terminal(&alice, 4).await;
    // A watch of a terminal with no driver known: told nothing more, drives nothing.
    let (bob, mut to_bob, _) = super::super::test_guest(&state, ShareRole::Collaborator, None);
    bob.sent_worktree(&shared_repo);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    state.drives.forget(5);
    state.watch(&bob, 13, (5, 0)).await;
    assert!(bob.spectating.watches(13) && !state.drives(&bob, 5));
    assert!(driving_on(&drained_frames(&mut to_bob).0, 13).is_empty());
    // Sharing off: one opened then is told nothing of who drives.
    state.share.store.set(Sharing::default()).unwrap();
    state.apply_sharing();
    state.open(&alice, 6, &shared_repo, (80, 24), None).await;
    assert!(driving_on(&drained_frames(&mut to_alice).0, 6).is_empty());
    state.close_terminal(&alice, 6).await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_made_a_viewer_then_taken_over_keeps_no_drive_and_a_failed_hand_over_says_why() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    state
        .share
        .store
        .set(bob_as(ShareRole::Collaborator))
        .unwrap();
    state.apply_sharing();
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let app_id = Some("bobs-mac".to_owned());
    let collaborator = ShareRole::Collaborator;
    let (bob, _, _) = super::super::test_guest_app(&state, collaborator, (None, app_id.clone()));
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // Made a Viewer while driving: back to alice; then taken over, nothing of his comes back.
    state.share.store.set(bob_as(ShareRole::Viewer)).unwrap();
    state.apply_sharing();
    state.unseat(&bob, super::super::app::Ended::Replaced).await;
    assert!(state.drives(&alice, 5));
    let (back, _, _) = super::super::test_guest_app(&state, collaborator, (None, app_id));
    back.sent_worktree(&shared_repo);
    state.watch(&back, 3, (5, 0)).await;
    assert!(state.drives(&alice, 5) && !state.drives(&back, 5));
    // Orphaned for an app that no longer drives it (a late `drives_end`): still alice's.
    state.drives.orphan(5, back.id);
    assert!(state.drives(&alice, 5));
    // Its ring gone from under it (a terminal no longer shared): the hand over says why.
    let plain = crate::terminal::Output::new(1, alice.terminal.clone(), false);
    let (input, _plain_typed) = crate::terminal::typing();
    state.inputs().insert(5, (input, plain));
    drained_frames(&mut to_alice);
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    let why = Control::Error {
        message: "terminal 5 is not shared".into(),
    };
    assert_eq!(drained_frames(&mut to_alice).0, [(1, why)]);
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn giving_back_what_nobody_can_have_changes_nothing_else() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    // A terminal that is not listed: its driver changes, no listing to name him in.
    let (_typed, _output) = fake_terminal(&state, &alice, (6, 6), &shared_repo);
    state.listed().remove(&6);
    let (other, _, _) = super::super::test_app(&state, None);
    other.channels().map(16, 6);
    assert!(state.set_driver_now(6, &other).is_ok());
    assert!(state.drives(&other, 6) && state.listed().get(&6).is_none());
    // Given back with its opener gone: its driver connected but its output gone, or its driver
    // gone, and no listing: nobody drives it.
    let collaborator = ShareRole::Collaborator;
    let (bob, _, _) = super::super::test_guest(&state, collaborator, None);
    state.opened_by(78, &bob);
    state.give_back_now(78);
    assert_eq!(state.drives.get(78).map(|d| d.session), Some(Some(bob.id)));
    let (gone, _, _) = super::super::test_guest(&state, collaborator, None);
    state.opened_by(79, &gone);
    state.apps.remove(&gone);
    state.give_back_now(79);
    assert_eq!(state.drives.get(79).map(|d| d.session), Some(Some(gone.id)));
    // An app that only watched its own terminal, gone after it: nothing left to unwatch.
    let (owner, _, _) = super::super::test_app(&state, None);
    let plain = crate::terminal::Output::new(7, owner.terminal.clone(), true);
    let _ = owner.spectating.own(7, (88, plain));
    state
        .unseat(&owner, super::super::app::Ended::Bye { end: false })
        .await;
    assert!(owner.spectating.owned().is_empty());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_drive_given_back_with_its_opener_gone_sends_him_nothing_more() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let (_typed, output) = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let (carol, _, _) = carol_app(&state);
    let (bob, _, mut bob_out) = super::super::test_guest(&state, collaborator, None);
    for (session, channel) in [(&carol, 4), (&bob, 3)] {
        session.sent_worktree(&shared_repo);
        state.watch(session, channel, (5, 0)).await;
    }
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    state
        .unseat(&alice, super::super::app::Ended::Bye { end: false })
        .await;
    // He gives it back to nobody connected: his app is detached, not carol's watch.
    state.take_back(&bob, 3).await;
    drained_frames(&mut bob_out);
    assert!(output.send(b"after").await);
    output.ack(u32::MAX);
    assert!(drained_frames(&mut bob_out).1.is_empty());
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_take_back_that_cannot_be_done_says_why_and_a_teammate_opener_takes_back_his_own() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let (bob, _, _) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    // Its ring gone from under it: alice's take back says why.
    let plain = crate::terminal::Output::new(1, alice.terminal.clone(), false);
    let (input, _plain_typed) = crate::terminal::typing();
    state.inputs().insert(5, (input, plain));
    drained_frames(&mut to_alice);
    state.take_back(&alice, 1).await;
    let why = Control::Error {
        message: "terminal 5 is not shared".into(),
    };
    assert_eq!(drained_frames(&mut to_alice).0, [(1, why)]);
    // A teammate's own terminal (he opened it): he, its opener, takes it back.
    let (carl, mut to_carl, _) = super::super::test_guest(&state, collaborator, None);
    carl.sent_worktree(&shared_repo);
    let _his = fake_terminal(&state, &carl, (6, 2), &shared_repo);
    let (dave, _, _) = super::super::test_guest(&state, collaborator, None);
    dave.sent_worktree(&shared_repo);
    state.in_scope().insert(6);
    state.watch(&dave, 7, (6, 0)).await;
    state.hand_over(&carl, 2, ("bob".into(), None)).await;
    drained_frames(&mut to_carl);
    state.set_driver_now(6, &dave).unwrap();
    state.take_back(&carl, 2).await;
    assert!(state.drives(&carl, 6));
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_leaving_drops_their_asks_whoever_else_is_connected() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, mut to_alice, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    // Another teammate, of another login, stays.
    let (_carol, _, _) = carol_app(&state);
    let (bob, _, _) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.ask_to_drive(&bob, 3);
    drained_frames(&mut to_alice);
    state
        .unseat(&bob, super::super::app::Ended::Bye { end: false })
        .await;
    let owner = state.owner_author().login;
    assert_eq!(
        driving_on(&drained_frames(&mut to_alice).0, 1),
        [(owner, true)]
    );
    state.end_sharing();
}

/// Carol's app (a Collaborator), connected to `state`.
fn carol_app(
    state: &State,
) -> (
    Arc<Session>,
    tokio::sync::mpsc::UnboundedReceiver<Frame>,
    tokio::sync::mpsc::UnboundedReceiver<Frame>,
) {
    let (control, control_rx) = tokio::sync::mpsc::unbounded_channel();
    let (terminal, terminal_rx) = tokio::sync::mpsc::unbounded_channel();
    let who = Some(hive_protocol::Guest {
        name: "carol".into(),
        display: "Carol".into(),
        role: ShareRole::Collaborator,
    });
    let session = Session::new(
        state.session_id(),
        who,
        (None, None),
        None,
        control,
        terminal,
    );
    let session = Arc::new(session);
    state.apps.lock().push(session.clone());
    (session, control_rx, terminal_rx)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_with_no_app_id_back_after_a_drop_drives_nothing_again() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    let (alice, _to_alice, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let collaborator = ShareRole::Collaborator;
    let (bob, _, _) = super::super::test_guest(&state, collaborator, None);
    bob.sent_worktree(&shared_repo);
    state.watch(&bob, 3, (5, 0)).await;
    state.hand_over(&alice, 1, ("bob".into(), None)).await;
    state.unseat(&bob, super::super::app::Ended::Dropped).await;
    // No `app_id` to know it by: not the same app, so it drives nothing.
    let (back, _, _) = super::super::test_guest(&state, collaborator, None);
    back.sent_worktree(&shared_repo);
    state.watch(&back, 3, (5, 0)).await;
    assert!(!state.drives(&back, 5));
    state.end_sharing();
}

#[test]
fn a_path_longer_than_any_is_refused_before_its_folders_are_walked() {
    let path = |len: usize| "a/".repeat(len / 2);
    assert!(relative(&path(4096)));
    assert!(!relative(&path(4098)));
    assert!(relative("./src/a.rs"));
    for out in ["../a", "/a", "a/../../b", ".git/config"] {
        assert!(!relative(out), "{out}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_find_paths_is_answered_on_the_terminal_they_watch() {
    let tmp = tempfile::tempdir().unwrap();
    let (state, shared_repo, _own) = two_spaces(tmp.path());
    std::fs::write(Path::new(&shared_repo).join("a.rs"), "a").unwrap();
    let (alice, _alice_rx, _alice_out) = super::super::test_app(&state, None);
    let _terminal = fake_terminal(&state, &alice, (5, 1), &shared_repo);
    state.rescope(true);
    let (mut bob, _) = hello(&state, app()).await;
    nothing_but_the_shared_space(&mut bob).await;
    assert!(matches!(next(&mut bob).await, Control::Terminals { .. }));
    let watch = Control::WatchTerminal {
        terminal: 5,
        from: 0,
    };
    bob.1.send(Frame::control(3, &watch)).await.unwrap();
    // Told it is open and who drives it.
    for _ in 0..2 {
        assert_eq!(next_watched(&mut bob).await.channel, 3);
    }
    let find = Control::FindPaths {
        query: 4,
        texts: vec!["a.rs:2".into(), "/etc/passwd".into()],
    };
    bob.1.send(Frame::control(3, &find)).await.unwrap();
    let found = next_watched(&mut bob).await;
    let file = hive_protocol::TerminalPath {
        path: "a.rs".into(),
        line: Some(2),
    };
    let expected = Control::TerminalPaths {
        query: 4,
        worktree: Some(shared_repo),
        paths: vec![Some(file), None],
    };
    assert_eq!((found.channel, found.to_control().unwrap()), (3, expected));
    state.end_sharing();
}

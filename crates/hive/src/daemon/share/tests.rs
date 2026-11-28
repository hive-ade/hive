use super::*;
use hive_protocol::{Guest, Person, ShareRole};
use std::os::unix::fs::MetadataExt;

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn gid() -> u32 {
    nix::unistd::getegid().as_raw()
}

/// A shareable service in `dir` whose users are `users` (uid, name); its groups are this
/// process's, named `team` and `crew`, and one it is not in, `gone`.
fn shared(dir: &std::path::Path, users: &[(u32, &str)]) -> Arc<State> {
    let fake = sharing::Fake {
        users: users.iter().map(|(id, n)| (*id, (*n).to_owned())).collect(),
        groups: vec![
            (gid(), "team".into()),
            (gid(), "crew".into()),
            (4_000_000_000, "gone".into()),
        ],
    };
    let share = Share::new(
        Store::load(dir.join("sharing.json")),
        Arc::new(fake),
        dir.join("tmp"),
        true,
    );
    std::fs::create_dir(dir.join("tmp")).unwrap();
    let state = super::super::test_state(dir);
    let mut state = Arc::into_inner(state).unwrap();
    state.share = share;
    Arc::new(state)
}

fn person(login: &str, role: ShareRole) -> Person {
    Person {
        login: login.into(),
        display: String::new(),
        git_name: String::new(),
        git_email: String::new(),
        role,
    }
}

fn on(people: Vec<Person>) -> Sharing {
    Sharing {
        on: true,
        group: "team".into(),
        spaces: vec![],
        people,
    }
}

fn socket(state: &State) -> PathBuf {
    sharing::dir(&state.share.root, me()).join(sharing::SOCKET)
}

type Client = (
    FramedRead<tokio::net::unix::OwnedReadHalf, FrameCodec>,
    FramedWrite<tokio::net::unix::OwnedWriteHalf, FrameCodec>,
);

/// Connects to the shared socket and says `hello`: the first answer (a peer refused before its
/// hello is read may find the socket closed by then: its refusal is still read).
async fn hello(state: &State, hello: Control) -> (Client, Control) {
    let stream = UnixStream::connect(socket(state)).await.unwrap();
    let (read, write) = stream.into_split();
    let (mut reader, mut writer) = (
        FramedRead::new(read, FrameCodec),
        FramedWrite::new(write, FrameCodec),
    );
    let _ = writer.send(Frame::control(0, &hello)).await;
    let next = tokio::time::timeout(Duration::from_secs(5), reader.next()).await;
    let answer = next.unwrap().unwrap().unwrap().to_control().unwrap();
    ((reader, writer), answer)
}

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

fn app() -> Control {
    Control::hello(Role::App, VERSION)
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

/// The connection closes: its reads end, after at most what it was sent before.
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

/// The next message `client` gets, at most 5 s from now.
async fn next(client: &mut Client) -> Control {
    let next = tokio::time::timeout(Duration::from_secs(5), client.0.next()).await;
    next.unwrap().unwrap().unwrap().to_control().unwrap()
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
    // Its requests are refused before any work (29.13a), the connection held.
    for request in [Control::ListProjects, Control::GetSharing] {
        client.1.send(Frame::control(0, &request)).await.unwrap();
        let refused = Control::NotAllowed {
            request: super::roles::name(&request),
        };
        assert_eq!(next(&mut client).await, refused);
    }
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
    let quiet = tokio::time::timeout(Duration::from_millis(200), client.0.next()).await;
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
    tokio::spawn(crate::daemon::app::connection(ours, state.clone(), gone));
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
    let (_c, answer) = hello(&state, app()).await;
    assert_eq!(answer, refusal("alice is not on alice's Sharing list"));
    // A teammate's hook, or an app of another version.
    state
        .share
        .store
        .set(on(vec![person("alice", ShareRole::Viewer)]))
        .unwrap();
    let (_c, answer) = hello(&state, Control::hello(Role::Hook, VERSION)).await;
    assert_eq!(
        answer,
        refusal("hook events come only through the owner's own socket")
    );
    let (_c, answer) = hello(&state, Control::hello(Role::App, "0.0.1")).await;
    let mismatch = Control::VersionMismatch {
        protocol: PROTOCOL_VERSION,
        version: VERSION.into(),
        terminals: None,
    };
    assert_eq!(answer, mismatch);
    // Something else than a hello.
    let (_c, answer) = hello(&state, Control::ListProjects).await;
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
    closed(&mut client).await;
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
    closed(&mut over).await;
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
    let gone = Err("bob's Hive is no longer shared".to_owned());
    assert_eq!(share.listed(Some("bob"), old), gone);
    let Outcome::Refused(why) = seat(share, Some("bob"), old, Some(app())) else {
        panic!("an old opening seats no one")
    };
    assert_eq!(Err(why), gone);
    assert_eq!(
        share
            .listed(Some("bob"), generation(&state))
            .map(|g| g.name),
        Ok("bob".into())
    );
    assert!(matches!(
        seat(share, Some("bob"), generation(&state), Some(app())),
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

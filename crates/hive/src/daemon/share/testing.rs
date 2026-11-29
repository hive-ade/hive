//! Test helpers for a shared service and its teammates' sessions (29.13a), for the tasks that
//! serve teammates (29.13b–29.18): an in-process service whose users are a fake
//! (`sharing::Fake`), so this process's own uid stands for a teammate; real separate users are
//! 29.19's. Nothing of this is in the binary.

use super::*;
use hive_protocol::{Person, ShareRole};

pub fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

pub fn gid() -> u32 {
    nix::unistd::getegid().as_raw()
}

/// A shareable service in `dir` whose users are `users` (uid, name); its groups are this
/// process's, named `team` and `crew`, and one it is not in, `gone`.
pub fn shared(dir: &std::path::Path, users: &[(u32, &str)]) -> Arc<State> {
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

/// [`shared`] with this process's user standing for the teammate `login`, its owner named
/// `owner` (29.15: presence tells the owner from a teammate by login).
pub fn shared_by(dir: &std::path::Path, owner: &str, login: &str) -> Arc<State> {
    let state = shared(dir, &[(me(), login)]);
    let mut state = Arc::into_inner(state).unwrap();
    state.share.owner = owner.to_owned();
    Arc::new(state)
}

pub fn person(login: &str, role: ShareRole) -> Person {
    Person {
        login: login.into(),
        display: String::new(),
        git_name: String::new(),
        git_email: String::new(),
        role,
    }
}

/// Sharing on for the group `team`, no space shared, with `people`.
pub fn on(people: Vec<Person>) -> Sharing {
    Sharing {
        on: true,
        group: "team".into(),
        spaces: vec![],
        people,
    }
}

pub fn socket(state: &State) -> PathBuf {
    sharing::dir(&state.share.root, me()).join(sharing::SOCKET)
}

/// An app's ends of a connection: what it reads, what it writes.
pub type Client = (
    FramedRead<tokio::net::unix::OwnedReadHalf, FrameCodec>,
    FramedWrite<tokio::net::unix::OwnedWriteHalf, FrameCodec>,
);

/// Connects to the shared socket and says `hello`: the first answer (a peer refused before its
/// hello is read may find the socket closed by then: its refusal is still read).
pub async fn hello(state: &State, hello: Control) -> (Client, Control) {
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

/// After a short wait, whether a connection of the shared socket is still pending.
async fn still_pending(state: &State) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    !lock(&state.share.pending).is_empty()
}

/// Waits until no connection of the shared socket is pending (a refused one is counted until
/// it closes), at most 5 s.
pub async fn settled(state: &State) {
    let wait = async { while still_pending(state).await {} };
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap();
}

pub fn app() -> Control {
    Control::hello(Role::App, VERSION)
}

/// A service in `dir` shared with `login` (this process's user, through a fake of the host's
/// users) in `role`, with the spaces `spaces` shared, and that teammate's app connected through
/// the shared socket and welcomed: the service, then the app's ends, its `welcome` read (what it
/// is sent next, the shared spaces and their projects, is left to read). Projects added to the
/// spaces after it joined reach it as any change does.
pub async fn guest_session(
    dir: &std::path::Path,
    login: &str,
    role: ShareRole,
    spaces: &[&str],
) -> (Arc<State>, Client) {
    let state = shared(dir, &[(me(), login)]);
    let sharing = Sharing {
        spaces: spaces.iter().map(|s| (*s).to_owned()).collect(),
        ..on(vec![person(login, role)])
    };
    state.share.store.set(sharing).unwrap();
    state.apply_sharing();
    let (client, welcome) = hello(&state, app()).await;
    let welcomed = |you: &Guest| you.name == login && you.role == role;
    let you = matches!(&welcome, Control::Welcome { you: Some(you), .. } if welcomed(you));
    assert!(you, "{welcome:?}");
    seated(&state).await;
    (state, client)
}

/// Waits, at most 5 s, until a teammate's session is seated among the service's sessions: its
/// `welcome` goes out before it is.
pub async fn seated(state: &State) {
    // A look after each short wait, the first one included.
    let ticks =
        futures_util::stream::repeat(()).then(|()| tokio::time::sleep(Duration::from_millis(5)));
    let unseated = |_: &()| std::future::ready(state.apps.all().iter().all(|s| s.owner()));
    let mut seated = std::pin::pin!(ticks.skip_while(unseated));
    let next = tokio::time::timeout(Duration::from_secs(5), seated.next());
    assert_eq!(next.await, Ok(Some(())));
}

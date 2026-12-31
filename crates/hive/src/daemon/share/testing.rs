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
    shared_with(dir, Arc::new(fake(users)))
}

/// The host's users `users` (uid, name), in this process's groups `team` and `crew`, and one it
/// is not in, `gone`.
pub fn fake(users: &[(u32, &str)]) -> sharing::Fake {
    sharing::Fake {
        users: users.iter().map(|(id, n)| (*id, (*n).to_owned())).collect(),
        groups: vec![
            (gid(), "team".into()),
            (gid(), "crew".into()),
            (4_000_000_000, "gone".into()),
        ],
    }
}

/// [`shared`], its host's users `users`.
pub fn shared_with(dir: &std::path::Path, users: Arc<dyn Users>) -> Arc<State> {
    let share = Share::new(
        Store::load(dir.join("sharing.json")),
        users,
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

/// How long the owner's service has to answer while a teammate attacks it (29.18): never a
/// timing number, only "it still answers".
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// An app on any `UnixStream` (29.18): a teammate's on the shared socket, hostile or not, or
/// the owner's on its own socket. It writes what a hostile app would, frames the codec refuses
/// included, and reads past `presence` unless asked for it.
pub struct GuestClient {
    pub reader: FramedRead<tokio::net::unix::OwnedReadHalf, FrameCodec>,
    pub writer: FramedWrite<tokio::net::unix::OwnedWriteHalf, FrameCodec>,
}

impl GuestClient {
    pub fn over(stream: UnixStream) -> Self {
        let (read, write) = stream.into_split();
        Self {
            reader: FramedRead::new(read, FrameCodec),
            writer: FramedWrite::new(write, FrameCodec),
        }
    }

    /// A connection to `state`'s shared socket, nothing said yet.
    pub async fn connect(state: &State) -> Self {
        Self::over(UnixStream::connect(socket(state)).await.unwrap())
    }

    /// A teammate's app of the launch `app_id` (none: `None`), welcomed: its `welcome`.
    pub async fn join(state: &State, app_id: Option<&str>) -> (Self, Control) {
        let mut client = Self::connect(state).await;
        let hello = Control::Hello {
            protocol: PROTOCOL_VERSION,
            version: VERSION.to_owned(),
            role: Role::App,
            keep_secs: None,
            app_id: app_id.map(str::to_owned),
        };
        let welcome = client.hello(&hello).await;
        (client, welcome)
    }

    /// The owner's app on its own socket (a pair), welcomed: past its `welcome`, `settings`,
    /// `themes`, `theme`, `plugins` and `plugin_problems`.
    pub async fn owner(state: &Arc<State>) -> Self {
        let (theirs, ours) = UnixStream::pair().unwrap();
        let (gone, gone_rx) = tokio::sync::mpsc::channel(1);
        // Kept open while the service runs: its end says nothing of the test's.
        std::mem::forget(gone_rx);
        tokio::spawn(super::super::app::connection(
            ours,
            None,
            state.clone(),
            gone,
        ));
        let mut owner = Self::over(theirs);
        owner.send(&app()).await;
        assert!(matches!(owner.next().await, Control::Welcome { .. }));
        assert!(matches!(owner.next().await, Control::Settings { .. }));
        assert!(matches!(owner.next().await, Control::Themes { .. }));
        assert!(matches!(owner.next().await, Control::Theme { .. }));
        assert!(matches!(
            owner.next().await,
            Control::PluginWithdrawals { .. }
        ));
        assert!(matches!(owner.next().await, Control::Plugins { .. }));
        assert!(matches!(owner.next().await, Control::PluginProblems { .. }));
        assert!(matches!(owner.next().await, Control::PluginGrammars { .. }));
        assert!(matches!(owner.next().await, Control::Layout { .. }));
        owner
    }

    /// Says `hello`: the first answer.
    pub async fn hello(&mut self, hello: &Control) -> Control {
        self.send(hello).await;
        self.next().await
    }

    /// Sends `message` on channel 0: whether it was written (a dropped session's is not).
    pub async fn send(&mut self, message: &Control) -> bool {
        self.frame(Frame::control(0, message)).await
    }

    /// Sends `frame`: whether it was written.
    /// A write the service never takes (it neither reads nor closes) fails the test after
    /// [`TIMEOUT`].
    pub async fn frame(&mut self, frame: Frame) -> bool {
        let sent = tokio::time::timeout(TIMEOUT, self.writer.send(frame)).await;
        sent.expect("a write taken in time").is_ok()
    }

    /// Sends `json` as a control frame on `channel`, whatever it holds.
    pub async fn raw(&mut self, channel: u32, json: &serde_json::Value) -> bool {
        let payload = serde_json::to_vec(json).unwrap();
        let kind = FrameType::Control;
        self.frame(Frame {
            kind,
            channel,
            payload: payload.into(),
        })
        .await
    }

    /// Sends `frames` again and again, `total` in all, as fast as they are written: how many
    /// were (the service may close the connection meanwhile).
    pub async fn flood(&mut self, frames: &[Frame], total: usize) -> usize {
        let mut written = 0;
        for frame in frames.iter().cycle().take(total) {
            written += usize::from(self.frame(frame.clone()).await);
        }
        written
    }

    /// The next frame, at most [`TIMEOUT`] from now; `None` once the connection is closed.
    pub async fn next_frame(&mut self) -> Option<Frame> {
        let next = tokio::time::timeout(TIMEOUT, self.reader.next()).await;
        next.expect("an answer in time").and_then(Result::ok)
    }

    /// The next message past `presence`, at most [`TIMEOUT`] from now.
    pub async fn next(&mut self) -> Control {
        self.until(|_| true).await
    }

    /// The next message `wanted` takes, past every other (and `presence`).
    /// At most [`TIMEOUT`] in all, however many others come meanwhile.
    pub async fn until(&mut self, wanted: impl Fn(&Control) -> bool) -> Control {
        let found = async {
            loop {
                let frame = self.next_frame().await.expect("still connected");
                let taken = |m: &Control| !matches!(m, Control::Presence { .. }) && wanted(m);
                if let Some(message) = frame.to_control().ok().filter(taken) {
                    return message;
                }
            }
        };
        let found = tokio::time::timeout(TIMEOUT, found).await;
        found.expect("the message wanted in time")
    }

    /// `request` is refused as not allowed, by its name.
    pub async fn expect_not_allowed(&mut self, request: &Control) {
        let name = super::super::roles::name(request);
        let refused = Control::NotAllowed { request: name };
        assert_eq!(self.next().await, refused, "{request:?}");
    }

    /// The next person in a `presence` it gets whom `wanted` takes, past every other message.
    pub async fn presence(
        &mut self,
        wanted: impl Fn(&hive_protocol::multiplayer::PresencePerson) -> bool,
    ) -> hive_protocol::multiplayer::PresencePerson {
        use hive_protocol::multiplayer::PresencePerson;
        let found = (&mut self.reader).filter_map(|frame| {
            let value = frame.ok().map(|f| serde_json::from_slice(&f.payload));
            let value: serde_json::Value = value.and_then(Result::ok).unwrap_or_default();
            let people = serde_json::from_value::<Vec<PresencePerson>>(value["people"].clone());
            std::future::ready(people.unwrap_or_default().into_iter().find(&wanted))
        });
        let mut found = std::pin::pin!(found);
        let next = tokio::time::timeout(TIMEOUT, found.next()).await;
        next.expect("in time").expect("still connected")
    }

    /// The next terminal output it gets, past every other frame.
    pub async fn output(&mut self) -> Frame {
        let output = |frame: &Result<Frame, _>| {
            let output = matches!(
                frame,
                Ok(Frame {
                    kind: FrameType::Terminal,
                    ..
                })
            );
            std::future::ready(output)
        };
        let mut outputs = (&mut self.reader).filter(output);
        let next = tokio::time::timeout(TIMEOUT, outputs.next()).await;
        next.expect("in time").expect("still connected").unwrap()
    }
}

/// Waits until `done`, at most [`TIMEOUT`], looking again every few milliseconds.
pub async fn eventually(done: impl Fn() -> bool) {
    let ticks =
        futures_util::stream::repeat(()).then(|()| tokio::time::sleep(Duration::from_millis(5)));
    let mut ready = std::pin::pin!(ticks.skip_while(|()| std::future::ready(!done())));
    let next = tokio::time::timeout(TIMEOUT, ready.next());
    assert_eq!(next.await, Ok(Some(())));
}

impl GuestClient {
    /// Its reading end, to read on its own (a task of its own), and the client that writes:
    /// whose own reading end is a spare one nothing writes to.
    pub fn split(self) -> (Self, Self) {
        let (spare, _) = UnixStream::pair().unwrap();
        let spare = Self::over(spare);
        let reading = Self {
            reader: self.reader,
            writer: spare.writer,
        };
        let writing = Self {
            reader: spare.reader,
            writer: self.writer,
        };
        (reading, writing)
    }

    /// The next `comments` it gets: the comments.
    pub async fn comments(&mut self) -> Vec<hive_protocol::ReviewComment> {
        let listed = self.until(|m| matches!(m, Control::Comments { .. })).await;
        let listed = serde_json::to_value(listed).unwrap();
        serde_json::from_value(listed["comments"].clone()).unwrap()
    }

    /// Reads until the service closes the connection: the last message it sent.
    /// At most [`TIMEOUT`] in all.
    pub async fn closed(&mut self) -> Option<Control> {
        let closed = async {
            let mut last = None;
            while let Some(frame) = self.next_frame().await {
                last = frame.to_control().ok().or(last);
            }
            last
        };
        let closed = tokio::time::timeout(TIMEOUT, closed).await;
        closed.expect("closed in time")
    }

    /// The service still serves this app (the owner's): a request answered within
    /// [`TIMEOUT`].
    pub async fn still_served(&mut self) {
        assert!(
            self.send(&Control::GetSharing).await,
            "the owner's link closed"
        );
        self.until(|m| matches!(m, Control::Sharing { .. })).await;
    }
}

pub fn repo(dir: &std::path::Path, name: &str) -> String {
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

/// A shareable service whose `default` space holds the repository `shared` and a second space
/// (current) the repository `own`; sharing on for `default`, with bob (this user) a Viewer.
pub fn two_spaces(dir: &std::path::Path) -> (Arc<State>, String, String) {
    let state = shared(dir, &[(me(), "bob")]);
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

/// A terminal of the owner's `session` (on its `channel`) as the service's `id`, in `cwd`, with
/// a ring, as a shared service opens one: what is typed in it, and its output.
pub fn fake_terminal(
    state: &State,
    session: &Session,
    (id, channel): (u32, u32),
    cwd: &str,
) -> (crate::terminal::Typed, crate::terminal::Output) {
    let output = crate::terminal::Output::new(channel, session.terminal.clone(), true);
    let (input, typed) = crate::terminal::typing();
    state.inputs().insert(id, (input, output.clone()));
    session.channels().map(channel, id);
    let entry = hive_protocol::multiplayer::SharedTerminal {
        id,
        opener: "alice".into(),
        opener_name: "Alice".into(),
        driver: "alice".into(),
        driver_name: "Alice".into(),
        cwd: cwd.into(),
        worktree: Some(cwd.into()),
        cols: 80,
        rows: 24,
        account: "Default".into(),
    };
    state.listed().insert(id, entry);
    // Its opener drives it (29.14b).
    state.opened_by(id, session);
    (typed, output)
}

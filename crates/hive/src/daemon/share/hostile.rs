//! A teammate cannot harm the owner (29.18, `docs/spike/multiplayer.md` §8, service side):
//! hostile teammates' apps ([`GuestClient`]) against a real in-process service, the owner's
//! app on its own socket. Each attack is refused, dropped or capped, and through each the owner
//! is still answered and still gets its terminal's output, and a teammate's other app is still
//! served.
//!
//! Attacks covered elsewhere, each with the owner's service up: a peer not on the list, a
//! hook, another version, an oversize or late `hello` and refusals held open (`tests.rs`, the
//! pending and refusing pools); a ninth teammate; a planted shared folder; a teammate that stops
//! reading (the owner keeps receiving) and one past 1000 messages a second; every place a
//! request names, `..` and links included; a Viewer's every Collaborator's and owner's request;
//! a watcher's input, resize and close; a watcher that never reads (the terminal never
//! stalls); the comment cap; the GitHub budget.

use super::testing::*;
use super::*;
use hive_protocol::multiplayer::ViewTab;
use hive_protocol::{AgentMark, DiffBase, Person, ShareRole};

/// Sharing on for the `default` space, with `bob` (this process's user).
fn sharing_with(state: &Arc<State>, bob: Person) {
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(vec![bob])
    };
    state.share.store.set(sharing).unwrap();
    state.apply_sharing();
}

/// What a hostile teammate is up against: the owner's app, connected, with a terminal of the
/// shared repository on its channel 1 (the service's 5), and the teammate's calm app ("calm"),
/// past what it is sent when welcomed.
struct Lab {
    state: Arc<State>,
    shared_repo: String,
    owner: GuestClient,
    typed: crate::terminal::Typed,
    output: crate::terminal::Output,
    calm: GuestClient,
}

impl Lab {
    async fn new(dir: &std::path::Path, role: ShareRole) -> Self {
        let (state, shared_repo, _own) = two_spaces(dir);
        let mut bob = person("bob", role);
        bob.display = "Bob".into();
        sharing_with(&state, bob);
        let owner = GuestClient::owner(&state).await;
        let session = (state.apps.all().into_iter()).find(|s| s.owner()).unwrap();
        let (typed, output) = fake_terminal(&state, &session, (5, 1), &shared_repo);
        state.rescope(true);
        let (mut calm, welcome) = GuestClient::join(&state, Some("calm")).await;
        assert!(matches!(welcome, Control::Welcome { .. }), "{welcome:?}");
        calm.until(|m| matches!(m, Control::Terminals { .. })).await;
        Self {
            state,
            shared_repo,
            owner,
            typed,
            output,
            calm,
        }
    }

    /// The owner is answered, gets its terminal's output, and nothing a teammate sent reached
    /// that terminal; the teammate's calm app is answered too.
    async fn unharmed(&mut self) {
        self.owner.still_served().await;
        assert!(self.output.send(b"still here").await);
        let shown = self.owner.output().await;
        assert_eq!((shown.channel, &shown.payload[..]), (1, &b"still here"[..]));
        assert!(self.typed.try_recv().is_err(), "a teammate typed in it");
        assert_eq!(self.state.listed()[&5].cols, 80);
        assert!(self.calm.send(&Control::ListProjects).await);
        self.calm
            .until(|m| matches!(m, Control::Projects { .. }))
            .await;
    }

    /// The teammate's hostile app ("hostile"), welcomed, past what it is sent then.
    async fn hostile(&self) -> GuestClient {
        let (mut client, welcome) = GuestClient::join(&self.state, Some("hostile")).await;
        assert!(matches!(welcome, Control::Welcome { .. }), "{welcome:?}");
        client
            .until(|m| matches!(m, Control::Terminals { .. }))
            .await;
        client
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forged_hello_role_app_or_author_is_never_believed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Collaborator).await;
    let state = lab.state.clone();
    // A role no app has, or a hook's: refused before it is seated.
    let mut hello = serde_json::to_value(app()).unwrap();
    for role in ["owner", "hook"] {
        hello["role"] = role.into();
        let mut client = GuestClient::connect(&state).await;
        assert!(client.raw(0, &hello).await);
        let refused = client.closed().await;
        assert!(
            matches!(refused, Some(Control::Error { .. })),
            "{refused:?}"
        );
    }
    // Who it says it is, alongside: never read. It is who the kernel says.
    hello["role"] = "app".into();
    hello["you"] = serde_json::json!({"name": "alice", "display": "Alice", "role": "collaborator"});
    hello["app_id"] = "forged".into();
    let mut forged = GuestClient::connect(&state).await;
    assert!(forged.raw(0, &hello).await);
    let welcome = forged.next().await;
    let bob =
        |w: &Control| matches!(w, Control::Welcome { you: Some(you), .. } if you.name == "bob");
    assert!(bob(&welcome), "{welcome:?}");
    // An app id that would show as another's (control or direction characters): refused.
    for id in ["calm\u{202E}", "a\nb"] {
        hello["app_id"] = id.into();
        let mut client = GuestClient::connect(&state).await;
        assert!(client.raw(0, &hello).await);
        let refused = Control::Error {
            message: "an app_id holds no control or direction characters".into(),
        };
        assert_eq!(client.closed().await, Some(refused));
    }
    // A comment's author and name as the app says: the session's, whatever it wrote.
    std::fs::write(std::path::Path::new(&lab.shared_repo).join("a.txt"), "a\n").unwrap();
    let comment = serde_json::json!({
        "type": "add_comment", "path": lab.shared_repo, "file": "a.txt", "from": 1, "to": 1,
        "body": "mine", "author": "alice", "author_name": "Alice",
    });
    assert!(forged.raw(0, &comment).await);
    let comments = forged.comments().await;
    let by: Vec<_> = (comments.iter())
        .map(|c| (c.author.as_str(), c.author_name.as_deref()))
        .collect();
    assert_eq!(by, [("bob", Some("Bob"))]);
    lab.unharmed().await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn every_request_that_is_the_owners_alone_is_refused_to_a_collaborator() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Collaborator).await;
    let mut hostile = lab.hostile().await;
    let requests = super::super::roles::tests::requests();
    let owners = (requests.into_iter())
        .filter(|(_, needs)| matches!(needs, super::super::roles::tests::Needs::Owner))
        .map(|(request, _)| request);
    for request in owners {
        assert!(hostile.send(&request).await);
        hostile.expect_not_allowed(&request).await;
    }
    lab.unharmed().await;
    lab.state.end_sharing();
}

/// Every kind of frame a teammate's app may send, many times over, each in its own session:
/// views (with hostile paths), comments, mentions read, alerts, watches, acknowledgements,
/// resizes and input to a terminal it does not drive, seen marks, project lists and resyncs.
fn floods(shared_repo: &str) -> Vec<(&'static str, Vec<Frame>)> {
    let view = |tab: Option<ViewTab>| Control::View {
        terminal: Some(3),
        focused: true,
        visible: true,
        worktree: Some(shared_repo.to_owned()),
        tab,
        line: Some(u32::MAX),
        following: None,
    };
    let path = |path: String| Some(ViewTab::File { path });
    let watch = Control::WatchTerminal {
        terminal: 5,
        from: 0,
    };
    let comment = Control::AddComment {
        path: shared_repo.to_owned(),
        file: "a.txt".into(),
        from: 1,
        to: 1,
        body: "@alice @bob look".into(),
    };
    let seen = Control::MarkSeen {
        path: shared_repo.to_owned(),
        base: DiffBase::Head,
        files: (0..5000)
            .map(|n| format!("f{n}"))
            .chain(["a.txt".into()])
            .collect(),
        seen: true,
        shown: None,
    };
    let changes = Control::ListChanges {
        path: shared_repo.to_owned(),
        base: DiffBase::Head,
    };
    let control = |message: &Control| Frame::control(0, message);
    vec![
        (
            "views",
            vec![
                control(&view(path("../../etc/passwd".into()))),
                control(&view(path("x".repeat(10_000)))),
                control(&view(path("\u{202E}txt.exe".into()))),
                control(&view(None)),
            ],
        ),
        ("comments", vec![control(&comment)]),
        (
            "mentions read",
            vec![control(&Control::ReadMention {
                id: "x".repeat(300),
            })],
        ),
        (
            "alerts",
            vec![
                control(&Control::AlertFor { every: true }),
                control(&Control::AlertFor { every: false }),
            ],
        ),
        (
            "reminders",
            // Accepted once he watches its terminal (`an_agent_waits`), one after the other.
            [
                ("x".repeat(10_000), AgentMark::Keep),
                ("s".into(), AgentMark::Remind { at_ms: u64::MAX }),
                ("s".into(), AgentMark::Keep),
                ("s".into(), AgentMark::Clear),
            ]
            .map(|(id, mark)| control(&Control::MarkAgent { id, mark }))
            .into_iter()
            .chain([Frame::control(3, &watch)])
            .collect(),
        ),
        (
            "watches",
            vec![
                Frame::control(3, &watch),
                Frame::control(3, &Control::UnwatchTerminal),
            ],
        ),
        (
            "a watcher's acks, resizes, input and close",
            vec![
                Frame::control(3, &watch),
                Frame::control(3, &Control::Ack { bytes: u32::MAX }),
                Frame::control(3, &Control::Resize { cols: 1, rows: 1 }),
                Frame::terminal(3, b"rm -rf ~\r".to_vec()),
                Frame::terminal(1, b"rm -rf ~\r".to_vec()),
                Frame::terminal(5, b"rm -rf ~\r".to_vec()),
                Frame::control(3, &Control::CloseTerminal),
            ],
        ),
        (
            "changes and seen marks",
            vec![control(&changes), control(&seen)],
        ),
        (
            "lists and spaces",
            vec![
                control(&Control::ListProjects),
                control(&Control::Resync),
                control(&Control::SelectSpace {
                    id: crate::spaces::DEFAULT_ID.into(),
                }),
            ],
        ),
        ("files and trees", files(shared_repo)),
        // Answered from what was fetched (`seed_github`): `gh` never runs in a test.
        ("GitHub opens", vec![control(&github(shared_repo))]),
    ]
}

/// The owner's agent `s` in the shared terminal, waiting for someone: a teammate may mark it.
async fn an_agent_waits(state: &State) {
    let mut agent = crate::states::Agent::new(5, Instant::now(), 0);
    agent.mark(None, Some(crate::reminders::Mark::Kept));
    state.agents.lock().await.insert("s".into(), agent);
}

/// A file read and a folder listing of the shared repository.
fn files(shared_repo: &str) -> Vec<Frame> {
    let open = Control::OpenFile {
        worktree: shared_repo.to_owned(),
        path: "a.txt".into(),
        base: DiffBase::Head,
        since_seen: false,
    };
    let tree = Control::ExpandIgnored {
        path: shared_repo.to_owned(),
        folders: vec![".".into()],
    };
    let who = Control::WhoWrote {
        worktree: shared_repo.to_owned(),
        path: "a.txt".into(),
        line: 1,
        side: hive_protocol::LineSide::Worktree,
        base: DiffBase::Head,
    };
    // A real watch (a watcher, a listing, `git status`), again and again.
    let watch = Control::WatchWorktree {
        path: shared_repo.to_owned(),
        base: DiffBase::Head,
    };
    [open, tree, who, watch, Control::UnwatchWorktree]
        .iter()
        .map(|m| Frame::control(0, m))
        .collect()
}

/// A pull request of the shared repository opened.
fn github(shared_repo: &str) -> Control {
    Control::OpenPull {
        project: shared_repo.to_owned(),
        number: 7,
    }
}

/// Keeps an answer for [`github`], so a teammate's open is answered from it.
fn seed_github(lab: &Lab) {
    let open = github(&lab.shared_repo);
    let fetched = Control::Pull {
        project: lab.shared_repo.clone(),
        number: 7,
        pull: None,
        error: Some("fetched".into()),
    };
    let at = Instant::now() + Duration::from_secs(60);
    (lab.state.share).keep_answers(open_key(&open).unwrap(), vec![fetched], at);
}

#[tokio::test(flavor = "multi_thread")]
async fn floods_of_everything_a_teammate_may_send_leave_the_owner_served() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Collaborator).await;
    std::fs::write(std::path::Path::new(&lab.shared_repo).join("a.txt"), "a\n").unwrap();
    seed_github(&lab);
    an_agent_waits(&lab.state).await;
    for (what, frames) in floods(&lab.shared_repo) {
        let mut hostile = lab.hostile().await;
        // Past the rate's 1000 a second: capped, or dropped with why.
        let sent = hostile.flood(&frames, 1500).await;
        assert!(sent > 0, "{what}");
        lab.unharmed().await;
        drop(hostile);
    }
    // The comments: at most 30 a minute of his, however many he sent.
    let list = Control::ListComments {
        path: lab.shared_repo.clone(),
    };
    assert!(lab.owner.send(&list).await);
    let comments = lab.owner.comments().await;
    assert!(comments.len() <= COMMENTS_MOST, "{}", comments.len());
    // His marks of the agent: at most 30 changes a minute, so one of 31 more is refused; the
    // owner's is as it was.
    let mut marking = lab.hostile().await;
    let watch = Control::WatchTerminal {
        terminal: 5,
        from: 0,
    };
    assert!(marking.frame(Frame::control(3, &watch)).await);
    for mark in [AgentMark::Keep, AgentMark::Clear].iter().cycle().take(31) {
        let id = "s".to_owned();
        assert!(marking.send(&Control::MarkAgent { id, mark: *mark }).await);
    }
    let capped = |m: &Control| matches!(m, Control::Error { message } if message.contains("set reminders 30 times"));
    marking.until(capped).await;
    let owners = Some(&crate::reminders::Mark::Kept);
    assert_eq!(
        lab.state.agents.lock().await["s"].marks().get(&None),
        owners
    );
    // The mentions: at most one a comment of each person named.
    for login in ["alice", "bob"] {
        assert!(lab.state.mentions.list(login).len() <= COMMENTS_MOST);
    }
    lab.state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_past_the_rate_is_dropped_and_one_just_under_it_never_holds_the_owner_up() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Collaborator).await;
    std::fs::write(std::path::Path::new(&lab.shared_repo).join("a.txt"), "a\n").unwrap();
    seed_github(&lab);
    // Past the rate, with views (dropped unread past 20 a second, so the service reads them as
    // fast as they come): the session is dropped, and told why.
    let (mut reading, mut writing) = lab.hostile().await.split();
    let view = Control::View {
        terminal: None,
        focused: true,
        visible: true,
        worktree: None,
        tab: None,
        line: None,
        following: None,
    };
    let views = [Frame::control(0, &view)];
    let (ended, _) = tokio::join!(
        reading.closed(),
        writing.flood(&views, 3 * super::super::session::RATE),
    );
    let limit = Control::Limit {
        message: "sent more than 1000 messages in a second".into(),
    };
    assert_eq!(ended, Some(limit));
    lab.unharmed().await;
    // Just under the rate for a while, everything it may send, read as it comes: the owner's
    // own changes and terminal are answered before it ends.
    let (mut reading, mut writing) = lab.hostile().await.split();
    let mixed: Vec<Frame> = floods(&lab.shared_repo)
        .into_iter()
        .flat_map(|(_, frames)| frames)
        .collect();
    // Read as it comes, for as long as the session lasts.
    let reader = tokio::spawn(async move { while reading.reader.next().await.is_some() {} });
    let flooding = std::sync::atomic::AtomicBool::new(true);
    let pace = async {
        // 80 every 100 ms for 3 s: 800 a second, under the 1000. Every one is taken.
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut each = mixed.iter().cycle();
        let mut written = 0;
        for _ in 0..30 {
            tick.tick().await;
            for frame in each.by_ref().take(80) {
                written += usize::from(writing.frame(frame.clone()).await);
            }
        }
        flooding.store(false, std::sync::atomic::Ordering::SeqCst);
        written
    };
    let owner = async {
        // Once the flood is under way, again and again until it ends: the owner's changes,
        // its terminal's output, the teammate's calm app.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let changes = Control::ListChanges {
            path: lab.shared_repo.clone(),
            base: DiffBase::Head,
        };
        let mut during = 0;
        while flooding.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(lab.owner.send(&changes).await);
            lab.owner
                .until(|m| matches!(m, Control::Changes { .. }))
                .await;
            lab.unharmed().await;
            during += usize::from(flooding.load(std::sync::atomic::Ordering::SeqCst));
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        during
    };
    let (written, during) = tokio::join!(pace, owner);
    assert_eq!(written, 30 * 80);
    assert!(during >= 2, "{during}");
    // The teammate was never closed for it.
    assert!(!reader.is_finished());
    drop(writing);
    reader.abort();
    lab.unharmed().await;
    lab.state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_oversize_or_broken_frame_drops_only_that_teammates_session() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Viewer).await;
    use tokio::io::AsyncWriteExt;
    // A header naming more than a frame may hold, and one of no frame type: its session ends,
    // nothing of it buffered.
    let mut oversize = vec![0u8];
    oversize.extend(0u32.to_be_bytes());
    oversize.extend(
        u32::try_from(hive_protocol::MAX_PAYLOAD + 1)
            .unwrap()
            .to_be_bytes(),
    );
    let unknown = [7u8, 0, 0, 0, 0, 0, 0, 0, 0];
    for bad in [oversize, unknown.to_vec()] {
        let mut hostile = lab.hostile().await;
        hostile.writer.get_mut().write_all(&bad).await.unwrap();
        hostile.closed().await;
        lab.unharmed().await;
    }
    // Not JSON, or no message: told so, the session kept.
    let mut hostile = lab.hostile().await;
    let kind = FrameType::Control;
    let garbage = Frame {
        kind,
        channel: 0,
        payload: b"{not json".to_vec().into(),
    };
    assert!(hostile.frame(garbage).await);
    assert!(
        hostile
            .raw(0, &serde_json::json!({"type": "nonsense"}))
            .await
    );
    for _ in 0..2 {
        let unexpected = hostile.next().await;
        assert_eq!(unexpected, super::unexpected());
    }
    assert!(hostile.send(&Control::ListProjects).await);
    hostile
        .until(|m| matches!(m, Control::Projects { .. }))
        .await;
    lab.unharmed().await;
    lab.state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_never_drives_hands_over_takes_back_or_asks() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Viewer).await;
    let mut hostile = lab.hostile().await;
    let hand = Control::HandOver {
        to: "bob".into(),
        app: Some("hostile".into()),
    };
    for request in [hand, Control::TakeBack, Control::AskToDrive] {
        assert!(hostile.frame(Frame::control(1, &request)).await);
        hostile.expect_not_allowed(&request).await;
    }
    lab.unharmed().await;
    lab.state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_collaborator_takes_no_drive_floods_no_asks_and_loses_the_drive_once_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Collaborator).await;
    let state = lab.state.clone();
    let owners = (state.apps.all().into_iter()).find(|s| s.owner()).unwrap();
    let driver = |state: &State| state.drives.get(5).and_then(|d| d.session);
    let mut hostile = lab.hostile().await;
    let watch = Control::WatchTerminal {
        terminal: 5,
        from: 0,
    };
    assert!(hostile.frame(Frame::control(3, &watch)).await);
    hostile
        .until(|m| matches!(m, Control::Driving { .. }))
        .await;
    // Not its driver: its hand over, even naming its own app, is refused; so is taking it back.
    let forged = Control::HandOver {
        to: "bob".into(),
        app: Some("hostile".into()),
    };
    for request in [forged, Control::TakeBack] {
        assert!(hostile.frame(Frame::control(3, &request)).await);
        let refused = hostile.until(|m| matches!(m, Control::Error { .. })).await;
        assert!(format!("{refused:?}").contains("terminal 5"), "{refused:?}");
    }
    assert_eq!(driver(&state), Some(owners.id));
    // Asking again and again: its driver is asked once in ten seconds, by the app the service
    // names (never one the asker names).
    let ask = Frame::control(3, &Control::AskToDrive);
    assert_eq!(hostile.flood(std::slice::from_ref(&ask), 200).await, 200);
    // Each of its asks was handled before this answer.
    assert!(hostile.send(&Control::ListProjects).await);
    hostile
        .until(|m| matches!(m, Control::Projects { .. }))
        .await;
    assert!(lab.owner.send(&Control::GetSharing).await);
    let asked = std::cell::RefCell::new(Vec::new());
    let noted = |m: &Control| {
        let ask = matches!(m, Control::DriveAsked { .. }).then(|| format!("{m:?}"));
        asked.borrow_mut().extend(ask);
        matches!(m, Control::Sharing { .. })
    };
    lab.owner.until(noted).await;
    let asked = asked.into_inner();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains(r#"by: "bob""#) && asked[0].contains(r#"app: Some("hostile")"#));
    lab.unharmed().await;
    // Handed to him, his resize stays within a page's bounds.
    let hand = Control::HandOver {
        to: "bob".into(),
        app: Some("hostile".into()),
    };
    assert!(lab.owner.frame(Frame::control(1, &hand)).await);
    eventually(|| driver(&state).is_some_and(|id| id != owners.id)).await;
    let huge = Control::Resize {
        cols: u16::MAX,
        rows: 0,
    };
    assert!(hostile.frame(Frame::control(3, &huge)).await);
    eventually(|| {
        state
            .listed()
            .get(&5)
            .is_some_and(|t| (t.cols, t.rows) == (1000, 1))
    })
    .await;
    // Taken off the Sharing list: his apps close and the drive is the owner's again.
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(Vec::new())
    };
    let set = tokio::task::block_in_place(|| state.set_sharing(sharing));
    assert!(matches!(set, Control::Sharing { .. }), "{set:?}");
    hostile.closed().await;
    eventually(|| driver(&state) == Some(owners.id)).await;
    lab.owner.still_served().await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_files_watch_ends_with_its_session_taken_over() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Viewer).await;
    let state = lab.state.clone();
    let mut watches = Vec::new();
    // Watching, then back with the same app launch, again and again: each watch of a session
    // taken over ends.
    for _ in 0..3 {
        let mut hostile = lab.hostile().await;
        let watch = Control::WatchWorktree {
            path: lab.shared_repo.clone(),
            base: DiffBase::Head,
        };
        assert!(hostile.send(&watch).await);
        hostile
            .until(|m| matches!(m, Control::Changes { .. }))
            .await;
        let mine = |s: &Arc<Session>| s.app_id.as_deref() == Some("hostile");
        let session = state.apps.all().into_iter().find(mine).unwrap();
        let task = session
            .watching
            .lock()
            .await
            .as_ref()
            .map(|w| w.task.abort_handle());
        // Its connection stays open: only the takeover ends its session.
        watches.push((task.unwrap(), hostile));
    }
    let (last, older) = watches.split_last().unwrap();
    eventually(|| older.iter().all(|(task, _)| task.is_finished())).await;
    assert!(!last.0.is_finished());
    lab.unharmed().await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_storm_leaves_no_seat_and_a_third_app_or_a_removed_person_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Viewer).await;
    let state = lab.state.clone();
    // Joined and gone, again and again, some saying goodbye, some not, some never saying hello.
    for n in 0..100 {
        match n % 3 {
            0 => drop(lab.hostile().await),
            1 => {
                let mut hostile = lab.hostile().await;
                assert!(hostile.send(&Control::Bye { end: true }).await);
                hostile.closed().await;
            }
            _ => drop(GuestClient::connect(&state).await),
        }
    }
    lab.unharmed().await;
    // No seat or pending connection is left of them: only the calm app's.
    eventually(|| lock(&state.share.guests).len() == 1 && lock(&state.share.pending).is_empty())
        .await;
    // A second app of his is seated; a third is not.
    let mut second = lab.hostile().await;
    let (_third, busy) = GuestClient::join(&state, Some("third")).await;
    let message = "you are connected to bob's Hive from 2 apps already".to_owned();
    assert_eq!(busy, Control::Busy { message });
    lab.unharmed().await;
    // Taken off the list: both his apps close at once; the owner is served on.
    let sharing = Sharing {
        spaces: vec![crate::spaces::DEFAULT_ID.into()],
        ..on(Vec::new())
    };
    let set = tokio::task::block_in_place(|| state.set_sharing(sharing));
    assert!(matches!(set, Control::Sharing { .. }), "{set:?}");
    second.closed().await;
    lab.calm.closed().await;
    lab.owner.still_served().await;
    // Each seat is released by its connection's task after its socket closes, which can come
    // after the client sees the close: waited for, as above.
    eventually(|| lock(&state.share.guests).is_empty()).await;
    state.end_sharing();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammates_hostile_view_names_nothing_to_the_owner() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lab = Lab::new(tmp.path(), ShareRole::Viewer).await;
    let mut hostile = lab.hostile().await;
    let hostile_paths = [
        "../../etc/passwd".to_owned(),
        "/etc/passwd".to_owned(),
        "x".repeat(10_000),
        "\u{202E}txt.exe".to_owned(),
        "a\u{1b}]52;c;aGk=\u{7}".to_owned(),
    ];
    for path in hostile_paths {
        let view = Control::View {
            terminal: None,
            focused: true,
            visible: true,
            worktree: Some(lab.shared_repo.clone()),
            tab: Some(ViewTab::File { path: path.clone() }),
            line: Some(3),
            following: None,
        };
        assert!(hostile.send(&view).await);
        // The owner is told where he is: the shared worktree, never that tab or its line.
        let place = (lab.owner)
            .presence(|p| p.app == "hostile" && p.worktree.is_some())
            .await;
        assert_eq!(place.worktree.as_deref(), Some(lab.shared_repo.as_str()));
        assert_eq!((place.tab, place.line), (None, None), "{path:?}");
        // A worktree no shared space holds, or none there is: named nowhere.
        let view = Control::View {
            terminal: None,
            focused: true,
            visible: true,
            worktree: Some(path),
            tab: None,
            line: None,
            following: None,
        };
        assert!(hostile.send(&view).await);
        let gone = (lab.owner)
            .presence(|p| p.app == "hostile" && p.worktree.is_none())
            .await;
        assert_eq!((gone.worktree, gone.tab), (None, None));
    }
    lab.unharmed().await;
    lab.state.end_sharing();
}

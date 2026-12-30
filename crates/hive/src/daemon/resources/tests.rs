use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use hive_protocol::multiplayer::SharedTerminal;
use hive_protocol::{Frame, ProcessUse, ShareRole};
use tokio::sync::mpsc::UnboundedReceiver;

use super::super::app::{Ended, app_frame};
use super::super::share::guest_frame;
use super::super::{Agent, test_app, test_guest, test_state};
use super::*;
use crate::{terminal, watch};

/// What a process of [`Fake`] does once signalled.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Signalled {
    #[default]
    Ends,
    /// Only once killed.
    IgnoresAsking,
    Stays,
    Refused,
    /// The signal fails, since it ended by itself meanwhile.
    Vanishes,
}

/// A process table made by the test: counts how often it is read, and signals nothing real.
#[derive(Default)]
pub(in super::super) struct Fake {
    table: Mutex<Vec<Sample>>,
    reads: AtomicUsize,
    then: Mutex<Signalled>,
    sent: Mutex<Vec<(i32, End)>>,
    /// In the table, but over since it was read.
    over: Mutex<Vec<i32>>,
}

impl Fake {
    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    /// The process `pid`, started by `ppid`, runs from now on.
    #[cfg(unix)]
    pub(in super::super) fn run(&self, pid: i32, ppid: i32) {
        let process = Sample {
            ppid,
            ..process(pid, pid, None)
        };
        self.table.lock().unwrap().push(process);
    }

    /// The signals sent since last asked.
    fn sent(&self) -> Vec<(i32, End)> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
}

impl procs::Table for Fake {
    fn read(&self) -> Vec<Sample> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.table.lock().unwrap().clone()
    }

    fn started(&self, pid: i32) -> Option<u64> {
        let over = self.over.lock().unwrap().contains(&pid);
        let table = self.table.lock().unwrap();
        let found = table.iter().find(|p| p.pid == pid && !over);
        found.map(|p| p.started)
    }

    fn parent(&self, pid: i32) -> Option<i32> {
        let table = self.table.lock().unwrap();
        table.iter().find(|p| p.pid == pid).map(|p| p.ppid)
    }

    fn end(&self, pid: i32, how: End) -> std::io::Result<()> {
        self.sent.lock().unwrap().push((pid, how));
        let then = *self.then.lock().unwrap();
        let ends = match then {
            Signalled::Ends | Signalled::Vanishes => true,
            Signalled::IgnoresAsking => how == End::Kill,
            Signalled::Stays | Signalled::Refused => false,
        };
        if ends {
            self.table.lock().unwrap().retain(|p| p.pid != pid);
        }
        match then {
            Signalled::Vanishes | Signalled::Refused => {
                Err(std::io::ErrorKind::PermissionDenied.into())
            }
            _ => Ok(()),
        }
    }
}

/// A test service whose processes are `Fake`'s.
pub(in super::super) fn service(dir: &Path) -> (Arc<State>, Arc<Fake>) {
    let mut state = test_state(dir);
    let fake = Arc::new(Fake::default());
    Arc::get_mut(&mut state).unwrap().table = Some(fake.clone());
    (state, fake)
}

/// The process `pid` of the session `session`, with `key`.
fn process(pid: i32, session: i32, key: Option<String>) -> Sample {
    Sample {
        pid,
        ppid: 1,
        session,
        terminal: false,
        started: 7,
        cpu: Duration::ZERO,
        memory: 10,
        name: format!("p{pid}"),
        mine: true,
        key,
    }
}

/// The terminal `id` of `opener`, open in `/r`, its shell leading the session `session`.
pub(in super::super) async fn open(state: &State, (id, session): (u32, i32), opener: &str) {
    let terminal = terminal::Terminal {
        session,
        watch: watch::Watch::default(),
        last_output: terminal::LastOutput::new(),
        claude_dir: None,
    };
    state.terminals.lock().await.insert(id, terminal);
    let entry = SharedTerminal {
        id,
        opener: opener.into(),
        opener_name: "Its Opener".into(),
        driver: opener.into(),
        driver_name: "Its Opener".into(),
        cwd: "/r".into(),
        worktree: Some("/w".into()),
        cols: 80,
        rows: 24,
        account: "Default".into(),
    };
    state.listed().insert(id, entry);
}

/// The next message queued for an app, at most 5 s from now.
async fn next(rx: &mut UnboundedReceiver<Frame>) -> Control {
    let frame = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await;
    frame.unwrap().unwrap().to_control().unwrap()
}

async fn asks(state: &Arc<State>, session: &Arc<Session>, message: Control) {
    app_frame(state, session, Frame::control(0, &message)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn processes_are_read_only_while_an_app_shows_them() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = service(dir.path());
    let (one, mut to_one, _out) = test_app(&state, None);
    let (two, mut to_two, _out_two) = test_app(&state, None);
    tokio::time::sleep(SECOND).await;
    assert_eq!(fake.reads(), 0, "nobody asked");

    asks(&state, &one, Control::WatchResources).await;
    let none = Control::Resources {
        available: true,
        memory: MEMORY,
        terminals: vec![],
        left: vec![],
        left_more: 0,
    };
    let start = Instant::now();
    assert_eq!(next(&mut to_one).await, none);
    assert_eq!(next(&mut to_one).await, none);
    assert!(start.elapsed() >= SECOND / 2, "{:?}", start.elapsed());
    assert_eq!(fake.reads(), 2);
    assert!(to_two.try_recv().is_err(), "only who asked");
    asks(&state, &one, Control::UnwatchResources).await;
    tokio::time::sleep(EVERY + SECOND).await;
    assert_eq!(fake.reads(), 2);

    // Asked twice: the first one's task ends, so one reads, not two.
    asks(&state, &two, Control::WatchResources).await;
    assert_eq!(next(&mut to_two).await, none);
    asks(&state, &two, Control::WatchResources).await;
    assert_eq!(next(&mut to_two).await, none);
    assert_eq!(next(&mut to_two).await, none);
    assert_eq!(fake.reads(), 5);
    // Its connection drops.
    state.unseat(&two, Ended::Dropped).await;
    tokio::time::sleep(EVERY + SECOND).await;
    assert_eq!(fake.reads(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_service_that_can_read_none_says_so_once_and_ends_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = test_state(dir.path());
    // As on native Windows.
    Arc::get_mut(&mut state).unwrap().table = None;
    let (one, mut to_one, _out) = test_app(&state, None);
    state.watch_resources(&one);
    let none = Control::Resources {
        available: false,
        memory: MEMORY,
        terminals: vec![],
        left: vec![],
        left_more: 0,
    };
    assert_eq!(next(&mut to_one).await, none);
    assert!(one.take_resources().is_none());
    let ended = state.end_left((40, 7), POLL).await;
    let none = "Hive cannot read what runs on Windows".to_owned();
    assert_eq!(ended, Err(none));
    assert!(!state.runs((40, 7)));
    // Nor can it tell its terminals from another run's.
    assert_eq!(keys(None, dir.path()).of(1), None);
}

/// `session`'s window is hidden, or shown again.
async fn show(state: &Arc<State>, session: &Arc<Session>, visible: bool) {
    let view = Control::View {
        terminal: None,
        focused: visible,
        visible,
        worktree: None,
        tab: None,
        line: None,
        following: None,
    };
    asks(state, session, view).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_window_pauses_the_reading_which_starts_again_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = service(dir.path());
    let (one, mut to_one, _out) = test_app(&state, None);
    // Another window of the owner's that stays shown is no reason to read for this one.
    let (_two, _to_two, _out_two) = test_app(&state, None);
    state.watch_resources(&one);
    next(&mut to_one).await;
    show(&state, &one, false).await;
    tokio::time::sleep(EVERY + SECOND).await;
    assert_eq!(fake.reads(), 1);
    let start = Instant::now();
    show(&state, &one, true).await;
    next(&mut to_one).await;
    assert!(start.elapsed() < SECOND, "{:?}", start.elapsed());
    // The second comes soon after, as at first: the CPU just told was the whole pause's.
    next(&mut to_one).await;
    assert!(start.elapsed() < EVERY, "{:?}", start.elapsed());
    // Shown all along, the next is a whole wait later.
    next(&mut to_one).await;
    assert!(start.elapsed() > EVERY, "{:?}", start.elapsed());
    assert_eq!(fake.reads(), 4);
}

/// Nothing holds the task's session once it is gone, and the task ends by itself, whether the
/// window was shown or hidden.
#[tokio::test(flavor = "multi_thread")]
async fn the_reading_ends_with_its_session() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = service(dir.path());
    for (visible, reads) in [(true, 1), (false, 2)] {
        let (one, mut to_one, _out) = test_app(&state, None);
        state.watch_resources(&one);
        next(&mut to_one).await;
        show(&state, &one, visible).await;
        let task = one.take_resources().unwrap();
        state.apps.lock().clear();
        drop(one);
        let ended = tokio::time::timeout(Duration::from_secs(10), task).await;
        ended.unwrap().unwrap();
        assert_eq!(fake.reads(), reads, "{visible}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_service_that_ends_stops_reading_first() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = service(dir.path());
    let (one, mut to_one, _out) = test_app(&state, None);
    state.watch_resources(&one);
    next(&mut to_one).await;
    let left = super::super::watches_left(&state).await;
    assert_eq!(left.len(), 1);
    for task in left {
        super::super::stop(task).await;
    }
    assert!(one.take_resources().is_none());
    tokio::time::sleep(SECOND * 2).await;
    assert_eq!(fake.reads(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_neither_sees_nor_ends_the_owners_processes() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = service(dir.path());
    *fake.table.lock().unwrap() = vec![process(40, 40, state.terminal_keys.of(3))];
    let space = Some(crate::spaces::DEFAULT_ID);
    let (bob, mut to_bob, _out) = test_guest(&state, ShareRole::Collaborator, space);
    for asked in [
        Control::WatchResources,
        Control::UnwatchResources,
        Control::EndProcess {
            pid: 40,
            started: 7,
        },
    ] {
        guest_frame(&state, &bob, Frame::control(0, &asked)).await;
        let request = super::super::roles::name(&asked);
        assert_eq!(next(&mut to_bob).await, Control::NotAllowed { request });
    }
    assert_eq!((fake.reads(), fake.sent()), (0, vec![]));
    // Nor is one of these messages his, sent him by mistake.
    state.end_process(&bob, 40, 7);
    tokio::time::sleep(SECOND).await;
    assert!(to_bob.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn each_terminal_and_each_left_process_is_named_and_placed() {
    let dir = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let root = crate::paths::canonical(project.path()).unwrap();
    let root = root.display().to_string();
    let (state, fake) = service(dir.path());
    state.projects.add(&root).unwrap();
    let (one, _to_one, _out) = test_app(&state, None);
    let me = state.login_of(&one);
    open(&state, (1, 10), &me).await;
    open(&state, (2, 20), "bob").await;
    // Closed, its processes held for its Undo: neither shown nor left behind.
    open(&state, (3, 30), &me).await;
    state.holds.keep(3);
    let mut agent = Agent::working(1, Instant::now());
    agent.title = Some("fix the login".into());
    let mut agents = state.agents.lock().await;
    agents.insert("b".into(), Agent::working(1, Instant::now()));
    agents.insert("a".into(), agent);
    agents.insert("c".into(), Agent::working(1, Instant::now()));
    drop(agents);
    // Its working folder, as `/proc` tells it.
    let cwd = |pid: i32, to: &str| {
        let folder = dir.path().join("procs").join(pid.to_string());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("stat"), format!("{pid} (x) S 1 {pid} {pid} 0")).unwrap();
        std::os::unix::fs::symlink(to, folder.join("cwd")).unwrap();
    };
    cwd(40, &root);
    cwd(41, "/");
    let closed = state.terminal_keys.of(4);
    *fake.table.lock().unwrap() = vec![
        process(10, 10, None),
        process(20, 20, None),
        process(30, 30, None),
        process(31, 31, state.terminal_keys.of(3)),
        process(40, 40, closed.clone()),
        process(41, 41, closed.clone()),
        process(42, 42, closed),
        process(50, 50, None),
    ];
    // More under the first than are named, each a child of the one before, the agent the last.
    let under = (60..67).map(|pid| Sample {
        ppid: if pid == 60 { 40 } else { pid - 1 },
        name: if pid == 66 { "claude" } else { "tmux" }.into(),
        ..process(pid, pid, None)
    });
    fake.table.lock().unwrap().extend(under);
    let used = |pid: u32| ProcessUse {
        pid,
        started: 7,
        name: format!("p{pid}"),
        cpu: None,
        memory: 10,
    };
    let terminal = |id: u32, agent, opener| TerminalUse {
        id,
        cwd: "/r".into(),
        worktree: Some("/w".into()),
        opener,
        agent,
        cpu: None,
        memory: 10,
        processes: vec![used(id * 10)],
        more: 0,
    };
    let left = |pid, cwd: Option<&str>, worktree: Option<&str>| LeftProcess {
        process: used(pid),
        cwd: cwd.map(str::to_owned),
        worktree: worktree.map(str::to_owned),
        below: Vec::new(),
        below_more: 0,
    };
    let first = LeftProcess {
        below: ["claude", "tmux", "tmux", "tmux", "tmux"]
            .map(str::to_owned)
            .into(),
        below_more: 2,
        ..left(40, Some(&root), Some(&root))
    };
    let (mut meter, mut places) = (Meter::default(), Places::new());
    let Control::Resources {
        available: true,
        memory: MEMORY,
        mut terminals,
        left: mut behind,
        left_more: 0,
    } = state.resources(&one, &mut meter, &mut places).await
    else {
        panic!("not the resources")
    };
    terminals.sort_by_key(|t| t.id);
    behind.sort_by_key(|p| p.process.pid);
    let agent = TerminalAgent {
        id: "a".into(),
        title: Some("fix the login".into()),
    };
    assert_eq!(
        terminals,
        [
            terminal(1, Some(agent), None),
            terminal(2, None, Some("Its Opener".into())),
        ]
    );
    assert_eq!(
        behind,
        [first, left(41, Some("/"), None), left(42, None, None),]
    );
    // Looked for once, and forgotten with its process.
    assert_eq!(places.len(), 3);
    std::fs::remove_file(dir.path().join("procs/40/cwd")).unwrap();
    fake.table.lock().unwrap().retain(|p| p.pid != 41);
    let again = state.resources(&one, &mut meter, &mut places).await;
    let Control::Resources { left: again, .. } = again else {
        panic!("not the resources")
    };
    assert!(again.iter().any(|p| p.cwd.as_ref() == Some(&root)));
    assert_eq!(places.len(), 2);
}

/// The error `end_process` answers with for the process 40 started at `started`, and the signals
/// it sent.
async fn ends(state: &State, fake: &Fake, started: u64) -> (Option<String>, Vec<(i32, End)>) {
    let error = state.end_left((40, started), POLL * 3).await.err();
    (error, fake.sent())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_left_process_is_asked_to_end_then_killed() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = service(dir.path());
    let (one, mut to_one, _out) = test_app(&state, None);
    let left = || vec![process(40, 40, state.terminal_keys.of(3))];
    let table = |table| *fake.table.lock().unwrap() = table;
    let then = |then| *fake.then.lock().unwrap() = then;
    let (ask, kill) = ((40, End::Ask), (40, End::Kill));

    table(left());
    asks(
        &state,
        &one,
        Control::EndProcess {
            pid: 40,
            started: 7,
        },
    )
    .await;
    let ended = |error| Control::ProcessEnded {
        pid: 40,
        started: 7,
        error,
    };
    assert_eq!(next(&mut to_one).await, ended(None));
    assert_eq!(fake.sent(), [ask]);

    table(left());
    then(Signalled::IgnoresAsking);
    assert_eq!(ends(&state, &fake, 7).await, (None, vec![ask, kill]));

    table(left());
    then(Signalled::Stays);
    let still = "It is still running, even after it was killed".to_owned();
    assert_eq!(ends(&state, &fake, 7).await, (Some(still), vec![ask, kill]));

    then(Signalled::Refused);
    let refused = "The system refused: permission denied".to_owned();
    assert_eq!(
        ends(&state, &fake, 7).await,
        (Some(refused.clone()), vec![ask])
    );
    state.end_process(&one, 40, 7);
    assert_eq!(next(&mut to_one).await, ended(Some(refused)));
    fake.sent();

    // It ended by itself as it was signalled.
    then(Signalled::Vanishes);
    assert_eq!(ends(&state, &fake, 7).await, (None, vec![ask]));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_same_process_still_left_behind_is_signalled() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = service(dir.path());
    let table = |table| *fake.table.lock().unwrap() = table;
    let not = Some("It is not a process that a closed terminal left behind".to_owned());

    // Gone: nothing to end.
    assert_eq!(ends(&state, &fake, 7).await, (None, vec![]));
    // Its pid is another process's by now, a left one too.
    table(vec![process(40, 40, state.terminal_keys.of(3))]);
    assert_eq!(ends(&state, &fake, 8).await, (None, vec![]));
    // It ended just after they were all read.
    fake.over.lock().unwrap().push(40);
    assert_eq!(ends(&state, &fake, 7).await, (None, vec![]));
    fake.over.lock().unwrap().clear();
    // No terminal's; another user's; an open terminal's, by its session and by its key.
    table(vec![process(40, 40, None)]);
    assert_eq!(ends(&state, &fake, 7).await, (not.clone(), vec![]));
    table(vec![Sample {
        mine: false,
        ..process(40, 40, state.terminal_keys.of(3))
    }]);
    assert_eq!(ends(&state, &fake, 7).await, (not.clone(), vec![]));
    open(&state, (3, 30), "bob").await;
    table(vec![process(40, 40, state.terminal_keys.of(3))]);
    assert_eq!(ends(&state, &fake, 7).await, (not.clone(), vec![]));
    table(vec![process(40, 30, state.terminal_keys.of(4))]);
    assert_eq!(ends(&state, &fake, 7).await, (not.clone(), vec![]));
    // The system's first two, this service, and a pid no system gives.
    let me = std::process::id();
    let mine = std::iter::once(me.cast_signed()).chain([0, 1]);
    table(
        mine.map(|pid| process(pid, 40, state.terminal_keys.of(5)))
            .collect(),
    );
    let (one, mut to_one, _out) = test_app(&state, None);
    for (pid, error) in [(0, &not), (1, &not), (me, &not), (u32::MAX, &not)] {
        state.end_process(&one, pid, 7);
        let ended = Control::ProcessEnded {
            pid,
            started: 7,
            error: error.clone(),
        };
        assert_eq!(next(&mut to_one).await, ended);
    }
    assert_eq!(fake.sent(), []);
}

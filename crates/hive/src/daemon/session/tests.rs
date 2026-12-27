// Teammates join a remote Linux service only: their sessions are tested on Unix.
#![cfg(unix)]

use super::*;
use hive_protocol::{ShareRole, SpaceEnv, WorktreeStatus};
use serde_json::json;
use std::sync::atomic::Ordering;

fn guest() -> Who {
    Some(Guest {
        name: "bob".into(),
        display: "Bob".into(),
        role: ShareRole::Viewer,
    })
}

/// A session of `who`, with its control queue's receiving end.
fn session(who: Who, space: Option<&str>) -> (Session, mpsc::UnboundedReceiver<Frame>) {
    let (control, queued) = mpsc::unbounded_channel();
    let (terminal, _) = mpsc::unbounded_channel();
    let space = space.map(str::to_owned);
    let session = Session::new(1, who, (None, None), space, control, terminal);
    (session, queued)
}

/// What `queued` holds: each frame's channel and message.
fn sent(queued: &mut mpsc::UnboundedReceiver<Frame>) -> Vec<(u32, Control)> {
    std::iter::from_fn(|| queued.try_recv().ok())
        .map(|frame| (frame.channel, frame.to_control().unwrap()))
        .collect()
}

fn worktree(path: &str, status: Option<WorktreeStatus>) -> Worktree {
    Worktree {
        id: path.into(),
        name: path.into(),
        path: path.into(),
        branch: Some("main".into()),
        main: true,
        claude: false,
        status,
        review_of: None,
    }
}

fn project(id: &str, parent: Option<&str>) -> Project {
    Project {
        id: id.into(),
        name: id.into(),
        path: id.into(),
        worktrees: vec![worktree(id, None)],
        error: None,
        group: false,
        folder: false,
        parent: parent.map(str::to_owned),
        jj: false,
        trunk: None,
    }
}

fn space(id: &str, projects: &[&str]) -> Space {
    Space {
        id: id.into(),
        name: id.to_uppercase(),
        projects: projects.iter().map(|p| (*p).to_owned()).collect(),
        groups: vec![],
        env: SpaceEnv {
            claude_account: Some("/h/.hive/accounts/work".into()),
            ..SpaceEnv::default()
        },
    }
}

/// `work` (`/r` and the group `/g`) shared; `home` (`/x`) not.
fn scope() -> Scope {
    let spaces = [space("work", &["/r", "/g"]), space("home", &["/x"])];
    Scope::new(&spaces, &["work".into()])
}

#[test]
fn a_session_knows_its_terminals_by_its_own_channels_both_ways() {
    let mut channels = Channels::default();
    // Unmapped: the owner's are the ids themselves (one app, a kept terminal); a teammate's
    // know none.
    assert_eq!(channels.terminal(4, true), Some(4));
    assert_eq!(channels.channel(4, true), Some(4));
    assert_eq!(channels.terminal(4, false), None);
    assert_eq!(channels.channel(4, false), None);
    // Mapped: both ways, for both.
    channels.map(1, 7);
    assert_eq!(channels.terminal(1, false), Some(7));
    assert_eq!(channels.channel(7, false), Some(1));
    assert!(channels.maps(7) && !channels.maps(1));
    // An owner's channel 1 is taken: the terminal 1 of another app is not shown on it.
    assert_eq!(channels.channel(1, true), None);
    assert_eq!(channels.terminal(1, true), Some(7));
    // Mapped again, either way: the old pairing goes.
    channels.map(1, 8);
    assert_eq!(channels.channel(7, false), None);
    channels.map(2, 8);
    assert_eq!(channels.terminal(1, false), None);
    assert_eq!(channels.mapped().collect::<Vec<_>>(), [8]);
    // Ended: gone; ending one it never had changes nothing.
    channels.unmap(8);
    channels.unmap(9);
    assert_eq!(channels.terminal(2, false), None);
    assert_eq!(channels.mapped().count(), 0);
}

#[test]
fn the_scope_holds_the_shared_spaces_projects_without_their_environment() {
    let scope = scope();
    assert_eq!(scope.first(), Some("work".into()));
    assert!(scope.holds(&project("/r", None)));
    // A group's repository, by its group.
    assert!(scope.holds(&project("/g/a", Some("/g"))));
    assert!(!scope.holds(&project("/x", None)));
    assert!(!scope.holds(&project("/x/a", Some("/x"))));
    assert_eq!(scope.spaces.len(), 1);
    assert_eq!(scope.spaces[0].env, SpaceEnv::default());
    assert_eq!(Scope::new(&[], &[]).first(), None);
}

#[test]
fn the_owners_session_gets_everything_as_it_is() {
    let (owner, mut queued) = session(None, None);
    assert!(owner.owner() && owner.guest().is_none());
    let settings = Control::Settings {
        settings: Default::default(),
        problems: Vec::new(),
    };
    owner.reply(3, &settings, None);
    let spaces = Control::Spaces {
        spaces: vec![space("home", &["/x"])],
        current: "home".into(),
    };
    owner.deliver(0, &spaces, (Some(&scope()), &HashSet::new()));
    // A terminal's: on the id itself, since it maps none.
    owner.deliver(5, &Control::UnhookedAgent, (None, &HashSet::new()));
    assert_eq!(
        sent(&mut queued),
        [(3, settings), (0, spaces), (5, Control::UnhookedAgent)]
    );
    // A frame already on its channel, as it is.
    owner.frame(Frame::data(9, "bytes"));
    assert_eq!(queued.try_recv().unwrap(), Frame::data(9, "bytes"));
    let projects = [project("/r", None), project("/x", None)];
    assert_eq!(owner.view(&projects, None).len(), 2);
}

#[test]
fn a_teammates_session_gets_the_shared_spaces_only_and_never_the_owners_own() {
    let (bob, mut queued) = session(guest(), Some("work"));
    assert_eq!(bob.guest().unwrap().name, "bob");
    let scope = scope();
    let all = vec![
        project("/r", None),
        project("/g/a", Some("/g")),
        project("/x", None),
    ];
    // Their spaces, without the environment, with his own selected one.
    let spaces = Control::Spaces {
        spaces: vec![space("work", &["/r", "/g"]), space("home", &["/x"])],
        current: "home".into(),
    };
    bob.deliver(0, &spaces, (Some(&scope), &HashSet::new()));
    let projects = Control::Projects {
        projects: all.clone(),
    };
    bob.deliver(0, &projects, (Some(&scope), &HashSet::new()));
    // Statuses of what he was sent only.
    let status = |path: &str| Control::WorktreeStatus {
        path: path.into(),
        status: None,
    };
    bob.deliver(0, &status("/x"), (Some(&scope), &HashSet::new()));
    bob.deliver(0, &status("/g/a"), (Some(&scope), &HashSet::new()));
    // Refusals as they are, on any channel; the owner's own never.
    let refused = Control::NotAllowed {
        request: "save_file".into(),
    };
    bob.reply(2, &refused, None);
    let settings = Control::Settings {
        settings: Default::default(),
        problems: Vec::new(),
    };
    bob.reply(0, &settings, Some(&scope));
    // Without a scope, neither spaces nor projects.
    bob.deliver(0, &spaces, (None, &HashSet::new()));
    bob.deliver(0, &projects, (None, &HashSet::new()));
    // A terminal it does not know.
    bob.deliver(5, &refused, (Some(&scope), &HashSet::new()));
    let mut shared = space("work", &["/r", "/g"]);
    shared.env = SpaceEnv::default();
    let shown = Control::Projects {
        projects: all[..2].to_vec(),
    };
    assert_eq!(
        sent(&mut queued),
        [
            (
                0,
                Control::Spaces {
                    spaces: vec![shared],
                    current: "work".into()
                }
            ),
            (0, shown),
            (0, status("/g/a")),
            (2, refused.clone()),
        ]
    );
    assert_eq!(bob.view(&all, Some(&scope)).len(), 2);
    assert!(bob.view(&all, None).is_empty());
    // One it knows, by its channel.
    bob.channels().map(1, 5);
    bob.deliver(5, &refused, (Some(&scope), &HashSet::new()));
    assert_eq!(sent(&mut queued), [(1, refused)]);
    // A project that left the shared spaces: its statuses no longer reach him, though he was
    // sent it, nor any without a scope.
    let left = Scope::new(&[space("work", &["/r"])], &["work".into()]);
    bob.deliver(0, &status("/g/a"), (Some(&left), &HashSet::new()));
    bob.deliver(0, &status("/r"), (None, &HashSet::new()));
    bob.deliver(0, &status("/r"), (Some(&left), &HashSet::new()));
    assert_eq!(sent(&mut queued), [(0, status("/r"))]);
}

#[test]
fn a_session_notes_the_worktrees_it_is_sent_without_their_status() {
    let (owner, _queued) = session(None, None);
    let status = WorktreeStatus {
        changes: 1,
        added: 1,
        removed: 0,
        ahead: None,
        behind: None,
        merged: false,
        last_commit_ms: 0,
    };
    let mut with = project("/r", None);
    with.worktrees = vec![worktree("/r", Some(status))];
    let listed = [project("/r", None), project("/x", None)];
    assert!(!owner.known(&listed.iter().collect::<Vec<_>>()));
    owner.reply(
        0,
        &Control::Projects {
            projects: vec![with.clone()],
        },
        None,
    );
    assert!(owner.known(&[&listed[0]]));
    assert!(!owner.known(&listed.iter().collect::<Vec<_>>()));
    // A delta adds or replaces one project; its removal forgets it.
    let added = Control::ProjectAdded {
        project: listed[1].clone(),
    };
    owner.reply(0, &added, None);
    assert!(owner.known(&listed.iter().collect::<Vec<_>>()));
    for message in [
        Control::ProjectCreated {
            project: with.clone(),
            path: "/r".into(),
        },
        Control::WorktreeCreated {
            project: with.clone(),
            path: "/r".into(),
            notes: vec![],
        },
        Control::WorktreeRemoved {
            project: with.clone(),
            path: "/r".into(),
        },
        Control::WorktreeRenamed {
            project: with.clone(),
            from: "/r".into(),
            path: "/r".into(),
        },
        Control::BroughtBack {
            project: with.clone(),
            path: "/r".into(),
            commits: 0,
            fast_forward: true,
        },
    ] {
        owner.reply(0, &message, None);
        assert!(
            owner.known(&listed.iter().collect::<Vec<_>>()),
            "{message:?}"
        );
    }
    let mut moved = listed[0].clone();
    moved.worktrees.push(worktree("/r/w", None));
    assert!(!owner.known(&[&moved, &listed[1]]));
    owner.reply(0, &Control::ProjectRemoved { id: "/x".into() }, None);
    assert!(owner.known(&[&listed[0]]));
    // Anything else changes nothing.
    owner.reply(0, &Control::UnhookedAgent, None);
    assert!(owner.known(&[&listed[0]]));
    assert!(owner.sees("/r", None) && !owner.sees("/x", None));
}

#[test]
fn a_session_keeps_its_own_view_lists_and_visibility() {
    let (owner, _queued) = session(None, None);
    assert_eq!(owner.watched(), 0);
    owner.watch(7);
    assert_eq!(owner.watched(), 7);
    assert!(owner.visible.load(Ordering::Relaxed));
    *owner.listed() = Some(Control::ListSessions);
    *owner.scripted() = Some(Control::ListSessions);
    assert_eq!(*owner.listed(), Some(Control::ListSessions));
    assert_eq!(*owner.scripted(), Some(Control::ListSessions));
    assert_eq!(owner.terminal_of(3), Some(3));
    let (bob, _queued) = session(guest(), None);
    assert_eq!(bob.terminal_of(3), None);
    let close = Arc::new(Notify::new());
    let bob = bob.closed_by(close.clone());
    assert!(Arc::ptr_eq(&bob.close, &close));
}

#[test]
fn the_sessions_are_listed_and_left_once() {
    let sessions = Sessions::default();
    let (one, _q1) = session(None, None);
    let (control, _q2) = mpsc::unbounded_channel();
    let (terminal, _) = mpsc::unbounded_channel();
    let two = Session::new(2, guest(), (None, None), None, control, terminal);
    let (one, two) = (Arc::new(one), Arc::new(two));
    sessions.lock().extend([one.clone(), two.clone()]);
    assert_eq!(sessions.all().len(), 2);
    assert!(sessions.remove(&one));
    assert!(!sessions.remove(&one));
    let left: Vec<u64> = sessions.all().iter().map(|s| s.id).collect();
    assert_eq!(left, [2]);
}

#[test]
fn a_teammate_past_a_thousand_messages_or_sixteen_mib_a_second_is_dropped() {
    let now = Instant::now();
    let control = Frame::control(0, &Control::ListProjects);
    let mut rate = Rate::default();
    for _ in 0..RATE {
        assert_eq!(rate.count(now, &control), Ok(()));
    }
    let too_many = Err("sent more than 1000 messages in a second".to_owned());
    assert_eq!(rate.count(now, &control), too_many);
    // A second later, counted afresh.
    let later = now + RATE_WINDOW;
    let mut rate = Rate::default();
    for _ in 0..RATE {
        rate.count(now, &control).unwrap();
    }
    assert_eq!(rate.count(later, &control), Ok(()));
    assert_eq!(
        rate.count(later - Duration::from_millis(1), &control),
        Ok(())
    );
    // Terminal input counts its bytes, never as a message.
    let mut rate = Rate::default();
    let mib = Frame::terminal(1, vec![b'x'; 1 << 20]);
    for _ in 0..RATE_BYTES >> 20 {
        assert_eq!(rate.count(now, &mib), Ok(()));
    }
    assert_eq!(rate.frames, 0);
    let too_big = Err("sent more than 16 MiB in a second".to_owned());
    assert_eq!(rate.count(now, &Frame::terminal(1, "x")), too_big);
}

#[test]
fn a_queue_past_its_frames_or_bytes_is_over_its_cap() {
    assert_eq!(GUEST_CAP.over(QUEUE_FRAMES, QUEUE_BYTES), None);
    assert_eq!(
        GUEST_CAP.over(QUEUE_FRAMES + 1, 0),
        Some("left more than 1024 messages unread".into())
    );
    assert_eq!(
        GUEST_CAP.over(0, QUEUE_BYTES + 1),
        Some("left more than 64 MiB unread".into())
    );
}

/// A message of the service's from its JSON.
fn message(json: serde_json::Value) -> Control {
    serde_json::from_value(json).unwrap()
}

#[test]
fn a_teammate_gets_its_terminals_worktrees_projects_and_sessions_its_way() {
    let (bob, mut queued) = session(guest(), Some("work"));
    let scope = scope();
    let none = HashSet::new();
    let to =
        |message: &Control, terminal: u32| bob.deliver(terminal, message, (Some(&scope), &none));
    let projects = Control::Projects {
        projects: vec![
            project("/r", None),
            project("/g/a", Some("/g")),
            project("/x", None),
        ],
    };
    to(&projects, 0);
    sent(&mut queued);
    // Its own terminal's messages on its channel, a terminal's notification never an OS one; of the service's
    // channel (none of its terminals) nothing.
    bob.channels().map(2, 7);
    let opened = message(json!({"type": "terminal_opened", "worktree": "/r", "account": "Work"}));
    let alert = Control::TerminalNotification {
        title: "t".into(),
        body: "b".into(),
        notify: true,
        quiet: false,
    };
    let hushed = Control::TerminalNotification {
        title: "t".into(),
        body: "b".into(),
        notify: false,
        quiet: false,
    };
    for message in [&opened, &alert] {
        to(message, 7);
        to(message, 0);
    }
    assert_eq!(sent(&mut queued), [(2, opened), (2, hushed)]);
    let state = message(json!({
        "type": "agent_state", "id": "s", "state": "working", "urgency": 2, "pending": true,
        "interrupted": false, "alert": null, "notify": true, "subagents": [], "activity": null,
        "since_ms": 0, "background": []
    }));
    // An agent's state passes as it is: its alerts were made for this session (29.16).
    to(&state, 7);
    assert_eq!(sent(&mut queued), [(2, state)]);
    // Of a worktree it was sent of a shared space only; sent to every session, a diff without
    // anyone's seen marks or counts (they are someone else's).
    let changes = |path: &str, seen: &str| {
        message(json!({
            "type": "changes", "path": path, "base": "head", "branch": null, "base_error": null,
            "files": [{"path": "a", "status": "modified", "old_path": null, "added": 1,
                       "removed": 0, "staged": null, "seen": seen, "since_seen": true}],
            "added": 1, "removed": 0, "error": null, "turns": [],
            "seen_by": [{"name": "alice", "count": 1}], "not_marked": "a"
        }))
    };
    let unseen = message(json!({
        "type": "changes", "path": "/r", "base": "head", "branch": null, "base_error": null,
        "files": [{"path": "a", "status": "modified", "old_path": null, "added": 1,
                   "removed": 0, "staged": null}],
        "added": 1, "removed": 0, "error": null, "turns": []
    }));
    to(&changes("/x", "seen"), 0);
    to(&changes("/r", "seen"), 0);
    let saved = Control::FileSaved {
        worktree: "/g/a".into(),
        path: "a".into(),
        version: "1".into(),
    };
    to(&saved, 0);
    assert_eq!(sent(&mut queued), [(0, unseen), (0, saved)]);
    // A reply to its own request carries its own marks and the others' counts, as computed.
    let own = changes("/r", "changed");
    bob.reply(0, &own, Some(&scope));
    assert_eq!(sent(&mut queued), [(0, own)]);
    // A project of a shared space, by the project it carries or by an id it was sent.
    let created = |id: &str| Control::WorktreeCreated {
        project: project(id, None),
        path: id.into(),
        notes: vec![],
    };
    let branches = |id: &str| Control::Branches {
        project: id.into(),
        local: vec![],
        remote: vec![],
        current: None,
        error: None,
    };
    for id in ["/x", "/r"] {
        to(&created(id), 0);
        to(&branches(id), 0);
    }
    to(&branches("/g/a"), 0);
    assert_eq!(
        sent(&mut queued),
        [
            (0, created("/r")),
            (0, branches("/r")),
            (0, branches("/g/a"))
        ]
    );
    // The sessions of the shared spaces only, without their log, account folder or resume
    // command.
    let listed = |project: &str, log: &str, dir: Option<&str>, resume: Option<&str>| {
        json!({
            "id": project, "project": project, "worktree": project, "cwd": project,
            "title": null, "last_role": null, "last_text": null, "messages": 1, "model": null,
            "branch": null, "context_tokens": 0, "output_tokens": 0, "updated_ms": 0,
            "log": log, "state": "idle", "running": false, "config_dir": dir,
            "resume_command": resume, "files_changed": 0
        })
    };
    let sessions = message(json!({
        "type": "sessions",
        "sessions": [
            listed("/r", "/h/.claude/projects/r/s.jsonl", Some("/h/.hive/accounts/work"), Some("claude -r s")),
            listed("/x", "/h/.claude/projects/x/s.jsonl", None, None),
        ],
        "error": null,
        "truncated": false
    }));
    to(&sessions, 0);
    let shown = message(json!({
        "type": "sessions",
        "sessions": [listed("/r", "", None, None)],
        "error": null,
        "truncated": false
    }));
    assert_eq!(sent(&mut queued), [(0, shown)]);
    // Never the owner's alone, nor anything without the shared spaces but a refusal.
    to(
        &Control::Notice {
            message: "m".into(),
        },
        0,
    );
    bob.deliver(0, &branches("/r"), (None, &none));
    assert!(sent(&mut queued).is_empty());
    // A message of no worktree or project is of none (the audiences never ask that of one).
    assert_eq!(worktree_of(&Control::UnhookedAgent), None);
    assert!(project_of(&Control::UnhookedAgent).is_none());
    assert_eq!(project_id_of(&Control::UnhookedAgent), None);
    assert_eq!(quiet(&Control::UnhookedAgent), Control::UnhookedAgent);
    // A session's files of the worktrees it was sent only (D29.9).
    let file = |worktree: &str| {
        json!({"worktree": worktree, "path": "a", "edits": 1, "lines_now": 1,
               "first_line": null, "last_ms": 0})
    };
    let files = |worktrees: &[&str]| {
        let files: Vec<_> = worktrees.iter().map(|w| file(w)).collect();
        message(json!({"type": "session_files", "id": "s", "files": files, "truncated": false}))
    };
    to(&files(&["/r", "/x"]), 0);
    assert_eq!(sent(&mut queued), [(0, files(&["/r"]))]);
    // A shared project it was sent leaving: told; one it was never sent, not.
    let removed = |id: &str| Control::ProjectRemoved { id: id.into() };
    to(&removed("/x"), 0);
    to(&removed("/r"), 0);
    assert_eq!(sent(&mut queued), [(0, removed("/r"))]);
    // Its selected space is its own.
    bob.select("home");
    assert_eq!(bob.space().as_deref(), Some("home"));
    assert!(scope.has_space("work") && !scope.has_space("home"));
}

#[tokio::test]
async fn a_teammates_work_is_bounded_held_by_its_tasks_and_stopped_with_it() {
    // A task stopped ends at once; one that does not, fails this test, never hangs it.
    let ended = async |task: tokio::task::JoinHandle<()>| {
        let ended = tokio::time::timeout(Duration::from_secs(5), task).await;
        ended.expect("still running").unwrap_err().is_cancelled()
    };
    // A request that started no task gives its place back: with one place, the next is
    // served only then.
    let (one, _queued) = session(guest(), None);
    let one = one.bounded(1);
    assert!(one.begin());
    assert!(!one.begin());
    assert!(one.begin());
    one.done();
    assert!(one.begin());
    one.done();
    let (bob, _queued) = session(guest(), None);
    let bob = bob.bounded(2);
    // Two places: each request's task holds its own; a third is refused.
    assert!(bob.begin());
    let first = bob.spawn(std::future::pending());
    assert!(bob.begin());
    let second = bob.spawn(std::future::pending());
    assert!(!bob.begin());
    bob.done();
    // Its session ends: its tasks are stopped, their places given back.
    bob.stop_work();
    assert!(ended(first).await);
    assert!(ended(second).await);
    assert!(bob.begin());
    bob.done();
    assert!(bob.begin());
    assert!(bob.begin());
    // A finished task's place is given back, and it is no longer tracked.
    bob.spawn(async {}).await.unwrap();
    assert!(bob.begin());
    // The owner's is never bounded, nor its tasks stopped.
    let (owner, _queued) = session(None, None);
    assert!(owner.begin());
    let running = owner.spawn(async {});
    // But none of its `get_moved`s is waited for any more (37.16).
    let asked = owner.moves.next();
    assert!(owner.moves.latest(asked));
    owner.stop_work();
    assert!(!owner.moves.latest(asked));
    running.await.unwrap();
}

#[test]
fn a_watched_terminal_counts_what_its_queue_holds_until_written() {
    let watched = Watched::default();
    assert!(!watched.watches(3) && watched.stop(3).is_none());
    let queued = watched.start(3, (7, None));
    assert_eq!(
        (watched.terminal(3), watched.channel_of(7)),
        (Some(7), Some(3))
    );
    queued.fetch_add(10, Ordering::Relaxed);
    watched.written(3, 4);
    assert_eq!(queued.load(Ordering::Relaxed), 6);
    // Another channel's, nothing.
    watched.written(4, 1);
    assert_eq!(watched.channels(), [3]);
    // Unwatched with some still queued: still counted, and a new watch of that terminal (on
    // any channel) goes on from there.
    assert_eq!(watched.stop(3), Some(7));
    assert!(!watched.watches(3) && watched.stop(3).is_none());
    assert_eq!((watched.terminal(3), watched.channel_of(7)), (None, None));
    assert!(watched.channels().is_empty());
    let again = watched.start(5, (7, None));
    assert_eq!(again.load(Ordering::Relaxed), 6);
    // Written out, the old channel is forgotten; more than it holds is all of it.
    watched.written(3, 100);
    assert_eq!(again.load(Ordering::Relaxed), 0);
    assert_eq!(watched.stop(5), Some(7));
    assert!(watched.start(6, (7, None)).load(Ordering::Relaxed) == 0);
    assert_eq!(watched.channels(), [6]);
}

#[test]
fn a_teammate_is_told_of_the_terminals_of_the_worktrees_it_was_sent_only() {
    let (bob, mut queued) = session(guest(), Some("work"));
    let scope = scope();
    let none = HashSet::new();
    let projects = Control::Projects {
        projects: vec![project("/r", None), project("/x", None)],
    };
    bob.deliver(0, &projects, (Some(&scope), &none));
    sent(&mut queued);
    let terminal = |id: u32, worktree: Option<&str>| hive_protocol::multiplayer::SharedTerminal {
        id,
        opener: "alice".into(),
        opener_name: "Alice".into(),
        driver: "alice".into(),
        driver_name: "Alice".into(),
        cwd: "/r".into(),
        worktree: worktree.map(str::to_owned),
        cols: 80,
        rows: 24,
        account: "Default".into(),
    };
    let all = Control::Terminals {
        terminals: vec![
            terminal(1, Some("/r")),
            terminal(2, Some("/x")),
            terminal(3, None),
        ],
    };
    bob.deliver(0, &all, (Some(&scope), &none));
    let shown = Control::Terminals {
        terminals: vec![terminal(1, Some("/r"))],
    };
    assert_eq!(sent(&mut queued), [(0, shown)]);
    // The owner's are all of them.
    let (owner, mut mine) = session(None, None);
    owner.deliver(0, &all, (Some(&scope), &none));
    assert_eq!(sent(&mut mine), [(0, all)]);
}

#[test]
fn an_own_terminal_watched_counts_its_queue_and_is_listed_until_disowned() {
    let watched = Watched::default();
    let (frames, _rx) = tokio::sync::mpsc::unbounded_channel();
    let output = crate::terminal::Output::new(4, frames, true);
    // A watch of another's terminal is no own one.
    let _ = watched.start(3, (7, None));
    let queued = watched.own(4, (9, output.clone()));
    assert_eq!(watched.owned(), [(4, 9)]);
    // Its count is the one its writer counts down.
    queued.fetch_add(10, Ordering::Relaxed);
    watched.written(4, 6);
    assert_eq!(queued.load(Ordering::Relaxed), 4);
    // Own again: the same count for the same terminal, a fresh one for another.
    assert_eq!(
        watched.own(4, (9, output.clone())).load(Ordering::Relaxed),
        4
    );
    assert_eq!(
        watched.own(4, (10, output.clone())).load(Ordering::Relaxed),
        0
    );
    // Disowned with some still queued: held, counted down until written; with none, gone.
    let queued = watched.own(4, (9, output.clone()));
    queued.fetch_add(3, Ordering::Relaxed);
    watched.disown(4);
    assert!(watched.owned().is_empty() && watched.holds(4));
    watched.written(4, 3);
    assert!(!watched.holds(4));
    let _ = watched.own(5, (9, output));
    watched.disown(5);
    assert!(!watched.holds(5));
    // Disowning a watch that is not an own one leaves it.
    watched.disown(3);
    assert!(watched.watches(3));
}

#[tokio::test]
async fn what_its_writer_writes_of_a_terminal_it_drives_is_counted_down_until_it_ends() {
    let watched = Watched::default();
    let (frames, _rx) = tokio::sync::mpsc::unbounded_channel();
    let output = crate::terminal::Output::new(4, frames, false);
    assert!(output.send(b"abcdef").await);
    watched.drive(4, (9, output.queue()));
    watched.written(4, 2);
    assert_eq!(output.queue().queued(), 4);
    // Another channel's, or another terminal ending: still counted.
    watched.written(5, 2);
    watched.forget(8);
    assert_eq!(output.queue().queued(), 4);
    watched.written(4, 1);
    assert_eq!(output.queue().queued(), 3);
    // Its terminal ended: nothing more of it is counted.
    watched.forget(9);
    watched.written(4, 3);
    assert_eq!(output.queue().queued(), 3);
}

#[test]
fn every_message_of_a_worktree_or_project_audience_names_its_place() {
    // The protocol's sample of every message the app receives (9.25): a teammate's session
    // filters each by the place its audience reads, so none may lack it.
    let samples: Vec<Control> = serde_json::from_str(include_str!(
        "../../../../hive-protocol/tests/app-messages.json"
    ))
    .unwrap();
    let mut placed = 0;
    for message in &samples {
        let place = match roles::audience(message) {
            Audience::Status | Audience::Worktree => worktree_of(message).map(str::to_owned),
            Audience::Project => project_of(message).map(|p| p.id.clone()),
            Audience::ProjectId => project_id_of(message).map(str::to_owned),
            _ => continue,
        };
        assert!(place.is_some_and(|p| !p.is_empty()), "{message:?}");
        placed += 1;
    }
    assert!(placed > 30, "{placed}");
}

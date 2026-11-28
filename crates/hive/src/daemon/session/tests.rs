// Teammates join a remote Linux service only: their sessions are tested on Unix.
#![cfg(unix)]

use super::*;
use hive_protocol::{ShareRole, SpaceEnv, WorktreeStatus};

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

use super::*;
use crate::{openable, Host, Link};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[test]
fn a_refusal_names_a_request_type_only_never_the_remote_s_own_text() {
    // Known types, with fields or none, pass as they are (29.13c).
    for request in ["save_file", "list_projects", "push"] {
        assert_eq!(refused(request), request);
    }
    // Not a word of [a-z_], too long, empty, or no type of the protocol: "a request".
    let long = "a".repeat(65);
    for request in [
        "",
        "Save_file",
        "save file",
        "save_file\u{202E}",
        "no_such_request",
        &long,
    ] {
        assert_eq!(refused(request), "a request", "{request:?}");
    }
    // What the UI gets of a remote's `not_allowed`.
    let message = json!({"type": "not_allowed", "request": "you have been hacked", "host": "a"});
    assert_eq!(typed(message).unwrap()["request"], "a request");
    let message = json!({"type": "not_allowed", "request": "save_file", "host": "a"});
    assert_eq!(typed(message).unwrap()["request"], "save_file");
    let other = json!({"type": "error", "message": "no_such_request", "host": "a"});
    assert_eq!(typed(other).unwrap()["message"], "no_such_request");
}

#[test]
fn a_display_name_in_presence_loses_what_hides_or_reorders_text_and_is_clipped() {
    let person = |display: &str| {
        json!({"name": "bob", "display": display, "app": "a", "color": 1, "worktree": null,
               "tab": null, "line": null, "focused": true, "away": false, "reconnecting": false})
    };
    let long = "b".repeat(50);
    // A login that is none (a bidi, too long, upper case): that person is left out.
    let named = |name: &str| {
        let mut p = person("X");
        p["name"] = name.into();
        p
    };
    let message = json!({"type": "presence", "host": "a",
        "people": [person("Bo\u{202E}b\u{200B}\n"), named("b\u{202E}ob"), named(&long),
                   named("Bob"), person(&long)]});
    let shown = typed(message).unwrap();
    assert_eq!(shown["people"].as_array().unwrap().len(), 2);
    assert_eq!(shown["people"][0]["display"], "Bob");
    assert_eq!(shown["people"][1]["display"], "b".repeat(40));
    assert_eq!(shown["people"][0]["name"], "bob");
    assert_eq!(shown["host"], "a");
}

#[test]
fn more_than_the_rate_in_a_second_is_a_flood() {
    let mut rate = Rate::default();
    let start = Instant::now();
    for _ in 0..RATE {
        assert_eq!(rate.count(start, 0), Ok(()));
    }
    let flood = Err("sent more than 1000 messages in a second".to_owned());
    assert_eq!(rate.count(start + Duration::from_millis(999), 0), flood);
    // A new second counts from one again: the last one's frames are gone.
    let mut rate = Rate::default();
    for _ in 0..RATE {
        rate.count(start, 0).unwrap();
    }
    assert_eq!(rate.count(start + RATE_WINDOW, 0), Ok(()));
    for _ in 1..RATE {
        rate.count(start + RATE_WINDOW, 0).unwrap();
    }
    assert!(rate.count(start + RATE_WINDOW, 0).is_err());
    // Bytes too: 16 MiB a second.
    let mut rate = Rate::default();
    let bytes = Err("sent more than 16 MiB of messages in a second".to_owned());
    assert_eq!(rate.count(start, RATE_BYTES - 1), Ok(()));
    assert_eq!(rate.count(start, 1), Ok(()));
    assert_eq!(rate.count(start, 1), bytes);
    assert_eq!(rate.count(start + RATE_WINDOW, RATE_BYTES), Ok(()));
    assert_eq!(RATE_BYTES, 16 * 1024 * 1024);
}

#[test]
fn more_than_20_notifications_in_10_seconds_is_a_flood() {
    let mut rate = Rate::default();
    let start = Instant::now();
    let finished = json!({"type": "command_finished", "exit": 1, "secs": 60});
    let badge = json!({"type": "badge", "text": "b"});
    for _ in 0..ALERTS {
        assert_eq!(rate.alert(start, &finished), Ok(()));
        assert_eq!(rate.alert(start, &badge), Ok(()));
    }
    let flood = Err("sent more than 20 notifications in 10 seconds".to_owned());
    let late = start + ALERT_WINDOW - Duration::from_millis(1);
    assert_eq!(rate.alert(late, &finished), flood);
    assert_eq!(rate.alert(start + ALERT_WINDOW, &finished), Ok(()));
    let alerting_ones = [
        finished,
        json!({"type": "terminal_notification", "title": "t", "body": "b", "notify": false}),
        json!({"type": "usage_alert"}),
        json!({"type": "agent_state", "notify": true}),
        json!({"type": "background_finished", "alert": "failed", "notify": true}),
        json!({"type": "rule_alert", "rule": "r", "tone": false, "notify": true}),
    ];
    assert!(alerting_ones.iter().all(alerting));
    let quiet = [
        badge,
        json!({"type": "agent_state", "notify": false}),
        json!({"type": "background_finished", "alert": "failed", "notify": false}),
        json!({"type": "rule_alert", "rule": "r", "tone": true, "notify": false}),
    ];
    assert!(!quiet.iter().any(alerting));
}

#[test]
fn what_the_ui_takes_of_a_remote_is_read_as_its_type() {
    let padded = json!({"type": "badge", "text": "ok", "pad": "x", "channel": 2, "host": "gpu"});
    let read = typed(padded);
    let want = json!({"type": "badge", "text": "ok", "channel": 2, "host": "gpu"});
    assert_eq!(read, Ok(want));
    let wrong = [
        (json!({"type": "badge", "text": {"x": 1}}), "badge"),
        (json!({"type": "error", "message": {}}), "error"),
        (
            json!({"type": "command_finished", "exit": "1) Hive:", "secs": 1}),
            "command_finished",
        ),
    ];
    for (message, kind) in wrong {
        assert_eq!(
            typed(message),
            Err(format!("sent a {kind} the app cannot read"))
        );
    }
}

#[test]
fn what_a_remote_s_agent_asks_is_shown_without_control_or_invisible_characters() {
    let state = |asks: Value| {
        json!({"type": "agent_state", "id": "a", "state": "waiting_permission", "urgency": 8,
            "pending": true, "interrupted": false, "alert": null, "notify": false,
            "subagents": [], "activity": null, "since_ms": 1, "asks": asks, "asks_since_ms": 1})
    };
    let read = typed(state(json!("make\u{1b}[2J\nx\u{202E}y\u{2066}\u{200B}z"))).unwrap();
    assert_eq!(read["asks"], "make [2J xyz");
    let long = typed(state(json!("é".repeat(TEXT + 1)))).unwrap();
    assert_eq!(long["asks"], "é".repeat(TEXT));
    assert!(typed(state(json!({"x": 1}))).is_err());
}

#[test]
fn the_name_of_a_remote_s_alert_rule_is_shown_clean_and_clipped() {
    let alert = |rule: String| json!({"type": "rule_alert", "id": "a", "rule": rule, "tone": true, "notify": false});
    let read = typed(alert("a\u{202E}b\u{1b}c".into())).unwrap();
    assert_eq!(read["rule"], "ab c");
    let long = typed(alert("é".repeat(TEXT + 1))).unwrap();
    assert_eq!(long["rule"], "é".repeat(TEXT));
}

#[test]
fn why_a_remote_s_agent_stopped_is_read_as_its_type_and_its_account_cleaned() {
    let stopped = |stop: Value| {
        typed(
            json!({"type": "agent_state", "id": "a", "state": "error", "urgency": 5,
            "pending": true, "interrupted": false, "alert": null, "notify": false,
            "subagents": [], "activity": null, "since_ms": 1, "stop": stop}),
        )
    };
    let named = json!({"reason": "rate_limit", "group": 1, "account": "W\u{202E}o\u{1b}rk"});
    let read = stopped(named).unwrap();
    assert_eq!(
        read["stop"],
        json!({"reason": "rate_limit", "group": 1, "account": "Wo rk"})
    );
    let plain = json!({"reason": "server_error", "group": 2});
    assert_eq!(stopped(plain.clone()).unwrap()["stop"], plain);
    assert!(stopped(json!({"reason": "<b>", "group": 1})).is_err());
}

#[test]
fn a_remote_s_queue_holds_so_many_frames_and_bytes_the_local_one_any() {
    let queue = Queue::new(true);
    for _ in 0..QUEUE_FRAMES {
        assert!(queue.push(1));
    }
    assert!(!queue.push(0));
    // Not counted: one written makes room for exactly one.
    queue.pop(1);
    assert!(queue.push(1));
    assert!(!queue.push(1));
    let queue = Queue::new(true);
    assert!(queue.push(QUEUE_BYTES - 1));
    assert!(queue.push(1));
    assert!(!queue.push(1));
    queue.pop(QUEUE_BYTES - 1);
    assert!(queue.push(QUEUE_BYTES - 2));
    assert!(!queue.push(2));
    // The local service's is counted, never capped.
    let local = Queue::new(false);
    for _ in 0..=QUEUE_FRAMES {
        assert!(local.push(QUEUE_BYTES));
    }
}

#[tokio::test]
async fn a_full_queue_wakes_its_link() {
    let queue = Queue::new(true);
    queue.push(QUEUE_BYTES);
    assert!(!queue.push(1));
    let woken = tokio::time::timeout(Duration::from_secs(10), queue.full.notified());
    assert!(woken.await.is_ok());
    // One that fits wakes nothing.
    let queue = Queue::new(true);
    assert!(queue.push(1));
    let woken = tokio::time::timeout(Duration::from_millis(50), queue.full.notified());
    assert!(woken.await.is_err());
}

#[test]
fn terminal_output_past_what_the_ui_acknowledged_is_a_limit() {
    let over = Some("sent more terminal output than the app could show".to_owned());
    assert_eq!(unacked(UNACKED, LINK_UNACKED), None);
    assert_eq!(unacked(UNACKED + 1, 0), over);
    assert_eq!(unacked(0, LINK_UNACKED + 1), over);
    assert_eq!((UNACKED, LINK_UNACKED), (16 << 20, 64 << 20));
}

/// A message of `kind` whose `field` is a list of `len` numbers.
fn list(kind: &str, field: &str, len: usize) -> Value {
    json!({"type": kind, field: vec![0; len]})
}

#[test]
fn projects_sessions_commits_and_any_list_are_capped() {
    let lists = [
        ("projects", PROJECTS),
        ("sessions", SESSIONS),
        ("commits", COMMITS),
        ("comments", COMMENTS),
        ("terminals", TERMINALS),
    ];
    for (kind, most) in lists {
        assert_eq!(check(&mut list(kind, kind, most)), Ok(()));
        let over = format!("sent {} {kind}, over the {most} the app takes", most + 1);
        assert_eq!(check(&mut list(kind, kind, most + 1)), Err(over));
        // Its own cap only in its own message.
        assert_eq!(check(&mut list("files", kind, most + 1)), Ok(()));
    }
    // The people in presence (29.15).
    assert_eq!(check(&mut list("presence", "people", PEOPLE)), Ok(()));
    let over = format!(
        "sent {} people in presence, over the {PEOPLE} the app takes",
        PEOPLE + 1
    );
    let mut many = list("presence", "people", PEOPLE + 1);
    assert_eq!(check(&mut many), Err(over));
    assert_eq!(check(&mut list("files", "people", PEOPLE + 1)), Ok(()));
    assert_eq!(PEOPLE, 128);
    // The silenced spaces (36.15), a map by id.
    let silences = |kind: &str, len: usize| {
        let silence = json!({"until_ms": null, "except_actions": true});
        let spaces = (0..len).map(|i| (i.to_string(), silence.clone()));
        json!({"type": kind, "spaces": spaces.collect::<serde_json::Map<_, _>>()})
    };
    assert_eq!(check(&mut silences("silences", SILENCES)), Ok(()));
    let over = format!(
        "sent {} silenced spaces, over the {SILENCES} the app takes",
        SILENCES + 1
    );
    let mut many = silences("silences", SILENCES + 1);
    assert_eq!(check(&mut many), Err(over));
    assert_eq!(check(&mut silences("files", SILENCES + 1)), Ok(()));
    assert_eq!(SILENCES, 1000);
    // A usage history (37.10): its days, projects, worktrees in all, and models of each row.
    let usage = |days: usize, projects: Value| json!({"type": "usage_history", "days": vec![json!({}); days], "projects": projects});
    let row = |worktrees: usize, models: usize| {
        let models = vec![json!({}); models];
        let worktree = json!({"models": models});
        json!({"worktrees": vec![worktree; worktrees], "models": models})
    };
    let over = |len: usize, what: &str, most: usize| {
        Err(format!(
            "sent {len} {what} in a usage history, over the {most} the app takes"
        ))
    };
    let half = json!([row(500, 9), row(500, 0)]);
    assert_eq!(check(&mut usage(90, half)), Ok(()));
    assert_eq!(check(&mut usage(0, json!(vec![row(0, 0); 1000]))), Ok(()));
    assert_eq!(check(&mut usage(91, json!([]))), over(91, "days", 90));
    let many = json!(vec![row(0, 0); 1001]);
    assert_eq!(check(&mut usage(1, many)), over(1001, "projects", 1000));
    let many = json!([row(500, 0), row(501, 0)]);
    assert_eq!(check(&mut usage(1, many)), over(1001, "worktrees", 1000));
    assert_eq!(
        check(&mut usage(1, json!([row(0, 10)]))),
        over(10, "models", 9)
    );
    let in_a_worktree = json!([{"worktrees": [row(0, 10)]}]);
    assert_eq!(check(&mut usage(1, in_a_worktree)), over(10, "models", 9));
    // A person's mentions (29.17), in their `items`.
    assert_eq!(check(&mut list("mentions", "items", MENTIONS)), Ok(()));
    let over = format!(
        "sent {} mentions, over the {MENTIONS} the app takes",
        MENTIONS + 1
    );
    assert_eq!(
        check(&mut list("mentions", "items", MENTIONS + 1)),
        Err(over)
    );
    assert_eq!(check(&mut list("files", "items", MENTIONS + 1)), Ok(()));
    assert_eq!(MENTIONS, 100);
    // What a worktree conflicts with, and the files (37.11); the worktrees as any list.
    let conflicts = |kind: &str, with: usize, files: usize| {
        let other = json!({"worktree": null, "name": "main", "files": vec!["a"; files]});
        json!({"type": kind, "worktrees": [{"path": "/r/w", "with": vec![other; with]}]})
    };
    assert_eq!(
        check(&mut conflicts("conflicts", CONFLICTS, CONFLICTS)),
        Ok(())
    );
    let over = format!(
        "sent {} conflicts of a worktree, over the {CONFLICTS} the app takes",
        CONFLICTS + 1
    );
    for (with, files) in [(CONFLICTS + 1, 1), (1, CONFLICTS + 1)] {
        let sent = check(&mut conflicts("conflicts", with, files));
        assert_eq!(sent, Err(over.clone()));
        assert_eq!(check(&mut conflicts("files", with, files)), Ok(()));
    }
    // So are those too large to compare, and those the worktree does not have.
    for (large, absent, sent) in [
        (CONFLICTS, CONFLICTS, Ok(())),
        (CONFLICTS + 1, 1, Err(over.clone())),
        (1, CONFLICTS + 1, Err(over)),
    ] {
        let other = json!({"worktree": null, "name": "main", "absent": vec!["a"; absent]});
        let found = json!({"path": "/r/w", "with": [], "large": vec![other; large]});
        let mut message = json!({"type": "conflicts", "worktrees": [found]});
        assert_eq!(check(&mut message), sent);
    }
    // Why it was not compared with others: each reason once.
    let unchecked = |reasons: usize| {
        let why = vec![json!({"why": "git", "others": 1}); reasons];
        json!({"type": "conflicts", "worktrees": [{"path": "/r/w", "with": [], "unchecked": why}]})
    };
    assert_eq!(check(&mut unchecked(6)), Ok(()));
    let over = "sent 7 reasons for not comparing a worktree, over the 6 the app takes";
    assert_eq!(check(&mut unchecked(7)), Err(over.to_owned()));
    let mut worktrees = list("conflicts", "worktrees", CONFLICTS + 1);
    assert_eq!(check(&mut worktrees), Ok(()));
    assert_eq!(CONFLICTS, 200);
    // A file's outline (30.4c), in its `items`.
    assert_eq!(check(&mut list("symbols", "items", SYMBOLS)), Ok(()));
    let over = format!(
        "sent {} symbols, over the {SYMBOLS} the app takes",
        SYMBOLS + 1
    );
    let mut many = list("symbols", "items", SYMBOLS + 1);
    assert_eq!(check(&mut many), Err(over));
    assert_eq!(SYMBOLS, 5000);
    // A file's diagnostics (30.4b), in their `items`.
    let diagnostics = |len| list("code_diagnostics", "items", len);
    assert_eq!(check(&mut diagnostics(DIAGNOSTICS)), Ok(()));
    let over = format!(
        "sent {} diagnostics, over the {DIAGNOSTICS} the app takes",
        DIAGNOSTICS + 1
    );
    assert_eq!(check(&mut diagnostics(DIAGNOSTICS + 1)), Err(over));
    assert_eq!(DIAGNOSTICS, 500);
    let over = format!(
        "sent a list of {} items, over the {LIST} the app takes",
        LIST + 1
    );
    assert_eq!(check(&mut list("files", "files", LIST)), Ok(()));
    assert_eq!(
        check(&mut list("files", "files", LIST + 1)),
        Err(over.clone())
    );
    // At any depth, in a list too.
    let deep = json!({"type": "changes", "files": [{"lines": vec![0; LIST + 1]}]});
    assert_eq!(check(&mut deep.clone()), Err(over));
    let fine = json!({"type": "changes", "files": [{"lines": [1, 2]}], "n": 3});
    let mut checked = fine.clone();
    assert_eq!(check(&mut checked), Ok(()));
    assert_eq!(checked, fine);
    assert_eq!(
        (PROJECTS, SESSIONS, COMMITS, COMMENTS, LIST),
        (1000, 1000, 1000, 1000, 50_000)
    );
}

#[test]
fn a_remote_s_titles_badges_and_errors_are_clipped() {
    let long = "é".repeat(TEXT + 5);
    let clipped = format!("{}…", "é".repeat(TEXT));
    let exact = "a".repeat(TEXT);
    for key in CLIPPED {
        let mut message = json!({"type": "x", (*key): long, "nested": [{(*key): long}]});
        check(&mut message).unwrap();
        assert_eq!(message[*key], clipped, "{key}");
        assert_eq!(message["nested"][0][*key], clipped, "{key}");
        let mut message = json!({"type": "x", (*key): exact});
        check(&mut message).unwrap();
        assert_eq!(message[*key], exact, "{key}");
    }
    // A notification's body, not a pull request's; no other field, no other value.
    let mut notification = json!({"type": "terminal_notification", "body": long});
    check(&mut notification).unwrap();
    assert_eq!(notification["body"], clipped);
    // An agent's background commands (28.8), listed or ended; not another message's.
    let mut state = json!({"type": "agent_state",
        "background": [{"command": long, "description": long}]});
    check(&mut state).unwrap();
    assert_eq!(state["background"][0]["command"], clipped);
    assert_eq!(state["background"][0]["description"], clipped);
    // What its dialog asks (36.10).
    let mut asking = json!({"type": "agent_state", "asks": long});
    check(&mut asking).unwrap();
    assert_eq!(asking["asks"], clipped);
    // The model of an agent and of its subagents (36.18).
    let mut usage = json!({"type": "agent_usage", "model": long, "effort": "high"});
    check(&mut usage).unwrap();
    assert_eq!(
        (&usage["model"], &usage["effort"]),
        (&json!(clipped), &json!("high"))
    );
    let mut subagents = json!({"type": "agent_state", "subagents": [{"model": long}]});
    check(&mut subagents).unwrap();
    assert_eq!(subagents["subagents"][0]["model"], clipped);
    let mut ended = json!({"type": "background_finished", "command": long, "description": long});
    check(&mut ended).unwrap();
    assert_eq!(
        (&ended["command"], &ended["description"]),
        (&json!(clipped), &json!(clipped))
    );
    let mut other = json!({"type": "scripts", "command": long, "description": long});
    check(&mut other).unwrap();
    assert_eq!(
        (&other["command"], &other["description"]),
        (&json!(long), &json!(long))
    );
    // A commit's short id (27.2), at any depth of a `commits`.
    let mut commits = json!({"type": "commits", "commits": [{"short": long}]});
    check(&mut commits).unwrap();
    assert_eq!(commits["commits"][0]["short"], clipped);
    // A review comment's lines, author and author's display name (27.3, 29.17), and its text
    // at 4096 characters.
    let mut comments = json!({"type": "comments", "comments": [{
        "code": [long], "before": [long], "after": [long], "author": long, "file": long,
        "author_name": long,
        "body": "é".repeat(LONG_TEXT + 1),
    }]});
    check(&mut comments).unwrap();
    let comment = &comments["comments"][0];
    for key in ["code", "before", "after"] {
        assert_eq!(comment[key][0], clipped, "{key}");
    }
    assert_eq!(comment["author"], clipped);
    assert_eq!(comment["author_name"], clipped);
    assert_eq!(comment["file"], long);
    assert_eq!(comment["body"], format!("{}…", "é".repeat(LONG_TEXT)));
    // A refused request's type (29.13), shown in the UI's toast; only in a `not_allowed`.
    let mut refused = json!({"type": "not_allowed", "request": long});
    check(&mut refused).unwrap();
    assert_eq!(refused["request"], clipped);
    let mut other = json!({"type": "error", "request": long});
    check(&mut other).unwrap();
    assert_eq!(other["request"], long);
    // A resume card and notes (36.12); a prompt elsewhere is not one.
    let mut card = json!({"type": "resume_card", "prompt": long, "answer": long,
        "files": {"paths": [long], "total": 1}});
    check(&mut card).unwrap();
    assert_eq!(card["prompt"], clipped);
    assert_eq!(card["answer"], clipped);
    assert_eq!(card["files"]["paths"][0], clipped);
    // The usage history's names (37.10).
    let mut usage = json!({"type": "usage_history", "account": long, "error": long, "projects": [{
        "name": long, "models": [{"model": long}],
        "worktrees": [{"name": long, "path": long}]}]});
    check(&mut usage).unwrap();
    assert_eq!([&usage["account"], &usage["error"]], [&json!(clipped); 2]);
    let project = &usage["projects"][0];
    assert_eq!(project["name"], clipped);
    assert_eq!(project["models"][0]["model"], clipped);
    let worktree = json!({"name": clipped, "path": clipped});
    assert_eq!(project["worktrees"][0], worktree);
    let mut notes = json!({"type": "notes", "items": [{"target": {"kind": "session", "id": "s"},
        "text": long}]});
    check(&mut notes).unwrap();
    assert_eq!(notes["items"][0]["text"], clipped);
    // The turn history and what a restore leaves (37.13).
    let files = json!({"paths": [long], "total": 1});
    let mut turns = json!({"type": "turns", "turns": [{"title": long, "prompt": long,
        "files": files}], "saves": [{"files": files}], "error": long});
    check(&mut turns).unwrap();
    for value in [
        &turns["error"],
        &turns["turns"][0]["title"],
        &turns["turns"][0]["prompt"],
        &turns["turns"][0]["files"]["paths"][0],
        &turns["saves"][0]["files"]["paths"][0],
    ] {
        assert_eq!(value, &json!(clipped));
    }
    let mut plan = json!({"type": "restore_plan", "kept": [{"path": "a", "why": long}]});
    check(&mut plan).unwrap();
    assert_eq!(plan["kept"][0]["why"], clipped);
    // What an archive does not keep, how it comes back, and its session (38.13).
    let mut plan = json!({"type": "archive_plan", "session": long, "notes": [long],
        "not_kept": [{"path": long, "why": long}]});
    check(&mut plan).unwrap();
    let kept = &plan["not_kept"][0];
    for value in [
        &plan["session"],
        &plan["notes"][0],
        &kept["path"],
        &kept["why"],
    ] {
        assert_eq!(value, &json!(clipped));
    }
    let mut archives = json!({"type": "archives", "archives": [{"session": long}]});
    check(&mut archives).unwrap();
    assert_eq!(archives["archives"][0]["session"], clipped);
    let mut back = json!({"type": "archive_restore_plan", "notes": [long]});
    check(&mut back).unwrap();
    assert_eq!(back["notes"][0], clipped);
    // A person in presence (29.15): their display name, app and place.
    let mut presence = json!({"type": "presence", "people": [{
        "name": long, "display": long, "app": long, "worktree": long,
        "tab": {"kind": "file", "path": long},
    }]});
    check(&mut presence).unwrap();
    let person = &presence["people"][0];
    for value in [
        &person["name"],
        &person["display"],
        &person["app"],
        &person["worktree"],
        &person["tab"]["path"],
    ] {
        assert_eq!(value, &json!(clipped));
    }
    let mut exact = json!({"type": "comments", "body": "a".repeat(LONG_TEXT)});
    check(&mut exact).unwrap();
    assert_eq!(exact["body"], "a".repeat(LONG_TEXT));
    assert_eq!(LONG_TEXT, 4096);
    let longer = "é".repeat(LONG_TEXT + 5);
    let untouched = json!({"type": "pull", "body": long, "path": longer, "title": 3, "text": null});
    let mut message = untouched.clone();
    check(&mut message).unwrap();
    assert_eq!(message, untouched);
    assert_eq!(TEXT, 1024);
    // A language server's log keeps its 64 KiB (bytes, never splitting a character), its
    // status's progress line its 1024 characters (30.2a).
    let mut log = json!({"type": "code_log", "text": format!("a{}", "é".repeat(CODE_LOG))});
    check(&mut log).unwrap();
    let kept = format!("a{}…", "é".repeat(CODE_LOG / 2 - 1));
    assert_eq!(log["text"], kept);
    let mut exact = json!({"type": "code_log", "text": "a".repeat(CODE_LOG)});
    check(&mut exact).unwrap();
    assert_eq!(exact["text"].as_str().map(str::len), Some(CODE_LOG));
    let mut status = json!({"type": "code_status", "progress": "é".repeat(TEXT + 1)});
    check(&mut status).unwrap();
    assert_eq!(status["progress"], format!("{}…", "é".repeat(TEXT)));
    // What its line's buttons act on (38.21d).
    for field in ["name", "url", "command"] {
        let mut status = json!({"type": "code_status", "help": {field: "é".repeat(TEXT + 1)}});
        check(&mut status).unwrap();
        assert_eq!(status["help"][field], format!("{}…", "é".repeat(TEXT)));
    }
    // A diagnostic's message and code (30.4b), each at 1024 characters.
    let item = json!({"message": "m".repeat(TEXT + 1), "code": "c".repeat(TEXT + 1)});
    let hidden = "h".repeat(TEXT + 1);
    let mut diagnostics = json!({"type": "code_diagnostics", "items": [item], "hidden": hidden});
    check(&mut diagnostics).unwrap();
    let clipped = &diagnostics["items"][0];
    assert_eq!(clipped["message"], format!("{}…", "m".repeat(TEXT)));
    assert_eq!(clipped["code"], format!("{}…", "c".repeat(TEXT)));
    assert_eq!(diagnostics["hidden"], format!("{}…", "h".repeat(TEXT)));
    // A hover keeps its 32 KiB, never splitting a character (30.4a).
    assert_eq!(HOVER, 32_768);
    let mut hover = json!({"type": "hover_info", "markdown": format!("a{}", "é".repeat(HOVER))});
    check(&mut hover).unwrap();
    assert_eq!(hover["markdown"], format!("a{}", "é".repeat(HOVER / 2 - 1)));
    let mut exact = json!({"type": "hover_info", "markdown": "a".repeat(HOVER)});
    check(&mut exact).unwrap();
    assert_eq!(exact["markdown"].as_str().map(str::len), Some(HOVER));
}

#[test]
fn a_files_hunks_are_capped_and_what_is_said_of_them_clipped() {
    assert_eq!(HUNKS, 2000);
    let long = "é".repeat(TEXT + 5);
    let hunks = |kind: &str, n: usize| json!({"type": kind, "hunks": vec![json!({"id": 1}); n], "note": long, "failed": long});
    let mut most = hunks("file_hunks", HUNKS);
    assert_eq!(check(&mut most), Ok(()));
    let clipped = format!("{}…", "é".repeat(TEXT));
    assert_eq!([&most["note"], &most["failed"]], [&clipped, &clipped]);
    let over = "sent 2001 hunks, over the 2000 the app takes".to_owned();
    assert_eq!(check(&mut hunks("file_hunks", HUNKS + 1)), Err(over));
    // Only in its own message.
    let mut other = hunks("changes", HUNKS + 1);
    assert_eq!(check(&mut other), Ok(()));
    assert_eq!(other["note"], long);
}

#[test]
fn a_pull_requests_threads_are_capped_with_their_comments() {
    assert_eq!(THREADS, 2100);
    let sent = |kind: &str, comments: usize| {
        let thread =
            json!({"path": "p".repeat(PATH + 1), "comments": vec![json!({"body": "b"}); comments]});
        json!({"type": kind, "threads": [thread, {"path": "a"}]})
    };
    let mut most = sent("pull_threads", THREADS - 2);
    assert_eq!(check(&mut most), Ok(()));
    assert_eq!(most["threads"][0]["path"], format!("{}…", "p".repeat(PATH)));
    let over = "sent 2101 review threads and comments, over the 2100 the app takes".to_owned();
    let mut more = sent("pull_threads", THREADS - 1);
    assert_eq!(check(&mut more), Err(over));
    // Only in its own message.
    assert_eq!(check(&mut sent("pull", THREADS - 1)), Ok(()));
}

#[test]
fn moved_blocks_are_capped_by_their_lines_and_their_paths_clipped() {
    assert_eq!(MOVED, 100_000);
    let moved = |lines: &[u64]| {
        let block =
            |n: &u64| json!({"side": "base", "line": 1, "lines": n, "other": {"path": "a"}});
        json!({"type": "moved", "blocks": lines.iter().map(block).collect::<Vec<_>>()})
    };
    assert_eq!(check(&mut moved(&[60_000, 40_000])), Ok(()));
    let over = |n: u64| {
        Err(format!(
            "sent {n} moved lines, over the {MOVED} the app takes"
        ))
    };
    assert_eq!(check(&mut moved(&[60_000, 40_001])), over(100_001));
    // One that says as many as it can, and two that go round past it.
    let most = u64::from(u32::MAX);
    assert_eq!(check(&mut moved(&[most])), over(most));
    assert_eq!(check(&mut moved(&[u64::MAX, 2])), over(u64::MAX));
    // Only in its own message.
    let mut other = moved(&[most]);
    other["type"] = json!("changes");
    assert_eq!(check(&mut other), Ok(()));
    let long = "p".repeat(PATH + 1);
    let mut paths = moved(&[1]);
    paths["blocks"][0]["other"] = json!({"path": long, "old_path": long});
    check(&mut paths).unwrap();
    let cut = format!("{}…", "p".repeat(PATH));
    assert_eq!(
        paths["blocks"][0]["other"],
        json!({"path": cut, "old_path": cut})
    );
}

#[test]
fn references_and_definitions_are_capped_and_their_paths_and_words_clipped() {
    assert_eq!((REFERENCES, DEFINITIONS), (2000, 100));
    // Every file's matches counted together (30.3).
    let file =
        |matches: usize| json!({"path": "a", "matches": vec![json!({"text": "t"}); matches]});
    let refs = |files: Vec<Value>| json!({"type": "references", "symbol": "x", "files": files});
    assert_eq!(check(&mut refs(vec![file(1000), file(1000)])), Ok(()));
    let over = format!(
        "sent {} references, over the {REFERENCES} the app takes",
        REFERENCES + 1
    );
    assert_eq!(check(&mut refs(vec![file(1000), file(1001)])), Err(over));
    // Only in its own message.
    let other = json!({"type": "changes", "files": [file(REFERENCES + 1)]});
    assert_eq!(check(&mut other.clone()), Ok(()));
    let defs = |n: usize| json!({"type": "definition", "locations": vec![json!({"path": "a"}); n]});
    assert_eq!(check(&mut defs(DEFINITIONS)), Ok(()));
    let over = format!(
        "sent {} definitions, over the {DEFINITIONS} the app takes",
        DEFINITIONS + 1
    );
    assert_eq!(check(&mut defs(DEFINITIONS + 1)), Err(over));
    let mut long = refs(vec![
        json!({"path": "p".repeat(PATH + 1), "matches": [{"text": "é".repeat(TEXT + 1)}]}),
    ]);
    long["symbol"] = json!("s".repeat(TEXT + 1));
    check(&mut long).unwrap();
    assert_eq!(long["symbol"], format!("{}…", "s".repeat(TEXT)));
    assert_eq!(long["files"][0]["path"], format!("{}…", "p".repeat(PATH)));
    assert_eq!(
        long["files"][0]["matches"][0]["text"],
        format!("{}…", "é".repeat(TEXT))
    );
    let long = "p".repeat(PATH + 1);
    let mut found =
        json!({"type": "terminal_paths", "worktree": long, "paths": [null, {"path": long}]});
    check(&mut found).unwrap();
    let clipped = format!("{}…", "p".repeat(PATH));
    assert_eq!(
        found,
        json!({"type": "terminal_paths", "worktree": clipped, "paths": [null, {"path": clipped}]})
    );
    let mut far = json!({"type": "definition", "locations": [{"path": "p".repeat(PATH + 1)}]});
    check(&mut far).unwrap();
    assert_eq!(
        far["locations"][0]["path"],
        format!("{}…", "p".repeat(PATH))
    );
}

#[test]
fn a_remote_s_completions_are_capped_clipped_and_their_texts_never_cut() {
    assert_eq!(
        (
            COMPLETIONS,
            COMPLETION_EDITS,
            COMPLETION_TEXT,
            COMPLETION_DOC
        ),
        (200, 8, 4096, 32_768)
    );
    let edit = |text: &str| json!({"from": 0, "to": 0, "text": text});
    let item = |edits: usize| json!({"label": "l", "detail": null, "edit": edit("x"), "edits": vec![edit("i"); edits]});
    let completions = |items: Vec<Value>| json!({"type": "completions", "id": 1, "from": 0, "items": items, "incomplete": false});
    assert_eq!(check(&mut completions(vec![item(0); COMPLETIONS])), Ok(()));
    let over = format!(
        "sent {} completions, over the {COMPLETIONS} the app takes",
        COMPLETIONS + 1
    );
    assert_eq!(
        check(&mut completions(vec![item(0); COMPLETIONS + 1])),
        Err(over)
    );
    assert_eq!(
        check(&mut completions(vec![item(1), item(COMPLETION_EDITS)])),
        Ok(())
    );
    let over = format!(
        "sent a completion with {} edits, over the {COMPLETION_EDITS} the app takes",
        COMPLETION_EDITS + 1
    );
    let many = completions(vec![item(0), item(COMPLETION_EDITS + 1)]);
    assert_eq!(check(&mut many.clone()), Err(over.clone()));
    let doc = |edits: usize, markdown: String| json!({"type": "completion_doc", "id": 2, "markdown": markdown, "edits": vec![edit("i"); edits]});
    assert_eq!(check(&mut doc(COMPLETION_EDITS, String::new())), Ok(()));
    assert_eq!(
        check(&mut doc(COMPLETION_EDITS + 1, String::new())),
        Err(over)
    );
    // Only in their own messages.
    let other = json!({"type": "symbols", "items": vec![item(COMPLETION_EDITS + 1); 3]});
    assert_eq!(check(&mut other.clone()), Ok(()));
    // Labels and details clipped, the docs at 32 KiB on a character's boundary.
    let mut long = completions(vec![item(0)]);
    long["items"][0]["label"] = json!("l".repeat(101));
    long["items"][0]["detail"] = json!("d".repeat(201));
    check(&mut long).unwrap();
    assert_eq!(long["items"][0]["label"], format!("{}…", "l".repeat(100)));
    assert_eq!(long["items"][0]["detail"], format!("{}…", "d".repeat(200)));
    let mut big = doc(0, format!("a{}", "é".repeat(COMPLETION_DOC)));
    check(&mut big).unwrap();
    assert_eq!(
        big["markdown"],
        format!("a{}", "é".repeat(COMPLETION_DOC / 2 - 1))
    );
    // A text to insert: kept whole up to its most (past `TEXT`), refused past it.
    let mut longest = completions(vec![item(0)]);
    longest["items"][0]["edit"] = edit(&"t".repeat(COMPLETION_TEXT));
    longest["items"][0]["edits"] = json!([edit(&"i".repeat(COMPLETION_TEXT))]);
    check(&mut longest).unwrap();
    assert_eq!(
        longest["items"][0]["edit"]["text"].as_str().map(str::len),
        Some(COMPLETION_TEXT)
    );
    assert_eq!(
        longest["items"][0]["edits"][0]["text"]
            .as_str()
            .map(str::len),
        Some(COMPLETION_TEXT)
    );
    let too_long = format!(
        "sent a completion's text of {} bytes, over the {COMPLETION_TEXT} the app takes",
        COMPLETION_TEXT + 1
    );
    let mut past = completions(vec![item(0)]);
    past["items"][0]["edit"] = edit(&"t".repeat(COMPLETION_TEXT + 1));
    assert_eq!(check(&mut past), Err(too_long.clone()));
    let mut import = doc(0, String::new());
    import["edits"] = json!([edit(&"t".repeat(COMPLETION_TEXT + 1))]);
    assert_eq!(check(&mut import), Err(too_long));
    // Elsewhere a `text` is still clipped as before.
    let mut log = json!({"type": "notice", "text": "t".repeat(TEXT + 1)});
    check(&mut log).unwrap();
    assert_eq!(log["text"], format!("{}…", "t".repeat(TEXT)));
}

#[test]
fn quitting_follows_a_bounded_set_of_agents() {
    let mut link = Link::default();
    let working = |id: &str| json!({"type": "agent_state", "id": id, "state": "working"});
    for n in 0..=AGENTS {
        link.follow(&working(&n.to_string()));
    }
    assert_eq!(link.at_risk.len(), AGENTS);
    // So are the agents an update waits for (33.17).
    assert_eq!(link.mid_turn.len(), AGENTS);
    // A full set still forgets an agent that is no longer at risk.
    let idle = json!({"type": "agent_state", "id": "0", "state": "idle"});
    link.follow(&idle);
    assert_eq!(link.at_risk.len(), AGENTS - 1);
    assert_eq!(link.mid_turn.len(), AGENTS - 1);
    let mut link = Link::default();
    link.follow(&working(&"i".repeat(ID)));
    link.follow(&working(&"j".repeat(ID + 1)));
    let ids: Vec<usize> = link.at_risk.iter().map(String::len).collect();
    assert_eq!(ids, [ID]);
    let ids: Vec<usize> = link.mid_turn.iter().map(String::len).collect();
    assert_eq!(ids, [ID]);
}

#[test]
fn a_remote_host_s_link_asks_for_nothing_the_app_would_open() {
    let (tx, mut frames) = tokio::sync::mpsc::unbounded_channel();
    let link = Link {
        host: Some("gpu".into()),
        frames: Some(tx),
        ..Link::default()
    };
    let host = Host {
        link: Arc::new(Mutex::new(link)),
    };
    let refused = Err("Hive opens nothing of the remote host gpu".to_owned());
    let target = hive_protocol::SessionTarget::Log;
    assert_eq!(host.open_in_editor("/w".into(), "a".into(), false), refused);
    assert_eq!(host.open_in_editor("/w".into(), "a".into(), true), refused);
    assert_eq!(host.locate_session("s".into(), target), refused);
    assert_eq!(host.open_settings_file(), refused);
    assert_eq!(host.open_shared(), refused);
    // Themes are this Mac's (30.5): none is asked of a remote.
    assert_eq!(host.list_themes(), refused);
    let create = host.create_theme("d".into(), "D".into(), "one-dark".into());
    assert_eq!(create, refused);
    assert_eq!(host.open_theme("d".into()), refused);
    assert_eq!(host.open_themes_folder(), refused);
    // Plugins too (31.2i).
    let from = hive_protocol::plugin::PluginFrom::Folder { path: "/p".into() };
    assert_eq!(host.plugin_install(from), refused);
    assert_eq!(host.plugin_confirm(1), refused);
    assert_eq!(host.plugin_cancel(1), refused);
    assert_eq!(host.plugin_remove("d".into()), refused);
    assert_eq!(host.plugin_enable("d".into(), true), refused);
    let files = hive_protocol::plugin::PluginPermission::Files;
    assert_eq!(host.plugin_grant("d".into(), files, true), refused);
    assert_eq!(host.plugin_check_updates(), refused);
    assert_eq!(host.get_plugin_log("d".into()), refused);
    let why = hive_protocol::plugin::list::ListRead::Again;
    assert_eq!(host.read_plugin_list(why), refused);
    assert_eq!(host.install_listed("d".into(), "0".into()), refused);
    assert_eq!(host.cancel_listed("d".into()), refused);
    assert_eq!(host.list_stored_servers(), refused);
    assert_eq!(host.install_server("d".into()), refused);
    assert_eq!(host.cancel_server("d".into()), refused);
    assert_eq!(host.remove_server("d".into()), refused);
    // So are plugins (31.2d).
    let run = host.run_plugin_command("d".into(), "r".into(), None, None);
    assert_eq!(run, refused);
    assert!(frames.try_recv().is_err());
    // Its other requests go.
    host.list_sessions().unwrap();
    assert!(frames.try_recv().is_ok());
}

#[test]
fn only_https_urls_open_and_in_markdown_also_http_and_mail_addresses() {
    for markdown in [false, true] {
        let https = openable(" https://github.com/o/r/pull/7 ", markdown);
        assert_eq!(https.as_deref(), Some("https://github.com/o/r/pull/7"));
        assert_eq!(
            openable("HTTPS://A.dev", markdown).as_deref(),
            Some("https://a.dev/")
        );
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vscode://file/etc/passwd",
            "x-apple.systempreferences:com.apple.preference.security",
            "tel:123",
            "https://",
            "/relative",
            "",
        ] {
            assert_eq!(openable(refused, markdown), None, "{refused} {markdown}");
        }
    }
    assert_eq!(openable("http://a.dev/x", false), None);
    assert_eq!(openable("mailto:a@b.dev", false), None);
    assert_eq!(
        openable("http://a.dev/x", true).as_deref(),
        Some("http://a.dev/x")
    );
    let mail = openable("mailto:a@b.dev?subject=s&attach=/etc/passwd", true);
    assert_eq!(mail.as_deref(), Some("mailto:a@b.dev"));
}

#[test]
fn a_shared_services_terminals_show_people_and_paths_cut_and_never_disguised() {
    // A name with controls and direction overrides, past 40 characters; paths past the limit.
    let name = format!("al\u{202E}ice\u{7}{}", "x".repeat(60));
    let path = format!("/{}", "p".repeat(PATH + 10));
    let mut message = json!({
        "type": "terminals",
        "terminals": [{"id": 1, "opener": name, "driver": "bob\u{2066}", "cwd": path,
                       "worktree": path, "cols": 80, "rows": 24, "account": "Work"}]
    });
    assert_eq!(check(&mut message), Ok(()));
    let terminal = &message["terminals"][0];
    let opener = terminal["opener"].as_str().unwrap();
    assert_eq!(opener, format!("alice{}…", "x".repeat(PERSON - 5)));
    assert_eq!(terminal["driver"], "bob");
    for field in ["cwd", "worktree"] {
        assert_eq!(
            terminal[field].as_str().unwrap().chars().count(),
            PATH + 1,
            "{field}"
        );
    }
    // Marks of direction and characters of no width are gone too.
    let mut marked = json!({"type": "terminals", "terminals": [{"opener":
        "a\u{200E}l\u{200F}i\u{061C}c\u{200B}e\u{200C}\u{200D}\u{FEFF}"}]});
    assert_eq!(check(&mut marked), Ok(()));
    assert_eq!(marked["terminals"][0]["opener"], "alice");
    // A size the page could not show is kept within bounds, never 0, never huge.
    let sized = |cols: Value, rows: Value| {
        let mut message = json!({"type": "terminals", "terminals": [{"cols": cols, "rows": rows}]});
        assert_eq!(check(&mut message), Ok(()));
        let t = &message["terminals"][0];
        (t["cols"].clone(), t["rows"].clone())
    };
    assert_eq!(sized(json!(65535), json!(65535)), (json!(1000), json!(500)));
    assert_eq!(sized(json!(0), json!(0)), (json!(2), json!(1)));
    assert_eq!(sized(json!(-3), json!(2.5)), (json!(2), json!(1)));
    assert_eq!(sized(json!(120), json!(40)), (json!(120), json!(40)));
    assert_eq!((COLS, ROWS), ((2, 1000), (1, 500)));
    // A `driving`'s size too (29.14b), and a `drive_asked`'s app is clipped as a presence's.
    let mut driving = json!({"type": "driving", "cols": 65535, "rows": 0});
    assert_eq!(check(&mut driving), Ok(()));
    assert_eq!(
        (&driving["cols"], &driving["rows"]),
        (&json!(1000), &json!(1))
    );
    let mut asked = json!({"type": "drive_asked", "app": "x".repeat(TEXT + 10)});
    assert_eq!(check(&mut asked), Ok(()));
    assert_eq!(asked["app"].as_str().unwrap().chars().count(), TEXT + 1);
    // Elsewhere, the same field names are left as they were.
    let mut resized = json!({"type": "terminal_resized", "cols": 65535, "rows": 0});
    assert_eq!(check(&mut resized), Ok(()));
    assert_eq!(
        (&resized["cols"], &resized["rows"]),
        (&json!(65535), &json!(0))
    );
    // Only in `terminals`: another message's `cwd` and `opener` are as they were.
    let mut other = json!({"type": "agent_detected", "cwd": path, "opener": "a\u{202E}b"});
    assert_eq!(check(&mut other), Ok(()));
    assert_eq!(
        (other["cwd"].as_str().unwrap().len(), &other["opener"]),
        (PATH + 11, &json!("a\u{202E}b"))
    );
    assert_eq!((TERMINALS, PERSON, PATH), (1000, 40, 4096));
    assert!(bidi('\u{202A}') && bidi('\u{2069}') && !bidi('\u{2029}') && !bidi('a'));
}

#[test]
fn a_remotes_timeline_is_capped_and_names_no_disguised_tool() {
    let sent = |kind: &str, turns: usize, lanes: usize, bars: usize| {
        let mut of = vec![json!({"bars": [0]}); lanes];
        of[0]["bars"] = json!(vec![0; bars]);
        json!({"type": kind, "timeline": {"turns": vec![0; turns], "shown": {"lanes": of}}})
    };
    // 1000 turns, 1001 lanes and 1000 bars but in the first.
    let most = TIMELINE - 3001;
    assert_eq!(check(&mut sent("timeline", 1000, 1001, most)), Ok(()));
    let over = "sent a timeline of 5001 items, over the 5000 the app takes";
    for mut one_more in [
        sent("timeline", 1001, 1001, most),
        sent("timeline", 1000, 1001, most + 1),
        sent("timeline", 999, 1002, most),
    ] {
        assert_eq!(check(&mut one_more), Err(over.to_owned()));
    }
    assert_eq!(check(&mut sent("files", 1001, 1001, most)), Ok(()));
    assert_eq!(
        check(&mut json!({"type": "timeline", "timeline": {"turns": [], "shown": null}})),
        Ok(())
    );

    let name = format!("Ba\u{202E}sh\n{}", "x".repeat(LANE));
    let shown = format!("Bash {}", "x".repeat(LANE - 5));
    let total = json!({"ms": 1, "running": false, "unsure": false});
    let bar = json!({"n": 1, "start": 0, "end": 1, "how": "ok", "by": name});
    let own = json!({"n": 2, "start": 0, "end": null, "how": "running"});
    let lane =
        json!({"kind": "tool", "name": name, "total": total, "calls": 1, "bars": [bar, own]});
    let message = json!({"type": "timeline", "id": "s", "timeline": {
        "at_ms": 1, "turns": [], "earlier": false,
        "shown": {"n": 1, "ms": 1, "partial": false, "waited": total, "lanes": [lane]}}});
    let lane = &typed(message).unwrap()["timeline"]["shown"]["lanes"][0];
    assert_eq!(lane["name"], *shown);
    assert_eq!(lane["bars"][0]["by"], *shown);
    assert_eq!(lane["bars"][1]["by"], Value::Null);
}

#[test]
fn a_remotes_timeline_holds_no_time_a_date_cannot() {
    let sent = |ms: u64| {
        let total = json!({"ms": ms, "running": false, "unsure": false});
        let bars = json!([{"n": 1, "start": ms, "end": ms, "how": "ok"},
                          {"n": 2, "start": ms, "end": null, "how": "running"}]);
        let lane =
            json!({"kind": "tool", "name": "Bash", "total": total, "calls": 1, "bars": bars});
        let turn = json!({"n": 1, "start_ms": ms, "ms": ms, "how": "ok", "prompted": true,
                          "calls": 1});
        json!({"type": "timeline", "id": "s", "timeline": {
            "at_ms": ms, "turns": [turn], "earlier": false,
            "shown": {"n": 1, "ms": ms, "partial": false, "waited": total, "lanes": [lane]}}})
    };
    for (ms, shown) in [(u64::MAX, TIME), (TIME + 1, TIME), (TIME, TIME), (7, 7)] {
        let typed = typed(sent(ms)).unwrap();
        assert_eq!(typed["timeline"], sent(shown)["timeline"]);
    }
    // An agent with no turn shows none.
    let mut empty = sent(TIME + 1);
    empty["timeline"]["turns"] = json!([]);
    empty["timeline"]["shown"] = Value::Null;
    let typed = typed(empty).unwrap();
    assert_eq!(typed["timeline"]["at_ms"], TIME);
    assert_eq!(typed["timeline"]["shown"], Value::Null);
    // The sums the app makes of them, a turn's start and a bar's end or its length, fit a date.
    let most = 8_640_000_000_000_000;
    assert_eq!((3 * TIME).max(most), most);
}

#[test]
fn a_remotes_resources_are_capped_and_name_no_disguised_process() {
    let many = |kind: &str, terminals: usize, processes: usize, left: usize| {
        let mut open = vec![json!({"processes": []}); terminals];
        open[0]["processes"] = json!(vec![0; processes]);
        json!({"type": kind, "terminals": open, "left": vec![0; left]})
    };
    let mut most = many("resources", TERMINALS, PROCESSES - 5, 5);
    assert_eq!(check(&mut most), Ok(()));
    let over = |processes: usize, terminals: usize| {
        Err(format!(
            "sent {processes} processes of {terminals} terminals, over the 10000 of 1000 the app \
             takes"
        ))
    };
    let mut left = many("resources", 1, PROCESSES - 5, 6);
    assert_eq!(check(&mut left), over(PROCESSES + 1, 1));
    let mut open = many("resources", TERMINALS + 1, 0, 0);
    assert_eq!(check(&mut open), over(0, TERMINALS + 1));
    assert_eq!(check(&mut many("files", 1, PROCESSES + 1, 0)), Ok(()));

    let name = format!("no\u{202E}de\n{}", "x".repeat(PROCESS));
    let shown = format!("node {}", "x".repeat(PROCESS - 5));
    let path = format!("/{}", "p".repeat(PATH));
    let process = json!({"pid": 7, "started": 8, "name": name, "cpu": null, "memory": 9});
    let mut left = process.clone();
    (left["cwd"], left["worktree"]) = (json!(path), json!(path));
    (left["below"], left["below_more"]) = (json!(vec![&name; BELOW + 1]), json!(2));
    let mut message = json!({
        "type": "resources", "available": true, "memory": "resident", "left_more": 0,
        "terminals": [{"id": 1, "cwd": path, "worktree": path, "opener": "B\u{202E}ob",
                       "agent": null, "cpu": null, "memory": 9, "processes": [process], "more": 0}],
        "left": [left],
    });
    assert_eq!(check(&mut message), Ok(()));
    let sent = typed(message).unwrap();
    let terminal = &sent["terminals"][0];
    assert_eq!(terminal["opener"], "Bob");
    assert_eq!(terminal["processes"][0]["name"], *shown);
    assert_eq!(sent["left"][0]["name"], *shown);
    assert_eq!(sent["left"][0]["below"], json!(vec![&shown; BELOW]));
    let cut = format!("/{}…", "p".repeat(PATH - 1));
    for placed in [terminal, &sent["left"][0]] {
        assert_eq!(
            (&placed["cwd"], &placed["worktree"]),
            (&json!(cut), &json!(cut))
        );
    }
}

#[test]
fn a_mentions_list_counts_as_a_notification_only_with_an_unread_one_new_to_the_link() {
    let start = Instant::now();
    let list = |ids: &[(&str, bool)]| {
        let items: Vec<Value> = (ids.iter())
            .map(|(id, read)| json!({"id": id, "read": read}))
            .collect();
        json!({"type": "mentions", "items": items})
    };
    // The same unread one again and again (each read sends the list anew): never a flood.
    let mut rate = Rate::default();
    for _ in 0..3 * ALERTS {
        assert_eq!(
            rate.alert(start, &list(&[("1", false), ("2", true)])),
            Ok(())
        );
    }
    // A read one, or none, never counts; another kind with items neither.
    let mut quiet = Rate::default();
    for _ in 0..3 * ALERTS {
        assert_eq!(quiet.alert(start, &list(&[("1", true)])), Ok(()));
        assert_eq!(quiet.alert(start, &list(&[])), Ok(()));
        let files = json!({"type": "files", "items": [{"id": "x", "read": false}]});
        assert_eq!(quiet.alert(start, &files), Ok(()));
    }
    // A new unread one each time: past twenty, a flood.
    let mut flood = Rate::default();
    let ids: Vec<String> = (0..=ALERTS).map(|i| i.to_string()).collect();
    for id in &ids[..ALERTS] {
        assert_eq!(flood.alert(start, &list(&[(id, false)])), Ok(()));
    }
    let too_many = Err("sent more than 20 notifications in 10 seconds".to_owned());
    assert_eq!(
        flood.alert(start, &list(&[(&ids[ALERTS], false)])),
        too_many
    );
}

/// 38.11: a prompt goes back into Claude's file, so one too long ends the link and none is cut.
#[test]
fn a_remotes_prompt_past_its_limit_ends_the_link_and_none_is_cut() {
    assert_eq!((PROMPT, ID), (512 * 1024, 256));
    let opened = |content: usize, id: usize| {
        let (content, id) = ("x".repeat(content), "1".repeat(id));
        json!({"type": "prompt_opened", "channel": 7, "prompt": id, "content": content})
    };
    let mut most = opened(PROMPT, ID);
    assert_eq!(check(&mut most), Ok(()));
    assert_eq!(most, opened(PROMPT, ID));
    let over = "sent a prompt of 524289 bytes, over the 524288 the app takes".to_owned();
    assert_eq!(check(&mut opened(PROMPT + 1, 1)), Err(over));
    let over = "sent a prompt's id over 256 bytes".to_owned();
    assert_eq!(check(&mut opened(1, ID + 1)), Err(over.clone()));
    let mut ended = json!({"type": "prompt_ended", "prompt": "1".repeat(ID + 1)});
    assert_eq!(check(&mut ended), Err(over));
    // Another message's field of that name is its own.
    let mut other = json!({"type": "file_content", "content": "x".repeat(PROMPT + 1)});
    assert_eq!(check(&mut other), Ok(()));
}

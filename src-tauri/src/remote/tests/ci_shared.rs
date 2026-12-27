//! Two real users on one host (29.19a; `docs/spike/multiplayer.md` §10, §12): the app's link
//! code, headless (no WebView), against an `sshd` in a Linux container with Unix users of their
//! own, so the kernel (the folder's and the socket's modes, `SO_PEERCRED`) decides who reaches
//! whose Hive, with 26.13's static release `hive`. Only ci.yml's `multiplayer` job builds it
//! (`--features remote-ci`), after setting up the host:
//!
//! - `alice` shares her Hive with the group `hive-team`; `bob` is in that group and on her
//!   Sharing list; `carol` is not in the group; `dave` is in it but not on the list.
//! - `HIVE_CI_SSH_ALICE`: alice's Mac, an `ssh` with its own temporary `HOME` whose alias
//!   `alice-box` logs in as alice.
//! - `HIVE_CI_SSH_TEAM`: the teammates' Mac, another `ssh` with another temporary `HOME`, whose
//!   aliases `bob-box`, `carol-box` and `dave-box` log in as each of them, with their own keys.
//! - `HIVE_CI_BUILDS`: the folder holding `hive-linux-x86_64`.
//! - `HIVE_CI_ELSEWHERE`: the folder every user's sshd session sets `HIVE_SHARED_ROOT` to, which
//!   a release build must never use.
//!
//! Each of 29.13b–29.17 adds what a teammate can do there once it merges (29.19b's plan), and
//! 29.19b bob's link dropping and coming back.

use super::*;

use std::time::Instant;

/// Waits on the links' states: an install over ssh takes seconds.
const LONG: Duration = Duration::from_secs(120);

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set (ci.yml's multiplayer job)"))
}

/// Runs `script` on `alias` through the `ssh` of `mac`: whether it succeeded, its stdout and
/// its stderr.
fn run(mac: &str, alias: &str, script: &str) -> (bool, String, String) {
    let out = std::process::Command::new(var(mac))
        .args(["-T", "--", alias, script])
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (out.status.success(), text(out.stdout), text(out.stderr))
}

/// [`run`], which must succeed: its stdout.
fn ssh(mac: &str, alias: &str, script: &str) -> String {
    let (ok, stdout, stderr) = run(mac, alias, script);
    assert!(ok, "ssh {alias} {script:?}: {stdout:?} {stderr:?}");
    stdout
}

/// The `host_link` messages of `host` up to the first in `state` (last), within [`LONG`]; the
/// other hosts' messages are passed over.
async fn reach(rx: &mut mpsc::UnboundedReceiver<Value>, host: &str, state: &str) -> Vec<Value> {
    let found = tokio::time::timeout(LONG, async {
        let mut seen = Vec::new();
        while let Some(message) = rx.recv().await {
            if message["type"] != "host_link" || message["host"] != host {
                continue;
            }
            let done = message["state"] == state;
            seen.push(message);
            if done {
                return seen;
            }
        }
        panic!("the UI channel closed: {seen:?}")
    });
    found
        .await
        .unwrap_or_else(|_| panic!("no host_link {state} for {host} in {LONG:?}"))
}

/// alice's Hive joined from `alias` (the teammate's own login there).
fn joined(alias: &str) -> hive_protocol::JoinedHost {
    hive_protocol::JoinedHost {
        alias: alias.into(),
        owner: "alice".into(),
    }
}

/// The teammates' links: alice's Hive joined from each of `aliases`.
fn team(aliases: &[&str]) -> RemoteSettings {
    RemoteSettings {
        joined: aliases.iter().map(|alias| joined(alias)).collect(),
        ..settings(&[], 1)
    }
}

/// A teammate's link to alice's Hive that is refused: it installs that teammate's own `hive`,
/// then stops with `kind: denied` and `reason`, never retried.
async fn refused(
    guests: &Arc<Remotes>,
    rx: &mut mpsc::UnboundedReceiver<Value>,
    host: &str,
    reason: &str,
) {
    let started = Instant::now();
    let seen = reach(rx, host, "disconnected").await;
    assert_eq!(
        states(&seen),
        ["connecting", "installing", "connecting", "disconnected"],
        "{host}: {seen:?}"
    );
    let stopped = seen.last().unwrap();
    assert_eq!(stopped["kind"], "denied", "{host}: {stopped}");
    assert_eq!(stopped["reason"], reason, "{host}");
    assert_eq!(stopped["owner"], "alice", "{host}");
    assert!(guests.link(host).unwrap().lock().unwrap().welcome.is_none());
    println!(
        "multiplayer-ci: {host} refused in {} ms: {reason}",
        started.elapsed().as_millis()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn alice_shares_bob_joins_carol_and_dave_are_refused() {
    let builds: PathBuf = var("HIVE_CI_BUILDS").into();
    let elsewhere = var("HIVE_CI_ELSEWHERE");

    // alice's Mac: her own Hive on the host, installed over ssh and linked.
    let hive = Hive::new("/nonexistent/hive-ci".into(), vec![])
        .with_remote(var("HIVE_CI_SSH_ALICE").into(), builds.clone());
    let alices = hive.remotes().unwrap();
    let (channel, mut alice_rx) = ui();
    alices.sync(settings(&["alice-box"], 60), Some(&channel));
    let seen = reach(&mut alice_rx, "alice-box", "connected").await;
    assert_eq!(
        states(&seen),
        ["connecting", "installing", "connecting", "connected"]
    );

    // She shares it with hive-team, and lists bob (not dave): a release build makes the folder
    // in the real `/tmp`, sticky, whatever `HIVE_SHARED_ROOT` her session has.
    let owner = hive.on(Some("alice-box")).unwrap();
    let bob = hive_protocol::Person {
        login: "bob".into(),
        display: "Bob".into(),
        git_name: String::new(),
        git_email: String::new(),
        role: hive_protocol::ShareRole::Collaborator,
    };
    let sharing = hive_protocol::Sharing {
        on: true,
        group: "hive-team".into(),
        spaces: Vec::new(),
        people: vec![bob],
    };
    owner.set_sharing(sharing.clone()).unwrap();
    let answer = next_of(&mut alice_rx, "sharing").await;
    assert_eq!(answer["host"], "alice-box");
    assert_eq!(answer["error"], Value::Null, "{answer}");
    assert_eq!(answer["unavailable"], Value::Null, "{answer}");
    assert_eq!(answer["owner"], "alice");
    assert_eq!(answer["sharing"], serde_json::to_value(&sharing).unwrap());
    let groups = answer["groups"].as_array().unwrap();
    assert!(groups.contains(&"hive-team".into()), "{answer}");

    let uid = ssh("HIVE_CI_SSH_ALICE", "alice-box", "id -u");
    let folder = format!("/tmp/hive-shared-{}", uid.trim());
    // The folder and its socket, in the group (`chown`) with the modes the kernel checks.
    let modes = ssh(
        "HIVE_CI_SSH_ALICE",
        "alice-box",
        &format!("stat -c '%U %G %a %F' /tmp {folder} {folder}/hive.sock"),
    );
    assert_eq!(
        modes,
        "root root 1777 directory\nalice hive-team 710 directory\nalice hive-team 660 socket\n"
    );
    // Her service had `HIVE_SHARED_ROOT` from her session, and did not take it.
    let environ = ssh(
        "HIVE_CI_SSH_ALICE",
        "alice-box",
        "for p in $(pgrep -u alice -x hive); do tr '\\0' '\\n' < /proc/$p/cmdline | grep -qx daemon && tr '\\0' '\\n' < /proc/$p/environ | grep '^HIVE_SHARED_ROOT='; done; true",
    );
    assert_eq!(environ, format!("HIVE_SHARED_ROOT={elsewhere}\n"));
    let planted = ssh(
        "HIVE_CI_SSH_ALICE",
        "alice-box",
        &format!("ls -A {elsewhere}"),
    );
    assert_eq!(planted, "");

    // The teammates' Mac: another app, another HOME, the same build; its requests go through
    // its own links (`Hive::on`).
    let team_hive = Hive::new("/nonexistent/hive-ci".into(), vec![])
        .with_remote(var("HIVE_CI_SSH_TEAM").into(), builds);
    let guests = team_hive.remotes().unwrap();
    assert_ne!(guests.app_id, alices.app_id);
    let (channel, mut team_rx) = ui();

    // bob joins over his own ssh: the kernel names him (`SO_PEERCRED`) and the service
    // welcomes him as the Sharing list's Bob.
    guests.sync(team(&["bob-box"]), Some(&channel));
    let seen = reach(&mut team_rx, "alice@bob-box", "connected").await;
    assert_eq!(
        states(&seen),
        ["connecting", "installing", "connecting", "connected"]
    );
    assert_eq!(seen.last().unwrap()["owner"], "alice");
    let welcome = guests
        .link("alice@bob-box")
        .unwrap()
        .lock()
        .unwrap()
        .welcome
        .clone()
        .unwrap();
    assert_eq!(
        welcome["you"],
        json!({"name": "bob", "display": "Bob", "role": "collaborator"}),
        "{welcome}"
    );
    assert_eq!(welcome["shared"], true, "{welcome}");
    assert_eq!(welcome["version"], VERSION);
    // His bridge reached the real `/tmp` too, not his session's `HIVE_SHARED_ROOT`.
    let bobs = ssh(
        "HIVE_CI_SSH_TEAM",
        "bob-box",
        "echo $HIVE_SHARED_ROOT; id -nG",
    );
    assert_eq!(bobs, format!("{elsewhere}\nbob hive-team\n"));

    // carol is not in the group: the kernel refuses her the folder (EACCES), and her bridge
    // says so on a line of its own.
    let line = "hive-join: you are not in the group alice's Hive is shared to";
    guests.sync(team(&["bob-box", "carol-box"]), Some(&channel));
    let reason = format!(
        "Cannot join alice's Hive on carol-box: {}",
        line.strip_prefix("hive-join: ").unwrap()
    );
    refused(&guests, &mut team_rx, "alice@carol-box", &reason).await;
    let (ok, stdout, stderr) = run(
        "HIVE_CI_SSH_TEAM",
        "carol-box",
        &format!("id -nG; stat -c %a {folder}; stat {folder}/hive.sock 2>&1; .hive/bin/hive bridge --join alice </dev/null"),
    );
    assert!(!ok);
    // `stat`'s own words vary (`stat` or `statx`); the path and the errno do not.
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines[..2], ["carol", "710"], "{stdout:?}");
    let denied = format!("'{folder}/hive.sock': Permission denied");
    assert!(
        lines.len() == 3 && lines[2].ends_with(&denied),
        "{stdout:?}"
    );
    // Its own line, the one the app reads (`classify`); whatever else `ssh` says around it.
    let said: Vec<_> = stderr.lines().filter(|l| l.starts_with("hive-")).collect();
    assert_eq!(said, [line], "{stderr:?}");

    // dave is in the group, so the kernel lets him reach the socket, but he is not on the
    // Sharing list: the service, naming him from his peer credentials, refuses him.
    guests.sync(team(&["bob-box", "carol-box", "dave-box"]), Some(&channel));
    let reason = "alice's Hive on dave-box refused you: dave is not on alice's Sharing list";
    refused(&guests, &mut team_rx, "alice@dave-box", reason).await;
    let groups = ssh(
        "HIVE_CI_SSH_TEAM",
        "dave-box",
        &format!("id -nG; test -w {folder}/hive.sock && echo reachable"),
    );
    assert_eq!(groups, "dave hive-team\nreachable\n");
    let log = ssh(
        "HIVE_CI_SSH_ALICE",
        "alice-box",
        "grep -F 'refused a connection on the shared socket' /tmp/hive-$(id -u)/daemon.log",
    );
    // dave's line, whatever other refusals the log holds.
    let dave = "hive: refused a connection on the shared socket (dave): dave is not on alice's Sharing list";
    assert!(log.lines().any(|line| line == dave), "{log:?}");

    // bob is still there: neither refusal touched his link.
    {
        let link = guests.link("alice@bob-box").unwrap();
        let held = link.lock().unwrap();
        assert!(held.welcome.is_some());
        assert_eq!(held.status.as_ref().unwrap()["state"], "connected");
    }

    a_collaborator_works_in_the_shared_space_only(
        (&hive, &mut alice_rx),
        (&team_hive, &mut team_rx),
        sharing,
    )
    .await;
    the_review_is_shared_each_marking_and_writing_as_themselves(
        (&hive, &mut alice_rx),
        (&team_hive, &mut team_rx),
    )
    .await;
    a_mention_reaches_bob_and_he_reads_it((&hive, &mut alice_rx), (&team_hive, &mut team_rx)).await;
    bob_drops_and_rejoins((&hive, &mut alice_rx), (&team_hive, &mut team_rx)).await;
    guests.end();
    alices.end();
}

/// The next `kind` message of `host` within [`LONG`], others passed over.
async fn next_from(rx: &mut mpsc::UnboundedReceiver<Value>, host: &str, kind: &str) -> Value {
    let found = tokio::time::timeout(LONG, async {
        while let Some(message) = rx.recv().await {
            if message["type"] == kind && message["host"] == host {
                return message;
            }
        }
        panic!("the UI channel closed")
    });
    found
        .await
        .unwrap_or_else(|_| panic!("no {kind} from {host} in {LONG:?}"))
}

/// 29.13b: alice shares a space holding a repository; bob, a Collaborator, sees it, reads and
/// writes its files (as alice: the service is hers), and is refused what is outside it or
/// hers alone, before any work.
async fn a_collaborator_works_in_the_shared_space_only(
    (hive, alice_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
    (team_hive, team_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
    sharing: hive_protocol::Sharing,
) {
    let home = ssh(
        "HIVE_CI_SSH_ALICE",
        "alice-box",
        "set -e; cd; git init -q -b main shared; echo hello > shared/a.txt; \
         mkdir -p private; echo secret > private/s.txt; pwd -P",
    );
    let home = home.trim();
    let repo = format!("{home}/shared");
    let owner = hive.on(Some("alice-box")).unwrap();
    owner.add_project(repo.clone()).unwrap();
    let added = next_from(alice_rx, "alice-box", "project_added").await;
    assert_eq!(added["project"]["id"], repo.as_str(), "{added}");
    // Sharing her default space (the repository's) closes bob's session: what he may see
    // changed. His link joins again and is sent the shared space and its repository.
    let shared = hive_protocol::Sharing {
        spaces: vec!["default".into()],
        ..sharing
    };
    owner.set_sharing(shared.clone()).unwrap();
    let answer = next_from(alice_rx, "alice-box", "sharing").await;
    assert_eq!(answer["error"], Value::Null, "{answer}");
    let bob = "alice@bob-box";
    reach(team_rx, bob, "connected").await;
    let projects = loop {
        let projects = next_from(team_rx, bob, "projects").await;
        if projects["projects"]
            .as_array()
            .is_some_and(|p| !p.is_empty())
        {
            break projects;
        }
    };
    let ids: Vec<_> = projects["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].clone())
        .collect();
    assert_eq!(ids, [Value::from(repo.as_str())], "{projects}");
    let link = team_hive.on(Some(bob)).unwrap();

    // He reads its file, and saves one: written by alice's service, so alice's.
    link.open_file(
        repo.clone(),
        "a.txt".into(),
        hive_protocol::DiffBase::Head,
        false,
    )
    .unwrap();
    let file = next_from(team_rx, bob, "file").await;
    assert_eq!(file["content"], "hello\n", "{file}");
    link.save_file(repo.clone(), "b.txt".into(), "by bob\n".into(), None)
        .unwrap();
    let saved = next_from(team_rx, bob, "file_saved").await;
    assert_eq!(saved["path"], "b.txt", "{saved}");
    let written = ssh(
        "HIVE_CI_SSH_ALICE",
        "alice-box",
        "stat -c %U ~/shared/b.txt; cat ~/shared/b.txt",
    );
    assert_eq!(written, "alice\nby bob\n");

    // Outside the shared space (a folder of alice's, a `..` out of the repository) and alice's
    // own settings: refused before any work, by name, never its payload.
    let private = format!("{home}/private");
    link.open_file(
        private,
        "s.txt".into(),
        hive_protocol::DiffBase::Head,
        false,
    )
    .unwrap();
    let refused = next_from(team_rx, bob, "not_allowed").await;
    assert_eq!(refused["request"], "open_file", "{refused}");
    link.open_file(
        repo.clone(),
        "../private/s.txt".into(),
        hive_protocol::DiffBase::Head,
        false,
    )
    .unwrap();
    let refused = next_from(team_rx, bob, "not_allowed").await;
    assert_eq!(refused["request"], "open_file", "{refused}");
    link.set_sharing(hive_protocol::Sharing::default()).unwrap();
    let refused = next_from(team_rx, bob, "not_allowed").await;
    assert_eq!(refused["request"], "set_sharing", "{refused}");
    // Her Sharing settings are as she left them.
    owner.get_sharing().unwrap();
    let kept = next_from(alice_rx, "alice-box", "sharing").await;
    assert_eq!(
        kept["sharing"],
        serde_json::to_value(&shared).unwrap(),
        "{kept}"
    );
    let untouched = ssh("HIVE_CI_SSH_ALICE", "alice-box", "cat ~/private/s.txt");
    assert_eq!(untouched, "secret\n");
    println!("multiplayer-ci: bob read and wrote the shared repository and was refused the rest");

    // 29.14a: alice opens a terminal in the shared repository; bob, told of it, watches it
    // read-only: he sees what she types, and what he types never reaches it.
    let (out, mut alice_out) = output();
    let mine = owner
        .open_terminal(repo.clone(), 80, 24, None, out)
        .unwrap();
    let listed = loop {
        let listed = next_from(team_rx, bob, "terminals").await;
        if listed["terminals"]
            .as_array()
            .is_some_and(|t| !t.is_empty())
        {
            break listed;
        }
    };
    let shared = &listed["terminals"][0];
    assert_eq!(
        (&shared["opener"], &shared["cwd"]),
        (&json!("alice"), &json!(repo)),
        "{listed}"
    );
    let id = u32::try_from(shared["id"].as_u64().unwrap()).unwrap();
    let (watched_out, mut bob_out) = output();
    let watched = link.watch_terminal(id, repo.clone(), watched_out).unwrap();
    hive.write_terminal(mine, "echo hive-$((6 * 7))-watched\r")
        .unwrap();
    let shown = seen_within(&mut bob_out, "hive-42-watched").await;
    assert!(shown, "bob never saw alice's output");
    team_hive
        .write_terminal(watched, "echo bob-$((6 * 7))-typed\r")
        .unwrap();
    // A round trip on his link: his keystrokes reached her service before she types again.
    link.list_projects().unwrap();
    next_from(team_rx, bob, "projects").await;
    hive.write_terminal(mine, "echo alice-done\r").unwrap();
    let mut hers = String::new();
    let done = tokio::time::timeout(LONG, async {
        while let Some(bytes) = alice_out.recv().await {
            hers.push_str(&String::from_utf8_lossy(&bytes));
            if hers.contains("alice-done\r\n") || hers.contains("alice-done\n") {
                return;
            }
        }
    });
    done.await.unwrap();
    assert!(!hers.contains("bob-42-typed"), "{hers:?}");
    // 29.14b: alice hands it over to bob, a Collaborator watching it: he is told he drives, and
    // what he types reaches her terminal; she takes it back, and his keys go nowhere again.
    let over = hive_protocol::Control::HandOver {
        to: "bob".into(),
        app: None,
    };
    hive.terminal_request(mine, &over).unwrap();
    // Past the `driving` his watch was told at its start (alice's).
    let mut driving = Value::Null;
    for _ in 0..8 {
        driving = next_from(team_rx, bob, "driving").await;
        if driving["you"] == json!(true) {
            break;
        }
    }
    assert_eq!(
        (&driving["driver"], &driving["you"]),
        (&json!("bob"), &json!(true)),
        "{driving}"
    );
    team_hive
        .write_terminal(watched, "echo bob-$((6 * 7))-drove\r")
        .unwrap();
    let mut hers = String::new();
    let drove = tokio::time::timeout(LONG, async {
        while let Some(bytes) = alice_out.recv().await {
            hers.push_str(&String::from_utf8_lossy(&bytes));
            if hers.contains("bob-42-drove") {
                return;
            }
        }
    });
    drove
        .await
        .expect("bob's keys never reached alice's terminal");
    hive.terminal_request(mine, &hive_protocol::Control::TakeBack)
        .unwrap();
    let back = next_from(team_rx, bob, "driving").await;
    assert_eq!(back["you"], json!(false), "{back}");
    println!("multiplayer-ci: alice handed bob her terminal and took it back");
    team_hive.unwatch_terminal(watched).unwrap();
    println!("multiplayer-ci: bob watched alice's terminal read-only");
    presence_in_the_shared_space_only((hive, alice_rx), (team_hive, team_rx), (&repo, home)).await;
}

/// The next `presence` of `host` in which `ready` holds of the person `name`, within [`LONG`]:
/// that person.
async fn present(
    rx: &mut mpsc::UnboundedReceiver<Value>,
    host: &str,
    name: &str,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    loop {
        let presence = next_from(rx, host, "presence").await;
        let people = presence["people"].as_array().cloned().unwrap_or_default();
        if let Some(person) = people.into_iter().find(|p| p["name"] == name && ready(p)) {
            return person;
        }
    }
}

/// 29.15: alice and bob, each on their own app, see where the other is in the shared space,
/// and nothing of what is outside it; bob's following of alice is the service's to keep, never
/// shown to her; a tab naming a path out of its worktree is dropped, silently, the rest of the
/// view still counting.
async fn presence_in_the_shared_space_only(
    (hive, alice_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
    (team_hive, team_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
    (repo, home): (&str, &str),
) {
    use hive_protocol::multiplayer::{Following, ViewAt, ViewTab};
    let bob = "alice@bob-box";
    let owner = hive.on(Some("alice-box")).unwrap();
    let link = team_hive.on(Some(bob)).unwrap();
    let file = |path: &str| ViewTab::File { path: path.into() };
    // alice in a file of the shared repository: bob sees her there, at her line.
    let at = ViewAt {
        worktree: Some(repo.into()),
        tab: Some(file("a.txt")),
        line: Some(3),
        following: None,
    };
    owner.set_view(None, (true, true), at).unwrap();
    let alice = present(team_rx, bob, "alice", |p| p["line"] == 3).await;
    assert_eq!(alice["worktree"], repo, "{alice}");
    assert_eq!(
        alice["tab"],
        json!({"kind": "file", "path": "a.txt"}),
        "{alice}"
    );
    assert_eq!(alice["focused"], true, "{alice}");
    let alice_app = alice["app"].clone();
    // alice in her private folder (no shared worktree): bob sees her, never where.
    let private = ViewAt {
        worktree: Some(format!("{home}/private")),
        tab: Some(file("s.txt")),
        line: Some(1),
        following: None,
    };
    owner.set_view(None, (true, true), private).unwrap();
    let alice = present(team_rx, bob, "alice", |p| p["worktree"].is_null()).await;
    assert_eq!(
        (&alice["tab"], &alice["line"]),
        (&Value::Null, &Value::Null),
        "{alice}"
    );
    // bob in the repository's diff, following alice: she sees him, as the Sharing list's Bob,
    // and nothing says whom he follows.
    let following = Following {
        name: "alice".into(),
        app: alice_app.as_str().unwrap_or_default().into(),
    };
    let diff = ViewAt {
        worktree: Some(repo.into()),
        tab: Some(ViewTab::Diff {
            path: "b.txt".into(),
        }),
        line: Some(1),
        following: Some(following),
    };
    link.set_view(None, (true, true), diff).unwrap();
    let seen = present(alice_rx, "alice-box", "bob", |p| !p["tab"].is_null()).await;
    assert_eq!(seen["display"], "Bob", "{seen}");
    assert_eq!(
        seen["tab"],
        json!({"kind": "diff", "path": "b.txt"}),
        "{seen}"
    );
    assert!(seen.get("following").is_none(), "{seen}");
    // A tab out of its worktree is no tab: alice sees him in the repository, at no file.
    let out = ViewAt {
        worktree: Some(repo.into()),
        tab: Some(file("../private/s.txt")),
        line: Some(9),
        following: None,
    };
    link.set_view(None, (true, true), out).unwrap();
    let seen = present(alice_rx, "alice-box", "bob", |p| p["tab"].is_null()).await;
    assert_eq!(seen["worktree"], repo, "{seen}");
    assert_eq!(seen["line"], Value::Null, "{seen}");
    println!("multiplayer-ci: alice and bob saw each other in the shared space only");
}

/// Whether what `rx` receives shows `text` within [`LONG`].
async fn seen_within(rx: &mut mpsc::UnboundedReceiver<Vec<u8>>, text: &str) -> bool {
    let mut seen = String::new();
    let found = tokio::time::timeout(LONG, async {
        while let Some(bytes) = rx.recv().await {
            seen.push_str(&String::from_utf8_lossy(&bytes));
            if seen.contains(text) {
                return true;
            }
        }
        false
    });
    found.await.unwrap_or(false)
}

/// The next `comments` of `host` that lists `n` comments, among its next 64 (each within
/// [`LONG`]): each comment's author, body and what that app may do to it.
async fn comments_of(
    rx: &mut mpsc::UnboundedReceiver<Value>,
    host: &str,
    n: usize,
) -> Vec<(String, String, bool, bool)> {
    for _ in 0..64 {
        let message = next_from(rx, host, "comments").await;
        let listed = message["comments"].as_array().cloned().unwrap_or_default();
        if listed.len() != n {
            continue;
        }
        let flag = |c: &Value, key: &str| c[key].as_bool().unwrap_or(false);
        return (listed.iter())
            .map(|c| {
                let author = c["author_name"].as_str().or(c["author"].as_str());
                let body = c["body"].as_str().unwrap_or_default().to_owned();
                let author = author.unwrap_or_default().to_owned();
                (author, body, flag(c, "can_edit"), flag(c, "can_delete"))
            })
            .collect();
    }
    panic!("no comments of {n} from {host} among its next 64")
}

/// 29.17a: in the shared repository, bob's seen marks are his own and alice sees his count;
/// each comment names its writer, its author alone edits it, and the owner deletes anyone's.
async fn the_review_is_shared_each_marking_and_writing_as_themselves(
    (hive, alice_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
    (team_hive, team_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
) {
    let home = ssh(
        "HIVE_CI_SSH_ALICE",
        "alice-box",
        "set -e; cd ~/shared; git add a.txt; \
         git -c user.name=Alice -c user.email=alice@example.com commit -qm a; \
         echo more >> a.txt; pwd -P",
    );
    let repo = home.trim().to_owned();
    let owner = hive.on(Some("alice-box")).unwrap();
    let bob = "alice@bob-box";
    let link = team_hive.on(Some(bob)).unwrap();
    let head = hive_protocol::DiffBase::Head;
    // bob marks a.txt seen: his mark, no one else's counted.
    link.mark_seen(repo.clone(), head.clone(), vec!["a.txt".into()], true, None)
        .unwrap();
    let his = next_from(team_rx, bob, "changes").await;
    let a = &his["files"][0];
    assert_eq!(
        (&a["path"], &a["seen"]),
        (&json!("a.txt"), &json!("seen")),
        "{his}"
    );
    assert_eq!(his.get("seen_by"), None, "{his}");
    // alice's own marks are none, and she sees that bob saw one.
    owner.list_changes(repo.clone(), head.clone()).unwrap();
    let hers = next_from(alice_rx, "alice-box", "changes").await;
    assert_eq!(hers["files"][0].get("seen"), None, "{hers}");
    assert_eq!(
        hers["seen_by"],
        json!([{"name": "bob", "count": 1}]),
        "{hers}"
    );

    // bob's comment is his, by his display name: his to edit and delete, alice's to delete.
    link.add_comment(repo.clone(), "a.txt".into(), (1, 1), "by bob".into())
        .unwrap();
    let mine =
        |author: &str, body: &str, edit, delete| (author.to_owned(), body.to_owned(), edit, delete);
    assert_eq!(
        comments_of(team_rx, bob, 1).await,
        [mine("Bob", "by bob", true, true)]
    );
    assert_eq!(
        comments_of(alice_rx, "alice-box", 1).await,
        [mine("Bob", "by bob", false, true)]
    );
    // alice's is hers alone.
    owner
        .add_comment(repo.clone(), "a.txt".into(), (1, 1), "by alice".into())
        .unwrap();
    let both = comments_of(team_rx, bob, 2).await;
    assert_eq!(both[1], mine("alice", "by alice", false, false));
    // bob may not delete hers; he edits his own.
    link.delete_comment(repo.clone(), 2).unwrap();
    let refused = next_from(team_rx, bob, "error").await;
    assert_eq!(
        refused["message"], "Cannot delete the comment: only its author or the owner may delete it",
        "{refused}"
    );
    link.edit_comment(repo.clone(), 1, "by bob, edited".into())
        .unwrap();
    let edited = comments_of(team_rx, bob, 2).await;
    assert_eq!(edited[0], mine("Bob", "by bob, edited", true, true));
    // alice deletes his.
    owner.delete_comment(repo.clone(), 1).unwrap();
    let left = comments_of(team_rx, bob, 1).await;
    assert_eq!(left, [mine("alice", "by alice", false, false)]);
    println!("multiplayer-ci: bob marked and commented as himself; alice saw his count");
}

/// 29.17b: alice names bob in a comment of the shared repository, by his display name: his app
/// is told at once, with where; he reads it, and his app is told so.
async fn a_mention_reaches_bob_and_he_reads_it(
    (hive, _alice_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
    (team_hive, team_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
) {
    let home = ssh("HIVE_CI_SSH_ALICE", "alice-box", "cd ~/shared; pwd -P");
    let repo = home.trim().to_owned();
    let owner = hive.on(Some("alice-box")).unwrap();
    let bob = "alice@bob-box";
    let link = team_hive.on(Some(bob)).unwrap();
    owner
        .add_comment(
            repo.clone(),
            "a.txt".into(),
            (1, 1),
            "@Bob please look".into(),
        )
        .unwrap();
    let mentions = next_from(team_rx, bob, "mentions").await;
    assert_eq!(
        mentions["items"].as_array().map(Vec::len),
        Some(1),
        "{mentions}"
    );
    let item = &mentions["items"][0];
    assert_eq!(
        (&item["by"], &item["file"], &item["line"], &item["read"]),
        (&json!("alice"), &json!("a.txt"), &json!(1), &json!(false)),
        "{mentions}"
    );
    let id = item["id"].as_str().unwrap().to_owned();
    link.read_mention(id).unwrap();
    let read = next_from(team_rx, bob, "mentions").await;
    assert_eq!(read["items"].as_array().map(Vec::len), Some(1), "{read}");
    assert_eq!(read["items"][0]["read"], true, "{read}");
    println!("multiplayer-ci: alice mentioned bob, who got it at once and read it");
    // 29.16: bob's app is alerted for every shared agent: any role's to say, so no refusal
    // comes before the comments he asks for next.
    link.alert_for(true).unwrap();
    link.list_comments(repo).unwrap();
    let answered = tokio::time::timeout(LONG, async {
        while let Some(message) = team_rx.recv().await {
            if message["host"] != bob {
                continue;
            }
            assert_ne!(message["type"], "not_allowed", "{message}");
            if message["type"] == "comments" {
                return;
            }
        }
    });
    answered.await.unwrap();
    println!("multiplayer-ci: bob's app is alerted for every shared agent");
}

/// What `rx` receives up to the first time it shows `text`, within [`LONG`].
async fn shown_until(rx: &mut mpsc::UnboundedReceiver<Vec<u8>>, text: &str) -> String {
    let mut seen = String::new();
    let found = tokio::time::timeout(LONG, async {
        while let Some(bytes) = rx.recv().await {
            seen.push_str(&String::from_utf8_lossy(&bytes));
            if seen.contains(text) {
                return true;
            }
        }
        false
    });
    let shown = found.await.unwrap_or(false);
    assert!(shown, "never shown {text:?}: {seen:?}");
    seen
}

/// Kills bob's sshd sessions on the host, his link's among them, as a network drop would end
/// it (the `ssh` running it ends too, so its result says nothing).
fn drop_bobs_link() {
    let _ = run(
        "HIVE_CI_SSH_TEAM",
        "bob-box",
        "pkill -KILL -f '^sshd(-session)?: bob@notty'",
    );
}

/// The next `driving` of `host` for which `done` holds, among its next 8.
async fn driving_until(
    rx: &mut mpsc::UnboundedReceiver<Value>,
    host: &str,
    done: impl Fn(&Value) -> bool,
) -> Value {
    for _ in 0..8 {
        let driving = next_from(rx, host, "driving").await;
        if done(&driving) {
            return driving;
        }
    }
    panic!("no such driving from {host} among its next 8")
}

/// bob's link `host` back, connected and welcomed as a `role` (past any other reconnect on the
/// way, at most 4): its states since the drop.
async fn back_as(rx: &mut mpsc::UnboundedReceiver<Value>, host: &str, role: &str) -> Vec<String> {
    let mut all = Vec::new();
    for _ in 0..4 {
        let seen = reach(rx, host, "connected").await;
        all.extend(states(&seen));
        let back = seen.last().unwrap();
        if back["you"]["role"] == role {
            assert_eq!(back["you"]["name"], "bob", "{back}");
            return all;
        }
    }
    panic!("{host} never came back as a {role}: {all:?}")
}

/// 29.19b (spike §4 "When one app drops", §12): bob drives alice's terminal when his link drops
/// (his sshd session killed). His app comes back with the same `app_id`: welcomed again as Bob,
/// shown to alice as reconnecting meanwhile and then back as the same app; his watch ended with
/// the old connection, and watching again he drives again (29.14b). Dropped again, and made a
/// Viewer meanwhile, he comes back watching only: alice drives, and his keys go nowhere. alice's
/// link and terminal never notice.
async fn bob_drops_and_rejoins(
    (hive, alice_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
    (team_hive, team_rx): (&Hive, &mut mpsc::UnboundedReceiver<Value>),
) {
    let home = ssh("HIVE_CI_SSH_ALICE", "alice-box", "cd ~/shared; pwd -P");
    let repo = home.trim().to_owned();
    let owner = hive.on(Some("alice-box")).unwrap();
    let alices = hive.remotes().unwrap();
    let guests = team_hive.remotes().unwrap();
    let bob = "alice@bob-box";
    let link = team_hive.on(Some(bob)).unwrap();

    // alice opens a second terminal in the shared repository; bob watches it, and she hands
    // it over to him.
    let (out, mut alice_out) = output();
    let mine = owner
        .open_terminal(repo.clone(), 80, 24, None, out)
        .unwrap();
    let id = loop {
        let listed = next_from(team_rx, bob, "terminals").await;
        let listed = listed["terminals"].as_array().cloned().unwrap_or_default();
        if listed.len() == 2 {
            break listed
                .iter()
                .filter_map(|t| t["id"].as_u64())
                .max()
                .unwrap();
        }
    };
    let id = u32::try_from(id).unwrap();
    let (watched_out, _bob_out) = output();
    let watched = link.watch_terminal(id, repo.clone(), watched_out).unwrap();
    // His watch has begun (it is told who drives) before she hands it over: only a
    // Collaborator watching it may be handed it.
    driving_until(team_rx, bob, |d| {
        d["terminal"] == id && d["driver"] == "alice"
    })
    .await;
    let over = hive_protocol::Control::HandOver {
        to: "bob".into(),
        app: None,
    };
    hive.terminal_request(mine, &over).unwrap();
    driving_until(team_rx, bob, |d| d["terminal"] == id && d["you"] == true).await;
    team_hive
        .write_terminal(watched, "echo bob-$((6 * 7))-before\r")
        .unwrap();
    shown_until(&mut alice_out, "bob-42-before").await;
    // alice's presence already shows him (29.15's scenario): his app is the teammates' Mac's.
    let his_app = json!(guests.app_id);

    // His link drops: alice sees him reconnecting, as the same app.
    drop_bobs_link();
    let away = present(alice_rx, "alice-box", "bob", |p| p["reconnecting"] == true).await;
    assert_eq!(away["app"], his_app, "{away}");
    // His app is back by itself, with no new install, welcomed again as the Sharing list's Bob.
    let states = back_as(team_rx, bob, "collaborator").await;
    assert_eq!(
        states.first().map(String::as_str),
        Some("reconnecting"),
        "{states:?}"
    );
    assert!(!states.contains(&"installing".to_owned()), "{states:?}");
    let welcome = guests.link(bob).unwrap().lock().unwrap().welcome.clone();
    let welcome = welcome.unwrap();
    assert_eq!(
        welcome["you"],
        json!({"name": "bob", "display": "Bob", "role": "collaborator"}),
        "{welcome}"
    );
    // The same app back: alice sees it, no longer reconnecting.
    let back = present(alice_rx, "alice-box", "bob", |p| p["reconnecting"] == false).await;
    assert_eq!(back["app"], his_app, "{back}");
    // A watch ends with its connection: his app is told so.
    loop {
        let exited = next_from(team_rx, bob, "terminal_exited").await;
        if exited["channel"] == watched {
            break;
        }
    }
    // Watching it again, the app that drove it drives it again.
    let (watched_out, _bob_out) = output();
    let watched = link.watch_terminal(id, repo.clone(), watched_out).unwrap();
    driving_until(team_rx, bob, |d| d["terminal"] == id && d["you"] == true).await;
    team_hive
        .write_terminal(watched, "echo bob-$((6 * 7))-again\r")
        .unwrap();
    shown_until(&mut alice_out, "bob-42-again").await;
    println!("multiplayer-ci: bob's link dropped and came back; he drives alice's terminal again");

    // Dropped again, and made a Viewer meanwhile: the drive he had goes back to alice. Her
    // service has seen the drop (he is reconnecting) before she changes his role.
    drop_bobs_link();
    let away = present(alice_rx, "alice-box", "bob", |p| p["reconnecting"] == true).await;
    assert_eq!(away["app"], his_app, "{away}");
    owner.get_sharing().unwrap();
    let current = next_from(alice_rx, "alice-box", "sharing").await;
    let mut sharing: hive_protocol::Sharing =
        serde_json::from_value(current["sharing"].clone()).unwrap();
    for person in &mut sharing.people {
        person.role = hive_protocol::ShareRole::Viewer;
    }
    owner.set_sharing(sharing).unwrap();
    let answer = next_from(alice_rx, "alice-box", "sharing").await;
    assert_eq!(answer["error"], Value::Null, "{answer}");
    back_as(team_rx, bob, "viewer").await;
    let (watched_out, _bob_out) = output();
    let watched = link.watch_terminal(id, repo.clone(), watched_out).unwrap();
    let driving = driving_until(team_rx, bob, |d| d["terminal"] == id).await;
    assert_eq!(
        (&driving["driver"], &driving["you"]),
        (&json!("alice"), &json!(false)),
        "{driving}"
    );
    team_hive
        .write_terminal(watched, "echo bob-$((6 * 7))-viewer\r")
        .unwrap();
    // A round trip on his link: his keystrokes reached her service before she types.
    link.list_projects().unwrap();
    next_from(team_rx, bob, "projects").await;
    hive.write_terminal(mine, "echo alice-$((6 * 7))-after\r")
        .unwrap();
    let hers = shown_until(&mut alice_out, "alice-42-after").await;
    assert!(!hers.contains("bob-42-viewer"), "{hers:?}");
    // alice's link never dropped.
    let held = alices.link("alice-box").unwrap();
    let state = held.lock().unwrap().status.clone().unwrap();
    assert_eq!(state["state"], "connected", "{state}");
    hive.close_terminal(mine).unwrap();
    println!("multiplayer-ci: bob came back a Viewer, watching only; alice drives");
}

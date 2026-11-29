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

    // The teammates' Mac: another app, another HOME, the same build.
    let guests = Arc::new(Remotes::new(
        var("HIVE_CI_SSH_TEAM").into(),
        builds,
        Arc::default(),
    ));
    assert_ne!(guests.app_id, alices.app_id);
    let (channel, mut team_rx) = ui();

    // bob joins over his own ssh: the kernel names him (`SO_PEERCRED`) and the service
    // welcomes him as the Sharing list's Bob. Until 29.13 his app is held there.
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

    // bob is still there, held: neither refusal touched his link.
    let link = guests.link("alice@bob-box").unwrap();
    let held = link.lock().unwrap();
    assert!(held.welcome.is_some());
    assert_eq!(held.status.as_ref().unwrap()["state"], "connected");
    drop(held);
    guests.end();
    alices.end();
}

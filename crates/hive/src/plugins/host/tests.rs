//! Each test runs a stand-in for `hive-plugins`: a `sh` script (the system's own, no new
//! executable) that reads the service's frames one at a time with `dd` and answers call `n`
//! with the frames of `answer<n>.bin`, prepared here. So, Unix only.
#![cfg(unix)]

use std::path::Path;

use bytes::BytesMut;
use hive_protocol::plugin::host::{PluginContext, PluginEvent};
use serde_json::json;
use tokio_util::codec::{Decoder, Encoder};

use super::*;

/// Reads frames one at a time (a header, then its payload, byte by byte so nothing past it is
/// taken) and answers the `n`th with `answer<n>.bin`, when there is one (they are numbered
/// from 1 with no gap).
///
/// Its last answer sent, it reads the rest with one `exec`, forking nothing more: an answer that
/// ends it (past a rate, or its crashes) has the group killed at once, and on macOS a child
/// being forked as `killpg` runs escapes the SIGKILL. That child (the next frame's `$(dd | od)`)
/// would hold the error output open, so the end would never be taken.
const ANSWERING: &str = r#"
n=1
while hdr=$(dd bs=1 count=9 2>/dev/null | od -An -tu1); [ -n "$hdr" ]; do
  set -- $hdr
  len=$(( $6 * 16777216 + $7 * 65536 + $8 * 256 + $9 ))
  dd bs=1 count=$len 2>/dev/null > /dev/null
  [ -f "$DIR/answer$n.bin" ] && cat "$DIR/answer$n.bin"
  n=$((n + 1))
  test -f "$DIR/answer$n.bin" || exec cat > /dev/null
done
"#;

struct Fake {
    dir: tempfile::TempDir,
    config: Config,
}

impl Fake {
    /// A process running `script` (`$1 $2 $3` are `host <id> <wasm>`, `$DIR` its folder).
    fn new(script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = format!("DIR='{}'\n{script}", dir.path().display());
        let mut config = Config::new(PathBuf::from("/bin/sh"));
        config.args = vec!["-c".into(), script, "sh".into()];
        config.nice = None;
        config.start = Duration::ZERO;
        config.grace = Duration::from_millis(200);
        config.tick = Duration::from_millis(20);
        config.memory = |_| 0;
        Self { dir, config }
    }

    /// The answering process, call `n` answered by `answers[n - 1]`.
    fn answering(answers: &[Vec<FromPlugin>]) -> Self {
        let fake = Fake::new(ANSWERING);
        for (n, messages) in answers.iter().enumerate() {
            let path = fake.dir.path().join(format!("answer{}.bin", n + 1));
            std::fs::write(path, frames(messages)).unwrap();
        }
        fake
    }

    fn hosts(&self) -> (Hosts, mpsc::UnboundedReceiver<TurnedOff>) {
        Hosts::new(self.config.clone())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

fn frames(messages: &[FromPlugin]) -> Vec<u8> {
    let mut out = BytesMut::new();
    for message in messages {
        FrameCodec.encode(frame(message), &mut out).unwrap();
    }
    out.to_vec()
}

fn result(id: u64, answer: Answer) -> FromPlugin {
    FromPlugin::Result { id, answer }
}

fn value(id: u64, value: Json) -> Vec<FromPlugin> {
    vec![result(id, Answer::Value(value))]
}

fn trap(id: u64) -> Vec<FromPlugin> {
    vec![result(id, Answer::Trap("unreachable\n executed".into()))]
}

fn log(id: u64) -> FromPlugin {
    FromPlugin::Host {
        id,
        call: "log".into(),
        args: json!({"level": "info", "message": "x"}),
    }
}

fn code(id: &str) -> Code {
    Code {
        id: id.into(),
        name: id.to_uppercase(),
        wasm: PathBuf::from("/p/plugin.wasm"),
        granted: Permissions::default(),
        settings: Vec::new(),
    }
}

fn command() -> PluginCall {
    PluginCall::RunCommand {
        command: "go".into(),
        context: PluginContext::default(),
    }
}

fn render() -> PluginCall {
    PluginCall::RenderView {
        view: "v".into(),
        context: PluginContext::default(),
    }
}

/// `hosts.call`, failing the test past 20 s instead of hanging it.
async fn call(hosts: &Hosts, code: &Code, call: PluginCall) -> Result<Json, Failure> {
    let answer = tokio::time::timeout(Duration::from_secs(20), hosts.call(code, call)).await;
    answer.unwrap()
}

/// Waits until `done`, at most 20 s.
async fn until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "never");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a_call_starts_the_process_and_gets_its_answer() {
    let fake = Fake::answering(&[value(1, json!("hi")), value(2, json!(2))]);
    let (hosts, _) = fake.hosts();
    let dusk = code("dusk");
    assert!(!hosts.running("dusk"));
    assert_eq!(call(&hosts, &dusk, command()).await, Ok(json!("hi")));
    assert!(hosts.running("dusk"));
    // The same process, its second call.
    assert_eq!(call(&hosts, &dusk, command()).await, Ok(json!(2)));
    hosts.shutdown();
    until(|| !hosts.running("dusk")).await;
    assert!(hosts.turned_off().is_empty());
}

#[tokio::test]
async fn it_runs_in_a_group_of_its_own_with_separate_arguments() {
    // Nothing of the service's environment (the tests' own `HOME` among it).
    let check = r#"[ "$1|$2|$3" = "host|dusk|/p/plugin.wasm" ] || exit 7
[ "$(ps -o pgid= -p $$ | tr -d ' ')" = "$$" ] || exit 8
[ -z "$HOME" ] || exit 6
"#;
    let fake = Fake::new(&format!("{check}{ANSWERING}"));
    std::fs::write(fake.path("answer1.bin"), frames(&value(1, json!(1)))).unwrap();
    let (hosts, _) = fake.hosts();
    assert_eq!(call(&hosts, &code("dusk"), command()).await, Ok(json!(1)));
    // Through `nice`: lower than the service (10 lower, but a runner may run the tests niced).
    let mut niced = Fake::new(&format!(
        "[ \"$(ps -o nice= -p $$)\" -gt \"$(ps -o nice= -p $PPID)\" ] || exit 9\n{ANSWERING}"
    ));
    niced.config.nice = Some(PathBuf::from("/usr/bin/nice"));
    std::fs::write(niced.path("answer1.bin"), frames(&value(1, json!(1)))).unwrap();
    let (hosts, _) = niced.hosts();
    assert_eq!(call(&hosts, &code("dusk"), command()).await, Ok(json!(1)));
    // A `nice` that is not there: run as it is.
    niced.config.nice = Some(niced.path("no-nice"));
    let mut plain = Fake::new(&format!("{check}{ANSWERING}"));
    plain.config.nice = niced.config.nice.clone();
    std::fs::write(plain.path("answer1.bin"), frames(&value(1, json!(3)))).unwrap();
    let (hosts, _) = plain.hosts();
    assert_eq!(call(&hosts, &code("dusk"), command()).await, Ok(json!(3)));
}

#[tokio::test]
async fn what_the_plugin_says_comes_back_as_such() {
    let said = vec![result(1, Answer::Error("boom\nat line 2".into()))];
    let late = |id| vec![result(id, Answer::Timeout("2s".into()))];
    let fake = Fake::answering(&[said, late(2), late(3), late(4)]);
    let (hosts, _) = fake.hosts();
    let dusk = code("dusk");
    let failure = call(&hosts, &dusk, command()).await;
    assert_eq!(failure, Err(Failure::Said("DUSK: boom at line 2".into())));
    // Running out of time inside the plugin is no crash: it is never turned off for it.
    for _ in 0..3 {
        let failure = call(&hosts, &dusk, command()).await.unwrap_err();
        let expected = "DUSK did not answer within 2s";
        assert_eq!(failure, Failure::NoAnswer(expected.into()));
        assert_eq!(failure.to_string(), expected);
    }
    assert!(hosts.turned_off().is_empty());
    assert!(hosts.running("dusk"));
}

#[tokio::test]
async fn host_calls_are_answered_and_logs_kept() {
    let fake = Fake::new(
        "dd bs=1 count=1 2>/dev/null > \"$DIR/in\"; cat \"$DIR/answer1.bin\"; echo oops >&2; exec cat >> \"$DIR/in\"",
    );
    let mut messages = vec![
        FromPlugin::Host {
            id: 1,
            call: "log".into(),
            args: json!({"level": "warn", "message": "a\u{1b}[31mb"}),
        },
        FromPlugin::Host {
            id: 2,
            call: "log".into(),
            args: json!({"message": "no level"}),
        },
        FromPlugin::Host {
            id: 3,
            call: "files".into(),
            args: json!({}),
        },
    ];
    messages.extend(value(1, json!(null)));
    std::fs::write(fake.path("answer1.bin"), frames(&messages)).unwrap();
    let (hosts, _) = fake.hosts();
    assert_eq!(
        call(&hosts, &code("dusk"), command()).await,
        Ok(json!(null))
    );
    until(|| String::from_utf8_lossy(&hosts.log("dusk")).contains("oops")).await;
    let log = String::from_utf8(hosts.log("dusk")).unwrap();
    // Its log calls (a level, else info) and its error output.
    for line in ["[warn] a [31mb\n", "[info] no level\n", "oops\n"] {
        assert!(log.contains(line), "{log}");
    }
    assert_eq!(hosts.log("other"), b"");
    // What the service sent: the call, then the three answers.
    let sent = |path: &Path| {
        let mut buf = BytesMut::from(&std::fs::read(path).unwrap()[..]);
        let mut messages = Vec::new();
        while let Some(frame) = FrameCodec.decode(&mut buf).unwrap() {
            messages.push(message::<ToPlugin>(&frame).unwrap());
        }
        messages
    };
    let path = fake.path("in");
    until(|| sent(&path).len() == 4).await;
    let answers = sent(&path).split_off(1);
    let null = || Answer::Value(Json::Null);
    let unsupported = Answer::Error("unsupported".into());
    let expected = [(1, null()), (2, null()), (3, unsupported)]
        .map(|(id, answer)| ToPlugin::Result { id, answer });
    assert_eq!(answers, expected);
}

#[tokio::test]
async fn three_crashes_in_ten_minutes_turn_it_off() {
    let fake = Fake::answering(&[trap(1), trap(2), trap(3)]);
    let (hosts, mut turned_off) = fake.hosts();
    let dusk = code("dusk");
    for _ in 0..2 {
        let failure = call(&hosts, &dusk, command()).await;
        let crashed = "DUSK crashed: unreachable  executed";
        assert_eq!(failure, Err(Failure::Crashed(crashed.into())));
        // A trap leaves the process running.
        assert!(hosts.running("dusk"));
    }
    assert!(turned_off.try_recv().is_err());
    let _ = call(&hosts, &dusk, command()).await;
    let why = "it crashed 3 times in 10 minutes, last: unreachable  executed";
    let off = TurnedOff {
        id: "dusk".into(),
        why: why.into(),
    };
    assert_eq!(turned_off.recv().await, Some(off));
    assert_eq!(
        hosts.turned_off(),
        [("dusk".to_owned(), why.to_owned())].into()
    );
    // Its process ended; asked, so no fourth crash to tell.
    until(|| !hosts.running("dusk")).await;
    let failure = call(&hosts, &dusk, command()).await;
    let expected = format!("DUSK is turned off: {why}");
    assert_eq!(failure, Err(Failure::Off(expected)));
    assert!(turned_off.try_recv().is_err());
    // Turned on again by the user: it runs, with its crashes forgotten.
    hosts.reset("dusk");
    hosts.reset("never-ran");
    assert!(hosts.turned_off().is_empty());
    let failure = call(&hosts, &dusk, command()).await;
    assert!(matches!(failure, Err(Failure::Crashed(_))), "{failure:?}");
    assert!(hosts.turned_off().is_empty());
}

/// A call answered by its process's end finds that process gone and its crash counted: the next
/// call starts a new one, never answered at once by the old one's end without running. On
/// several threads, so the caller can run while the end is being taken.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_is_taken_before_its_call_is_answered() {
    let fake = Fake::new("dd bs=1 count=1 2>/dev/null >/dev/null; echo ran >&2; exit 3");
    let (hosts, _) = fake.hosts();
    let dusk = code("dusk");
    for n in 1..=40 {
        let failure = call(&hosts, &dusk, command()).await.unwrap_err();
        assert!(matches!(failure, Failure::Crashed(_)), "{failure:?}");
        assert!(
            !hosts.running("dusk"),
            "call {n}: its process was still there"
        );
        // Its crashes forgotten, so it is never turned off here.
        hosts.reset("dusk");
    }
    // Every call ran a process of its own.
    let log = String::from_utf8(hosts.log("dusk")).unwrap();
    assert_eq!(log.matches("ran\n").count(), 40);
}

#[tokio::test]
async fn a_process_that_ends_is_a_crash_and_starts_again_on_the_next_call() {
    let fake = Fake::new("dd bs=1 count=1 2>/dev/null >/dev/null; exit 3");
    let (hosts, mut turned_off) = fake.hosts();
    let dusk = code("dusk");
    for _ in 0..2 {
        let failure = call(&hosts, &dusk, command()).await.unwrap_err();
        let Failure::Crashed(why) = failure else {
            panic!("{failure:?}");
        };
        assert!(why.starts_with("DUSK crashed: it ended ("), "{why}");
        assert!(why.contains('3'), "{why}");
        until(|| !hosts.running("dusk")).await;
    }
    let _ = call(&hosts, &dusk, command()).await;
    let off = turned_off.recv().await.unwrap();
    assert!(
        off.why
            .starts_with("it crashed 3 times in 10 minutes, last: it ended (")
    );
    // What it said last before it ended says why.
    let fake = Fake::new(
        "dd bs=1 count=1 2>/dev/null >/dev/null; printf '\\n \\n' >&2; sleep 0.5; printf 'compiling\\nhive-plugins: dusk: no export\\n\\n' >&2; exit 1",
    );
    let (hosts, _) = fake.hosts();
    let failure = call(&hosts, &dusk, command()).await.unwrap_err();
    let Failure::Crashed(why) = failure else {
        panic!("{failure:?}");
    };
    assert!(why.starts_with("DUSK crashed: it ended ("), "{why}");
    assert!(why.ends_with("): hive-plugins: dusk: no export"), "{why}");
}

#[tokio::test]
async fn a_process_that_does_not_answer_in_time_is_ended() {
    let mut fake = Fake::new("exec cat > /dev/null");
    fake.config.start = Duration::from_millis(300);
    let (hosts, _) = fake.hosts();
    let started = Instant::now();
    let failure = call(&hosts, &code("dusk"), render()).await;
    // The render's 2 s, the grace and, a first call, the start.
    let why = "DUSK crashed: it did not answer within 2.5s";
    assert_eq!(failure, Err(Failure::Crashed(why.into())));
    assert!(started.elapsed() >= Duration::from_millis(2500));
    until(|| !hosts.running("dusk")).await;
}

#[tokio::test]
async fn frames_past_the_rates_end_it() {
    // One host call more than a second allows.
    let flood: Vec<FromPlugin> = (1..=101).map(log).collect();
    let fake = Fake::answering(&[flood]);
    let (hosts, _) = fake.hosts();
    let failure = call(&hosts, &code("dusk"), render()).await;
    let why = "DUSK crashed: it made more than 100 host calls in a second";
    assert_eq!(failure, Err(Failure::Crashed(why.into())));
    // As many as a second allows.
    let mut most: Vec<FromPlugin> = (1..=100).map(log).collect();
    most.extend(value(1, json!("ok")));
    let fake = Fake::answering(&[most]);
    let (hosts, _) = fake.hosts();
    assert_eq!(
        call(&hosts, &code("dusk"), command()).await,
        Ok(json!("ok"))
    );
    // Bytes: frames, then error output.
    let mut fake = Fake::answering(&[value(1, json!("x".repeat(1000)))]);
    let size = frames(&value(1, json!("x".repeat(1000)))).len() as u64;
    fake.config.byte_rate = size - 1;
    let (hosts, _) = fake.hosts();
    let failure = call(&hosts, &code("dusk"), render()).await;
    let why = format!(
        "DUSK crashed: it sent more than {} bytes in a second",
        size - 1
    );
    assert_eq!(failure, Err(Failure::Crashed(why)));
    fake.config.byte_rate = size;
    let (hosts, _) = fake.hosts();
    let answer = call(&hosts, &code("dusk"), command()).await;
    assert_eq!(answer, Ok(json!("x".repeat(1000))));
    let mut fake = Fake::new("head -c 2000 /dev/zero >&2; exec cat > /dev/null");
    fake.config.byte_rate = 1000;
    let (hosts, _) = fake.hosts();
    let failure = call(&hosts, &code("dusk"), render()).await;
    let why = "DUSK crashed: it sent more than 1000 bytes in a second";
    assert_eq!(failure, Err(Failure::Crashed(why.into())));
}

#[tokio::test]
async fn the_rates_count_each_second_on_its_own() {
    let half: Vec<FromPlugin> = (1..=60).map(log).collect();
    let fake = Fake::new(
        "dd bs=1 count=1 2>/dev/null >/dev/null; cat \"$DIR/a\"; sleep 1.2; cat \"$DIR/a\" \"$DIR/b\"; exec cat > /dev/null",
    );
    std::fs::write(fake.path("a"), frames(&half)).unwrap();
    std::fs::write(fake.path("b"), frames(&value(1, json!("ok")))).unwrap();
    let (hosts, _) = fake.hosts();
    assert_eq!(
        call(&hosts, &code("dusk"), command()).await,
        Ok(json!("ok"))
    );
}

#[test]
fn the_first_second_starts_with_what_the_process_first_sends() {
    let config = Fake::new("").config;
    let start = Instant::now();
    let ms = |ms| start + Duration::from_millis(ms);
    let mut rate = Rate::new();
    // Its compile took most of a second: the storm still has a whole second of its own.
    assert_eq!(rate.add((100, 0), &config, ms(900)), None);
    let why = "it made more than 100 host calls in a second";
    assert_eq!(rate.add((1, 0), &config, ms(1100)), Some(why.into()));
    // A second after it began, the next one begins.
    let mut rate = Rate::new();
    assert_eq!(rate.add((100, 0), &config, ms(900)), None);
    assert_eq!(rate.add((100, 0), &config, ms(1900)), None);
    assert_eq!(rate.add((1, 0), &config, ms(1900)), Some(why.into()));
    // And that one began when it was reset: a second later, another.
    let mut rate = Rate::new();
    assert_eq!(rate.add((100, 0), &config, ms(900)), None);
    assert_eq!(rate.add((100, 0), &config, ms(1900)), None);
    assert_eq!(rate.add((100, 0), &config, ms(2900)), None);
    // Bytes the same.
    let mut rate = Rate::new();
    let most = config.byte_rate;
    assert_eq!(rate.add((0, most), &config, ms(900)), None);
    let why = format!("it sent more than {most} bytes in a second");
    assert_eq!(rate.add((0, 1), &config, ms(1100)), Some(why));
}

#[tokio::test]
async fn frames_that_are_not_the_protocol_end_it() {
    let fake = Fake::new(
        "dd bs=1 count=1 2>/dev/null >/dev/null; printf 'junkjunkjunk'; exec cat > /dev/null",
    );
    let (hosts, _) = fake.hosts();
    let failure = call(&hosts, &code("dusk"), command()).await;
    let why = "DUSK crashed: it broke the frames: unknown frame type 106";
    assert_eq!(failure, Err(Failure::Crashed(why.into())));
    let fake = Fake::new(
        "dd bs=1 count=1 2>/dev/null >/dev/null; printf '\\000\\000\\000\\000\\000\\000\\000\\000\\001{'; exec cat > /dev/null",
    );
    let (hosts, _) = fake.hosts();
    let failure = call(&hosts, &code("dusk"), command()).await.unwrap_err();
    let prefix = "DUSK crashed: it broke the frames: invalid control message";
    assert!(failure.to_string().starts_with(prefix), "{failure}");
    // An answer to no call is ignored.
    let fake = Fake::answering(&[vec![
        result(9, Answer::Value(json!(9))),
        value(1, json!(1)).remove(0),
    ]]);
    let (hosts, _) = fake.hosts();
    assert_eq!(call(&hosts, &code("dusk"), command()).await, Ok(json!(1)));
}

#[tokio::test]
async fn memory_past_the_limit_ends_it() {
    let mut fake = Fake::new("exec cat > /dev/null");
    fake.config.memory = |_| MEMORY_LIMIT + 1;
    let (hosts, _) = fake.hosts();
    let watch = tokio::spawn(hosts.clone().watch());
    let failure = call(&hosts, &code("dusk"), command()).await;
    let why = "DUSK crashed: it used more than 256 MiB of memory";
    assert_eq!(failure, Err(Failure::Crashed(why.into())));
    watch.abort();
    // At the limit is within it.
    let mut fake = Fake::answering(&[value(1, json!(1))]);
    fake.config.memory = |_| MEMORY_LIMIT;
    let (hosts, _) = fake.hosts();
    let watch = tokio::spawn(hosts.clone().watch());
    assert_eq!(call(&hosts, &code("dusk"), command()).await, Ok(json!(1)));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(hosts.running("dusk"));
    watch.abort();
}

#[tokio::test]
async fn an_idle_process_stops_unless_held() {
    let answers: Vec<Vec<FromPlugin>> = (1..=4).map(|n| value(n, json!(n))).collect();
    let mut fake = Fake::answering(&answers);
    fake.config.idle = Duration::from_millis(600);
    let (hosts, _) = fake.hosts();
    let watch = tokio::spawn(hosts.clone().watch());
    let dusk = code("dusk");
    hosts.hold("dusk", true);
    assert_eq!(call(&hosts, &dusk, command()).await, Ok(json!(1)));
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert!(hosts.running("dusk"));
    hosts.hold("dusk", false);
    assert!(!hosts.held("dusk"));
    until(|| !hosts.running("dusk")).await;
    // Letting go of one never held keeps nothing of it.
    hosts.hold("never", false);
    assert!(!hosts.state().slots.contains_key("never"));
    // Stopped, not crashed: three times over, it is never turned off. Not idle long enough yet,
    // it runs.
    for _ in 0..3 {
        assert_eq!(call(&hosts, &dusk, command()).await, Ok(json!(1)));
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(hosts.running("dusk"));
        until(|| !hosts.running("dusk")).await;
    }
    assert!(hosts.turned_off().is_empty());
    // Busy is not idle: a call that takes longer than `idle` keeps it.
    let late = Fake::new(
        "dd bs=1 count=1 2>/dev/null >/dev/null; sleep 0.5; cat \"$DIR/a\"; exec cat > /dev/null",
    );
    std::fs::write(late.path("a"), frames(&value(1, json!("late")))).unwrap();
    let mut config = late.config.clone();
    config.idle = Duration::from_millis(100);
    let (hosts, _) = Hosts::new(config);
    let watch_late = tokio::spawn(hosts.clone().watch());
    assert_eq!(call(&hosts, &dusk, command()).await, Ok(json!("late")));
    watch.abort();
    watch_late.abort();
}

#[tokio::test]
async fn at_most_so_many_run_and_the_idlest_makes_room() {
    let mut fake = Fake::new(&format!(
        "[ \"$2\" = busy ] && exec cat > /dev/null\n{ANSWERING}"
    ));
    std::fs::write(fake.path("answer1.bin"), frames(&value(1, json!(1)))).unwrap();
    fake.config.most = 2;
    let (hosts, _) = fake.hosts();
    let (a, b, c) = (code("a"), code("b"), code("c"));
    assert_eq!(call(&hosts, &a, command()).await, Ok(json!(1)));
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(call(&hosts, &b, command()).await, Ok(json!(1)));
    // A third: the one idle longest (a) makes room, and that is no crash.
    assert_eq!(call(&hosts, &c, command()).await, Ok(json!(1)));
    until(|| !hosts.running("a")).await;
    assert!(hosts.running("b") && hosts.running("c"));
    assert!(hosts.turned_off().is_empty());
    // Two busy or held: no room.
    hosts.hold("c", true);
    let busy = code("busy");
    let calling = {
        let hosts = hosts.clone();
        let busy = busy.clone();
        tokio::spawn(async move { hosts.call(&busy, command()).await })
    };
    until(|| hosts.running("busy")).await;
    let failure = call(&hosts, &a, command()).await;
    let why = "A cannot start: 2 plugins are running, each busy or showing a view";
    assert_eq!(failure, Err(Failure::Unavailable(why.into())));
    calling.abort();
    hosts.shutdown();
}

#[tokio::test]
async fn retain_ends_the_processes_it_does_not_keep() {
    let mut fake = Fake::answering(&[value(1, json!(1))]);
    fake.config.most = 8;
    let (hosts, _) = fake.hosts();
    for id in ["a", "b"] {
        assert_eq!(call(&hosts, &code(id), command()).await, Ok(json!(1)));
    }
    hosts.retain(|id| id == "b", true);
    until(|| !hosts.running("a")).await;
    assert!(hosts.running("b"));
    hosts.shutdown();
    until(|| !hosts.running("b")).await;
    assert!(hosts.turned_off().is_empty());
}

#[tokio::test]
async fn a_program_that_cannot_start_is_unavailable() {
    use std::os::unix::fs::PermissionsExt;
    let fake = Fake::new("");
    // Not there, through the real `nice`: no process, and no crash of the plugin's, however
    // often it is called.
    let missing = fake.path("missing");
    let (hosts, mut turned_off) = Hosts::new(Config::new(missing.clone()));
    let not_installed = format!(
        "DUSK cannot start: hive-plugins is not installed at {}",
        missing.display()
    );
    for _ in 0..4 {
        let failure = call(&hosts, &code("dusk"), command()).await;
        assert_eq!(failure, Err(Failure::Unavailable(not_installed.clone())));
    }
    assert!(!hosts.running("dusk"));
    assert!(turned_off.try_recv().is_err());
    // There, but not a program.
    let plain = fake.path("plain");
    std::fs::write(&plain, "#!/bin/sh\n").unwrap();
    let (hosts, _) = Hosts::new(Config::new(plain.clone()));
    let failure = call(&hosts, &code("dusk"), command()).await;
    let why = format!(
        "DUSK cannot start: hive-plugins is not installed at {}",
        plain.display()
    );
    assert_eq!(failure, Err(Failure::Unavailable(why)));
    // A program, but one the system cannot start as asked (an argument it cannot pass).
    std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = Config::new(plain);
    config.args = vec!["a\0b".into()];
    let (hosts, _) = Hosts::new(config);
    let failure = call(&hosts, &code("dusk"), command()).await.unwrap_err();
    let Failure::Unavailable(why) = failure else {
        panic!("{failure:?}");
    };
    assert!(
        why.starts_with("DUSK cannot start: hive-plugins: "),
        "{why}"
    );
    assert!(!hosts.running("dusk"));
}

#[tokio::test]
async fn a_call_too_large_for_a_frame_is_never_sent() {
    let fake = Fake::new(
        "dd bs=1 count=1 2>/dev/null >/dev/null; cat \"$DIR/answer\"; exec cat > /dev/null",
    );
    std::fs::write(fake.path("answer"), frames(&value(1, json!("sent")))).unwrap();
    let (hosts, _) = fake.hosts();
    // A command whose call is exactly a frame's most: sent.
    let sized = |len: usize| PluginCall::RunCommand {
        command: "x".repeat(len),
        context: PluginContext::default(),
    };
    // Measured with the largest id a call may have.
    let empty = frame(&ToPlugin::Call {
        id: u64::MAX,
        call: sized(0),
        network: Vec::new(),
    });
    let most = MAX_PAYLOAD - empty.payload.len();
    let failure = call(&hosts, &code("dusk"), sized(most + 1)).await;
    let why = "DUSK cannot be called: the call is larger than 4194304 bytes";
    assert_eq!(failure, Err(Failure::Unavailable(why.into())));
    assert!(!hosts.running("dusk"));
    assert_eq!(
        call(&hosts, &code("dusk"), sized(most)).await,
        Ok(json!("sent"))
    );
    hosts.shutdown();
}

#[tokio::test]
async fn at_most_so_many_calls_wait_for_one_plugin() {
    let fake = Fake::new("exec cat > /dev/null");
    let (hosts, _) = fake.hosts();
    let waiting: Vec<_> = (0..WAITING)
        .map(|_| {
            let hosts = hosts.clone();
            tokio::spawn(async move { hosts.call(&code("dusk"), command()).await })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let failure = call(&hosts, &code("dusk"), command()).await;
    let why = format!("DUSK is busy: {WAITING} calls wait for it");
    assert_eq!(failure, Err(Failure::Unavailable(why)));
    for task in waiting {
        task.abort();
    }
    hosts.shutdown();
}

#[tokio::test]
async fn a_call_after_a_trap_has_time_for_a_new_instance() {
    // The second call is answered 2.5 s on: past its 2 s and the grace, within a new
    // instance's start on top.
    let slow = ANSWERING.replace("  [ -f", "  [ \"$n\" = 2 ] && sleep 2.5\n  [ -f");
    let fake = Fake::new(&slow);
    std::fs::write(fake.path("answer1.bin"), frames(&trap(1))).unwrap();
    std::fs::write(fake.path("answer2.bin"), frames(&value(2, json!("late")))).unwrap();
    let (hosts, _) = fake.hosts();
    let dusk = code("dusk");
    assert!(matches!(
        call(&hosts, &dusk, command()).await,
        Err(Failure::Crashed(_))
    ));
    assert_eq!(call(&hosts, &dusk, render()).await, Ok(json!("late")));
    hosts.shutdown();
}

#[tokio::test]
async fn an_event_is_a_render_by_its_deadline() {
    let fake = Fake::answering(&[value(1, json!(null))]);
    let (hosts, _) = fake.hosts();
    let event = PluginCall::OnEvent {
        event: PluginEvent::Timer,
        context: PluginContext::default(),
    };
    assert_eq!(call(&hosts, &code("dusk"), event).await, Ok(json!(null)));
}

#[test]
fn the_program_is_beside_the_services_own() {
    let program = program().unwrap();
    let exe = std::env::current_exe().unwrap();
    assert_eq!(program.parent(), exe.parent());
    let name = format!("hive-plugins{}", std::env::consts::EXE_SUFFIX);
    assert_eq!(program.file_name().unwrap().to_str(), Some(name.as_str()));
    let config = Config::new(program.clone());
    assert_eq!(config.program, program);
    assert_eq!(config.nice, cfg!(unix).then(|| PathBuf::from(NICE)));
    assert_eq!((config.idle, config.most), (IDLE, MOST_RUNNING));
    assert_eq!((config.call_rate, config.byte_rate), (CALL_RATE, BYTE_RATE));
    assert_eq!(config.memory_limit, MEMORY_LIMIT);
    // No such group: nothing to stop it for. This test's own group takes more than a MiB.
    assert_eq!((config.memory)(999_999_999), 0);
    let own = u32::try_from(nix::unistd::getpgrp().as_raw()).unwrap();
    assert!((config.memory)(own) > 1 << 20);
}

#[test]
fn a_line_is_clipped_without_control_characters() {
    let long = "é".repeat(LINE_CHARS + 5);
    assert_eq!(clipped(&long).chars().count(), LINE_CHARS);
    assert_eq!(clipped("a\nb\u{7}c\u{202e}d"), "a b c d");
    for failure in [
        Failure::Said("s".into()),
        Failure::NoAnswer("n".into()),
        Failure::Crashed("c".into()),
        Failure::Off("o".into()),
        Failure::Unavailable("u".into()),
    ] {
        assert_eq!(failure.to_string().len(), 1);
    }
}

#[test]
fn crashes_count_for_ten_minutes() {
    let (hosts, mut turned_off) = Hosts::new(Config::new(PathBuf::from("/nonexistent")));
    let start = Instant::now();
    hosts.crashed_at("dusk", "one", start);
    hosts.crashed_at("dusk", "two", start);
    // Ten minutes on, the first two still count.
    hosts.crashed_at("dusk", "three", start + CRASH_WINDOW);
    let off = turned_off.try_recv().unwrap();
    assert_eq!(off.why, "it crashed 3 times in 10 minutes, last: three");
    // A moment past ten minutes, they do not.
    hosts.crashed_at("late", "one", start);
    hosts.crashed_at("late", "two", start);
    let late = start + CRASH_WINDOW + Duration::from_millis(1);
    hosts.crashed_at("late", "three", late);
    assert!(turned_off.try_recv().is_err());
    assert_eq!(hosts.turned_off().len(), 1);
    // One more crash of a plugin already off is not told again.
    hosts.crashed("dusk", "four");
    assert!(turned_off.try_recv().is_err());
}

#[tokio::test]
async fn a_child_without_its_pipes_is_ended() {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "exec sleep 30"])
        .spawn()
        .unwrap();
    let err = piped(&mut child).err().unwrap();
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    let status = tokio::time::timeout(Duration::from_secs(20), child.wait()).await;
    assert!(!status.unwrap().unwrap().success());
}

#[test]
fn no_group_but_a_plugins_own_is_ever_signalled() {
    // 0 is the caller's own group, 1 `kill(-1)`: every process.
    for group in [i32::MIN, -1, 0, 1, nix::unistd::getpgrp().as_raw()] {
        assert!(!may_signal(group), "{group}");
    }
    let other = if nix::unistd::getpgrp().as_raw() == 2 {
        3
    } else {
        2
    };
    assert!(may_signal(other));
}

#[tokio::test]
async fn a_process_that_ends_late_never_takes_its_successors_place() {
    let fake = Fake::answering(&[value(1, json!(1))]);
    let (hosts, _) = fake.hosts();
    let dusk = code("dusk");
    assert_eq!(call(&hosts, &dusk, command()).await, Ok(json!(1)));
    // Ended, and a new one started before the first is seen ending.
    hosts.retain(|_| false, true);
    assert_eq!(call(&hosts, &dusk, command()).await, Ok(json!(1)));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(hosts.running("dusk"));
    hosts.shutdown();
}

/// Like [`ANSWERING`], keeping each frame's payload received, one a line, in `in`; it waits
/// `delay<n>` seconds, when there is one, before answering the `n`th.
const RECORDING: &str = r#"
n=1
while hdr=$(dd bs=1 count=9 2>/dev/null | od -An -tu1); [ -n "$hdr" ]; do
  set -- $hdr
  len=$(( $6 * 16777216 + $7 * 65536 + $8 * 256 + $9 ))
  dd bs=1 count=$len 2>/dev/null >> "$DIR/in"
  echo >> "$DIR/in"
  [ -f "$DIR/delay$n" ] && sleep "$(cat "$DIR/delay$n")"
  [ -f "$DIR/answer$n.bin" ] && cat "$DIR/answer$n.bin"
  n=$((n + 1))
done
"#;

/// A recording process, the `n`th frame it receives answered by its messages.
fn recording(answers: &[(usize, Vec<FromPlugin>)]) -> Fake {
    let fake = Fake::new(RECORDING);
    for (n, messages) in answers {
        let path = fake.dir.path().join(format!("answer{n}.bin"));
        std::fs::write(path, frames(messages)).unwrap();
    }
    fake
}

/// Every message the process received so far.
fn received(fake: &Fake) -> Vec<ToPlugin> {
    let text = std::fs::read_to_string(fake.path("in")).unwrap_or_default();
    // Only whole lines: the process may be writing the next one.
    let whole = &text[..text.rfind('\n').map_or(0, |end| end + 1)];
    let lines = whole.lines().filter(|line| !line.is_empty());
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The service of a test: one agent; `dusk` the only plugin in use for its events.
struct Agents;

impl Service for Agents {
    fn worktree(&self, _: &str) -> std::io::Result<PathBuf> {
        Err(std::io::ErrorKind::NotFound.into())
    }

    fn agents(&self) -> calls::Pending<'_, Vec<hive_protocol::plugin::host::PluginAgent>> {
        Box::pin(async {
            vec![hive_protocol::plugin::host::PluginAgent {
                id: "s1".into(),
                ..Default::default()
            }]
        })
    }

    fn notify(&self, _: String) -> calls::Pending<'_, ()> {
        Box::pin(async {})
    }

    fn settings(&self, _: &str) -> std::collections::BTreeMap<String, Json> {
        Default::default()
    }

    fn data(&self) -> Option<PathBuf> {
        None
    }

    fn secrets(&self) -> Option<Arc<dyn super::super::secrets::Secrets>> {
        None
    }

    fn path(&self) -> Option<std::ffi::OsString> {
        None
    }

    fn code(&self, id: &str, _: &PluginEvent) -> calls::Pending<'_, Option<(Code, u64)>> {
        let found = (id == "dusk").then(|| (code(id), 0));
        Box::pin(async move { found })
    }
}

/// [`Agents`], but the plugins change as each is looked up (as the catalog may between a
/// lookup and its call).
struct Changing(Hosts);

impl Service for Changing {
    fn worktree(&self, path: &str) -> std::io::Result<PathBuf> {
        Agents.worktree(path)
    }

    fn agents(&self) -> calls::Pending<'_, Vec<hive_protocol::plugin::host::PluginAgent>> {
        Box::pin(async { Agents.agents().await })
    }

    fn notify(&self, text: String) -> calls::Pending<'_, ()> {
        Box::pin(async { Agents.notify(text).await })
    }

    fn settings(&self, id: &str) -> std::collections::BTreeMap<String, Json> {
        Agents.settings(id)
    }

    fn data(&self) -> Option<PathBuf> {
        Agents.data()
    }

    fn secrets(&self) -> Option<Arc<dyn super::super::secrets::Secrets>> {
        Agents.secrets()
    }

    fn path(&self) -> Option<std::ffi::OsString> {
        Agents.path()
    }

    fn code(&self, id: &str, _: &PluginEvent) -> calls::Pending<'_, Option<(Code, u64)>> {
        let found = (code(id), self.0.changes());
        self.0.retain(|_| true, true);
        Box::pin(async move { Some(found) })
    }
}

/// The host call `list-agents` (id `id`), then the answer to call `id`.
fn asks_agents(id: u64) -> Vec<FromPlugin> {
    let host = FromPlugin::Host {
        id,
        call: "list-agents".into(),
        args: json!({}),
    };
    let mut messages = vec![host];
    messages.extend(value(id, json!(null)));
    messages
}

fn answered(id: u64, answer: Answer) -> ToPlugin {
    ToPlugin::Result { id, answer }
}

#[tokio::test]
async fn a_host_call_is_judged_by_the_grants_of_the_call_running() {
    let fake = recording(&[(1, asks_agents(1)), (3, asks_agents(2))]);
    let (hosts, _) = fake.hosts();
    hosts.serve(Arc::new(Agents));
    let mut granted = code("dusk");
    granted.granted = Permissions {
        agents: true,
        network: vec!["api.example.com".into()],
        ..Permissions::default()
    };
    assert_eq!(call(&hosts, &granted, command()).await, Ok(json!(null)));
    // Revoked: the next call is denied, the process the same.
    assert_eq!(
        call(&hosts, &code("dusk"), command()).await,
        Ok(json!(null))
    );
    until(|| received(&fake).len() == 4).await;
    let got = received(&fake);
    let networks: Vec<_> = [&got[0], &got[2]]
        .map(|message| match message {
            ToPlugin::Call { network, .. } => network.clone(),
            other => panic!("not a call: {other:?}"),
        })
        .into();
    assert_eq!(networks, [vec!["api.example.com".to_owned()], Vec::new()]);
    let agents = json!([{"id": "s1", "state": "", "title": "", "activity": ""}]);
    assert_eq!(got[1], answered(1, Answer::Value(agents)));
    assert_eq!(got[3], answered(2, Answer::Error("denied".into())));
    hosts.shutdown();
}

#[tokio::test]
async fn with_no_service_nothing_is_granted() {
    let fake = recording(&[(1, asks_agents(1))]);
    let (hosts, _) = fake.hosts();
    let mut granted = code("dusk");
    granted.granted.agents = true;
    assert_eq!(call(&hosts, &granted, command()).await, Ok(json!(null)));
    until(|| received(&fake).len() == 2).await;
    let denied = answered(1, Answer::Error("denied".into()));
    assert_eq!(received(&fake)[1], denied);
    hosts.shutdown();
}

#[tokio::test]
async fn events_of_a_kind_wait_one_at_a_time_the_latest_kept() {
    let fake = recording(&[
        (1, value(1, json!(null))),
        (2, value(2, json!(null))),
        (3, value(3, json!(null))),
    ]);
    // The first event takes a while to answer.
    std::fs::write(fake.path("delay1"), "0.5").unwrap();
    let (hosts, _) = fake.hosts();
    let saved = |path: &str| PluginEvent::FileSaved { path: path.into() };
    let at = PluginContext::default;
    // Before the service serves, no plugin is in use: nothing is delivered.
    hosts.event("dusk", saved("early"), at());
    until(|| lock(&hosts.inner.events).is_empty()).await;
    hosts.serve(Arc::new(Agents));
    hosts.event("dusk", saved("a"), at());
    until(|| received(&fake).len() == 1).await;
    // While it runs, two more: only the latest is delivered after it.
    hosts.event("dusk", saved("b"), at());
    hosts.event("dusk", saved("c"), at());
    // Another kind waits on its own.
    hosts.event("dusk", PluginEvent::Timer, at());
    // A plugin not in use (turned off, removed, its grant revoked) is never started for one.
    hosts.event("off", PluginEvent::Timer, at());
    until(|| received(&fake).len() == 3).await;
    // Nothing left waiting.
    until(|| lock(&hosts.inner.events).is_empty()).await;
    let events: Vec<PluginEvent> = (received(&fake).into_iter())
        .filter_map(|message| match message {
            ToPlugin::Call {
                call: PluginCall::OnEvent { event, .. },
                ..
            } => Some(event),
            _ => None,
        })
        .collect();
    assert_eq!(events.len(), 3, "{events:?}");
    assert_eq!(events[0], saved("a"));
    assert!(events.contains(&saved("c")));
    assert!(events.contains(&PluginEvent::Timer));
    assert!(!events.contains(&saved("b")));
    assert!(!events.contains(&saved("early")));
    assert!(!hosts.running("off"));
    // Every kind has its name.
    let kinds = [
        PluginEvent::WorktreeShown,
        saved("x"),
        PluginEvent::AgentState {
            agent: Default::default(),
        },
        PluginEvent::Timer,
    ]
    .map(|event| kind(&event));
    assert_eq!(
        kinds,
        ["worktree-shown", "file-saved", "agent-state", "timer"]
    );
    hosts.shutdown();
}

#[tokio::test]
async fn a_process_being_ended_is_never_given_a_call() {
    let fake = Fake::new("exec cat > /dev/null");
    let (hosts, _) = fake.hosts();
    let first = hosts.process(&code("dusk"), None).unwrap();
    first.busy.fetch_sub(1, Ordering::SeqCst);
    assert!(!first.ending());
    // Ended (idle, or over its memory) but not seen ending yet: a new one starts.
    first.end(None);
    assert!(first.ending());
    let second = hosts.process(&code("dusk"), None).unwrap();
    assert_ne!(second.generation, first.generation);
    // Still running: the same one.
    let again = hosts.process(&code("dusk"), None).unwrap();
    assert_eq!(again.generation, second.generation);
    hosts.shutdown();
}

#[tokio::test]
async fn a_host_call_has_until_the_calls_own_deadline() {
    let fake = Fake::new("exec cat > /dev/null");
    let (hosts, _) = fake.hosts();
    let process = hosts.process(&code("dusk"), None).unwrap();
    let asked = {
        let (hosts, process) = (hosts.clone(), process.clone());
        tokio::spawn(async move { hosts.ask(&process, &code("dusk"), render()).await })
    };
    until(|| lock(&process.current).is_some()).await;
    let current = lock(&process.current).clone().unwrap();
    // A render's 2 s from when it was sent (the start's time is none here), never past it.
    let left = current.until.saturating_duration_since(Instant::now());
    assert!(left > Duration::from_millis(1500), "{left:?}");
    assert!(left <= RENDER_DEADLINE, "{left:?}");
    assert_eq!(
        (current.id.as_str(), current.name.as_str()),
        ("dusk", "DUSK")
    );
    // Answered or not, no call is running afterwards.
    let _ = asked.await;
    assert!(lock(&process.current).is_none());
    hosts.shutdown();
}

#[test]
fn an_answer_is_sent_whole_or_says_it_is_too_large() {
    // `{"type":"result","id":7,"answer":{"value":"…"}}`: the text and 46 bytes more.
    let at = |len: usize| Answer::Value(Json::String("a".repeat(len)));
    let most = MAX_PAYLOAD - 46;
    let sent = fitted(7, at(most));
    assert_eq!(frame(&sent).payload.len(), MAX_PAYLOAD);
    assert_eq!(
        sent,
        ToPlugin::Result {
            id: 7,
            answer: at(most)
        }
    );
    let why = "its answer is larger than 4194304 bytes".to_owned();
    let refused = ToPlugin::Result {
        id: 7,
        answer: Answer::Error(why),
    };
    assert_eq!(fitted(7, at(most + 1)), refused);
}

/// An input that is gone.
struct Broken;

impl tokio::io::AsyncWrite for Broken {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        _: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()))
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn a_process_whose_input_breaks_is_ended_saying_so() {
    let fake = Fake::new("exec cat > /dev/null");
    let (hosts, _) = fake.hosts();
    let process = hosts.process(&code("dusk"), None).unwrap();
    let (out, messages) = mpsc::unbounded_channel();
    out.send(ToPlugin::Call {
        id: 1,
        call: command(),
        network: Vec::new(),
    })
    .unwrap();
    write(Box::new(Broken), messages, process.clone()).await;
    assert!(process.ending());
    let why = lock(&process.why).clone().unwrap();
    assert!(why.starts_with("its input broke: "), "{why}");
    hosts.shutdown();
}

#[tokio::test]
async fn an_event_whose_plugin_changed_since_it_was_looked_up_is_dropped() {
    let fake = recording(&[(1, value(1, json!(null)))]);
    let (hosts, _) = fake.hosts();
    assert_eq!(hosts.changes(), 0);
    hosts.serve(Arc::new(Changing(hosts.clone())));
    hosts.event("dusk", PluginEvent::Timer, PluginContext::default());
    until(|| lock(&hosts.inner.events).is_empty()).await;
    // Looked up, then changed: never called, nor started.
    assert_eq!(hosts.changes(), 1);
    assert!(received(&fake).is_empty());
    assert!(!hosts.running("dusk"));
    // Looked up after the change: called.
    let seen = hosts.changes();
    let call = PluginCall::OnEvent {
        event: PluginEvent::Timer,
        context: PluginContext::default(),
    };
    let stale = hosts
        .call_at(&code("dusk"), call.clone(), Some(seen - 1))
        .await;
    let why = "DUSK changed since it was looked up".to_owned();
    assert_eq!(stale, Err(Failure::Unavailable(why)));
    assert_eq!(
        hosts.call_at(&code("dusk"), call, Some(seen)).await,
        Ok(json!(null))
    );
    // Every change counts, the service's end too.
    hosts.shutdown();
    assert_eq!(hosts.changes(), seen + 1);
}

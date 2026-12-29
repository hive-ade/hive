use std::path::Path;
use std::time::Instant;

use super::*;
use crate::code::tests::{fake_server, log_lines, wait_for};

const KEY: (&str, &str) = ("/w", "fake");

fn key() -> super::super::Key {
    (KEY.0.to_owned(), KEY.1.to_owned())
}

/// A server of a test, its group killed when the test is done with it, whatever a mutant did
/// to stopping it.
struct Reaped(Arc<Running>);

impl std::ops::Deref for Reaped {
    type Target = Running;

    fn deref(&self) -> &Running {
        &self.0
    }
}

impl Drop for Reaped {
    fn drop(&mut self) {
        // One that ended had its group killed already (and its id may be another's by now).
        if !self.0.exited() {
            signal_group(self.0.pid, nix::sys::signal::Signal::SIGKILL);
        }
    }
}

type Started = (Reaped, mpsc::UnboundedReceiver<Event>, Arc<Mutex<Ring>>);

/// A fake server started with `modes`, logging to `<dir>/log`.
fn started(dir: &Path, modes: &[&str]) -> Started {
    started_as(fake_server(), dir, modes)
}

/// The same, run as `program`.
fn started_as(program: PathBuf, dir: &Path, modes: &[&str]) -> Started {
    let mut args: Vec<String> = modes.iter().map(|&m| m.to_owned()).collect();
    args.push(format!("log={}", dir.join("log").display()));
    let spec = Spec {
        program,
        args,
        root: dir.to_owned(),
        path: std::env::var_os("PATH").unwrap_or_default(),
        confined: None,
        told: false,
        stored: None,
    };
    let (events, rx) = mpsc::unbounded_channel();
    let log = Arc::new(Mutex::new(Ring::new(hive_protocol::CODE_LOG_LIMIT)));
    let running = spawn(&spec, (key(), 7), events, log.clone()).unwrap();
    (Reaped(running), rx, log)
}

async fn exited(rx: &mut mpsc::UnboundedReceiver<Event>) -> Option<String> {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await;
        if let Ok(Some(Event::Exited {
            key: k,
            generation,
            why,
        })) = event
        {
            assert_eq!((k, generation), (key(), 7));
            return why;
        }
        assert!(event.is_ok(), "no exit");
    }
}

const SECOND: Duration = Duration::from_secs(10);

/// Deno's looks for a newer version of itself at each start (38.21e): not when Hive starts it.
#[test]
fn deno_alone_is_started_without_its_own_look_for_a_newer_version() {
    for (program, expected) in [("/srv/deno", Some("1")), ("/srv/denos", None)] {
        let spec = Spec {
            program: PathBuf::from(program),
            args: vec!["lsp".into()],
            root: PathBuf::from("/w"),
            path: OsString::from("/login/bin"),
            confined: None,
            told: true,
            stored: None,
        };
        let command = command(&spec, None);
        let mut envs = command.as_std().get_envs();
        let given = envs.find(|(key, _)| *key == "DENO_NO_UPDATE_CHECK");
        let given = given.and_then(|(_, value)| value);
        assert_eq!(given, expected.map(std::ffi::OsStr::new), "{program}");
    }
}

#[test]
fn the_command_runs_the_server_through_nice_when_there_in_its_own_group() {
    let spec = Spec {
        program: PathBuf::from("/srv/ls"),
        args: vec!["--stdio".into()],
        root: PathBuf::from("/w"),
        path: OsString::from("/login/bin"),
        confined: None,
        told: false,
        stored: None,
    };
    let nice = fake_server();
    let through = command(&spec, Some(&nice));
    let through = through.as_std();
    assert_eq!(through.get_program(), nice.as_os_str());
    let args: Vec<_> = through.get_args().collect();
    assert_eq!(args, ["-n", "10", "--", "/srv/ls", "--stdio"]);
    assert_eq!(through.get_current_dir(), Some(Path::new("/w")));
    let path = through
        .get_envs()
        .find(|(k, _)| *k == "PATH")
        .and_then(|(_, v)| v);
    assert_eq!(path, Some(std::ffi::OsStr::new("/login/bin")));
    for missing in [None, Some(Path::new("/no/nice"))] {
        let direct = command(&spec, missing);
        assert_eq!(direct.as_std().get_program(), "/srv/ls");
        assert_eq!(direct.as_std().get_args().count(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_starts_answers_and_stops_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (running, mut events, _) = started(dir.path(), &[]);
    assert!(running.pid > 1);
    let root = dir.path().to_string_lossy().into_owned();
    assert_eq!(running.start(&root, SECOND).await, Some(true));
    let echo = running.request("test/echo", json!({"a": 1}), SECOND).await;
    assert_eq!(echo, Ok(json!({"method": "test/echo"})));
    let error = running.request("test/error", Value::Null, SECOND).await;
    assert_eq!(error, Err("it failed".to_owned()));
    let big = running
        .request("test/big", Value::Null, SECOND)
        .await
        .unwrap();
    assert_eq!(big.as_array().map(Vec::len), Some(3000));
    // Not answered in time: given up, the answer when it comes dropped.
    let slow = running
        .request("test/slow", Value::Null, Duration::from_millis(50))
        .await;
    assert_eq!(slow, Err("no answer to test/slow in 0 s".to_owned()));
    let (id, answer) = running.send("test/slow", Value::Null);
    running.cancel(id);
    let answer = tokio::time::timeout(SECOND, answer).await.unwrap();
    assert_eq!(answer.unwrap(), Err("cancelled".to_owned()));
    // Cancelling one no longer waiting tells nobody.
    running.cancel(id);
    running.notify("test/note", json!({"n": 1}));
    assert!(!running.exited());
    assert_eq!(running.capabilities()["textDocumentSync"], json!(2));
    let start = Instant::now();
    running.stop(SECOND).await;
    // Ended by `exit`, well before SIGTERM's grace.
    assert!(start.elapsed() < SECOND);
    assert!(running.exited());
    assert_eq!(exited(&mut events).await, None);
    let lines = log_lines(&dir.path().join("log"));
    let methods: Vec<&str> = lines.iter().filter_map(|l| l["method"].as_str()).collect();
    assert_eq!(
        methods,
        [
            "initialize",
            "initialized",
            "test/echo",
            "test/error",
            "test/big",
            "test/slow",
            "test/slow",
            "$/cancelRequest",
            "test/note",
            "shutdown",
            "exit"
        ]
    );
    let init = &lines[0]["params"];
    assert_eq!(init["rootUri"], json!(crate::code::lsp::uri(&root)));
    assert_eq!(init["processId"], json!(std::process::id()));
    assert_eq!(
        init["capabilities"]["general"]["positionEncodings"],
        json!(["utf-16"])
    );
    assert_eq!(lines[7]["params"], json!({"id": id}));
    // A stopped server answers nothing more.
    let after = running.request("test/echo", Value::Null, SECOND).await;
    assert_eq!(after, Err("the server stopped".to_owned()));
    running.stop(SECOND).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whole_text_sync_is_read_from_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (running, _, _) = started(dir.path(), &["full"]);
    assert_eq!(running.start("/w", SECOND).await, Some(false));
    running.stop(SECOND).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_does_not_answer_initialize_in_time_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let (running, mut events, _) = started(dir.path(), &["slow-init"]);
    assert_eq!(running.start("/w", Duration::from_millis(100)).await, None);
    let why = exited(&mut events).await;
    assert_eq!(
        why.as_deref(),
        Some("it did not start: no answer to initialize in 0 s")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_ends_at_once_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (running, mut events, _) = started(dir.path(), &["crash-start"]);
    assert_eq!(running.start("/w", SECOND).await, None);
    let why = exited(&mut events).await.unwrap();
    // Whichever comes first: the start's failure, or the process's end.
    let outcomes = [
        "it did not start: the server stopped",
        "it ended (exit status: 3)",
    ];
    assert!(outcomes.contains(&why.as_str()), "{why}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_to_a_server_that_ended_is_answered_at_once() {
    let dir = tempfile::tempdir().unwrap();
    // It ends once `initialized` comes: nothing written since, its input is still taken.
    let (running, mut events, _) = started(dir.path(), &["crash"]);
    assert_eq!(running.start("/w", SECOND).await, Some(true));
    exited(&mut events).await;
    let (_, answer) = running.send("test/echo", Value::Null);
    let answer = tokio::time::timeout(SECOND, answer).await.unwrap();
    assert_eq!(answer.unwrap(), Err("the server stopped".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn broken_output_drops_the_server_with_why() {
    for (mode, why) in [
        (
            "flood",
            "it sent a message of 17000000 bytes, over the 16 MiB a server may send",
        ),
        ("garbage", "it sent a message with no Content-Length"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (running, mut events, _) = started(dir.path(), &[mode]);
        assert_eq!(running.start("/w", SECOND).await, Some(true));
        assert_eq!(exited(&mut events).await.as_deref(), Some(why));
        assert!(running.exited());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_error_output_is_kept_to_its_last_64_kib() {
    let dir = tempfile::tempdir().unwrap();
    let (running, _, log) = started(dir.path(), &["noisy"]);
    assert_eq!(running.start("/w", SECOND).await, Some(true));
    wait_for(|| lock(&log).end() >= 100_000).await;
    let text = {
        let ring = lock(&log);
        String::from_utf8(ring.since(ring.start()).unwrap()).unwrap()
    };
    assert_eq!(text.len(), hive_protocol::CODE_LOG_LIMIT);
    assert!(text.ends_with("noise 0999: ..........................................................................................\n"));
    running.stop(SECOND).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_ignores_shutdown_and_sigterm_is_killed_with_its_children() {
    let dir = tempfile::tempdir().unwrap();
    let (running, mut events, _) = started(dir.path(), &["hang", "child"]);
    assert_eq!(running.start("/w", SECOND).await, Some(true));
    let group = nix::unistd::Pid::from_raw(i32::try_from(running.pid).unwrap());
    assert!(nix::sys::signal::killpg(group, None).is_ok());
    let grace = Duration::from_millis(200);
    let start = Instant::now();
    running.stop(grace).await;
    // `shutdown`'s wait, the wait after `exit`, then after SIGTERM.
    assert!(start.elapsed() >= grace * 3, "{:?}", start.elapsed());
    assert!(running.exited());
    exited(&mut events).await;
    wait_for(|| nix::sys::signal::killpg(group, None).is_err()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_ignores_shutdown_ends_at_sigterm() {
    let dir = tempfile::tempdir().unwrap();
    let (running, mut events, _) = started(dir.path(), &["deaf"]);
    assert_eq!(running.start("/w", SECOND).await, Some(true));
    let grace = Duration::from_millis(500);
    let start = Instant::now();
    running.stop(grace).await;
    let took = start.elapsed();
    assert!(took >= grace * 2, "{took:?}");
    assert!(running.exited());
    // SIGTERM ended it, not the SIGKILL after.
    let why = exited(&mut events).await;
    assert_eq!(why.as_deref(), Some("it ended (signal: 15 (SIGTERM))"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_servers_own_requests_are_answered_as_a_plain_client() {
    let dir = tempfile::tempdir().unwrap();
    let (running, _, _) = started(dir.path(), &["asks"]);
    assert_eq!(running.start("/w", SECOND).await, Some(true));
    let log = dir.path().join("log");
    wait_for(|| {
        log_lines(&log)
            .iter()
            .filter(|l| l.get("method").is_none())
            .count()
            == 3
    })
    .await;
    let answers: Vec<Value> = log_lines(&log)
        .into_iter()
        .filter(|l| l.get("method").is_none())
        .collect();
    assert_eq!(
        answers[0],
        json!({"jsonrpc": "2.0", "id": 2001, "result": [null, null]})
    );
    assert_eq!(
        answers[1],
        json!({"jsonrpc": "2.0", "id": 2002, "result": null})
    );
    assert_eq!(answers[2]["error"]["code"], json!(-32601));
    running.stop(SECOND).await;
}

/// The TypeScript servers fetch type packages with `npm` unless told not to (37.21): TypeScript 7
/// and vtsls ask for the setting.
#[tokio::test(flavor = "multi_thread")]
async fn a_typescript_server_that_asks_is_told_to_fetch_no_types() {
    let dir = tempfile::tempdir().unwrap();
    let (running, _, _) = started(dir.path(), &["asks-ts"]);
    assert_eq!(running.start("/w", SECOND).await, Some(true));
    let log = dir.path().join("log");
    let answers = || -> Vec<Value> {
        let lines = log_lines(&log).into_iter();
        lines.filter(|l| l.get("method").is_none()).collect()
    };
    wait_for(|| answers().len() == 2).await;
    let unified = json!({"tsserver": {"automaticTypeAcquisition": {"enabled": false}}});
    let classic = json!({"disableAutomaticTypeAcquisition": true});
    let answers = answers();
    assert_eq!(answers[0]["result"], json!([unified, classic, null, null]));
    assert_eq!(
        answers[1]["result"],
        json!([{"js/ts": unified, "typescript": classic}])
    );
    running.stop(SECOND).await;
}

/// `typescript-language-server` asks for nothing: it is told in `initialize`, and no other
/// server is told anything there (gopls complains of an option it does not know).
#[tokio::test(flavor = "multi_thread")]
async fn typescript_language_server_is_told_at_its_start_to_fetch_no_types() {
    let off = json!({"disableAutomaticTypingAcquisition": true});
    for (name, options) in [
        ("typescript-language-server", Some(off)),
        ("vtsls", None),
        ("gopls", None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(name);
        std::os::unix::fs::symlink(fake_server(), &program).unwrap();
        let (running, _, _) = started_as(program, dir.path(), &[]);
        assert_eq!(running.start("/w", SECOND).await, Some(true));
        let first = log_lines(&dir.path().join("log")).remove(0);
        assert_eq!(first["method"], "initialize");
        let sent = first["params"].get("initializationOptions");
        assert_eq!(sent, options.as_ref(), "{name}");
        running.stop(SECOND).await;
    }
}

/// A manifest's `init` (38.21b) goes with what Hive tells the server, and never in its place.
#[tokio::test(flavor = "multi_thread")]
async fn a_manifests_init_is_told_at_the_start_and_never_replaces_an_option_of_hives() {
    let init = json!({"disableAutomaticTypingAcquisition": false, "lint": true});
    for (name, disabled) in [("typescript-language-server", true), ("deno", false)] {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(name);
        std::os::unix::fs::symlink(fake_server(), &program).unwrap();
        let (running, _, _) = started_as(program, dir.path(), &[]);
        running.tell(init.as_object().unwrap());
        assert_eq!(running.start("/w", SECOND).await, Some(true));
        let first = log_lines(&dir.path().join("log")).remove(0);
        let told = json!({"disableAutomaticTypingAcquisition": disabled, "lint": true});
        assert_eq!(first["params"]["initializationOptions"], told, "{name}");
        running.stop(SECOND).await;
    }
}

/// The files a server registers (38.21b2) are told to the manager, all of them each time; what
/// is past the limits is answered as an error, and nothing else is told.
#[test]
fn the_files_a_server_registers_are_handed_on() {
    let (mut reading, mut events, mut written) = reading();
    let mut ask = |method: &str, params: Value| {
        reading.message(json!({"jsonrpc": "2.0", "id": 3, "method": method, "params": params}));
        reply(&mut written)
    };
    let mut told = || match events.try_recv() {
        Ok(Event::Watches {
            key: k,
            generation,
            watches,
        }) => {
            assert_eq!((k, generation), (key(), 7));
            Some(watches.is_empty())
        }
        _ => None,
    };
    let done = json!({"jsonrpc": "2.0", "id": 3, "result": null});
    let files = |id: &str| {
        let watchers = json!({"watchers": [{"globPattern": "**/*.ts"}]});
        json!({"registrations": [
            {"id": id, "method": "workspace/didChangeWatchedFiles", "registerOptions": watchers}
        ]})
    };
    assert_eq!(ask("client/registerCapability", files("a")), done);
    assert_eq!(told(), Some(false));
    let other = json!({"registrations": [{"id": "b", "method": "textDocument/hover"}]});
    assert_eq!(ask("client/registerCapability", other), done);
    assert_eq!(told(), None);
    let refused = ask("client/registerCapability", files(&"i".repeat(300)));
    let error = json!({"code": -32602, "message": "the registration's id is too long"});
    assert_eq!(refused, json!({"jsonrpc": "2.0", "id": 3, "error": error}));
    assert_eq!(told(), None);
    let gone = |id: &str| json!({"unregisterations": [{"id": id}]});
    assert_eq!(ask("client/unregisterCapability", gone("b")), done);
    assert_eq!(told(), None);
    assert_eq!(ask("client/unregisterCapability", gone("a")), done);
    assert_eq!(told(), Some(true));
    // One outside the sandbox was offered none of it: answered as ever, whatever it says.
    let (mut reading, mut events, mut written) = self::reading();
    reading.told = false;
    for (method, params) in [
        ("client/registerCapability", files("a")),
        ("client/registerCapability", files(&"i".repeat(300))),
        ("client/unregisterCapability", gone("a")),
    ] {
        reading.message(json!({"jsonrpc": "2.0", "id": 3, "method": method, "params": params}));
        assert_eq!(reply(&mut written), done);
        assert!(events.try_recv().is_err());
    }
}

/// A reader fed messages by hand, and what it tells and writes.
fn reading() -> (
    Reading,
    mpsc::UnboundedReceiver<Event>,
    mpsc::UnboundedReceiver<Option<String>>,
) {
    let (events, events_rx) = mpsc::unbounded_channel();
    let (tx, written) = mpsc::unbounded_channel();
    let out = Outbox {
        tx,
        queued: Arc::default(),
        pid: 0,
        why: Arc::default(),
    };
    let reading = Reading {
        key: key(),
        generation: 7,
        events,
        pending: Arc::default(),
        out,
        root: "/w x".to_owned(),
        progress: HashMap::new(),
        reports: 0,
        told: true,
        watches: Arc::default(),
    };
    (reading, events_rx, written)
}

/// The next message the reader wrote.
fn reply(written: &mut mpsc::UnboundedReceiver<Option<String>>) -> Value {
    let text = written.try_recv().unwrap().unwrap();
    serde_json::from_str(&text).unwrap()
}

fn progress(token: Value, value: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "$/progress", "params": {"token": token, "value": value}})
}

fn texts(rx: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Option<String>> {
    let mut texts = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let Event::Progress {
            text, generation, ..
        } = event
        {
            assert_eq!(generation, 7);
            texts.push(text);
        }
    }
    texts
}

#[test]
fn progress_tokens_begin_report_and_end_and_the_first_line_shows() {
    let (mut reading, mut events, _) = reading();
    let begin = |title: &str| json!({"kind": "begin", "title": title});
    reading.message(progress(json!("b"), begin("Loading\u{1b}")));
    reading.message(progress(json!(3), begin("Building")));
    reading.message(progress(
        json!(3),
        json!({"kind": "report", "message": "x", "percentage": 140}),
    ));
    reading.message(progress(json!(3), json!({"kind": "report", "message": ""})));
    // Unknown tokens and kinds change nothing.
    reading.message(progress(
        json!("z"),
        json!({"kind": "report", "message": "y"}),
    ));
    reading.message(progress(json!("b"), json!({"kind": "other"})));
    reading.message(progress(json!("b"), json!({"kind": "end"})));
    reading.message(progress(json!(3), json!({"kind": "end"})));
    reading.message(progress(json!("c"), json!({"kind": "begin"})));
    // The latest begun or reported shows, whatever the others say.
    reading.message(progress(json!("d"), begin("Zeta")));
    reading.message(progress(
        json!("c"),
        json!({"kind": "report", "message": "m"}),
    ));
    assert_eq!(
        texts(&mut events),
        [
            Some("Loading".to_owned()),
            Some("Building".to_owned()),
            Some("Building: x (100%)".to_owned()),
            Some("Building".to_owned()),
            Some("Building".to_owned()),
            None,
            Some("Working".to_owned()),
            Some("Zeta".to_owned()),
            Some("Working: m".to_owned()),
        ]
    );
    for n in 0..TOKENS {
        reading.message(progress(json!(n), begin(&"t".repeat(200))));
    }
    assert_eq!(reading.progress.len(), TOKENS);
    assert_eq!(texts(&mut events).len(), TOKENS - 2);
    let longest = reading
        .progress
        .values()
        .map(|(_, line, _)| line.chars().count())
        .max();
    assert_eq!(longest, Some(PROGRESS_TEXT));
}

#[test]
fn answers_go_to_their_request_and_anything_else_is_left() {
    let (reading, _, mut written) = reading();
    let (tx, mut rx) = oneshot::channel();
    lock(&reading.pending).insert(4, tx);
    let mut reading = reading;
    reading.message(json!({"jsonrpc": "2.0", "id": 9, "result": 1}));
    reading.message(json!({"jsonrpc": "2.0", "id": "4", "result": 1}));
    reading.message(json!({"jsonrpc": "2.0", "method": "window/logMessage"}));
    assert!(rx.try_recv().is_err());
    // Only `$/progress` is progress, whatever another notification holds.
    let mut other = progress(json!("t"), json!({"kind": "begin", "title": "T"}));
    other["method"] = json!("window/logMessage");
    reading.message(other);
    assert!(reading.progress.is_empty());
    reading.message(json!({"jsonrpc": "2.0", "id": 4, "error": {"code": 1}}));
    assert_eq!(rx.try_recv().unwrap(), Err("an error".to_owned()));
    let (tx, mut rx) = oneshot::channel();
    lock(&reading.pending).insert(5, tx);
    reading.message(json!({"jsonrpc": "2.0", "id": 5}));
    assert_eq!(rx.try_recv().unwrap(), Ok(Value::Null));
    reading.message(json!({"jsonrpc": "2.0", "id": 6, "method": "workspace/workspaceFolders"}));
    let answer = reply(&mut written);
    assert_eq!(
        answer["result"],
        json!([{"uri": "file:///w%20x", "name": "root"}])
    );
    let items: Vec<Value> = vec![json!({}); 500];
    reading
        .message(json!({"id": 7, "method": "workspace/configuration", "params": {"items": items}}));
    let answer = reply(&mut written);
    assert_eq!(
        answer["result"].as_array().map(Vec::len),
        Some(CONFIG_ITEMS)
    );
    for method in [
        "window/workDoneProgress/create",
        "client/unregisterCapability",
    ] {
        reading.message(json!({"id": 8, "method": method}));
        assert_eq!(reply(&mut written)["result"], Value::Null);
    }
}

#[test]
fn text_from_a_server_is_clipped_without_control_characters() {
    assert_eq!(clipped("a\u{0}b\nc", 2), "ab");
    let value = json!({"message": "m", "percentage": 5});
    assert_eq!(line(&value, "T"), "T: m (5%)");
    assert_eq!(line(&json!({}), "T"), "T");
}

#[test]
fn a_progress_token_is_kept_to_its_first_characters() {
    let (mut reading, _, _) = reading();
    let long = "k".repeat(1000);
    reading.message(progress(json!(long), json!({"kind": "begin"})));
    let keys: Vec<usize> = reading.progress.keys().map(String::len).collect();
    assert_eq!(keys, [TOKEN_TEXT]);
}

#[test]
fn no_group_but_a_servers_own_is_ever_signalled() {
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

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_reads_too_slowly_is_ended_as_broken() {
    let dir = tempfile::tempdir().unwrap();
    let (running, mut events, _) = started(dir.path(), &["noread"]);
    let text = "x".repeat(1 << 20);
    // Its input's pipe holds a little; 32 MiB more wait for it at most.
    for _ in 0..40 {
        running.notify("test/note", json!({ "text": text }));
    }
    let why = exited(&mut events).await;
    assert_eq!(
        why.as_deref(),
        Some("it read too slowly (32 MiB waited for it)")
    );
    let (_, answer) = running.send("test/echo", Value::Null);
    let answer = tokio::time::timeout(SECOND, answer).await.unwrap();
    assert_eq!(answer.unwrap(), Err("the server stopped".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_child_without_its_pipes_is_killed() {
    let mut child = tokio::process::Command::new("sleep")
        .arg("30")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let err = piped(&mut child).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    let status = tokio::time::timeout(SECOND, child.wait()).await.unwrap();
    assert!(!status.unwrap().success());
}

#[test]
fn the_servers_diagnostics_are_handed_on_and_its_other_notifications_left() {
    let (mut reading, mut events, _) = reading();
    let params = json!({"uri": "file:///w/a.fk", "diagnostics": []});
    reading.message(json!({"method": "textDocument/publishDiagnostics", "params": params}));
    reading.message(json!({"method": "window/showMessage", "params": {}}));
    let notified = Event::Notified {
        key: key(),
        generation: 7,
        method: "textDocument/publishDiagnostics".to_owned(),
        params,
    };
    assert_eq!(events.try_recv().ok(), Some(notified));
    assert!(events.try_recv().is_err());
}

/// Who has much to tell waits for a server that reads, and not for ever for one that does not.
#[tokio::test(flavor = "multi_thread")]
async fn much_to_tell_waits_for_the_server_to_read_it() {
    let dir = tempfile::tempdir().unwrap();
    let text = "x".repeat(1 << 20);
    let (running, _events, _) = started(dir.path(), &[]);
    let until = Instant::now() + 6 * SECOND;
    for _ in 0..48 {
        running.paced(until).await;
        running.notify("test/note", json!({ "text": text }));
        assert!(running.out.queued.load(Ordering::SeqCst) <= QUEUE);
    }
    assert_eq!(*lock(&running.out.why), None);
    let (running, _events, _) = started(dir.path(), &["noread"]);
    for _ in 0..20 {
        running.notify("test/note", json!({ "text": text }));
    }
    let start = Instant::now();
    running.paced(start + Duration::from_millis(200)).await;
    assert!(start.elapsed() >= Duration::from_millis(200));
    assert!(start.elapsed() < SECOND);
    // One that ended is not waited for.
    signal_group(running.pid, nix::sys::signal::Signal::SIGKILL);
    let start = Instant::now();
    running.paced(start + 6 * SECOND).await;
    assert!(start.elapsed() < SECOND);
}

#[test]
fn exactly_32_mib_may_wait_for_a_server() {
    let (tx, _waiting) = mpsc::unbounded_channel();
    let out = Outbox {
        tx,
        queued: Arc::new(AtomicUsize::new(QUEUE - 3)),
        pid: 0,
        why: Arc::default(),
    };
    // `"x"`: 3 bytes, the queue full to its last byte.
    assert!(out.post(&json!("x")));
    assert_eq!(*lock(&out.why), None);
    assert!(!out.post(&json!("x")));
    let why = lock(&out.why).clone();
    assert_eq!(
        why.as_deref(),
        Some("it read too slowly (32 MiB waited for it)")
    );
}

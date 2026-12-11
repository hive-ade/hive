//! The binary itself, started by the service's side (`hive::plugins::host`) or by hand.

use std::io::{Read, Write};

use crate::components;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use bytes::BytesMut;
use std::collections::BTreeMap;
use std::sync::Arc;

use hive::plugins::calls::{Pending, Service};
use hive::plugins::host::{Code, Config, Failure, Hosts};
use hive::plugins::secrets::Secrets;
use hive_protocol::FrameCodec;
use hive_protocol::plugin::host::{
    Answer, FromPlugin, PluginAgent, PluginCall, PluginContext, PluginEvent, ToPlugin, frame,
    message,
};
use serde_json::{Value as Json, json};
use tokio_util::codec::{Decoder, Encoder};

pub(crate) const BIN: &str = env!("CARGO_BIN_EXE_hive-plugins");

/// A plugin folder holding `wasm` as its code.
pub(crate) struct Plugin {
    dir: tempfile::TempDir,
}

impl Plugin {
    pub(crate) fn new(wasm: &[u8]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("plugin.wasm"), wasm).unwrap();
        Self { dir }
    }

    pub(crate) fn wasm(&self) -> PathBuf {
        self.dir.path().join("plugin.wasm")
    }

    pub(crate) fn code(&self) -> Code {
        Code {
            id: "dusk".into(),
            name: "Dusk".into(),
            wasm: self.wasm(),
            granted: Default::default(),
            settings: Vec::new(),
        }
    }
}

/// The service's side, running the real binary at its limits; idle processes and memory
/// looked at every 50 ms.
pub(crate) fn hosts() -> (Hosts, tokio::task::JoinHandle<()>) {
    let mut config = Config::new(PathBuf::from(BIN));
    config.tick = Duration::from_millis(50);
    let (hosts, _) = Hosts::new(config);
    let watch = tokio::spawn(hosts.clone().watch());
    (hosts, watch)
}

pub(crate) fn context() -> PluginContext {
    PluginContext {
        host: None,
        worktree: Some("/w".into()),
    }
}

pub(crate) fn command() -> PluginCall {
    PluginCall::RunCommand {
        command: "go".into(),
        context: context(),
    }
}

pub(crate) fn render() -> PluginCall {
    PluginCall::RenderView {
        view: "list".into(),
        context: context(),
    }
}

/// `hosts.call`, failing past 60 s instead of hanging the test.
pub(crate) async fn call(hosts: &Hosts, code: &Code, call: PluginCall) -> Result<Json, Failure> {
    let answer = tokio::time::timeout(Duration::from_secs(60), hosts.call(code, call)).await;
    answer.unwrap()
}

pub(crate) async fn until(mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "never");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_answers_through_the_service() {
    let plugin = Plugin::new(&components::plugin(components::OK));
    let (hosts, watch) = hosts();
    let code = plugin.code();
    assert_eq!(call(&hosts, &code, render()).await, Ok(json!([])));
    let event = PluginCall::OnEvent {
        event: PluginEvent::Timer,
        context: context(),
    };
    assert_eq!(call(&hosts, &code, event).await, Ok(json!(null)));
    let said = Plugin::new(&components::plugin(components::ERR));
    let code = Code {
        id: "said".into(),
        ..said.code()
    };
    let failure = call(&hosts, &code, command()).await;
    assert_eq!(failure, Err(Failure::Said("Dusk: boom".into())));
    // Its WASI context, in the process too: a clock, no environment.
    let wasi = Plugin::new(&components::plugin(components::WASI));
    let code = Code {
        id: "wasi".into(),
        ..wasi.code()
    };
    assert_eq!(call(&hosts, &code, command()).await, Ok(json!(null)));
    let logs = Plugin::new(&components::plugin(components::LOG));
    let code = Code {
        id: "logs".into(),
        ..logs.code()
    };
    assert_eq!(call(&hosts, &code, command()).await, Ok(json!(null)));
    assert_eq!(hosts.log("logs"), b"[info] hello\n");
    hosts.shutdown();
    watch.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_hangs_is_stopped_and_its_process_stays() {
    let plugin = Plugin::new(&components::plugin(components::HANG));
    let (hosts, watch) = hosts();
    let code = plugin.code();
    for _ in 0..3 {
        let failure = call(&hosts, &code, render()).await;
        let why = "Dusk did not answer within 2s";
        assert_eq!(failure, Err(Failure::NoAnswer(why.into())));
        assert!(hosts.running("dusk"));
    }
    // Not a crash: never turned off for it.
    assert!(hosts.turned_off().is_empty());
    hosts.shutdown();
    watch.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_traps_is_turned_off_after_three() {
    let plugin = Plugin::new(&components::plugin(components::TRAP));
    let (hosts, watch) = hosts();
    let code = plugin.code();
    for _ in 0..3 {
        let failure = call(&hosts, &code, command()).await.unwrap_err();
        assert!(matches!(failure, Failure::Crashed(_)), "{failure:?}");
        assert!(failure.to_string().contains("unreachable"), "{failure}");
    }
    let why = &hosts.turned_off()["dusk"];
    assert!(why.starts_with("it crashed 3 times in 10 minutes"), "{why}");
    until(|| !hosts.running("dusk")).await;
    watch.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_grows_is_refused_memory() {
    // Within the instance: refused at 128 MiB, which the plugin sees.
    let plugin = Plugin::new(&components::plugin(components::GROW));
    let (hosts, watch) = hosts();
    assert_eq!(
        call(&hosts, &plugin.code(), command()).await,
        Ok(json!(null))
    );
    // Its memories together: a second one cannot take another 100 MiB past 100 MiB.
    let two = Plugin::new(&components::plugin(components::TWO_MEMORIES));
    let code = Code {
        id: "two".into(),
        ..two.code()
    };
    assert_eq!(call(&hosts, &code, command()).await, Ok(json!(null)));
    hosts.shutdown();
    watch.abort();
    // The whole process, past the service's limit: ended.
    let hog = "(drop (memory.grow (i32.const 1600))) (memory.fill (i32.const 0) (i32.const 1) (i32.const 104857600)) (loop $l (br $l)) unreachable";
    let plugin = Plugin::new(&components::plugin(hog));
    let mut config = Config::new(PathBuf::from(BIN));
    config.tick = Duration::from_millis(50);
    config.memory_limit = 64 << 20;
    let (hosts, _) = Hosts::new(config);
    let watch = tokio::spawn(hosts.clone().watch());
    let failure = call(&hosts, &plugin.code(), command()).await;
    let why = "Dusk crashed: it used more than 64 MiB of memory";
    assert_eq!(failure, Err(Failure::Crashed(why.into())));
    watch.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_floods_is_ended() {
    let plugin = Plugin::new(&components::plugin(components::FLOOD));
    let (hosts, watch) = hosts();
    let failure = call(&hosts, &plugin.code(), command()).await;
    let why = "Dusk crashed: it made more than 100 host calls in a second";
    assert_eq!(failure, Err(Failure::Crashed(why.into())));
    until(|| !hosts.running("dusk")).await;
    watch.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_does_not_fit_crashes_saying_why() {
    let exports = ["run-command", "render-view", "on-action"];
    let plugin = Plugin::new(&components::build(components::OK, &exports, None, ""));
    let (hosts, watch) = hosts();
    let failure = call(&hosts, &plugin.code(), command()).await.unwrap_err();
    let failure = failure.to_string();
    assert!(failure.starts_with("Dusk crashed: it ended ("), "{failure}");
    assert!(
        failure.contains("an export of the plugin world is missing"),
        "{failure}"
    );
    watch.abort();
    // And `hive plugin check` says so first.
    let why = hive::plugins::check_code(Path::new(BIN), &plugin.wasm()).unwrap_err();
    assert!(
        why.starts_with("plugin.wasm: an export of the plugin world is missing: "),
        "{why}"
    );
    let fits = Plugin::new(&components::plugin(components::OK));
    assert_eq!(
        hive::plugins::check_code(Path::new(BIN), &fits.wasm()),
        Ok(())
    );
}

/// The frames of `messages`.
fn frames(messages: &[ToPlugin]) -> Vec<u8> {
    let mut out = BytesMut::new();
    for message in messages {
        FrameCodec.encode(frame(message), &mut out).unwrap();
    }
    out.to_vec()
}

/// `child`'s end and all it wrote, failing past 20 s (and ending it) instead of hanging.
fn exited(mut child: std::process::Child) -> (std::process::ExitStatus, Vec<u8>) {
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        tx.send(out)
    });
    match rx.recv_timeout(Duration::from_secs(20)) {
        Ok(out) => (child.wait().unwrap(), out),
        Err(e) => {
            let _ = child.kill();
            panic!("it did not end within 20 s: {e}");
        }
    }
}

/// On Linux the process caps its own address space and makes no core dump.
#[cfg(target_os = "linux")]
#[test]
fn its_address_space_is_capped_on_linux() {
    let plugin = Plugin::new(&components::plugin(components::OK));
    let mut child = Command::new(BIN)
        .arg("host")
        .arg("dusk")
        .arg(plugin.wasm())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let limits = format!("/proc/{}/limits", child.id());
    let line = |name: &str| {
        let text = std::fs::read_to_string(&limits).unwrap_or_default();
        let found = text.lines().find(|line| line.starts_with(name));
        found
            .unwrap_or_default()
            .split_whitespace()
            .skip(name.split_whitespace().count())
            .take(2)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while line("Max address space") != "1073741824 1073741824" {
        assert!(
            std::time::Instant::now() < deadline,
            "{}",
            line("Max address space")
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(line("Max core file size"), "0 0");
    drop(child.stdin.take());
    assert!(exited(child).0.success());
}

/// `check` run as the program (the service runs it with no environment, `plugins::check_code`).
#[test]
fn the_binary_checks_a_component_and_says_why_one_does_not_fit() {
    let check = |wasm: &[u8]| {
        let plugin = Plugin::new(wasm);
        let out = Command::new(BIN)
            .arg("check")
            .arg(plugin.wasm())
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8(out.stderr).unwrap())
    };
    assert_eq!(
        check(&components::plugin(components::OK)),
        (Some(0), "ok\n".into())
    );
    let (code, said) = check(b"junk");
    assert_eq!(code, Some(1));
    assert!(
        said.starts_with("it is not a WebAssembly component: "),
        "{said}"
    );
}

#[test]
fn the_binary_serves_frames_until_its_input_ends() {
    let plugin = Plugin::new(&components::plugin(components::OK));
    let mut child = Command::new(BIN)
        .arg("host")
        .arg("dusk")
        .arg(plugin.wasm())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let calls = [1, 2].map(|id| ToPlugin::Call {
        id,
        call: command(),
        network: Vec::new(),
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&frames(&calls))
        .unwrap();
    let (status, out) = exited(child);
    assert!(status.success());
    let mut buf = BytesMut::from(&out[..]);
    let mut answers = Vec::new();
    while let Some(frame) = FrameCodec.decode(&mut buf).unwrap() {
        answers.push(message::<FromPlugin>(&frame).unwrap());
    }
    let null = || Answer::Value(Json::Null);
    let expected = [1, 2].map(|id| FromPlugin::Result { id, answer: null() });
    assert_eq!(answers, expected);
    // Its code missing: it says why and ends.
    let out = Command::new(BIN)
        .args(["host", "dusk", "/nonexistent/plugin.wasm"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(
        said.starts_with("hive-plugins: dusk: /nonexistent/plugin.wasm: "),
        "{said}"
    );
    // Frames it cannot read: it says so and ends.
    let mut child = Command::new(BIN)
        .arg("host")
        .arg("dusk")
        .arg(plugin.wasm())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"junkjunkjunk")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        said,
        "hive-plugins: dusk: the frames broke: unknown frame type 106\n"
    );
    let out = Command::new(BIN).arg("--version").output().unwrap();
    let version = format!("{}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(String::from_utf8(out.stderr).unwrap(), version);
    // Anything else: its usage.
    let out = Command::new(BIN).arg("serve").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.starts_with("usage: hive-plugins host "), "{said}");
}

/// A service that follows one worktree, and nothing more.
struct Follows(PathBuf);

impl Service for Follows {
    fn worktree(&self, worktree: &str) -> std::io::Result<PathBuf> {
        match Path::new(worktree) == self.0 {
            true => Ok(self.0.clone()),
            false => Err(std::io::ErrorKind::NotFound.into()),
        }
    }

    fn agents(&self) -> Pending<'_, Vec<PluginAgent>> {
        Box::pin(async { Vec::new() })
    }

    fn notify(&self, _: String) -> Pending<'_, ()> {
        Box::pin(async {})
    }

    fn settings(&self, _: &str) -> BTreeMap<String, Json> {
        BTreeMap::new()
    }

    fn data(&self) -> Option<PathBuf> {
        Some(self.0.clone())
    }

    fn secrets(&self) -> Option<Arc<dyn Secrets>> {
        None
    }

    fn path(&self) -> Option<std::ffi::OsString> {
        None
    }

    fn code(&self, _: &str, _: &PluginEvent) -> Pending<'_, Option<(Code, u64)>> {
        Box::pin(async { None })
    }

    /// Dusk's view `hello` only.
    fn refresh(&self, id: &str, view: &str) -> Pending<'_, bool> {
        let found = id == "dusk" && view == "hello";
        Box::pin(async move { found })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_view_is_rendered_acted_on_and_rendered_again_through_the_service() {
    use hive_protocol::plugin::view::{StatusItem, TreeNode, ViewItem, ViewNode};
    let dir = tempfile::tempdir().unwrap();
    let text = |text: &str| ViewNode::Text { text: text.into() };
    let item = |parent, node| ViewItem { parent, node };
    let before = [
        item(
            None,
            ViewNode::Section {
                title: "Box".into(),
            },
        ),
        item(Some(0), text("before")),
    ];
    let after = [item(None, text("after"))];
    let deep: Vec<ViewItem> = (0..17)
        .map(|i: u32| item(i.checked_sub(1), ViewNode::Section { title: "s".into() }))
        .collect();
    let shown = StatusItem {
        text: "3 up".into(),
        ..StatusItem::default()
    };
    let mut data = components::Data::default();
    let (before_at, after_at) = (data.items(&before), data.items(&after));
    let (deep_at, status_at) = (data.items(&deep), data.status(&shown));
    // Its render follows its action; the action asks for its view `hello` again; a render of
    // the view `deeper` (its id 6 bytes long) is 17 deep.
    let render = format!(
        "(if (i32.eq (local.get 1) (i32.const 6)) (then (return (i32.const {deep_at})))) (if (global.get $acted) (then (return (i32.const {after_at})))) i32.const {before_at}"
    );
    let act = format!("(global.set $acted (i32.const 1)) {}", components::REFRESH);
    let bodies = [
        ("render-view", render),
        ("render-status", format!("i32.const {status_at}")),
        ("on-action", act),
    ];
    let plugin = Plugin::new(&components::with(&bodies, &data));
    let (hosts, watch) = hosts();
    hosts.serve(Arc::new(Follows(dir.path().to_path_buf())));
    let code = plugin.code();
    let view = |view: &str| PluginCall::RenderView {
        view: view.into(),
        context: context(),
    };
    let tree = |value: Json| hive::plugins::view::tree(&value);
    let leaf = |node| TreeNode {
        node,
        children: Vec::new(),
    };
    let rendered = call(&hosts, &code, view("list")).await.unwrap();
    let expected = vec![TreeNode {
        node: ViewNode::Section {
            title: "Box".into(),
        },
        children: vec![leaf(text("before"))],
    }];
    assert_eq!(tree(rendered), Ok(expected));
    let status = PluginCall::RenderStatus {
        view: "count".into(),
        context: context(),
    };
    let value = call(&hosts, &code, status).await.unwrap();
    assert_eq!(hive::plugins::view::status(&value, &[]), Ok(shown));
    // A cap passed through the real process: the view says why, and nothing crashed.
    let deep = call(&hosts, &code, view("deeper")).await.unwrap();
    assert_eq!(
        tree(deep),
        Err("its view is more than 16 nodes deep".into())
    );
    // The action: its `on-action`, which asked for its view again.
    let action = |view: &str| PluginCall::OnAction {
        view: view.into(),
        action: "restart:web".into(),
        context: context(),
    };
    assert_eq!(call(&hosts, &code, action("list")).await, Ok(json!(null)));
    let rendered = call(&hosts, &code, view("list")).await.unwrap();
    assert_eq!(tree(rendered), Ok(vec![leaf(text("after"))]));
    // Another plugin's view `hello` is none of Dusk's: refused, so its action fails.
    let other = Code {
        id: "other".into(),
        ..plugin.code()
    };
    let failed = call(&hosts, &other, action("list")).await;
    assert_eq!(failed, Err(Failure::Said("Dusk: boom".into())));
    assert!(hosts.turned_off().is_empty());
    hosts.shutdown();
    watch.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_call_goes_through_the_service_and_its_checks() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(worktree.join("hello"), "hi there").unwrap();
    let plugin = Plugin::new(&components::plugin(components::READ));
    let (hosts, watch) = hosts();
    hosts.serve(Arc::new(Follows(worktree.clone())));
    let at = |host: Option<&str>| PluginCall::RenderView {
        view: "list".into(),
        context: PluginContext {
            host: host.map(str::to_owned),
            worktree: Some(worktree.display().to_string()),
        },
    };
    let mut code = plugin.code();
    code.granted.files = true;
    // The guest read `hello` of its worktree through the service.
    let text = json!([{"parent": null, "node": {"kind": "text", "text": "hi there"}}]);
    assert_eq!(call(&hosts, &code, at(None)).await, Ok(text));
    // Revoked, or in a remote space: refused, and the plugin says so.
    let boom = Err(Failure::Said("Dusk: boom".into()));
    assert_eq!(call(&hosts, &code, at(Some("box"))).await, boom);
    code.granted.files = false;
    assert_eq!(call(&hosts, &code, at(None)).await, boom);
    assert!(hosts.turned_off().is_empty());
    hosts.shutdown();
    watch.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_asleep_in_wasi_ends_its_call_in_time_never_a_crash() {
    let plugin = Plugin::new(&components::plugin(components::SLEEPS));
    let (hosts, watch) = hosts();
    let code = plugin.code();
    let started = std::time::Instant::now();
    for _ in 0..3 {
        let failure = call(&hosts, &code, render()).await;
        let late = Failure::NoAnswer("Dusk did not answer within 2s".into());
        assert_eq!(failure, Err(late));
    }
    // Woken at each deadline: well before 10 s each, and never turned off.
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(hosts.turned_off().is_empty());
    assert!(hosts.running("dusk"));
    // One sleep past the deadline ends its call there; a nap is a nap.
    for (id, body) in [
        ("sleep", components::SLEEP),
        ("until", components::SLEEP_UNTIL),
        ("nap", components::NAP),
    ] {
        let plugin = Plugin::new(&components::plugin(body));
        let code = Code {
            id: id.into(),
            ..plugin.code()
        };
        assert_eq!(call(&hosts, &code, render()).await, Ok(json!([])));
    }
    assert!(started.elapsed() < Duration::from_secs(30));
    hosts.shutdown();
    watch.abort();
}

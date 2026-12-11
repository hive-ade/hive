use std::time::Instant;

use hive_protocol::plugin::host::PluginAgent;

use serde_json::json;

use super::*;
use crate::components::{self, ERR, GROW, HANG, OK, TRAP};
use hive_protocol::plugin::view::{
    ButtonStyle, RowAction, StatusItem, ViewItem, ViewNode, ViewRow,
};

/// `tests/fixtures/plugin.wasm`: the component `macos-bundle.sh smoke` has the bundled
/// `hive-plugins` check, so a signed build really compiles code. Rewritten when stale.
#[test]
fn the_committed_component_is_one_that_fits() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/plugin.wasm");
    let before = std::fs::read(path).unwrap_or_default();
    let now = components::plugin(OK);
    std::fs::write(path, &now).unwrap();
    assert!(
        before == now,
        "{path} was stale and has been rewritten: commit it"
    );
    assert!(Runtime::new(&now).is_ok());
}

/// A host that keeps each host call and answers `answer`.
struct Recorder {
    calls: Vec<(String, Json)>,
    answer: Result<Answer, String>,
}

fn recorder(answer: Result<Answer, String>) -> Arc<Mutex<Recorder>> {
    Arc::new(Mutex::new(Recorder {
        calls: Vec::new(),
        answer,
    }))
}

impl Host for Recorder {
    fn call(&mut self, call: &str, args: Json) -> Result<Answer, String> {
        self.calls.push((call.to_owned(), args));
        self.answer.clone()
    }
}

fn instance(body: &str) -> (Instance, Arc<Mutex<Recorder>>) {
    let host = recorder(Ok(Answer::Value(Json::Null)));
    let runtime = Runtime::new(&components::plugin(body)).unwrap();
    (runtime.instance(host.clone()).unwrap(), host)
}

fn context() -> PluginContext {
    PluginContext {
        host: Some("box".into()),
        worktree: Some("/w".into()),
    }
}

fn command(id: &str) -> PluginCall {
    PluginCall::RunCommand {
        command: id.into(),
        context: context(),
    }
}

fn render() -> PluginCall {
    PluginCall::RenderView {
        view: "list".into(),
        context: context(),
    }
}

/// One call of each export, each event of the world among them.
fn every_call() -> Vec<PluginCall> {
    let event = |event| PluginCall::OnEvent {
        event,
        context: PluginContext::default(),
    };
    let agent = PluginAgent {
        id: "a1".into(),
        state: "working".into(),
        title: "fix".into(),
        activity: "Edit".into(),
    };
    vec![
        command("restart"),
        render(),
        PluginCall::RenderStatus {
            view: "count".into(),
            context: context(),
        },
        PluginCall::OnAction {
            view: "list".into(),
            action: "stop".into(),
            context: context(),
        },
        event(PluginEvent::WorktreeShown),
        event(PluginEvent::FileSaved {
            path: "src/a.rs".into(),
        }),
        event(PluginEvent::AgentState { agent }),
        event(PluginEvent::Timer),
    ]
}

#[test]
fn each_export_answers_what_the_plugin_returned() {
    let (mut ok, _) = instance(OK);
    for call in every_call() {
        let empty = match call {
            PluginCall::RenderView { .. } => json!([]),
            PluginCall::RenderStatus { .. } => {
                json!({"text": "", "icon": null, "tooltip": null, "state": null, "command": null})
            }
            _ => Json::Null,
        };
        assert_eq!(ok.call(&call), Answer::Value(empty), "{call:?}");
    }
    let (mut err, _) = instance(ERR);
    for call in every_call() {
        assert_eq!(err.call(&call), Answer::Error("boom".into()), "{call:?}");
    }
}

/// A render of every node, each button style among them.
pub(crate) fn every_node() -> Vec<ViewItem> {
    let item = |parent: Option<u32>, node| ViewItem { parent, node };
    let button = |style| ViewNode::Button {
        label: "Go".into(),
        action: "go".into(),
        style,
    };
    let row = ViewRow {
        label: "web".into(),
        detail: Some("Up".into()),
        icon: Some("box".into()),
        badge: Some("1".into()),
        state: Some("state.idle".into()),
        actions: vec![RowAction {
            id: "restart".into(),
            label: "Restart".into(),
        }],
    };
    vec![
        item(
            None,
            ViewNode::Section {
                title: "Box".into(),
            },
        ),
        item(Some(0), ViewNode::List),
        item(Some(1), ViewNode::Row(row)),
        item(Some(1), ViewNode::Row(ViewRow::default())),
        item(
            Some(0),
            ViewNode::Table {
                columns: vec!["a".into(), "b".into()],
                rows: vec![vec!["1".into(), "2".into()], vec![]],
            },
        ),
        item(None, ViewNode::Text { text: "hi".into() }),
        item(
            None,
            ViewNode::Markdown {
                text: "*hi*".into(),
            },
        ),
        item(None, button(ButtonStyle::Normal)),
        item(None, button(ButtonStyle::Primary)),
        item(None, button(ButtonStyle::Danger)),
        item(
            None,
            ViewNode::Empty {
                message: "none".into(),
            },
        ),
        item(
            None,
            ViewNode::Progress {
                label: "a".into(),
                value: Some(40),
            },
        ),
        item(
            None,
            ViewNode::Progress {
                label: "b".into(),
                value: None,
            },
        ),
    ]
}

#[test]
fn a_render_and_a_status_reach_the_service_as_its_types() {
    let items = every_node();
    let shown = StatusItem {
        text: "3 up".into(),
        icon: Some("box".into()),
        tooltip: Some("Containers".into()),
        state: Some("state.working".into()),
        command: Some("show".into()),
    };
    let mut data = components::Data::default();
    let view = data.items(&items);
    let status = data.status(&shown);
    let bodies = [
        ("render-view", format!("i32.const {view}")),
        ("render-status", format!("i32.const {status}")),
    ];
    let runtime = Runtime::new(&components::with(&bodies, &data)).unwrap();
    let host = recorder(Ok(Answer::Value(Json::Null)));
    let mut instance = runtime.instance(host).unwrap();
    let Answer::Value(rendered) = instance.call(&render()) else {
        panic!("no render");
    };
    let read: Vec<ViewItem> = serde_json::from_value(rendered).unwrap();
    assert_eq!(read, items);
    let call = PluginCall::RenderStatus {
        view: "count".into(),
        context: context(),
    };
    let Answer::Value(status) = instance.call(&call) else {
        panic!("no status");
    };
    assert_eq!(serde_json::from_value::<StatusItem>(status).unwrap(), shown);
}

#[test]
fn a_call_past_its_deadline_is_stopped() {
    let (mut hang, _) = instance(HANG);
    let started = Instant::now();
    let answer = crate::bounded(move || hang.call(&render()));
    assert_eq!(answer, Answer::Timeout("2s".into()));
    // The deadline, not a tick sooner.
    assert!(started.elapsed() >= Duration::from_secs(2));
}

#[test]
fn a_guest_asleep_in_wasi_is_stopped_at_its_deadline() {
    // A sleep of 10 s, by a duration or until an instant, in a render of 2 s: woken at the
    // deadline (so the call ends in time, never a crash of the process); one that sleeps again
    // is stopped there.
    let sleepers = [
        (components::SLEEP, Answer::Value(json!([]))),
        (components::SLEEP_UNTIL, Answer::Value(json!([]))),
        (components::SLEEPS, Answer::Timeout("2s".into())),
    ];
    for (body, expected) in sleepers {
        let (mut sleeper, _) = instance(body);
        let started = Instant::now();
        let answer = crate::bounded(move || sleeper.call(&render()));
        assert_eq!(answer, expected);
        let took = started.elapsed();
        assert!(took >= Duration::from_secs(2), "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }
    // A nap within the deadline is a nap.
    let (mut napper, _) = instance(components::NAP);
    let started = Instant::now();
    assert_eq!(napper.call(&render()), Answer::Value(json!([])));
    assert!(started.elapsed() >= Duration::from_millis(10));
}

#[test]
fn a_guest_asks_for_its_view_to_be_rendered_again() {
    let host = recorder(Ok(Answer::Value(Json::Null)));
    let runtime = Runtime::new(&components::plugin(components::REFRESH)).unwrap();
    let mut guest = runtime.instance(host.clone()).unwrap();
    assert_eq!(guest.call(&command("go")), Answer::Value(Json::Null));
    let calls = host.lock().unwrap().calls.clone();
    assert_eq!(calls, [("refresh-view".to_owned(), json!({"id": "hello"}))]);
    // Refused: the guest's own `err`.
    host.lock().unwrap().answer = Ok(Answer::Error("no such view".into()));
    assert_eq!(guest.call(&command("go")), Answer::Error("boom".into()));
}

#[test]
fn a_host_call_of_the_guest_reaches_the_host_and_comes_back() {
    let host = recorder(Ok(Answer::Value(json!("hi there"))));
    let runtime = Runtime::new(&components::plugin(components::READ)).unwrap();
    let mut reader = runtime.instance(host.clone()).unwrap();
    let text = json!([{"parent": null, "node": {"kind": "text", "text": "hi there"}}]);
    assert_eq!(reader.call(&render()), Answer::Value(text));
    let calls = host.lock().unwrap().calls.clone();
    let args = json!({"worktree": "/w", "path": "hello"});
    assert_eq!(calls, [("read-file".to_owned(), args)]);
    // Refused: the guest's own `err`.
    host.lock().unwrap().answer = Ok(Answer::Error("denied".into()));
    assert_eq!(reader.call(&render()), Answer::Error("boom".into()));
    // What it may reach is the call's grant.
    reader.grant(vec!["api.example.com".into()]);
    assert_eq!(reader.store.data().network, ["api.example.com"]);
}

#[test]
fn what_is_copied_out_of_the_guest_at_once_is_at_most_4_mib() {
    // One text of 1 MiB at 1 MiB in memory, and pointer pairs at 3 MiB naming it `count` times.
    let fill = "(call $fill (i32.const 64) (i32.const 1048576) (i32.const 1048576))";
    let pairs = |count: u32| {
        format!(
            "{fill} (call $repeat (i32.const 3145728) (i32.const {count}) (i32.const 1048576) (i32.const 1048576))"
        )
    };
    let mut data = components::Data::default();
    // A table whose columns are that same text: 3 MiB copied, or 5 MiB.
    let three = data.raw_table((3145728, 3), (0, 0));
    let five = data.raw_table((3145728, 5), (0, 0));
    let (program, len) = data.text("docker");
    // A program whose arguments are that same text: 1 of them, or 5.
    let run = |count: u32| {
        format!(
            "{} (call $run (i32.const {program}) (i32.const {len}) (i32.const 3145728) (i32.const {count}) (local.get 6) (local.get 7) (i32.const 200)) (call $verdict (i32.const 200))",
            pairs(count)
        )
    };
    let table = format!(
        "{} (if (i32.eq (local.get 1) (i32.const 3)) (then (return (i32.const {five})))) i32.const {three}",
        pairs(5)
    );
    let bodies = [
        ("render-view", table),
        ("run-command", run(1)),
        ("on-action", run(5)),
    ];
    let output = json!({"status": 0, "stdout": "", "stderr": ""});
    let host = recorder(Ok(Answer::Value(output)));
    let runtime = Runtime::new(&components::hostile(&bodies, "", &data)).unwrap();
    let mut guest = runtime.instance(host.clone()).unwrap();
    let copied = Answer::Trap("it gave Hive more than 4 MiB at once".into());
    let view = |id: &str| PluginCall::RenderView {
        view: id.into(),
        context: context(),
    };
    let Answer::Value(rendered) = guest.call(&view("list")) else {
        panic!("not a render");
    };
    let columns = rendered[0]["node"]["columns"].as_array().unwrap();
    assert_eq!(columns.len(), 3);
    assert_eq!(columns[0].as_str().unwrap().len(), 1 << 20);
    assert_eq!(guest.call(&view("big")), copied);
    // Its arguments: past the limit, the host is never asked.
    let mut guest = runtime.instance(host.clone()).unwrap();
    assert_eq!(guest.call(&command("go")), Answer::Error("ok".into()));
    assert_eq!(host.lock().unwrap().calls.len(), 1);
    let action = PluginCall::OnAction {
        view: "list".into(),
        action: "go".into(),
        context: context(),
    };
    assert_eq!(guest.call(&action), copied);
    assert_eq!(host.lock().unwrap().calls.len(), 1);
}

#[test]
fn the_clamped_clock_is_wasis_own_but_for_its_waits() {
    use wasmtime_wasi::p2::bindings::clocks::monotonic_clock::Host as _;
    let net = Arc::new(Mutex::new(crate::net::Net::default()));
    let mut guest = Guest::new(recorder(Ok(Answer::Value(Json::Null))), net);
    // A clock of the test's: its reading and resolution are what the guest sees.
    struct Fixed;
    impl wasmtime_wasi::HostMonotonicClock for Fixed {
        fn resolution(&self) -> u64 {
            1000
        }
        fn now(&self) -> u64 {
            42_000
        }
    }
    let mut wasi = WasiCtx::builder();
    wasi.monotonic_clock(Fixed);
    guest.wasi = wasi.build();
    let mut clock = clamped(&mut guest);
    assert_eq!(clock.resolution().unwrap(), 1000);
    assert_eq!(clock.now().unwrap(), 42_000);
}

#[test]
fn a_trap_is_answered_with_why() {
    let (mut trap, _) = instance(TRAP);
    let Answer::Trap(why) = trap.call(&command("go")) else {
        panic!("not a trap");
    };
    assert!(why.contains("unreachable"), "{why}");
    assert!(!why.contains('\n'), "{why}");
}

#[test]
fn the_wasi_context_is_empty_but_its_clock_runs() {
    // The guest answers `ok` only when it read the clock and found no environment.
    let (mut wasi, _) = instance(components::WASI);
    assert_eq!(wasi.call(&command("go")), Answer::Value(Json::Null));
}

#[test]
fn memory_past_the_limit_is_refused() {
    // The guest answers `ok` only when its growth was refused at 128 MiB exactly.
    let (mut grow, _) = instance(GROW);
    assert_eq!(grow.call(&command("go")), Answer::Value(Json::Null));
    // Two memories share the 128 MiB: the second's growth past it is refused.
    let (mut two, _) = instance(components::TWO_MEMORIES);
    assert_eq!(two.call(&command("go")), Answer::Value(Json::Null));
}

#[test]
fn the_budget_counts_every_memory_and_table_together() {
    let mut budget = Budget::default();
    // Up to the limit, from nothing; then not a byte more, however it is split.
    assert!(budget.memory_growing(0, MEMORY_LIMIT - 10, None).unwrap());
    assert!(budget.memory_growing(0, 10, None).unwrap());
    assert!(!budget.memory_growing(10, 11, None).unwrap());
    assert!(!budget.memory_growing(0, 1, None).unwrap());
    // A memory that grows again counts once, at its new size.
    assert!(budget.memory_growing(10, 10, None).unwrap());
    assert!(budget.table_growing(0, TABLE_LIMIT, None).unwrap());
    assert!(!budget.table_growing(0, 1, None).unwrap());
    assert!(
        !budget
            .table_growing(TABLE_LIMIT, TABLE_LIMIT + 1, None)
            .unwrap()
    );
    assert!(
        budget
            .table_growing(TABLE_LIMIT, TABLE_LIMIT, None)
            .unwrap()
    );
    let counts = (budget.instances(), budget.memories(), budget.tables());
    assert_eq!(counts, (INSTANCES, MEMORIES, TABLES));
    assert_eq!((INSTANCES, MEMORIES, TABLES), (16, 4, 8));
}

#[test]
fn a_growth_past_a_parts_own_maximum_is_refused_and_a_failure_gives_nothing_back() {
    let mut budget = Budget::default();
    assert!(budget.memory_growing(0, 100, Some(200)).unwrap());
    // Past its own maximum: refused here, nothing counted.
    assert!(!budget.memory_growing(100, 201, Some(200)).unwrap());
    assert!(budget.memory_growing(100, 200, Some(200)).unwrap());
    // A growth approved and done, then a failure `wasmtime` reports without asking first (a
    // size a 32-bit memory cannot hold): nothing is given back, however often.
    for _ in 0..3 {
        let failed = budget.memory_grow_failed(wasmtime::Error::msg("too large"));
        failed.unwrap();
    }
    assert!(budget.memory_growing(0, MEMORY_LIMIT - 200, None).unwrap());
    assert!(!budget.memory_growing(0, 1, None).unwrap());
    // Tables alike.
    let mut budget = Budget::default();
    assert!(budget.table_growing(0, 10, Some(20)).unwrap());
    assert!(!budget.table_growing(10, 21, Some(20)).unwrap());
    assert!(budget.table_growing(10, 20, Some(20)).unwrap());
    for _ in 0..3 {
        let failed = budget.table_grow_failed(wasmtime::Error::msg("overflow"));
        failed.unwrap();
    }
    assert!(budget.table_growing(0, TABLE_LIMIT - 20, None).unwrap());
    assert!(!budget.table_growing(0, 1, None).unwrap());
}

#[test]
fn logs_go_to_the_host_at_their_level() {
    for (level, name) in [(0, "debug"), (1, "info"), (2, "warn"), (3, "error")] {
        let body =
            format!("(call $log (i32.const {level}) (i32.const 128) (i32.const 5)) i32.const 0");
        let (mut logs, host) = instance(&body);
        assert_eq!(logs.call(&command("go")), Answer::Value(Json::Null));
        let calls = host.lock().unwrap().calls.clone();
        let args = json!({"level": name, "message": "hello"});
        assert_eq!(calls, [("log".to_owned(), args)]);
    }
    // A host that cannot be asked traps the guest, saying why.
    let runtime = Runtime::new(&components::plugin(components::LOG)).unwrap();
    let broken = recorder(Err("the frames broke".into()));
    let mut logs = runtime.instance(broken).unwrap();
    let Answer::Trap(why) = logs.call(&command("go")) else {
        panic!("not a trap");
    };
    assert!(why.contains("the frames broke"), "{why}");
}

#[test]
fn a_component_that_does_not_fit_the_world_is_refused() {
    let err = |wasm: &[u8]| Runtime::new(wasm).err().unwrap();
    assert!(
        err(b"not wasm").starts_with("it is not a WebAssembly component: "),
        "{}",
        err(b"not wasm")
    );
    let missing = components::build(OK, &["run-command", "render-view", "on-action"], None, "");
    let why = err(&missing);
    assert!(
        why.starts_with("an export of the plugin world is missing: "),
        "{why}"
    );
    assert!(why.contains("on-event"), "{why}");
    let foreign = r#"(import "evil:net/socket@1.0.0" (instance (export "open" (func))))"#;
    let why = err(&components::build(OK, &[], None, foreign));
    assert!(why.starts_with("an import Hive does not give: "), "{why}");
    assert!(why.contains("evil:net/socket"), "{why}");
    // One whose start never ends is stopped at a render's deadline, not sooner.
    let exports = components::EXPORTS.map(|(name, _)| name);
    let endless = components::build(OK, &exports, Some("(loop $l (br $l))"), "");
    let runtime = Runtime::new(&endless).unwrap();
    let started = Instant::now();
    let why = crate::bounded(move || runtime.instance(recorder(Err(String::new()))).err());
    assert!(why.unwrap().starts_with("it did not start: "));
    assert!(started.elapsed() >= Duration::from_secs(2));
    // A component that fits but cannot start says so when it is started.
    let trapping = components::build(OK, &exports, Some("unreachable"), "");
    let runtime = Runtime::new(&trapping).unwrap();
    let why = runtime
        .instance(recorder(Err(String::new())))
        .err()
        .unwrap();
    assert!(why.starts_with("it did not start: "), "{why}");
}

#[test]
fn a_line_is_cut_at_its_limit() {
    let long = "x".repeat(ERROR_CHARS);
    assert_eq!(one_line(&long), long);
    assert_eq!(one_line(&format!("{long}y")), format!("{long}…"));
    assert_eq!(one_line("a\n  b\tc"), "a b c");
}

/// A host that only counts its calls.
struct Counter(u64);

impl Host for Counter {
    fn call(&mut self, _: &str, _: Json) -> Result<Answer, String> {
        self.0 += 1;
        Ok(Answer::Value(Json::Null))
    }
}

#[test]
fn a_flood_of_host_calls_runs_into_the_deadline() {
    // The service ends the process for the flood itself (its rates); here the call's own
    // deadline still stops it.
    let runtime = Runtime::new(&components::plugin(components::FLOOD)).unwrap();
    let counter = Arc::new(Mutex::new(Counter(0)));
    let mut flood = runtime.instance(counter.clone()).unwrap();
    let answer = crate::bounded(move || flood.call(&render()));
    assert_eq!(answer, Answer::Timeout("2s".into()));
    assert!(counter.lock().unwrap().0 > 100);
}

//! `plugins/example-docker` (31.2l), built for `wasm32-wasip2`, checked as a plugin folder, and
//! loaded by `hive-plugins` through the service's side, with a fake `docker` alone on the login
//! `PATH`.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hive::plugins::calls::{Pending, Service};
use hive::plugins::host::{Code, Config, Failure, Hosts};
use hive::plugins::secrets::Secrets;
use hive_protocol::plugin::host::{PluginAgent, PluginCall, PluginContext, PluginEvent};
use hive_protocol::plugin::view::{RowAction, StatusItem, TreeNode, ViewNode, ViewRow};
use serde_json::{Value as Json, json};

const BIN: &str = env!("CARGO_BIN_EXE_hive-plugins");
/// The example's folder in the repository.
const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/example-docker");
/// Its component, as `cargo build -p docker --target wasm32-wasip2` leaves it.
const WASM: &str = concat!(
    env!("CARGO_TARGET_TMPDIR"),
    "/../wasm32-wasip2/debug/docker.wasm"
);

/// What the fake `docker` prints for `docker compose ps` (Compose 2.21's object a line): two
/// containers of the project in `worktree` (a label's value holding commas), and one of the
/// project in `main`, the folder above it, which Compose also finds from the worktree.
fn ps(worktree: &Path, main: &Path) -> String {
    let labels = |dir: &Path| {
        let dir = dir.display();
        format!(
            "com.docker.compose.project=shop,com.docker.compose.project.working_dir={dir},note=a,b"
        )
    };
    let (here, there) = (labels(worktree), labels(main));
    [
        json!({"Name": "shop-web-1", "Service": "web", "State": "running", "Status": "Up 2 hours",
               "Health": "", "ExitCode": 0, "Publishers": [], "Labels": here}),
        json!({"Name": "shop-worker-1", "Service": "worker", "State": "exited",
               "Status": "Exited (1) 3 minutes ago", "ExitCode": 1, "Labels": here}),
        json!({"Name": "main-api-1", "Service": "api", "State": "running", "Status": "Up 1 day",
               "Labels": there}),
    ]
    .map(|line| format!("{line}\n"))
    .concat()
}

/// A service that follows one worktree, finds programs on `path`, has the example's views, and
/// notes each render a plugin asks for.
struct Follows {
    worktree: PathBuf,
    path: String,
    refreshed: Mutex<Vec<String>>,
}

impl Service for Follows {
    fn worktree(&self, worktree: &str) -> std::io::Result<PathBuf> {
        match Path::new(worktree) == self.worktree {
            true => Ok(self.worktree.clone()),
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
        None
    }

    fn secrets(&self) -> Option<Arc<dyn Secrets>> {
        None
    }

    fn path(&self) -> Option<std::ffi::OsString> {
        Some(self.path.clone().into())
    }

    fn code(&self, _: &str, _: &PluginEvent) -> Pending<'_, Option<(Code, u64)>> {
        Box::pin(async { None })
    }

    fn refresh(&self, id: &str, view: &str) -> Pending<'_, bool> {
        self.refreshed.lock().unwrap().push(format!("{id}.{view}"));
        let found = id == "docker" && ["containers", "running"].contains(&view);
        Box::pin(async move { found })
    }
}

/// A fake `docker` in `dir/bin`: it notes where it ran and what it was asked in `dir/asked`,
/// prints `dir/ps` for the listing, and restarts `web` only. It names every program by its path,
/// since the `PATH` it gets holds only its own folder.
fn fake_docker(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let (asked, ps) = (dir.join("asked"), dir.join("ps"));
    let script = format!(
        "#!/bin/sh\nprintf '%s|%s\\n' \"$(pwd -P)\" \"$*\" >> '{}'\ncase \"$*\" in\n  'compose ps --all --format json') exec /bin/cat '{}' ;;\n  'compose restart -- web') echo ' Container shop-web-1  Restarting' >&2 ;;\n  *) echo \"docker: unknown command $*\" >&2; exit 1 ;;\nesac\n",
        asked.display(),
        ps.display()
    );
    let docker = bin.join("docker");
    std::fs::write(&docker, script).unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// `hosts.call`, failing past 60 s instead of hanging the test.
async fn call(hosts: &Hosts, code: &Code, call: PluginCall) -> Result<Json, Failure> {
    let answer = tokio::time::timeout(Duration::from_secs(60), hosts.call(code, call)).await;
    answer.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_docker_example_lists_and_restarts_through_hive_plugins() {
    let wasm = std::fs::read(WASM).unwrap_or_else(|e| {
        panic!("{WASM}: {e}: build it first, `cargo build -p docker --target wasm32-wasip2`")
    });
    // The example as a plugin folder: its manifest and its component.
    let folder = tempfile::tempdir().unwrap();
    let manifest = std::fs::read(Path::new(EXAMPLE).join("hive-plugin.json")).unwrap();
    std::fs::write(folder.path().join("hive-plugin.json"), manifest).unwrap();
    std::fs::write(folder.path().join("plugin.wasm"), &wasm).unwrap();
    let checked = hive::plugins::check(folder.path());
    assert_eq!(checked.problems, Vec::<String>::new());
    let manifest = checked.manifest.unwrap();
    assert_eq!(manifest.permissions.process, ["docker"]);
    let wasm = folder.path().join("plugin.wasm");
    assert_eq!(hive::plugins::check_code(Path::new(BIN), &wasm), Ok(()));

    // The main checkout, and a worktree inside it as Hive makes them.
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let worktree = root.join(".claude/worktrees/shop");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(root.join("ps"), ps(&worktree, &root)).unwrap();
    let bin = fake_docker(&root);
    let mut config = Config::new(PathBuf::from(BIN));
    config.tick = Duration::from_millis(50);
    let (hosts, _) = Hosts::new(config);
    let watch = tokio::spawn(hosts.clone().watch());
    let service = Arc::new(Follows {
        worktree: worktree.clone(),
        path: bin.display().to_string(),
        refreshed: Mutex::new(Vec::new()),
    });
    hosts.serve(service.clone());
    let refreshed = || service.refreshed.lock().unwrap().clone();
    let code = Code {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        wasm,
        granted: manifest.permissions.clone(),
        settings: manifest.settings.clone(),
    };
    let context = PluginContext {
        host: None,
        worktree: Some(worktree.display().to_string()),
    };
    let render = PluginCall::RenderView {
        view: "containers".into(),
        context: context.clone(),
    };

    // The panel: a row a container of the worktree's own project, Restart on each.
    let rendered = call(&hosts, &code, render.clone()).await.unwrap();
    let row = |label: &str, detail: &str, state: &str| TreeNode {
        node: ViewNode::Row(ViewRow {
            label: label.into(),
            detail: Some(detail.into()),
            icon: Some("box".into()),
            badge: None,
            state: Some(state.into()),
            actions: vec![RowAction {
                id: format!("restart:{label}"),
                label: "Restart".into(),
            }],
        }),
        children: Vec::new(),
    };
    let list = TreeNode {
        node: ViewNode::List,
        children: vec![
            row("web", "Up 2 hours", "state.working"),
            row("worker", "Exited (1) 3 minutes ago", "state.error"),
        ],
    };
    assert_eq!(hive::plugins::view::tree(&rendered), Ok(vec![list]));

    // The status item: the running count.
    let status = PluginCall::RenderStatus {
        view: "running".into(),
        context: context.clone(),
    };
    let value = call(&hosts, &code, status).await.unwrap();
    let commands = ["restart".to_owned()];
    let shown = StatusItem {
        text: "1 running".into(),
        icon: Some("box".into()),
        tooltip: Some("Compose containers running: 1 of 2".into()),
        state: Some("state.error".into()),
        command: Some("restart".into()),
    };
    assert_eq!(hive::plugins::view::status(&value, &commands), Ok(shown));

    // Restart: the service listed, restarted in the worktree, the status item asked for again;
    // the main checkout's service is none of the worktree's.
    let action = |service: &str| PluginCall::OnAction {
        view: "containers".into(),
        action: format!("restart:{service}"),
        context: context.clone(),
    };
    assert_eq!(call(&hosts, &code, action("web")).await, Ok(json!(null)));
    assert_eq!(refreshed(), ["docker.running"]);
    let failed = call(&hosts, &code, action("api")).await;
    let none = Failure::Said("Docker: no service api in this worktree".into());
    assert_eq!(failed, Err(none));
    let asked = std::fs::read_to_string(root.join("asked")).unwrap();
    let at = worktree.display();
    let ps = format!("{at}|compose ps --all --format json");
    let restart = format!("{at}|compose restart -- web");
    let expected = [&ps, &ps, &ps, &restart, &ps].map(|l| format!("{l}\n"));
    assert_eq!(asked, expected.concat());

    // The timer: both rendered again.
    let timer = PluginCall::OnEvent {
        event: PluginEvent::Timer,
        context: context.clone(),
    };
    assert_eq!(call(&hosts, &code, timer).await, Ok(json!(null)));
    let both = ["docker.running", "docker.containers", "docker.running"];
    assert_eq!(refreshed(), both);

    // What docker prints is untrusted: past what it can read, the panel says so.
    std::fs::write(root.join("ps"), "{\"Service\": [").unwrap();
    let rendered = call(&hosts, &code, render.clone()).await.unwrap();
    let unread = TreeNode {
        node: ViewNode::Empty {
            message: "docker compose ps printed what this plugin cannot read".into(),
        },
        children: Vec::new(),
    };
    assert_eq!(hive::plugins::view::tree(&rendered), Ok(vec![unread]));
    // Not granted `docker`: refused before it runs.
    let refused = Code {
        granted: Default::default(),
        ..code.clone()
    };
    let rendered = call(&hosts, &refused, render).await.unwrap();
    let denied = TreeNode {
        node: ViewNode::Empty {
            message: "Docker could not run: not granted".into(),
        },
        children: Vec::new(),
    };
    assert_eq!(hive::plugins::view::tree(&rendered), Ok(vec![denied]));
    let asked = std::fs::read_to_string(root.join("asked")).unwrap();
    assert_eq!(asked.lines().count(), 6);
    assert!(hosts.turned_off().is_empty());
    hosts.shutdown();
    watch.abort();
}

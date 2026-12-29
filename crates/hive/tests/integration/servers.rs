//! The language servers Hive downloads (38.21a) through a running service: the list, a cancel
//! and a removal, what a stopped service left behind, and nothing on a remote service. Nothing
//! here installs one: that would download it.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;

use hive_protocol::servers::ServerVersion;
use hive_protocol::{Control, Role};
use serde_json::json;

use crate::common::{Conn, Daemon, Env, wait_until};

/// The next answer about the servers, the messages of a new connection passed over.
async fn answer(app: &mut Conn) -> Control {
    loop {
        let (_, message) = app.control().await;
        if matches!(
            message,
            Control::StoredServers { .. }
                | Control::StoredServer { .. }
                | Control::PluginFailed { .. }
        ) {
            return message;
        }
    }
}

fn failed(message: &str) -> Control {
    Control::PluginFailed {
        message: message.into(),
    }
}

fn rust() -> String {
    "rust".into()
}

#[tokio::test]
async fn an_installed_server_is_listed_and_removed() {
    let env = Env::new();
    let store = env.path("data/hive/servers");
    // An older version, installed by an older Hive, and what a stopped service left.
    let folder = store.join("rust/darwin-arm64-000000000000");
    std::fs::create_dir_all(&folder).unwrap();
    let program = folder.join("rust-analyzer");
    std::fs::write(&program, "old").unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o500)).unwrap();
    let old = json!({"name": "rust-analyzer", "version": "2026-01-01",
                     "folder": "darwin-arm64-000000000000",
                     "program": "rust-analyzer", "bytes": 3});
    let record = json!({"servers": {"rust": old}}).to_string();
    std::fs::write(store.join("installed.json"), record).unwrap();
    std::fs::create_dir_all(store.join(".get-1-1/files")).unwrap();

    let mut daemon = env.daemon();
    let mut app = env.connect(Role::App).await;
    app.send(0, Control::ListStoredServers).await;
    let Control::StoredServers { servers } = answer(&mut app).await else {
        panic!("not the servers");
    };
    // Swept before anything is answered.
    assert!(!store.join(".get-1-1").exists());
    let ids: Vec<_> = servers.iter().map(|server| &*server.plugin).collect();
    assert_eq!(ids, ["deno", "python", "rust", "typescript"]);
    let version = ServerVersion {
        version: "2026-01-01".into(),
        bytes: 3,
    };
    assert_eq!(servers[2].installed, Some(version));
    // Another build than the one Hive names, where it can download one (`hive-plugins` is built).
    assert_eq!(servers[2].update, servers[2].offered.is_some());

    // Nothing on its way: a cancel says nothing, and the removal is what is told next.
    app.send(0, Control::CancelServer { plugin: rust() }).await;
    app.send(0, Control::RemoveServer { plugin: rust() }).await;
    let Control::StoredServer { server } = answer(&mut app).await else {
        panic!("not the server");
    };
    assert_eq!((&*server.plugin, server.installed), ("rust", None));
    assert!(!store.join("rust").exists());
    app.send(0, Control::RemoveServer { plugin: rust() }).await;
    let gone = failed("rust-analyzer is not installed");
    assert_eq!(answer(&mut app).await, gone);
    let plugin = "../x".into();
    app.send(0, Control::InstallServer { plugin }).await;
    let unknown = failed("No plugin \"../x\" has a server to download");
    assert_eq!(answer(&mut app).await, unknown);
    drop(app);
    assert!(daemon.wait_exit().success());
}

#[tokio::test]
async fn a_remote_service_has_no_store() {
    let env = Env::new();
    // Another program's folder, on the host: left alone.
    let theirs = env.path("data/hive/servers/.get-1-1");
    std::fs::create_dir_all(&theirs).unwrap();
    let mut hive = env.hive();
    hive.args(["daemon", "--remote"])
        .stdin(std::process::Stdio::null());
    let mut daemon = Daemon(hive.spawn().unwrap());
    wait_until(|| UnixStream::connect(env.socket()).is_ok());
    let mut app = env.connect(Role::App).await;
    for asked in [
        Control::ListStoredServers,
        Control::InstallServer { plugin: rust() },
        Control::RemoveServer { plugin: rust() },
    ] {
        app.send(0, asked).await;
        let refused = failed("Hive downloads no language server on a remote host");
        assert_eq!(answer(&mut app).await, refused);
    }
    assert!(theirs.exists());
    drop(app);
    assert!(daemon.wait_exit().success());
}

//! Unix only: the stand-ins are `sh` scripts.
#![cfg(unix)]

use std::path::Path;
use std::time::Duration;

use hive_protocol::Frame;
use hive_protocol::servers::StoredServer;
use tokio::sync::mpsc;

use super::*;
use crate::daemon::{test_app, test_state};
use crate::program::write_program;
use crate::servers::fetch::{Config, Servers};
use crate::servers::store::Store;
use crate::servers::{Platform, pins};

/// A state whose servers are Hive's own pins, downloaded by a child that runs `script`.
fn state(dir: &Path, script: &str) -> Arc<State> {
    state_with(dir, script, |_| {})
}

/// [`state`], its installs made as `change`d.
fn state_with(dir: &Path, script: &str, change: impl FnOnce(&mut Config)) -> Arc<State> {
    let program = dir.join("hive-plugins");
    write_program(&program, format!("#!/bin/sh\n{script}\n"));
    let mut config = Config {
        // rust-analyzer's build there is signed by no team: nothing asks `codesign`.
        platform: Some(Platform::DarwinArm64),
        ..Config::new(program)
    };
    change(&mut config);
    let servers = Servers::new(Store::new(dir.join("servers")), pins(), config);
    let state = Arc::try_unwrap(test_state(dir)).ok().unwrap();
    Arc::new(state.with_servers(servers))
}

/// The next control message of `queue`, within 20 s.
async fn next(queue: &mut mpsc::UnboundedReceiver<Frame>) -> Control {
    let frame = tokio::time::timeout(Duration::from_secs(20), queue.recv()).await;
    frame.unwrap().unwrap().to_control().unwrap()
}

/// `queue`'s next change of a server that is not being downloaded.
async fn ended(queue: &mut mpsc::UnboundedReceiver<Frame>) -> StoredServer {
    loop {
        if let Control::StoredServer { server } = next(queue).await
            && server.download.is_none()
        {
            return server;
        }
    }
}

const UNPACK: &str = "mkdir -p \"$2/files\"; printf one > \"$2/files/rust-analyzer\"; \
                      chmod 500 \"$2/files/rust-analyzer\"; echo '{\"unpacked\":3}'";

#[tokio::test(flavor = "multi_thread")]
async fn every_app_is_told_of_an_install_and_a_removal() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path(), UNPACK);
    let (asking, mut asked, _) = test_app(&state, None);
    let (_other, mut other, _) = test_app(&state, None);
    let driving = tokio::spawn(drive(state.clone()));
    let Control::StoredServers { servers } = state.stored_servers() else {
        panic!("not the servers");
    };
    let ids: Vec<_> = servers.iter().map(|server| &*server.plugin).collect();
    assert_eq!(ids, ["deno", "python", "rust", "typescript"]);
    assert!(servers.iter().all(|server| server.offered.is_some()));

    state.install_server(&asking, "rust");
    for queue in [&mut asked, &mut other] {
        let installed = ended(queue).await.installed.unwrap();
        assert_eq!(installed.version, "2026-12-21");
    }
    state.remove_server(&asking, "rust");
    for queue in [&mut asked, &mut other] {
        assert_eq!(ended(queue).await.installed, None);
    }

    // A refusal is the asker's alone.
    let message = "rust-analyzer is not installed".to_owned();
    state.remove_server(&asking, "rust");
    assert_eq!(next(&mut asked).await, Control::PluginFailed { message });
    let message = "No plugin \"x\" has a server to download".to_owned();
    state.install_server(&asking, "x");
    assert_eq!(next(&mut asked).await, Control::PluginFailed { message });
    assert!(other.try_recv().is_err());
    driving.abort();
    // Its receiver taken by the first, a second ends at once.
    let again = tokio::time::timeout(Duration::from_secs(20), drive(state.clone()));
    assert!(again.await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_service_downloads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = Arc::try_unwrap(state(dir.path(), UNPACK)).ok().unwrap();
    state.plugins_dir = None;
    let state = Arc::new(state);
    let (asking, mut asked, _) = test_app(&state, None);
    let refused = Control::PluginFailed {
        message: "Hive downloads no language server on a remote host".into(),
    };
    assert_eq!(state.stored_servers(), refused);
    assert_eq!(state.server_copy("rust").err(), Some(NoCopy::NotInstalled));
    state.install_server(&asking, "rust");
    assert_eq!(next(&mut asked).await, refused);
    state.remove_server(&asking, "rust");
    assert_eq!(next(&mut asked).await, refused);
    assert!(!dir.path().join("servers").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_is_the_stores_held_while_it_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path(), UNPACK);
    let copy = |state: &State| tokio::task::block_in_place(|| state.server_copy("rust"));
    assert_eq!(copy(&state).err(), Some(NoCopy::NotInstalled));
    let (asking, mut asked, _) = test_app(&state, None);
    let driving = tokio::spawn(drive(state.clone()));
    state.install_server(&asking, "rust");
    ended(&mut asked).await;
    let stored = copy(&state).unwrap();
    assert_eq!(std::fs::read(&stored.program).unwrap(), b"one");
    assert!(stored.program.starts_with(&stored.folder));
    // Removed while it runs: its files stay until it ended.
    state.remove_server(&asking, "rust");
    ended(&mut asked).await;
    assert!(stored.program.exists());
    let folder = stored.folder.clone();
    drop(stored);
    assert!(!folder.exists());

    state.install_server(&asking, "rust");
    ended(&mut asked).await;
    std::fs::remove_file(folder.join("rust-analyzer")).unwrap();
    assert_eq!(copy(&state).err(), Some(NoCopy::Damaged));
    driving.abort();
    // The store behind a link is not Hive's own.
    std::fs::rename(dir.path().join("servers"), dir.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("elsewhere"), dir.path().join("servers")).unwrap();
    assert!(matches!(copy(&state), Err(NoCopy::Refused(_))));
}

/// What was running from a removed server is stopped: its files go, which it held.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_stops_the_servers_that_run_from_it() {
    use crate::code::languages::{Languages, Plugged};
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path(), UNPACK);
    let of = state.clone();
    state.code.set_host(crate::code::Host {
        stored: Box::new(move |plugin| of.server_copy(plugin)),
        ..Default::default()
    });
    let mut language = Plugged::clone(Languages::default().iter().next().unwrap());
    language.plugin = "rust".into();
    language.language.id = "fake".into();
    language.language.name = "Fake".into();
    language.language.files = vec!["*.fk".into()];
    language.language.server.existing.clear();
    language.language.server.project = None;
    state.code.set_languages(Languages::new(vec![language]).0);
    let (asking, mut asked, _) = test_app(&state, None);
    let driving = tokio::spawn(drive(state.clone()));
    state.install_server(&asking, "rust");
    ended(&mut asked).await;
    let w = dir.path().join("w").display().to_string();
    std::fs::create_dir(&w).unwrap();
    let mut settings = hive_protocol::Settings::default();
    let project = hive_protocol::ProjectSettings {
        code: Some(true),
        ..Default::default()
    };
    settings.projects.insert(w.clone(), project);
    tokio::task::block_in_place(|| {
        let opening = state.code.open(
            1,
            (&w, &w, "a.fk"),
            Some("x".into()),
            &state.code.read(|| settings),
        );
        state.code.start(opening.unwrap(), "/none".into());
    });
    let folders = || std::fs::read_dir(dir.path().join("servers/rust")).map_or(0, |r| r.count());
    assert_eq!(folders(), 1);
    state.remove_server(&asking, "rust");
    for _ in 0..2000 {
        if folders() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(folders(), 0);
    driving.abort();
}

/// Asked about by nobody.
struct Signed;

impl crate::servers::publisher::Publisher for Signed {
    fn check(&self, _: &Path, _: &str) -> Result<(), crate::servers::publisher::Unsigned> {
        Ok(())
    }
}

/// A state whose app carries TypeScript's server, installed once the file `go` of its folder is
/// there, which a file opened waits for at most `need`.
fn carrying(need: Duration) -> (tempfile::TempDir, Arc<State>) {
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    // It says how far it is, then waits to be let go.
    let script = format!(
        "echo '{{\"received\":7}}'; while [ ! -e '{}' ]; do sleep 0.05; done; \
         mkdir -p \"$2/files/package/lib\"; program=\"$2/files/package/lib/tsc\"; \
         printf '#!/bin/sh\\nexec cat\\n' > \"$program\"; chmod 500 \"$program\"; \
         echo '{{\"unpacked\":18}}'",
        go.display()
    );
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let pins = pins();
    let pin = pins.iter().find(|pin| pin.plugin == "typescript").unwrap();
    let size = pin.get[&Platform::DarwinArm64].size;
    let archive = std::fs::File::create(app.join("typescript-darwin-arm64.tgz")).unwrap();
    archive.set_len(size).unwrap();
    let state = state_with(dir.path(), &script, |config| {
        config.carried = app;
        config.need = need;
        config.publisher = Arc::new(Signed);
    });
    let host = crate::daemon::code::host(&state, dir.path().join("cache"), false);
    state.code.set_host(host);
    assert!(tokio::task::block_in_place(
        || state.server_carried("typescript")
    ));
    let offers = tokio::task::block_in_place(|| state.server_store.all());
    state.code.set_offers(offers, Default::default());
    (dir, state)
}

/// Opens `w/a.ts` of `dir`, in a project where TypeScript is allowed: it runs without the sandbox,
/// which only a Mac has.
fn opening(dir: &Path, state: &Arc<State>) -> tokio::task::JoinHandle<Control> {
    let w = dir.join("w").display().to_string();
    std::fs::create_dir(&w).unwrap();
    let mut settings = hive_protocol::Settings::default();
    let project = settings.projects.entry(w.clone()).or_default();
    (project.code_languages).insert("typescript".into(), true.into());
    let state = state.clone();
    tokio::task::spawn_blocking(move || {
        let read = state.code.read(|| settings);
        let place = (&*w, &*w, "a.ts");
        let opening = state.code.open(1, place, Some("x".into()), &read);
        state.code.start(opening.unwrap(), "/none".into())
    })
}

/// What the app carries is installed while the first file waits for its server: every change of that
/// install is told meanwhile, and the server starts once.
#[tokio::test(flavor = "multi_thread")]
async fn an_install_is_told_while_a_server_waits_for_it() {
    let (dir, state) = carrying(Duration::from_secs(60));
    let (_app, mut told, _) = test_app(&state, None);
    let driving = tokio::spawn(drive(state.clone()));
    let opened = opening(dir.path(), &state);
    loop {
        if let Control::StoredServer { server } = next(&mut told).await
            && server.download.is_some_and(|d| d.received == 7)
        {
            break;
        }
    }
    assert!(!opened.is_finished());
    std::fs::write(dir.path().join("go"), "").unwrap();
    assert!(ended(&mut told).await.installed.is_some());
    let Control::CodeStatus { state: said, .. } = opened.await.unwrap() else {
        panic!("not a status");
    };
    assert_eq!(said, hive_protocol::CodeState::Starting);
    assert_eq!(state.code.pids().len(), 1);
    driving.abort();
}

/// An install that outlasts the wait: the file has no server meanwhile, and gets it once the install
/// ends, with nobody asking again.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_installed_after_the_wait_starts_by_itself() {
    let (dir, state) = carrying(Duration::from_millis(50));
    let (_app, mut told, _) = test_app(&state, None);
    let driving = tokio::spawn(drive(state.clone()));
    let opened = opening(dir.path(), &state).await.unwrap();
    let Control::CodeStatus { state: said, .. } = opened else {
        panic!("not a status");
    };
    assert_eq!(said, hive_protocol::CodeState::Installing);
    assert_eq!(state.code.pids(), Vec::<u32>::new());
    std::fs::write(dir.path().join("go"), "").unwrap();
    assert!(ended(&mut told).await.installed.is_some());
    for _ in 0..2000 {
        if !state.code.pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(state.code.pids().len(), 1);
    driving.abort();
}

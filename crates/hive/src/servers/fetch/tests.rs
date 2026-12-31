//! Unix only: the stand-ins are `sh` scripts.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use tokio::sync::mpsc::UnboundedReceiver;

use super::super::{Format, Get};
use super::*;
use crate::program::write_program;
use crate::waiting::wait_for;

const HERE: Platform = Platform::DarwinArm64;
const TEAM: &str = "UBF8T346G9";

/// A publisher that refuses with its words, or accepts, and keeps what it was asked.
#[derive(Default)]
struct Signed {
    refused: Option<Unsigned>,
    asked: Mutex<Vec<(PathBuf, String)>>,
}

impl Publisher for Signed {
    fn check(&self, program: &Path, team: &str) -> Result<(), Unsigned> {
        let mut asked = self.asked.lock().unwrap();
        asked.push((program.to_owned(), team.to_owned()));
        self.refused.clone().map_or(Ok(()), Err)
    }
}

fn pin(plugin: &str, digit: &str, team: Option<&str>) -> Pin {
    let get = Get {
        url: "https://registry.npmjs.org/a".into(),
        format: Format::TarGz,
        size: 10,
        unpacked: 100,
        sha256: digit.repeat(64),
        program: "bin/server".into(),
        team: team.map(str::to_owned),
    };
    let download = Download::try_from(get).unwrap();
    Pin {
        plugin: plugin.into(),
        name: format!("{plugin}-server"),
        version: digit.into(),
        get: [(HERE, download.clone()), (Platform::LinuxX64, download)].into(),
    }
}

/// Unpacks a server of 3 bytes, as `hive-plugins fetch` leaves it.
const UNPACK: &str = "mkdir -p \"$2/files/bin\"; printf one > \"$2/files/bin/server\"; \
                      chmod 500 \"$2/files/bin/server\"; echo '{\"unpacked\":3}'";

struct Fixture {
    tmp: tempfile::TempDir,
    publisher: Arc<Signed>,
}

impl Fixture {
    fn new() -> Self {
        Self {
            tmp: tempfile::tempdir().unwrap(),
            publisher: Arc::default(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    /// A child that runs `script`.
    fn config(&self, script: &str) -> Config {
        let program = self.path("hive-plugins");
        write_program(&program, format!("#!/bin/sh\n{script}\n"));
        Config {
            platform: Some(HERE),
            publisher: self.publisher.clone(),
            ..Config::new(program)
        }
    }

    /// Hive's own servers are `pins`; its list, read anew at each click, has none.
    fn servers(&self, pins: Vec<Pin>, config: Config) -> Running {
        let (lists, _) = Lists::none(self.tmp.path(), pins);
        self.following(lists, config)
    }

    fn following(&self, lists: Lists, config: Config) -> Running {
        let store = Store::new(self.path("servers"));
        let (servers, told) = Servers::new(store, lists, config);
        Running { servers, told }
    }

    /// The servers of `rust` alone, whose child runs `script`.
    fn rust(&self, script: &str) -> Running {
        self.servers(vec![pin("rust", "1", None)], self.config(script))
    }

    /// The hidden folders of the store.
    fn hidden(&self) -> usize {
        let read = std::fs::read_dir(self.path("servers"));
        let names = read.into_iter().flatten().flatten();
        let hidden = names.filter(|e| e.file_name().to_string_lossy().starts_with('.'));
        hidden.count()
    }
}

struct Running {
    servers: Servers,
    told: UnboundedReceiver<Changed>,
}

impl Running {
    /// The next change told, at most 20 s from now.
    async fn next(&mut self) -> StoredServer {
        let next = tokio::time::timeout(Duration::from_secs(20), self.told.recv());
        next.await.expect("a change in time").unwrap().server
    }

    /// The first change `is` accepts.
    async fn until(&mut self, is: impl Fn(&StoredServer) -> bool) -> StoredServer {
        loop {
            let next = self.next().await;
            if is(&next) {
                return next;
            }
        }
    }

    async fn ended(&mut self) -> StoredServer {
        self.until(|server| server.download.is_none()).await
    }
}

fn version(version: &str, bytes: u64) -> Option<ServerVersion> {
    Some(ServerVersion {
        version: version.into(),
        bytes,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_downloads_checks_and_installs_a_server() {
    let at = Fixture::new();
    let args = at.path("args");
    let script = format!(
        "printf '%s\\n' \"$@\" \"$HOME\" > '{}'\necho '{{\"received\":4}}'\n\
         echo '{{\"received\":99}}'\n{UNPACK}",
        args.display()
    );
    let mut on = at.servers(vec![pin("rust", "1", Some(TEAM))], at.config(&script));
    let new = StoredServer {
        plugin: "rust".into(),
        name: "rust-server".into(),
        offered: version("1", 10),
        installed: None,
        update: false,
        download: None,
        failed: None,
        left: 0,
        withdrawn: None,
    };
    assert_eq!(on.servers.all(), std::slice::from_ref(&new));
    // Nothing is downloaded, nor made, by asking.
    assert!(!at.path("servers").exists() && on.told.try_recv().is_err());

    on.servers.install("rust").unwrap();
    // Waiting, then what arrived, never more than there is.
    for received in [0, 4, 10] {
        let download = Some(ServerDownload { received, size: 10 });
        let going = StoredServer {
            download,
            ..new.clone()
        };
        assert_eq!(on.next().await, going);
    }
    let installed = StoredServer {
        installed: version("1", 3),
        ..new
    };
    assert_eq!(on.next().await, installed);
    assert_eq!(on.servers.all(), [installed]);
    let lease = on.servers.lease("rust").ok().unwrap();
    assert_eq!(std::fs::read(lease.program()).unwrap(), b"one");
    assert_eq!(at.hidden(), 0);

    // The child: its folder, the download, and nothing of the environment.
    let args = std::fs::read_to_string(args).unwrap();
    let args: Vec<_> = args.lines().collect();
    let sha = "1".repeat(64);
    let url = "https://registry.npmjs.org/a";
    assert_eq!(args[0], "fetch");
    assert!(args[1].starts_with(&*at.path("servers/.get-").to_string_lossy()));
    assert_eq!(
        args[2..],
        ["tar.gz", "10", &sha, "100", "bin/server", "--", url, ""]
    );
    // Its publisher, asked of the program before it had a server's name.
    let asked = at.publisher.asked.lock().unwrap().clone();
    let program = Path::new(args[1]).join("files/bin/server");
    assert_eq!(asked, [(program, TEAM.to_owned())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_its_publisher_did_not_sign_is_never_installed() {
    let mut at = Fixture::new();
    let pins = || vec![pin("rust", "1", Some(TEAM))];
    for (why, kind, message) in [
        // Not known: never said to be another's.
        (
            Unsigned::Unchecked("timed out".into()),
            Kind::Other,
            "Hive could not check who signed the program: timed out",
        ),
        (
            Unsigned::Refused("not theirs".into()),
            Kind::Publisher,
            "The program is not signed by its publisher: not theirs",
        ),
    ] {
        at.publisher = Arc::new(Signed {
            refused: Some(why),
            ..Signed::default()
        });
        let mut on = at.servers(pins(), at.config(UNPACK));
        on.servers.install("rust").unwrap();
        let ended = on.ended().await;
        assert_eq!(ended.failed, Some(failure(kind, message)));
        assert_eq!((ended.installed, at.hidden()), (None, 0));
    }

    // Linux has no such signature: only the SHA-256.
    let config = Config {
        platform: Some(Platform::LinuxX64),
        ..at.config(UNPACK)
    };
    let mut on = at.servers(pins(), config);
    on.servers.install("rust").unwrap();
    assert_eq!(on.ended().await.installed, version("1", 3));
    assert_eq!(at.publisher.asked.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_is_told_until_the_next_try() {
    let at = Fixture::new();
    let long = "x".repeat(1000);
    let lost = "The download ended before it was done.";
    let cases = [
        (
            r#"echo '{"failed":{"kind":"mismatch","message":"another file"}}'"#.to_owned(),
            Kind::Mismatch,
            "another file",
        ),
        // It ended, or said what is no line of its own.
        ("exit 1".into(), Kind::Other, lost),
        ("echo nonsense; sleep 60".into(), Kind::Other, lost),
        // It said it was done, but its program is not there.
        (
            r#"echo '{"unpacked":3}'"#.into(),
            Kind::Disk,
            "It could not be written: its program is not there. It needs 1 MB of free space.",
        ),
    ];
    for (script, kind, message) in cases {
        let mut on = at.rust(&script);
        on.servers.install("rust").unwrap();
        let ended = on.ended().await;
        assert_eq!(ended.failed, Some(failure(kind, message)));
        assert_eq!(on.servers.all(), [ended]);
        assert_eq!(at.hidden(), 0);
        // The next try starts without it.
        on.servers.install("rust").unwrap();
        assert_eq!(on.next().await.failed, None);
        on.ended().await;
    }
    let script = format!(r#"echo '{{"failed":{{"kind":"disk","message":"{long}"}}}}'"#);
    let mut on = at.rust(&script);
    on.servers.install("rust").unwrap();
    let failed = on.ended().await.failed.unwrap();
    assert!(failed.message.chars().count() <= MESSAGE + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_cannot_start_or_never_ends_fails_the_install() {
    let at = Fixture::new();
    // There, but not one that may run.
    let program = at.path("broken");
    std::fs::write(&program, "").unwrap();
    let config = Config::new(program.clone());
    assert_eq!((config.platform, config.time), (Platform::here(), TIME));
    assert_eq!((config.leave, config.need), (LEAVE, NEED));
    assert_eq!(config.carried, at.path("servers"));
    let config = Config {
        platform: Some(HERE),
        ..config
    };
    let mut on = at.servers(vec![pin("rust", "1", None)], config);
    on.servers.install("rust").unwrap();
    let failed = on.ended().await.failed.unwrap();
    assert_eq!(failed.kind, Kind::Other);
    let start = format!("rust-server cannot be installed: {}: ", program.display());
    assert!(failed.message.starts_with(&start), "{}", failed.message);

    let config = Config {
        time: Duration::from_millis(100),
        ..at.config("exec sleep 60")
    };
    let mut on = at.servers(vec![pin("rust", "1", None)], config);
    on.servers.install("rust").unwrap();
    let failed = on.ended().await.failed;
    let late = failure(Kind::Network, "The download took too long.");
    assert_eq!((failed, at.hidden()), (Some(late), 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_store_that_cannot_be_written_fails_the_install() {
    let at = Fixture::new();
    std::fs::write(at.path("servers"), "a file in its place").unwrap();
    let mut on = at.rust(UNPACK);
    on.servers.install("rust").unwrap();
    assert_eq!(on.ended().await.failed.unwrap().kind, Kind::Disk);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_click_joins_the_first_and_a_third_plugin_waits() {
    let at = Fixture::new();
    let (runs, go) = (at.path("runs"), at.path("go"));
    let script = format!(
        "echo run >> '{}'\nwhile [ ! -e '{}' ]; do sleep 0.02; done\n{UNPACK}",
        runs.display(),
        go.display()
    );
    let started = || {
        let text = std::fs::read_to_string(at.path("runs"));
        text.unwrap_or_default().lines().count()
    };
    let pins = ["a", "b", "c"].map(|plugin| pin(plugin, "1", None));
    let mut on = at.servers(pins.to_vec(), at.config(&script));
    for plugin in ["a", "b", "c", "a", "b", "c"] {
        on.servers.install(plugin).unwrap();
    }
    wait_for(|| started() == AT_ONCE).await;
    // Long enough for a third to have started.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(started(), AT_ONCE);
    let going = on.servers.all();
    assert!(going.iter().all(|server| server.download.is_some()));
    std::fs::write(go, "").unwrap();
    for _ in 0..3 {
        assert_eq!(on.ended().await.installed, version("1", 3));
    }
    assert_eq!(started(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_download_ends_its_child_and_leaves_nothing() {
    let at = Fixture::new();
    let pid = at.path("pid");
    let script = format!(
        "touch \"$2/archive\"; echo $$ > '{0}.new'; mv '{0}.new' '{0}'; exec sleep 60",
        pid.display()
    );
    let pins = ["a", "b", "c"].map(|plugin| pin(plugin, "1", None));
    let mut on = at.servers(pins.to_vec(), at.config(&script));
    // Nothing on its way: nothing happens.
    on.servers.cancel("a");
    on.servers.cancel("unknown");
    assert!(on.told.try_recv().is_err());

    on.servers.install("a").unwrap();
    wait_for(|| pid.exists()).await;
    assert_eq!(at.hidden(), 1);
    on.servers.cancel("a");
    let ended = on.ended().await;
    assert_eq!((ended.failed, ended.installed), (None, None));
    assert_eq!(at.hidden(), 0);
    let child: i32 = std::fs::read_to_string(&pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let alive = nix::sys::signal::kill(nix::unistd::Pid::from_raw(child), None);
    assert!(alive.is_err(), "its child still runs");

    // One waiting for its turn never starts.
    for plugin in ["a", "b", "c"] {
        on.servers.install(plugin).unwrap();
    }
    on.servers.cancel("c");
    let ended = on.ended().await;
    assert_eq!((&*ended.plugin, ended.failed), ("c", None));
    on.servers.leave();
    assert!(on.servers.jobs().running.is_empty());
    assert_eq!(at.hidden(), 0);
    // Nothing is installed any more.
    on.servers.install("b").unwrap();
    let refused = on.until(|server| server.failed.is_some()).await;
    let message = refused.failed.unwrap().message;
    assert!(message.contains("Hive is being uninstalled"), "{message}");
}

/// A publisher asked while the install is cancelled.
struct Cancelling(Mutex<Option<Servers>>);

impl Publisher for Cancelling {
    fn check(&self, _: &Path, _: &str) -> Result<(), Unsigned> {
        let servers = self.0.lock().unwrap().take().unwrap();
        servers.cancel("rust");
        // Still on its way: a new click is told to wait.
        let again = servers.install("rust");
        assert_eq!(again, Err("rust-server is still being cancelled".into()));
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_cancelled_while_it_is_checked_is_not_installed() {
    let at = Fixture::new();
    let publisher = Arc::new(Cancelling(Mutex::default()));
    let config = Config {
        publisher: publisher.clone(),
        ..at.config(UNPACK)
    };
    let mut on = at.servers(vec![pin("rust", "1", Some(TEAM))], config);
    *publisher.0.lock().unwrap() = Some(on.servers.clone());
    on.servers.install("rust").unwrap();
    let ended = on.ended().await;
    assert_eq!((ended.failed, ended.installed), (None, None));
    assert_eq!(at.hidden(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_replaces_and_a_removal_removes() {
    let at = Fixture::new();
    let mut on = at.rust(UNPACK);
    on.servers.install("rust").unwrap();
    on.ended().await;

    // The next Hive names another build.
    let two = vec![pin("rust", "2", None)];
    let mut on = at.servers(two, at.config(UNPACK));
    let old = on.servers.all().remove(0);
    assert_eq!((old.update, old.installed), (true, version("1", 3)));
    assert_eq!(old.offered, version("2", 10));
    let running = on.servers.lease("rust").ok().unwrap();
    on.servers.install("rust").unwrap();
    // The old one is there while the new one comes.
    assert_eq!(on.next().await.installed, version("1", 3));
    let new = on.ended().await;
    assert_eq!((new.update, new.installed), (false, version("2", 3)));
    assert!(running.program().exists());
    drop(running);

    on.servers.remove("rust").await.unwrap();
    let removed = on.next().await;
    assert_eq!((removed.installed, removed.left), (None, 0));
    assert!(on.servers.lease("rust").is_err());
    let again = on.servers.remove("rust").await;
    assert_eq!(again, Err("rust-server is not installed".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removal_stops_the_download_first() {
    let at = Fixture::new();
    let mut on = at.rust("touch \"$2/started\"; echo '{\"received\":1}'; exec sleep 60");
    on.servers.install("rust").unwrap();
    on.until(|server| server.download.is_some_and(|d| d.received == 1))
        .await;
    on.servers.remove("rust").await.unwrap();
    assert!(on.ended().await.failed.is_none());
    assert_eq!(at.hidden(), 0);
    assert!(on.servers.jobs().running.is_empty());

    // One that cannot be removed says why.
    on.servers.leave();
    let refused = on.servers.remove("rust").await.unwrap_err();
    assert_eq!(
        refused,
        "rust-server was not removed: Hive is being uninstalled"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_without_a_server_or_a_build_is_refused() {
    let at = Fixture::new();
    let on = at.rust(UNPACK);
    let unknown = "No plugin \"x\" has a server to download";
    assert_eq!(on.servers.install("x"), Err(unknown.into()));
    let none = on.servers.remove("x").await;
    assert_eq!(none, Err("x is not installed".into()));
    for platform in [None, Some(Platform::DarwinX64)] {
        let config = Config {
            platform,
            ..at.config(UNPACK)
        };
        let on = at.servers(vec![pin("rust", "1", None)], config);
        assert_eq!(on.servers.all()[0].offered, None);
        let refused = on.servers.install("rust");
        let none = "rust-server has no build for this computer";
        assert_eq!(refused, Err(none.into()));
    }
    // A service with no `hive-plugins` beside it (Linux, WSL) offers none either.
    let config = Config {
        program: at.path("none"),
        ..at.config(UNPACK)
    };
    let on = at.servers(vec![pin("rust", "1", None)], config);
    assert_eq!(on.servers.all()[0].offered, None);
    assert!(on.servers.install("rust").is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_hive_no_longer_lists_can_only_be_removed() {
    let at = Fixture::new();
    let mut on = at.rust(UNPACK);
    on.servers.install("rust").unwrap();
    on.ended().await;
    // The next Hive lists others.
    let pins = ["deno", "zig"].map(|plugin| pin(plugin, "1", None));
    let mut on = at.servers(pins.to_vec(), at.config(UNPACK));
    on.servers.sweep();
    let all = on.servers.all();
    let ids: Vec<_> = all.iter().map(|server| &*server.plugin).collect();
    assert_eq!(ids, ["deno", "rust", "zig"]);
    let kept = StoredServer {
        plugin: "rust".into(),
        name: "rust-server".into(),
        offered: None,
        installed: version("1", 3),
        update: false,
        download: None,
        failed: None,
        left: 0,
        withdrawn: None,
    };
    assert_eq!(all[1], kept);
    assert!(on.servers.install("rust").is_err());
    on.servers.remove("rust").await.unwrap();
    let removed = StoredServer {
        installed: None,
        ..kept
    };
    assert_eq!(on.next().await, removed);
    assert_eq!(on.servers.all().len(), 2);
    assert!(!at.path("servers/rust").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removal_comes_before_the_install_asked_after_it() {
    let at = Fixture::new();
    let mut on = at.rust(UNPACK);
    on.servers.install("rust").unwrap();
    on.ended().await;
    // Asked, not run yet: an install now would be the one it removes.
    let removal = on.servers.remove("rust");
    let refused = "rust-server is still being removed";
    assert_eq!(on.servers.install("rust"), Err(refused.into()));
    // A second one is the first.
    assert_eq!(on.servers.remove("rust").await, Ok(()));
    assert!(on.servers.install("rust").is_err());
    removal.await.unwrap();
    assert_eq!(on.next().await.installed, None);
    on.servers.install("rust").unwrap();
    assert_eq!(on.ended().await.installed, version("1", 3));
    // One given up before it ran (its app left) removes nothing, and holds nothing up.
    drop(on.servers.remove("rust"));
    assert!(on.servers.install("rust").is_ok());
    assert_eq!(on.ended().await.installed, version("1", 3));
}

/// A publisher that answers once it is told to, at most 20 s later.
struct Slow(Mutex<std::sync::mpsc::Receiver<()>>);

impl Publisher for Slow {
    fn check(&self, _: &Path, _: &str) -> Result<(), Unsigned> {
        let told = self.0.lock().unwrap();
        let _ = told.recv_timeout(Duration::from_secs(20));
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_uninstall_waits_for_an_install_only_so_long() {
    let at = Fixture::new();
    let (tell, told) = std::sync::mpsc::channel();
    let config = Config {
        publisher: Arc::new(Slow(Mutex::new(told))),
        leave: Duration::from_millis(100),
        ..at.config("echo '{\"received\":1}'; echo '{\"unpacked\":3}'")
    };
    let mut on = at.servers(vec![pin("rust", "1", Some(TEAM))], config);
    on.servers.install("rust").unwrap();
    on.until(|server| server.download.is_some_and(|d| d.received == 1))
        .await;
    let before = Instant::now();
    tokio::task::block_in_place(|| on.servers.leave());
    let waited = before.elapsed();
    assert!(waited >= Duration::from_millis(100), "{waited:?}");
    assert!(waited < Duration::from_secs(10), "{waited:?}");
    // Still there, and it puts nothing in place once it goes on.
    assert!(on.servers.jobs().running.contains_key("rust"));
    tell.send(()).unwrap();
    let ended = on.ended().await;
    assert_eq!((ended.failed, ended.installed), (None, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_sweeps_the_store() {
    let at = Fixture::new();
    let on = at.rust(UNPACK);
    std::fs::create_dir_all(at.path("servers/.get-1-1/files")).unwrap();
    on.servers.sweep();
    assert_eq!(at.hidden(), 0);
    let meta = std::fs::metadata(at.path("hive-plugins")).unwrap();
    assert_eq!(meta.permissions().mode() & 0o111, 0o111);
}

/// A child that unpacks what the app carries, and downloads something else; each run is noted.
const EITHER: &str = "echo \"$1\" >> \"$0.log\"; mkdir -p \"$2/files/bin\"; \
    p=\"$2/files/bin/server\"; if [ \"$1\" = unpack ]; then cp \"$3\" \"$p\"; else printf net > \"$p\"; fi; \
    chmod 500 \"$p\"; echo '{\"unpacked\":3}'";

impl Fixture {
    /// The app carries `text` as `rust`'s archive for this Mac.
    fn carry(&self, text: &str) {
        std::fs::create_dir_all(self.path("app")).unwrap();
        std::fs::write(self.path("app/rust-darwin-arm64.tgz"), text).unwrap();
    }

    /// `rust` of version `digit`, its child running `script`, what the app carries looked for.
    fn carrying(&self, digit: &str, script: &str) -> Running {
        let config = Config {
            carried: self.path("app"),
            ..self.config(script)
        };
        self.servers(vec![pin("rust", digit, None)], config)
    }

    /// What the children were run for.
    fn ran(&self) -> String {
        std::fs::read_to_string(self.path("hive-plugins.log")).unwrap_or_default()
    }
}

/// What the program of `servers`' `rust` says, installed first when it is due.
fn needed(servers: &Servers) -> Result<String, Missing> {
    let lease = tokio::task::block_in_place(|| servers.need("rust"))?;
    Ok(std::fs::read_to_string(lease.program()).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_app_carries_is_installed_when_it_is_first_needed() {
    let at = Fixture::new();
    // None carried (a development build, Linux), or a file of another size: as not installed.
    let on = at.carrying("1", EITHER);
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    at.carry("another size");
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    std::fs::remove_file(at.path("app/rust-darwin-arm64.tgz")).unwrap();
    std::fs::create_dir(at.path("app/rust-darwin-arm64.tgz")).unwrap();
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    std::fs::remove_dir(at.path("app/rust-darwin-arm64.tgz")).unwrap();
    assert_eq!(at.ran(), "");
    assert!(!on.servers.carries("rust"));

    at.carry("app's own.");
    assert!(on.servers.carries("rust"));
    assert_eq!(needed(&on.servers).as_deref(), Ok("app's own."));
    assert!(!on.servers.carries("rust"));
    // Once: it is there now, and another plugin's is not carried.
    assert_eq!(needed(&on.servers).as_deref(), Ok("app's own."));
    assert_eq!(at.ran(), "unpack\n");
    assert_eq!(on.servers.need("deno").err(), Some(Missing::NotInstalled));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_server_comes_back_only_by_a_click_and_without_the_network() {
    let at = Fixture::new();
    at.carry("app's own.");
    let mut on = at.carrying("1", EITHER);
    needed(&on.servers).unwrap();
    on.ended().await;
    on.servers.remove("rust").await.unwrap();
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    // The next Hive carries a newer one.
    let mut on = at.carrying("2", EITHER);
    on.servers.sweep();
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    assert!(!on.servers.carries("rust"));
    // Nor one found due just before it was removed.
    on.servers.begin("rust", By::Need).unwrap();
    assert_eq!(on.ended().await.installed, None);
    assert_eq!(at.ran(), "unpack\n");
    on.servers.install("rust").unwrap();
    assert_eq!(on.ended().await.installed, version("2", 3));
    assert_eq!(at.ran(), "unpack\nunpack\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn it_updates_with_the_app_never_back() {
    let at = Fixture::new();
    at.carry("version 2.");
    needed(&at.carrying("2", EITHER).servers).unwrap();
    // An older app opened afterwards leaves the newer one.
    at.carry("version 1.");
    let older = at.carrying("1", EITHER);
    assert_eq!(needed(&older.servers).as_deref(), Ok("version 2."));
    // Nor does it offer to, nor puts its own in the place of a damaged newer one.
    assert!(!older.servers.all()[0].update);
    let lease = older.servers.lease("rust").unwrap();
    let program = lease.program().to_owned();
    drop(lease);
    std::fs::rename(&program, at.path("aside")).unwrap();
    assert_eq!(needed(&older.servers), Err(Missing::Damaged));
    std::fs::rename(at.path("aside"), &program).unwrap();
    at.carry("version 3.");
    let newer = at.carrying("3", EITHER);
    assert!(newer.servers.all()[0].update);
    assert_eq!(needed(&newer.servers).as_deref(), Ok("version 3."));
    assert_eq!(at.ran(), "unpack\nunpack\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carried_archive_that_is_not_the_pins_is_downloaded_only_by_a_click() {
    let at = Fixture::new();
    at.carry("damaged...");
    let refuse = "if [ \"$1\" = unpack ]; then echo unpack >> \"$0.log\"; \
        echo '{\"failed\":{\"kind\":\"mismatch\",\"message\":\"Not it.\"}}'; exit 1; fi; ";
    let mut on = at.carrying("1", &format!("{refuse}{EITHER}"));
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    let why = on.ended().await.failed.unwrap();
    assert_eq!((why.kind, &*why.message), (Kind::Mismatch, "Not it."));
    // Not tried again by itself.
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    assert_eq!(at.ran(), "unpack\n");
    on.servers.install("rust").unwrap();
    on.ended().await;
    assert_eq!(needed(&on.servers).as_deref(), Ok("net"));
    assert_eq!(at.ran(), "unpack\nunpack\nfetch\n");
    // Any other failure of it is only told: a click tries again.
    let at = Fixture::new();
    at.carry("app's own.");
    let refuse = refuse.replace("mismatch", "disk");
    let mut on = at.carrying("1", &format!("{refuse}{EITHER}"));
    on.servers.install("rust").unwrap();
    assert_eq!(on.ended().await.failed.unwrap().kind, Kind::Disk);
    assert_eq!(at.ran(), "unpack\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_waits_for_the_apps_archive_only_so_long() {
    let at = Fixture::new();
    at.carry("app's own.");
    let config = Config {
        carried: at.path("app"),
        need: Duration::from_millis(50),
        ..at.config("exec sleep 60")
    };
    let mut on = at.servers(vec![pin("rust", "1", None)], config);
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    on.servers.cancel("rust");
    assert_eq!(on.ended().await.failed, None);
}

/// [`EITHER`], after `go` is there.
fn waiting(at: &Fixture) -> String {
    let go = at.path("go");
    format!(
        "while [ ! -e '{}' ]; do sleep 0.02; done; {EITHER}",
        go.display()
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_install_stopped_by_a_removal_stays_removed() {
    let at = Fixture::new();
    at.carry("app's own.");
    let mut on = at.carrying("1", &waiting(&at));
    on.servers.begin("rust", By::Need).unwrap();
    on.servers.remove("rust").await.unwrap();
    std::fs::write(at.path("go"), "").unwrap();
    on.until(|server| server.download.is_none()).await;
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    // Nor by the next start, until a click.
    let mut on = at.carrying("2", EITHER);
    on.servers.sweep();
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    assert_eq!(at.ran(), "");
    on.servers.install("rust").unwrap();
    assert_eq!(on.ended().await.installed, version("2", 3));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_install_starts_again_by_a_click_or_at_the_next_start() {
    let at = Fixture::new();
    at.carry("app's own.");
    let mut on = at.carrying("1", &waiting(&at));
    // With none on its way there is nothing to cancel.
    on.servers.cancel("rust");
    on.servers.begin("rust", By::Need).unwrap();
    on.servers.cancel("rust");
    let ended = on.ended().await;
    assert_eq!((ended.installed, ended.failed), (None, None));
    std::fs::write(at.path("go"), "").unwrap();
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
    // Nor for one found due just before.
    let refused = on.servers.begin("rust", By::Need);
    assert_eq!(refused, Err("rust-server is installed by a click".into()));
    assert_eq!(at.ran(), "");
    on.servers.install("rust").unwrap();
    on.ended().await;
    assert_eq!(needed(&on.servers).as_deref(), Ok("app's own."));

    let at = Fixture::new();
    at.carry("app's own.");
    let mut on = at.carrying("1", &waiting(&at));
    on.servers.begin("rust", By::Need).unwrap();
    on.servers.cancel("rust");
    on.ended().await;
    std::fs::write(at.path("go"), "").unwrap();
    let next = at.carrying("1", EITHER);
    assert_eq!(needed(&next.servers).as_deref(), Ok("app's own."));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_app_carries_waits_for_no_download() {
    let at = Fixture::new();
    at.carry("app's own.");
    let script = format!("[ \"$1\" = fetch ] && exec sleep 60; {EITHER}");
    let config = Config {
        carried: at.path("app"),
        ..at.config(&script)
    };
    let pins = ["a", "b", "rust"].map(|plugin| pin(plugin, "1", None));
    let on = at.servers(pins.to_vec(), config);
    for plugin in ["a", "b"] {
        on.servers.install(plugin).unwrap();
    }
    wait_for(|| on.servers.inner.turns.available_permits() == 0).await;
    assert_eq!(needed(&on.servers).as_deref(), Ok("app's own."));
    on.servers.cancel("a");
    on.servers.cancel("b");
    tokio::task::block_in_place(|| on.servers.leave());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_server_is_repaired_once_from_the_app() {
    let at = Fixture::new();
    at.carry("app's own.");
    let mut on = at.carrying("1", EITHER);
    let damage = |servers: &Servers| {
        let lease = tokio::task::block_in_place(|| servers.lease("rust")).unwrap();
        std::fs::remove_file(lease.program()).unwrap();
    };
    needed(&on.servers).unwrap();
    // Put there for another file since it was found due: its folder is left alone.
    on.ended().await;
    on.servers.begin("rust", By::Need).unwrap();
    on.ended().await;
    assert_eq!(at.ran(), "unpack\n");

    damage(&on.servers);
    assert_eq!(needed(&on.servers).as_deref(), Ok("app's own."));
    assert_eq!(at.ran(), "unpack\nunpack\n");
    damage(&on.servers);
    assert_eq!(needed(&on.servers), Err(Missing::Damaged));
    assert_eq!(at.ran(), "unpack\nunpack\n");
}

/// A removal says it is one: the end of the install may be told once the server is removed again,
/// as one that never was.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_is_told_as_one_and_nothing_else_is() {
    let at = Fixture::new();
    at.carry("app's own.");
    let mut on = at.carrying("1", EITHER);
    let next = async |on: &mut Running| {
        let next = tokio::time::timeout(Duration::from_secs(20), on.told.recv());
        next.await.unwrap().unwrap()
    };
    on.servers.install("rust").unwrap();
    loop {
        let told = next(&mut on).await;
        assert!(!told.removed);
        if told.server.installed.is_some() {
            break;
        }
    }
    // An end told only once the server is removed.
    on.servers.inner.store.remove("rust", false).unwrap();
    on.servers.tell(("rust", "rust-server"), false);
    on.servers.tell(("rust", "rust-server"), true);
    let (end, removal) = (next(&mut on).await, next(&mut on).await);
    assert_eq!((&end.server, end.removed), (&removal.server, false));
    assert_eq!((end.server.installed, removal.removed), (None, true));
    // By the user's click.
    on.servers.install("rust").unwrap();
    on.ended().await;
    on.servers.remove("rust").await.unwrap();
    let told = next(&mut on).await;
    assert_eq!((told.server.installed, told.removed), (None, true));
}

/// A list (serial `serial`) that has a server for `zig` in version `version`, with `more` in its entry.
fn listing(serial: u64, version: &str, more: serde_json::Value) -> String {
    use crate::plugins::listed::tests::{body, entry_of, zig};
    let mut manifest = zig("1.0.0");
    let server = &mut manifest["languages"][0]["server"];
    server["version"] = version.into();
    // Another build for each version: its SHA-256 is its folder's name.
    let last = version.chars().last().unwrap().to_string();
    server["get"]["darwin-arm64"]["sha256"] = last.repeat(64).into();
    server["get"]["darwin-arm64"]["program"] = "bin/server".into();
    body(serial, &[entry_of(&manifest, more)])
}

impl Fixture {
    /// The next read of the list gives `list`.
    fn serves(&self, list: &str) {
        std::fs::write(self.path("list"), format!("signature\n{list}")).unwrap();
    }

    /// The servers of a list that reads what it [`Fixture::serves`], and of `pins`; `zig` came from it.
    fn listed(&self, pins: Vec<Pin>, config: Config) -> Running {
        let none = crate::plugins::listed::tests::body(1, &[]);
        let read = format!("cat '{}'", self.path("list").display());
        let (lists, _) = Lists::test(self.tmp.path(), (&none, pins), &read);
        let on = self.following(lists, config);
        on.servers.follow(["zig".to_owned()].into());
        on
    }
}

const GONE: &str = "Withdrawn from Hive's list on 2026-12-30: Bad.";

fn gone(versions: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "withdrawn": { "date": "2026-12-30", "reason": "Bad.", "versions": versions },
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_installs_what_the_list_names_once_it_is_read_anew() {
    let at = Fixture::new();
    let mut on = at.listed(Vec::new(), at.config(UNPACK));
    let nothing = "No plugin \"zig\" has a server to download";
    assert_eq!(on.servers.install("zig").unwrap_err(), nothing);
    let none = serde_json::json!({});
    at.serves(&listing(2, "1.1", none.clone()));
    on.servers.lists().anew().await.unwrap();
    assert!(!on.servers.has("zig"));
    // What it names when it is read, not what it named when it was clicked.
    at.serves(&listing(3, "1.2", none.clone()));
    on.servers.install("zig").unwrap();
    let done = on.ended().await;
    assert_eq!((done.installed, done.update), (version("1.2", 3), false));
    assert!(on.servers.has("zig") && on.servers.holds("zig"));

    // The signed list may go back to an older one.
    at.serves(&listing(4, "1.1", none.clone()));
    on.servers.lists().anew().await.unwrap();
    assert!(on.servers.all()[0].update && !on.servers.has("zig"));
    on.servers.install("zig").unwrap();
    assert_eq!(on.ended().await.installed, version("1.1", 3));

    // It left the list meanwhile: it stays, to remove or keep.
    at.serves(&crate::plugins::listed::tests::body(5, &[]));
    on.servers.install("zig").unwrap();
    let ended = on.ended().await;
    let left = failure(Kind::Other, "zls is not in Hive's list any more.");
    assert_eq!(
        (ended.failed, ended.installed),
        (Some(left), version("1.1", 3))
    );

    // One its list did not install has none of it, whatever its id.
    at.serves(&listing(6, "1.1", none));
    on.servers.lists().anew().await.unwrap();
    on.servers.follow(BTreeSet::new());
    assert_eq!(on.servers.install("zig").unwrap_err(), nothing);
    assert_eq!(on.servers.all()[0].offered, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_list_nothing_is_downloaded() {
    let at = Fixture::new();
    let runs = at.path("runs");
    let script = format!("echo run >> '{}'\n{UNPACK}", runs.display());
    let own = || vec![pin("rust", "1", None)];
    let mut on = at.listed(own(), at.config(&script));
    on.servers.install("rust").unwrap();
    let why = "Hive could not check that rust-server is still in its list. \
               Reading it ended before it was done.";
    assert_eq!(on.ended().await.failed, Some(failure(Kind::Other, why)));
    assert!(!runs.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_list_a_click_installs_what_the_app_carries_and_nothing_else() {
    let at = Fixture::new();
    at.carry("app's own.");
    // The network is gone: nothing is served.
    let offline = |digit: &str, script: &str| {
        let config = Config {
            carried: at.path("app"),
            ..at.config(script)
        };
        at.listed(vec![pin("rust", digit, None)], config)
    };
    let mut on = offline("2", EITHER);
    assert_eq!(on.servers.offline("rust").unwrap().version, "2");
    on.servers.install("rust").unwrap();
    assert_eq!(on.ended().await.installed, version("2", 3));
    assert!(on.servers.has("rust"));
    // For a page of the list, whose own read failed.
    on.servers.install_carried("rust").unwrap();
    assert_eq!(on.ended().await.installed, version("2", 3));
    assert_eq!(at.ran(), "unpack\nunpack\n");
    let why = on.servers.install_carried("zig").unwrap_err();
    assert_eq!(why, "No plugin \"zig\" has a server to download");

    // Never in the place of a newer one.
    let mut older = offline("1", EITHER);
    assert_eq!(older.servers.offline("rust"), None);
    older.servers.install("rust").unwrap();
    let ended = older.ended().await;
    let why = "Hive could not check that rust-server is still in its list. ";
    assert!(ended.failed.unwrap().message.starts_with(why));
    assert_eq!(ended.installed, version("2", 3));

    // Not the file it should be: without the list, the right one is not downloaded.
    let refuse = "echo \"$1\" >> \"$0.log\"; \
        echo '{\"failed\":{\"kind\":\"mismatch\",\"message\":\"Not it.\"}}'; exit 1";
    let mut on = offline("3", refuse);
    on.servers.install("rust").unwrap();
    assert_eq!(
        on.ended().await.failed,
        Some(failure(Kind::Mismatch, "Not it."))
    );
    // Gone since the click.
    std::fs::remove_file(at.path("app/rust-darwin-arm64.tgz")).unwrap();
    on.servers.install_carried("rust").unwrap();
    let gone = "Hive's own copy of rust-server is not there any more.";
    assert_eq!(on.ended().await.failed, Some(failure(Kind::Disk, gone)));
    assert_eq!(at.ran(), "unpack\nunpack\nunpack\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_withdrawn_server_is_neither_started_nor_installed() {
    let at = Fixture::new();
    let mut on = at.listed(Vec::new(), at.config(UNPACK));
    let none = serde_json::json!({});
    at.serves(&listing(2, "1.1", none.clone()));
    on.servers.lists().anew().await.unwrap();
    on.servers.install("zig").unwrap();
    on.ended().await;
    // One that runs keeps its files; only the next start is refused.
    let running = on.servers.lease("zig").unwrap();
    at.serves(&listing(3, "1.1", gone(serde_json::json!(["1.1"]))));
    on.servers.lists().anew().await.unwrap();
    assert_eq!(
        on.servers.lease("zig").err(),
        Some(Missing::Refused(GONE.into()))
    );
    assert_eq!(
        on.servers.need("zig").err(),
        Some(Missing::Refused(GONE.into()))
    );
    assert!(running.program().exists() && !on.servers.has("zig"));
    let server = on.servers.all().remove(0);
    assert_eq!(
        (server.withdrawn.as_deref(), server.offered),
        (Some(GONE), None)
    );
    // Told as removed, so what runs from it stops.
    on.servers.listed();
    let told = on.told.recv().await.unwrap();
    assert_eq!((told.server.plugin.as_str(), told.removed), ("zig", true));
    on.servers.install("zig").unwrap();
    assert_eq!(on.ended().await.failed, Some(failure(Kind::Other, GONE)));

    // The next version of it is another server.
    at.serves(&listing(4, "1.2", gone(serde_json::json!(["1.1"]))));
    on.servers.install("zig").unwrap();
    let done = on.ended().await;
    assert_eq!((done.installed, done.withdrawn), (version("1.2", 3), None));
    on.servers.listed();
    assert!(!on.told.recv().await.unwrap().removed);

    // Hive's own copy, carried or not, neither.
    let at = Fixture::new();
    at.carry("app's own.");
    let on = at.carrying("1", EITHER);
    assert!(on.servers.carries("rust") && on.servers.offline("rust").is_some());
    let told = hive_protocol::plugin::list::Withdrawal {
        id: "rust".into(),
        versions: None,
        why: GONE.into(),
    };
    on.servers.lists().told(1 << 40, vec![told]);
    assert!(!on.servers.carries("rust") && on.servers.offline("rust").is_none());
    assert_eq!(needed(&on.servers), Err(Missing::NotInstalled));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_withdrawn_while_it_is_downloaded_is_not_installed() {
    let at = Fixture::new();
    let go = at.path("go");
    let wait = format!("while [ ! -e '{}' ]; do sleep 0.02; done", go.display());
    let mut on = at.listed(Vec::new(), at.config(&format!("{wait}\n{UNPACK}")));
    at.serves(&listing(2, "1.1", serde_json::json!({})));
    on.servers.lists().anew().await.unwrap();
    on.servers.install_listed("zig").unwrap();
    wait_for(|| at.hidden() == 1).await;
    at.serves(&listing(3, "1.1", gone(serde_json::json!("all"))));
    on.servers.lists().anew().await.unwrap();
    std::fs::write(go, "").unwrap();
    let ended = on.ended().await;
    assert_eq!(
        (ended.failed, ended.installed),
        (Some(failure(Kind::Other, GONE)), None)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_the_list_no_longer_builds_for_this_mac_is_not_installed() {
    let at = Fixture::new();
    let mut on = at.listed(Vec::new(), at.config(UNPACK));
    at.serves(&listing(2, "1.1", serde_json::json!({})));
    on.servers.lists().anew().await.unwrap();
    let newer = listing(3, "1.2", serde_json::json!({}));
    let linux = newer.replace("darwin-arm64", "linux-arm64");
    assert_ne!(newer, linux);
    at.serves(&linux);
    on.servers.install("zig").unwrap();
    let why = "zls has no build for this computer.";
    let ended = on.ended().await;
    assert_eq!(
        (ended.failed, ended.installed),
        (Some(failure(Kind::Other, why)), None)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_is_cancelled_while_the_list_is_read() {
    let at = Fixture::new();
    let none = crate::plugins::listed::tests::body(1, &[]);
    let what = (&*none, vec![pin("rust", "1", None)]);
    let (lists, _) = Lists::test(at.tmp.path(), what, "exec sleep 60");
    let mut on = at.following(lists, at.config(UNPACK));
    on.servers.install("rust").unwrap();
    assert!(on.next().await.download.is_some());
    on.servers.cancel("rust");
    let ended = on.ended().await;
    assert_eq!((ended.failed, ended.installed), (None, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_click_forgets_the_last_failure_and_only_a_click_installs_it_still() {
    let at = Fixture::new();
    let mut on = at.rust("echo nonsense");
    on.servers.install("rust").unwrap();
    assert!(on.ended().await.failed.is_some());
    on.servers.forget_failure("rust");
    assert_eq!(on.told.recv().await.unwrap().server.failed, None);
    assert!(on.servers.jobs().asks("rust"));
    // None to forget: nothing is told.
    on.servers.forget_failure("rust");
    on.servers.forget_failure("nothing");
    assert!(on.told.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recorded_server_that_is_not_all_there_is_damaged() {
    let at = Fixture::new();
    let mut on = at.rust(UNPACK);
    assert!(!on.servers.damaged("rust"));
    on.servers.install("rust").unwrap();
    on.ended().await;
    assert!(!on.servers.damaged("rust"));
    let program = on.servers.lease("rust").ok().unwrap().program().to_owned();
    std::fs::remove_file(program).unwrap();
    assert!(on.servers.damaged("rust"));
}

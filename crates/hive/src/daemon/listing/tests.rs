//! Unix only: the stand-ins are `sh` scripts.
#![cfg(unix)]

use std::path::Path;
use std::time::Duration;

use hive_protocol::Frame;
use hive_protocol::plugin::list::ListedUpdate;
use serde_json::{Value as Json, json};
use tokio::sync::mpsc;

use super::*;
use crate::daemon::{test_app, test_state};
use crate::plugins::listed::lists::Lists;
use crate::plugins::listed::tests::{body, entry_of, zig};
use crate::plugins::store::Installed;
use crate::program::write_program;
use crate::servers::fetch::{Config, Servers};
use crate::servers::store::{Missing, Store};
use crate::servers::{Platform, pins};

/// Unpacks a server of 3 bytes at the program it is asked for.
const UNPACK: &str = "program=\"$2/files/$7\"; mkdir -p \"$(dirname \"$program\")\"; \
                      printf one > \"$program\"; chmod 500 \"$program\"; echo '{\"unpacked\":3}'";

struct Fixture {
    dir: tempfile::TempDir,
    state: Arc<State>,
    /// What the list's drives and the servers' run on.
    drives: [tokio::task::JoinHandle<()>; 2],
    app: Arc<Session>,
    told: mpsc::UnboundedReceiver<Frame>,
    _data: mpsc::UnboundedReceiver<Frame>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.drives.iter().for_each(tokio::task::JoinHandle::abort);
    }
}

/// A service that came with a list (serial 1) of no plugin, and reads what [`Fixture::serves`].
async fn fixture() -> Fixture {
    fixture_with(|_| {}, |_, _| {}).await
}

async fn fixture_with(
    change: impl FnOnce(&mut State),
    config: impl FnOnce(&Path, &mut Config),
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("hive-plugins");
    write_program(&program, format!("#!/bin/sh\n{UNPACK}\n"));
    let mut made = Config {
        platform: Some(Platform::DarwinArm64),
        ..Config::new(program)
    };
    config(dir.path(), &mut made);
    let read = format!("cat '{}'", dir.path().join("served").display());
    let (lists, changed) = Lists::test(dir.path(), (&body(1, &[]), pins()), &read);
    let servers = Servers::new(Store::new(dir.path().join("servers")), lists, made);
    let state = Arc::try_unwrap(test_state(dir.path())).ok().unwrap();
    let mut state = state.with_servers(servers, changed);
    change(&mut state);
    let state = Arc::new(state);
    std::fs::create_dir_all(dir.path().join("plugins")).unwrap();
    // The settings were changed (38.21e): that is recorded, and told, in the background else.
    std::fs::write(
        dir.path().join("plugins.json"),
        json!({"languages_changed": true}).to_string(),
    )
    .unwrap();
    state.reload_plugins().await;
    let drives = [
        tokio::spawn(drive(state.clone())),
        tokio::spawn(crate::daemon::servers::drive(state.clone())),
    ];
    // The list's changes are taken by its own drive, before a test starts another.
    crate::waiting::wait_for(|| state.listing.changed.lock().unwrap().is_none()).await;
    let (app, told, data) = test_app(&state, None);
    Fixture {
        dir,
        state,
        drives,
        app,
        told,
        _data: data,
    }
}

impl Fixture {
    fn serves(&self, serial: u64, plugins: &[Json]) {
        let file = format!("signature\n{}", body(serial, plugins));
        std::fs::write(self.dir.path().join("served"), file).unwrap();
    }

    /// The next message `is` takes, within 20 s; those before it are dropped.
    async fn next<T>(&mut self, is: impl Fn(Control) -> Option<T>) -> T {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(20), self.told.recv());
            let frame = frame.await.expect("told in time").unwrap();
            if let Some(found) = is(frame.to_control().unwrap()) {
                return found;
            }
        }
    }

    async fn list(&mut self, is: impl Fn(&PluginList) -> bool) -> PluginList {
        self.next(|message| match message {
            Control::PluginList { list } => Some(list).filter(|list| is(list)),
            _ => None,
        })
        .await
    }

    async fn page(&mut self, is: impl Fn(&ListedPlugin) -> bool) -> ListedPlugin {
        self.next(|message| match message {
            Control::ListedPlugin { plugin } => Some(plugin).filter(|plugin| is(plugin)),
            _ => None,
        })
        .await
    }

    async fn failed(&mut self) -> String {
        self.next(|message| match message {
            Control::PluginFailed { message } => Some(message),
            _ => None,
        })
        .await
    }

    /// Reads the list of `plugins` now, and gives it.
    async fn reads(&mut self, serial: u64, plugins: &[Json]) -> PluginList {
        self.serves(serial, plugins);
        self.state
            .read_plugin_list(&self.app, ListRead::Again)
            .await;
        self.list(|list| list.serial == serial && !list.reading)
            .await
    }

    /// Clicks Install on the page of `id` as the list has it, and gives how it ends.
    async fn install(&mut self, id: &str, shown: &str) -> ListedPlugin {
        let page = (id.to_owned(), shown.to_owned());
        self.state.install_listed(&self.app, page.0, page.1).await;
        self.page(|page| page.id == id && page.installing).await;
        self.page(|page| page.id == id && !page.installing).await
    }
}

fn withdrawn(versions: Json) -> Json {
    json!({ "withdrawn": { "date": "2026-12-30", "reason": "Bad.", "versions": versions } })
}

const GONE: &str = "Withdrawn from Hive's list on 2026-12-30: Bad.";

#[tokio::test(flavor = "multi_thread")]
async fn the_list_is_answered_as_it_is_then_as_it_is_read() {
    let mut at = fixture().await;
    at.serves(2, &[entry_of(&zig("1.0.0"), json!({}))]);
    // The app's daily check: nobody asked to see it.
    at.state.read_plugin_list(&at.app, ListRead::Daily).await;
    at.next(|message| matches!(message, Control::PluginWithdrawals { .. }).then_some(()))
        .await;
    assert_eq!(at.state.server_store.lists().list().serial, 2);

    // Read a moment ago: only as it is.
    at.state.read_plugin_list(&at.app, ListRead::Opened).await;
    let list = at.list(|_| true).await;
    assert_eq!(
        (list.serial, list.old, list.problem.clone()),
        (2, false, None)
    );
    let zig = &list.plugins[0];
    assert_eq!((zig.id.as_str(), zig.installed.as_ref()), ("zig", None));

    at.serves(1, &[]);
    at.state.read_plugin_list(&at.app, ListRead::Again).await;
    let list = at.list(|list| list.problem.is_some()).await;
    let why = "The new list is older than the one Hive has (1, not 2), so it was not used.";
    assert_eq!(list.problem.unwrap().message, why);
    assert_eq!((list.serial, list.plugins.len()), (2, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_installs_a_plugin_and_its_server_and_a_withdrawal_stops_both() {
    let mut at = fixture().await;
    let first = entry_of(&zig("1.0.0"), json!({}));
    let list = at.reads(2, std::slice::from_ref(&first)).await;
    let done = at.install("zig", &list.plugins[0].shown).await;
    assert_eq!(
        (done.installed.as_deref(), done.failed),
        (Some("1.0.0"), None)
    );
    // Its server too, downloaded right after.
    assert_eq!(done.update, None);
    let lease = |at: &Fixture| at.state.server_store.lease("zig");
    assert_eq!(lease(&at).ok().unwrap().version(), "0.14.0");

    // A newer version of the plugin, with the same server.
    let newer = entry_of(&zig("1.1.0"), json!({}));
    let list = at.reads(3, &[newer]).await;
    let update = ListedUpdate {
        version: "1.1.0".into(),
        asks: Vec::new(),
        alone: false,
    };
    assert_eq!(list.plugins[0].update, Some(update));
    let done = at.install("zig", &list.plugins[0].shown).await;
    assert_eq!(done.installed.as_deref(), Some("1.1.0"));
    // The very same again: there is nothing to do.
    let done = at.install("zig", &list.plugins[0].shown).await;
    assert_eq!(
        (done.installed.as_deref(), done.update, done.failed),
        (Some("1.1.0"), None, None)
    );

    // Withdrawn by its server's version alone: that is refused, wherever it is asked.
    let list = at
        .reads(4, &[entry_of(&zig("1.1.0"), withdrawn(json!(["0.14.0"])))])
        .await;
    let page = &list.plugins[0];
    assert_eq!(
        (page.withdrawn.as_deref(), page.refused.as_deref()),
        (Some(GONE), Some(GONE))
    );
    assert_eq!(lease(&at).err(), Some(Missing::Refused(GONE.into())));
    let servers = at.state.server_store.all();
    let server = servers
        .iter()
        .find(|server| server.plugin == "zig")
        .unwrap();
    assert_eq!(
        (server.withdrawn.as_deref(), &server.offered),
        (Some(GONE), &None)
    );
    let refused = at.install("zig", &page.shown).await;
    assert_eq!(refused.failed.unwrap().message, GONE);

    // Then all of it: the plugin is off, and cannot be turned on.
    at.reads(5, &[entry_of(&zig("1.1.0"), withdrawn(json!("all")))])
        .await;
    let off = || async {
        let sent = at.state.plugins.lock().await;
        let zig = sent.catalog().find("zig").unwrap();
        (
            zig.info.withdrawn.clone(),
            zig.enabled().is_none(),
            zig.info.enabled,
        )
    };
    assert_eq!(off().await, (Some(GONE.into()), true, true));
    let enable = crate::daemon::plugins::Change::Enable("zig".into(), true);
    at.state.plugin_change(&at.app, enable).await;
    assert_eq!(off().await, (Some(GONE.into()), true, true));
    let told = at.state.withdrawals();
    let gone = Withdrawal {
        id: "zig".into(),
        versions: None,
        why: GONE.into(),
    };
    let withdrawals = vec![gone];
    assert_eq!(told, Control::PluginWithdrawals { withdrawals });

    // Removed, nothing of it is left, and the list has it no more.
    let remove = crate::daemon::plugins::Change::Remove("zig".into());
    at.state.plugin_change(&at.app, remove).await;
    crate::waiting::wait_for(|| !at.state.server_store.holds("zig")).await;
    let list = at
        .reads(6, &[entry_of(&zig("1.1.0"), withdrawn(json!("all")))])
        .await;
    assert_eq!(list.plugins, []);
    assert!(!at.dir.path().join("plugins/zig").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_installed_that_the_list_read_anew_does_not_say() {
    let mut at = fixture().await;
    let entry = entry_of(&zig("1.0.0"), json!({}));
    let list = at.reads(2, std::slice::from_ref(&entry)).await;
    let shown = list.plugins[0].shown.clone();
    let another = "Zig is not what its page showed any more: look at it again, then install it.";
    let mut theme = json!({"schema": 1, "api": "1.0", "id": "zig", "name": "Zig",
        "version": "1.0.0", "themes": ["themes/a.json"]});
    // An address no one answers at: this machine's own.
    let source = json!({"source": {"url": "https://127.0.0.1:1/zig", "tag": "v1",
        "commit": "0".repeat(40)}});
    let linux = {
        let mut manifest = zig("1.0.0");
        let get = &mut manifest["languages"][0]["server"]["get"];
        get.as_object_mut().unwrap().remove("darwin-arm64");
        manifest
    };
    let page = |entry: &Json| {
        let list = format!("signature\n{}", body(9, std::slice::from_ref(entry)));
        let list = List::read(list.as_bytes(), |_, _| Ok(())).unwrap();
        list.find("zig").unwrap().digest()
    };
    let (gone, linux) = (
        entry_of(&zig("1.0.0"), withdrawn(json!("all"))),
        entry_of(&linux, json!({})),
    );
    let mut newer = zig("1.0.0");
    newer["api"] = json!("1.99");
    let newer = entry_of(&newer, json!({}));
    for (serial, entry, shown, why) in [
        (
            3,
            entry_of(&zig("1.0.1"), json!({})),
            shown.clone(),
            another,
        ),
        (4, gone.clone(), page(&gone), GONE),
        (
            5,
            linux.clone(),
            page(&linux),
            "zls has no build for this computer",
        ),
        (6, newer.clone(), page(&newer), "It needs a newer Hive."),
    ] {
        at.serves(serial, &[entry]);
        at.state.install_listed(&at.app, "zig".into(), shown).await;
        crate::waiting::wait_for(|| {
            let installs = at.state.listing.installs();
            matches!(installs.get("zig"), Some(Some(failed)) if failed.message == why)
        })
        .await;
    }
    // Its repository cannot be reached.
    theme["name"] = json!("Zig");
    let theme = entry_of(&theme, source);
    let list = at.reads(7, &[theme]).await;
    let failed = at
        .install("zig", &list.plugins[0].shown)
        .await
        .failed
        .unwrap();
    assert_eq!(failed.kind, Kind::Other);
    // It left the list, or the list cannot be read.
    at.serves(8, &[]);
    at.state
        .install_listed(&at.app, "zig".into(), shown.clone())
        .await;
    let left = "zig is not in Hive's list any more.";
    crate::waiting::wait_for(|| {
        let installs = at.state.listing.installs();
        matches!(installs.get("zig"), Some(Some(failed)) if failed.message == left)
    })
    .await;
    at.reads(9, &[entry]).await;
    std::fs::remove_file(at.dir.path().join("served")).unwrap();
    let failed = at.install("zig", &shown).await.failed.unwrap();
    let why = "Hive could not check that Zig is still in its list. \
               Reading it ended before it was done.";
    assert_eq!(failed.message, why);
    // Nor by the server's own request, before the plugin is there.
    let why = at.state.server_store.install("zig").unwrap_err();
    assert_eq!(why, "No plugin \"zig\" has a server to download");
    assert!(!at.dir.path().join("plugins/zig").exists());
    let (installed, _) = Installed::load(&at.dir.path().join("plugins.json"));
    assert!(installed.plugins.is_empty());

    // One the list never had: said at once.
    at.state.install_listed(&at.app, "zag".into(), shown).await;
    assert_eq!(at.failed().await, "No plugin \"zag\" in Hive's list");
}

/// The files are the new version's all the same, so it is said apart from how the install ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_secret_an_update_cannot_delete_is_told() {
    let mut at = fixture().await;
    let dir = at.dir.path().to_owned();
    // A Keychain that deletes nothing.
    let program = dir.join("security");
    write_program(&program, "#!/bin/sh\necho locked >&2\nexit 1\n");
    let service = Arc::new(at.state.plugin_service(&program));
    at.state.plugin_hosts.serve(service);
    let mire = |version: &str| {
        let manifest = json!({"schema": 1, "api": "1.0", "id": "mire", "name": "Mire",
            "version": version, "layout": [{"hide": "panel.files"}]});
        entry_of(&manifest, json!({}))
    };
    let list = at.reads(2, &[mire("1.0.0")]).await;
    let done = at.install("mire", &list.plugins[0].shown).await;
    assert_eq!(done.installed.as_deref(), Some("1.0.0"));
    let file = dir.join("plugins.json");
    let (mut installed, _) = Installed::load(&file);
    let entry = installed.plugins.get_mut("mire").unwrap();
    entry.secrets.insert("token".into());
    installed.save(&file).unwrap();
    let list = at.reads(3, &[mire("1.1.0")]).await;
    let page = ("mire".to_owned(), list.plugins[0].shown.clone());
    at.state.install_listed(&at.app, page.0, page.1).await;
    let why = "mire is updated, but the Keychain still holds secrets it no longer declares: \
               token (the Keychain: locked)";
    assert_eq!(at.failed().await, why);
    let done = at.page(|page| !page.installing).await;
    assert_eq!(
        (done.installed.as_deref(), done.failed),
        (Some("1.1.0"), None)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_that_came_together_are_told_once() {
    let mut at = fixture().await;
    let (changes, changed) = mpsc::unbounded_channel();
    for change in [Changed::Reading, Changed::List, Changed::Reading] {
        changes.send(change).unwrap();
    }
    drop(changes);
    *at.state.listing.changed.lock().unwrap() = Some(changed);
    drive(at.state.clone()).await;
    let mut told = 0;
    while let Ok(frame) = at.told.try_recv() {
        let control = frame.to_control().unwrap();
        told += usize::from(matches!(control, Control::PluginWithdrawals { .. }));
    }
    assert_eq!(told, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_click_joins_the_first() {
    let mut at = fixture().await;
    let list = at.reads(2, &[entry_of(&zig("1.0.0"), json!({}))]).await;
    let shown = list.plugins[0].shown.clone();
    at.state.listing.installs().insert("zig".into(), None);
    at.state.install_listed(&at.app, "zig".into(), shown).await;
    // Told of nothing: the first one tells.
    while let Ok(frame) = at.told.try_recv() {
        let control = frame.to_control().unwrap();
        assert!(!matches!(control, Control::ListedPlugin { .. }));
    }
    assert_eq!(at.state.listing.installs()["zig"], None);
}

/// TypeScript comes with the app, archive and all: the one install that needs no list.
#[tokio::test(flavor = "multi_thread")]
async fn typescript_is_installed_from_the_app_when_the_list_cannot_be_read() {
    struct Signed;
    impl crate::servers::publisher::Publisher for Signed {
        fn check(&self, _: &Path, _: &str) -> Result<(), crate::servers::publisher::Unsigned> {
            Ok(())
        }
    }
    let carried = List::carried();
    let texts = |id: &str| {
        let text = &carried.find(id).unwrap().text;
        entry_of(&serde_json::from_str(text).unwrap(), json!({}))
    };
    let mut at = fixture_with(
        |_| {},
        |dir, config| {
            let pins = pins();
            let pin = pins.iter().find(|pin| pin.plugin == "typescript").unwrap();
            let app = dir.join("app");
            std::fs::create_dir(&app).unwrap();
            let archive = std::fs::File::create(app.join("typescript-darwin-arm64.tgz")).unwrap();
            let size = pin.get[&Platform::DarwinArm64].size;
            archive.set_len(size).unwrap();
            config.carried = app;
            config.publisher = Arc::new(Signed);
            // `unpack <folder> <archive> <format> <size> <sha256> <unpacked> <program>`.
            let script = UNPACK.replace("$7", "$8");
            write_program(&config.program, format!("#!/bin/sh\n{script}\n"));
        },
    )
    .await;
    let list = at.reads(2, &[texts("typescript"), texts("rust")]).await;
    std::fs::remove_file(at.dir.path().join("served")).unwrap();
    let shown = |id: &str| {
        let page = list.plugins.iter().find(|page| page.id == id);
        page.unwrap().shown.clone()
    };
    let failed = at.install("rust", &shown("rust")).await.failed.unwrap();
    let why = "Hive could not check that Rust is still in its list. ";
    assert!(failed.message.starts_with(why), "{failed:?}");
    let done = at.install("typescript", &shown("typescript")).await;
    assert_eq!((done.id.as_str(), done.failed), ("typescript", None));
    assert_eq!(
        (done.installed.as_deref(), done.update),
        (Some("7.1.2"), None)
    );

    // Once withdrawn, not even that.
    let mut gone = texts("typescript");
    let more = withdrawn(json!("all"));
    gone["withdrawn"] = more["withdrawn"].clone();
    let list = at.reads(3, &[gone]).await;
    assert_eq!(list.plugins[0].withdrawn.as_deref(), Some(GONE));
    std::fs::remove_file(at.dir.path().join("served")).unwrap();
    let failed = at
        .install("typescript", &list.plugins[0].shown)
        .await
        .failed;
    assert!(
        failed
            .unwrap()
            .message
            .starts_with("Hive could not check that ")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_service_reads_no_list_and_is_told_what_is_withdrawn() {
    let mut at = fixture_with(|state| state.plugins_dir = None, |_, _| {}).await;
    at.state.read_plugin_list(&at.app, ListRead::Again).await;
    assert_eq!(at.failed().await, REMOTE);
    at.state
        .install_listed(&at.app, "zig".into(), String::new())
        .await;
    assert_eq!(at.failed().await, REMOTE);

    let gone = || Withdrawal {
        id: "rust".into(),
        versions: Some(vec!["2026-12-21".into()]),
        why: GONE.into(),
    };
    at.state.withdrawn_there(vec![gone()]);
    // Each server is told again, so the one withdrawn stops.
    let told = at.next(|message| match message {
        Control::StoredServer { server } => Some(server).filter(|s| s.plugin == "rust"),
        _ => None,
    });
    assert_eq!(told.await.offered, None);
    let lists = at.state.server_store.lists().clone();
    let why = lists.withdrawn_server("rust", "2026-12-21");
    assert_eq!(why.as_deref(), Some(GONE));

    // The local one knows its own: an app tells it nothing.
    let local = fixture().await;
    local.state.withdrawn_there(vec![gone()]);
    let lists = local.state.server_store.lists();
    assert_eq!(lists.withdrawn_server("rust", "2026-12-21"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_is_told_what_is_withdrawn_before_its_plugins() {
    let mut at = fixture().await;
    at.state.send_plugins(&at.app).await;
    let first = at.next(Some).await;
    let withdrawals = Vec::new();
    assert_eq!(first, Control::PluginWithdrawals { withdrawals });
    // Its receiver taken by the first, a second drive ends at once.
    let again = tokio::time::timeout(Duration::from_secs(20), drive(at.state.clone()));
    assert!(again.await.is_ok());
}

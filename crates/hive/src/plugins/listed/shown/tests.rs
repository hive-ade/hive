use serde_json::{Value as Json, json};

use super::super::tests::{body, entry_of, zig};
use super::*;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const URL: &str = "https://github.com/x/dusk";
const HERE: Option<Platform> = Some(Platform::DarwinArm64);

/// `~/.hive` with the plugins the test writes.
struct Home {
    tmp: tempfile::TempDir,
    plugins: serde_json::Map<String, Json>,
    servers: BTreeMap<String, StoredServer>,
    installs: BTreeMap<String, Option<ServerFailure>>,
    platform: Option<Platform>,
    damaged: BTreeSet<String>,
    code: CodeSettings,
}

impl Home {
    fn new() -> Self {
        Self {
            tmp: tempfile::tempdir().unwrap(),
            plugins: serde_json::Map::new(),
            servers: BTreeMap::new(),
            installs: BTreeMap::new(),
            platform: HERE,
            damaged: BTreeSet::new(),
            code: CodeSettings::default(),
        }
    }

    /// The plugin of `manifest` is installed with `entry` in `plugins.json`.
    fn has(&mut self, manifest: &Json, mut entry: Json) {
        entry["enabled"] = json!(true);
        let id = manifest["id"].as_str().unwrap();
        let folder = self.tmp.path().join("plugins").join(id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("hive-plugin.json"), manifest.to_string()).unwrap();
        self.plugins.insert(id.into(), entry);
        let file = json!({ "plugins": self.plugins }).to_string();
        std::fs::write(self.tmp.path().join("plugins.json"), file).unwrap();
    }

    fn server(&mut self, plugin: &str, change: impl FnOnce(&mut StoredServer)) {
        let mut server = StoredServer {
            plugin: plugin.into(),
            name: "zls".into(),
            offered: None,
            installed: None,
            update: false,
            download: None,
            failed: None,
            left: 0,
            withdrawn: None,
        };
        change(&mut server);
        self.servers.insert(plugin.into(), server);
    }

    /// The pages of the list of `entries`.
    fn pages(&self, entries: &[Json]) -> Vec<ListedPlugin> {
        let at = |name: &str| self.tmp.path().join(name);
        let mut catalog = Catalog::read(&at("plugins"), &at("plugins.json"));
        let file = format!("signature\n{}", body(1, entries));
        let list = List::read(file.as_bytes(), |_, _| Ok(())).unwrap();
        catalog.set_withdrawn(&list);
        let (bin, home) = (at("bin"), at("home"));
        let here = Here {
            catalog: &catalog,
            servers: &self.servers,
            installs: &self.installs,
            platform: self.platform,
            damaged: &self.damaged,
            code: &self.code,
            path: bin.as_os_str(),
            home: Some(&home),
        };
        plugins(&list, &here)
    }

    fn page(&self, entry: Json) -> ListedPlugin {
        let mut pages = self.pages(&[entry]);
        assert_eq!(pages.len(), 1);
        pages.remove(0)
    }
}

fn version(version: &str, bytes: u64) -> Option<ServerVersion> {
    Some(ServerVersion {
        version: version.into(),
        bytes,
    })
}

/// A plugin of commands, whose files are in a repository.
fn dusk(version: &str, permissions: Json) -> Json {
    json!({"schema": 1, "api": "1.0", "id": "dusk", "name": "Dusk", "version": version,
        "description": "Night.", "authors": ["Ana"], "layout": [{"hide": "panel.files"}],
        "permissions": permissions})
}

fn at(tag: &str) -> Json {
    json!({"kind": "theme", "source": {"url": URL, "tag": tag, "commit": COMMIT}})
}

fn git(tag: &str, commit: &str) -> Json {
    json!({"kind": "git", "url": "https://github.com/x/dusk.git", "ref": tag, "commit": commit})
}

#[test]
fn a_page_says_what_its_manifest_does() {
    let home = Home::new();
    let page = home.page(entry_of(&zig("1.0.0"), json!({})));
    let expected = ListedPlugin {
        id: "zig".into(),
        name: "Zig".into(),
        version: "1.0.0".into(),
        description: "Zig files.".into(),
        authors: vec!["Ana".into()],
        kind: hive_protocol::plugin::list::ListedKind::Language,
        languages: vec!["zig".into()],
        bundled: false,
        notes: "New.".into(),
        added: "2026-12-01".into(),
        repository: None,
        tag: None,
        adds: "1 language".into(),
        asks: Vec::new(),
        server: Some(ListedServer {
            name: "zls".into(),
            license: Some("MIT".into()),
            home: Some("https://zigtools.org".into()),
            reads: true,
            offered: version("0.14.0", 10),
            platforms: vec!["darwin-arm64".into(), "linux-x64".into()],
            unpacked: 100,
            needs: Vec::new(),
            mac: None,
            setup: None,
        }),
        refused: None,
        withdrawn: None,
        installed: None,
        listed: false,
        damaged: false,
        update: None,
        installing: false,
        failed: None,
        shown: page.shown.clone(),
    };
    assert_eq!(page, expected);
    let asks = json!({"notify": true, "process": ["docker"]});
    let page = home.page(entry_of(&dusk("1.0.0", asks), at("v1")));
    assert_eq!(page.asks.len(), 2);
    let from = (page.repository.as_deref(), page.tag.as_deref());
    assert_eq!((from, page.server), ((Some(URL), Some("v1")), None));
}

#[test]
fn what_cannot_be_installed_here_says_why() {
    let mut home = Home::new();
    home.platform = Some(Platform::DarwinX64);
    let page = home.page(entry_of(&zig("1.0.0"), json!({})));
    let none = "zls has no build for this computer";
    assert_eq!(page.refused.as_deref(), Some(none));
    let server = page.server.unwrap();
    assert_eq!((server.offered, server.platforms.len()), (None, 2));
    assert_eq!(server.unpacked, 0);
    home.platform = None;
    let page = home.page(entry_of(&zig("1.0.0"), json!({})));
    assert_eq!(page.refused.as_deref(), Some(none));

    // One this Hive cannot read has little to show.
    let mut newer = zig("1.0.0");
    newer["api"] = json!("1.99");
    let page = home.page(entry_of(&newer, json!({})));
    assert_eq!(page.refused.as_deref(), Some("It needs a newer Hive"));
    assert_eq!((page.name.as_str(), page.version.as_str()), ("zig", ""));

    // Go comes with Hive, and its server with Go.
    let carried = List::carried();
    let go: Json = serde_json::from_str(&carried.find("go").unwrap().text).unwrap();
    let page = home.page(entry_of(&go, json!({})));
    let why = "Hive has no server of it to download";
    assert_eq!(page.refused.as_deref(), Some(why));
}

#[test]
fn an_update_says_what_it_asks_more() {
    let mut home = Home::new();
    let none = json!({});
    home.has(
        &dusk("1.0.0", none.clone()),
        json!({"from_list": true, "source": git("v1", COMMIT)}),
    );
    let update = |home: &Home, version: &str, asks: Json, tag: &str| {
        let page = home.page(entry_of(&dusk(version, asks), at(tag)));
        assert_eq!(page.installed.as_deref(), Some("1.0.0"));
        page.update
    };
    // The very one.
    assert_eq!(update(&home, "1.0.0", none.clone(), "v1"), None);
    let plain = |version: &str| {
        Some(ListedUpdate {
            version: version.into(),
            asks: Vec::new(),
            alone: false,
        })
    };
    assert_eq!(update(&home, "1.1.0", none.clone(), "v1"), plain("1.1.0"));
    // The list goes back, for what it installed.
    assert_eq!(update(&home, "0.9.0", none.clone(), "v1"), plain("0.9.0"));
    let more = update(&home, "1.1.0", json!({"notify": true}), "v1").unwrap();
    assert_eq!((more.asks.len(), more.alone), (1, true));

    // The user's own, from the same repository: only to a newer one.
    home.has(
        &dusk("1.0.0", none.clone()),
        json!({"source": git("v1", COMMIT)}),
    );
    assert_eq!(update(&home, "1.0.0", none.clone(), "v1"), None);
    assert_eq!(update(&home, "0.9.0", none.clone(), "v1"), None);
    assert_eq!(update(&home, "1.1.0", none.clone(), "v1"), plain("1.1.0"));

    // From anywhere else it is not the list's.
    let folder = json!({"source": {"kind": "folder", "path": "/x"}});
    home.has(&dusk("1.0.0", none.clone()), folder);
    let page = home.page(entry_of(&dusk("1.1.0", none), at("v1")));
    assert_eq!((page.installed, page.update), (None, None));
}

#[test]
fn one_the_list_installed_is_its_entrys_whatever_address_that_has_since() {
    let mut home = Home::new();
    let none = json!({});
    let from = json!({"from_list": true, "source": git("v1", COMMIT)});
    home.has(&dusk("1.0.0", none.clone()), from);
    let moved = |version: &str, gone: Json| {
        let mut entry = entry_of(&dusk(version, none.clone()), at("v2"));
        entry["source"]["url"] = json!("https://gitlab.com/y/dusk");
        entry["withdrawn"] = gone;
        home.page(entry)
    };
    let gone = |versions: Json| {
        let day = "2026-12-30";
        json!({"date": day, "reason": "Bad.", "versions": versions})
    };
    let why = Some("Withdrawn from Hive's list on 2026-12-30: Bad.");
    let page = moved("1.0.0", gone(json!("all")));
    assert_eq!(
        (page.withdrawn.as_deref(), page.refused.as_deref()),
        (why, why)
    );
    assert_eq!(
        (page.installed.as_deref(), page.listed),
        (Some("1.0.0"), true)
    );
    // Its next version is at the new address: asked about, though it asks for nothing more.
    let page = moved("1.1.0", gone(json!(["1.0.0"])));
    assert_eq!((page.withdrawn.as_deref(), page.refused), (why, None));
    let update = page.update.unwrap();
    assert_eq!((update.version.as_str(), update.alone), ("1.1.0", true));
    assert_eq!(update.asks, Vec::<String>::new());
}

#[test]
fn a_server_that_only_read_and_no_longer_does_updates_alone() {
    let mut home = Home::new();
    home.has(&zig("1.0.0"), json!({"source": {"kind": "list"}}));
    home.server("zig", |server| server.installed = version("0.14.0", 1));
    let update = |home: &Home, manifest: &Json| home.page(entry_of(manifest, json!({}))).update;
    assert_eq!(update(&home, &zig("1.0.0")), None);
    let mut more = zig("1.1.0");
    assert!(!update(&home, &more).unwrap().alone);
    more["languages"][0]["server"]["access"] = json!("project");
    let more = update(&home, &more).unwrap();
    assert_eq!((more.asks.len(), more.alone), (0, true));
    // Only its server is another, or not there.
    home.server("zig", |server| {
        server.installed = version("0.13.0", 1);
        server.update = true;
    });
    assert_eq!(update(&home, &zig("1.0.0")).unwrap().version, "1.0.0");
    home.server("zig", |_| {});
    assert!(update(&home, &zig("1.0.0")).is_some());
}

#[test]
fn one_of_hives_own_is_its_server() {
    let carried = List::carried();
    let rust: Json = serde_json::from_str(&carried.find("rust").unwrap().text).unwrap();
    let entry = || entry_of(&rust, json!({}));
    let mut home = Home::new();
    let page = home.page(entry());
    assert_eq!(
        (page.installed, page.update, page.refused),
        (None, None, None)
    );
    home.server("rust", |server| server.installed = version("2026-12-14", 1));
    let page = home.page(entry());
    assert_eq!(
        (page.installed.as_deref(), page.update),
        (Some("2026-12-14"), None)
    );
    home.server("rust", |server| {
        server.installed = version("2026-12-14", 1);
        server.update = true;
    });
    assert_eq!(home.page(entry()).update.unwrap().version, "2026-12-21");

    // An entry for another Hive: this one offers what it carries, unless that was withdrawn.
    let other = |more: Json| {
        let mut other = rust.clone();
        other["languages"][0]["files"] = json!(["*.rs", "*.toml"]);
        other["languages"][0]["server"]["version"] = json!("2027-01-04");
        home.page(entry_of(&other, more))
    };
    let page = other(json!({}));
    assert_eq!((page.refused, page.notes.as_str()), (None, ""));
    let offered = page.server.unwrap().offered.unwrap();
    assert_eq!(
        (offered.version.as_str(), page.update.unwrap().version),
        ("2026-12-21", "2026-12-21".to_owned())
    );
    let gone = |version: &str| {
        let more =
            json!({"withdrawn": {"date": "2026-12-30", "reason": "Bad.", "versions": [version]}});
        other(more).refused
    };
    assert_eq!(gone("2027-01-04"), None);
    let why = "Withdrawn from Hive's list on 2026-12-30: Bad.";
    assert_eq!(gone("2026-12-21").as_deref(), Some(why));
}

#[test]
fn an_install_shows_until_its_server_is_there() {
    let entry = || entry_of(&zig("1.0.0"), json!({}));
    let failed = |message: &str| {
        crate::servers::failure(hive_protocol::servers::ServerFailureKind::Disk, message)
    };
    let mut home = Home::new();
    home.installs.insert("zig".into(), None);
    let page = home.page(entry());
    assert_eq!((page.installing, page.failed), (true, None));
    home.installs.clear();
    home.server("zig", |server| {
        server.download = Some(hive_protocol::servers::ServerDownload {
            received: 1,
            size: 2,
        });
    });
    assert!(home.page(entry()).installing);
    home.server("zig", |server| server.failed = Some(failed("server")));
    let page = home.page(entry());
    assert_eq!(
        (page.installing, page.failed),
        (false, Some(failed("server")))
    );
    home.installs.insert("zig".into(), Some(failed("plugin")));
    assert_eq!(home.page(entry()).failed, Some(failed("plugin")));
    // Tried again, from here or from the editor: how the last one ended is no news.
    home.server("zig", |server| {
        server.failed = Some(failed("server"));
        server.download = Some(hive_protocol::servers::ServerDownload {
            received: 1,
            size: 2,
        });
    });
    let page = home.page(entry());
    assert_eq!((page.installing, page.failed), (true, None));
    home.server("zig", |server| server.failed = Some(failed("server")));
    home.installs.insert("zig".into(), None);
    let page = home.page(entry());
    assert_eq!((page.installing, page.failed), (true, None));
}

#[test]
fn a_withdrawn_one_shows_only_while_it_is_installed() {
    let gone = |versions: Json| {
        let day = "2026-12-30";
        json!({"withdrawn": {"date": day, "reason": "Bad.", "versions": versions}})
    };
    let why = "Withdrawn from Hive's list on 2026-12-30: Bad.";
    let mut home = Home::new();
    let all = || entry_of(&zig("1.0.0"), gone(json!("all")));
    assert_eq!(home.pages(&[all()]), []);
    // An older version was: the one offered is right.
    let page = home.page(entry_of(&zig("1.1.0"), gone(json!(["1.0.0"]))));
    assert_eq!((page.withdrawn, page.refused), (None, None));

    home.has(&zig("1.0.0"), json!({"source": {"kind": "list"}}));
    let page = home.page(all());
    assert_eq!(
        (page.withdrawn.as_deref(), page.refused.as_deref()),
        (Some(why), Some(why))
    );
    assert_eq!(
        (page.installed.as_deref(), page.update),
        (Some("1.0.0"), None)
    );
    // The one installed was, the one offered was not: it can be updated.
    let page = home.page(entry_of(&zig("1.1.0"), gone(json!(["1.0.0"]))));
    assert_eq!((page.withdrawn.as_deref(), page.refused), (Some(why), None));
    assert_eq!(page.update.unwrap().version, "1.1.0");
    // One whose manifest this Hive cannot read is withdrawn all the same.
    let mut unread = all();
    unread["manifest"] = json!("{}");
    let page = home.page(unread);
    assert_eq!(page.withdrawn.as_deref(), Some(why));
}

/// The whole of a full list fits a frame of the protocol, everything of it installed.
#[test]
fn a_full_list_fits_a_message() {
    let letter = |n: usize| char::from(b"abcdefghkmnopqrtuwxyz23467"[n % 26]);
    let entry = |n: usize| {
        let mut manifest = dusk(
            "1.0.0",
            json!({"network": ["api.example.com"], "notify": true}),
        );
        let id = format!("{}{}x", letter(n / 26), letter(n));
        manifest["id"] = json!(id);
        manifest["name"] = json!(id);
        manifest["description"] = json!("d".repeat(300));
        entry_of(&manifest, at("v1"))
    };
    let entries: Vec<_> = (0..super::super::ENTRIES).map(entry).collect();
    let list = hive_protocol::plugin::list::PluginList {
        serial: 1,
        made: "2026-12-30".into(),
        old: false,
        reading: false,
        problem: None,
        plugins: Home::new().pages(&entries),
    };
    assert_eq!(list.plugins.len(), super::super::ENTRIES);
    assert!(list.plugins.is_sorted_by(|a, b| a.id < b.id));
    let message = hive_protocol::Control::PluginList { list };
    let bytes = serde_json::to_vec(&message).unwrap().len();
    assert!(bytes < hive_protocol::MAX_PAYLOAD / 4, "{bytes}");
}

#[test]
fn the_kinds_of_computer_have_the_lists_names() {
    for platform in [
        Platform::DarwinArm64,
        Platform::DarwinX64,
        Platform::LinuxArm64,
        Platform::LinuxX64,
    ] {
        let name = serde_json::to_value(platform).unwrap();
        assert_eq!(name, json!(platform.name()));
    }
}

/// The page of Hive's own language `id`, as it is in the list Hive came with.
fn own(home: &Home, id: &str) -> ListedPlugin {
    let carried = List::carried();
    let manifest: Json = serde_json::from_str(&carried.find(id).unwrap().text).unwrap();
    home.page(entry_of(&manifest, json!({})))
}

#[cfg(unix)]
#[test]
fn a_page_says_what_this_computer_has_already() {
    let mut home = Home::new();
    let program = |name: &str| {
        let path = home.tmp.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::program::write_program(&path, "#!/bin/sh\n");
        path.to_str().unwrap().to_owned()
    };
    let rust = own(&home, "rust");
    assert!(rust.bundled && rust.languages == ["rust"]);
    let server = rust.server.unwrap();
    assert_eq!((server.mac, server.setup), (None, None));
    assert!(!server.needs.is_empty() && server.needs.iter().all(|need| !need.found));

    let (needed, analyzer) = (&server.needs[0].program, "rust-analyzer");
    program(&format!("bin/{needed}"));
    let path = program(&format!("bin/{analyzer}"));
    let server = own(&home, "rust").server.unwrap();
    let mut mac = ListedMac {
        name: analyzer.into(),
        path,
        version: None,
        settings: false,
    };
    assert!(server.needs[0].found && server.needs[0].url.starts_with("https://"));
    assert_eq!(server.mac, Some(mac.clone()));
    // The settings' own first.
    mac.path = program("mine");
    mac.name = "mine".into();
    mac.settings = true;
    let entry = json!({"language": "rust", "files": ["*.rs"], "program": mac.path});
    home.code.servers = vec![serde_json::from_value(entry).unwrap()];
    assert_eq!(own(&home, "rust").server.unwrap().mac, Some(mac));

    // Hive downloads no server for Go: a command to copy.
    let server = own(&home, "go").server.unwrap();
    let setup = server.setup.unwrap();
    assert!(setup.starts_with("go install "), "{setup}");
    assert_eq!((server.offered, server.unpacked), (None, 0));
}

#[test]
fn a_page_says_who_installed_it_and_when_it_is_not_all_there() {
    let mut home = Home::new();
    let page = |home: &Home| {
        let page = home.page(entry_of(&zig("1.0.0"), json!({})));
        (page.installed.is_some(), page.listed, page.damaged)
    };
    assert_eq!(page(&home), (false, false, false));
    home.has(&zig("1.0.0"), json!({"source": {"kind": "list"}}));
    assert_eq!(page(&home), (true, true, false));
    // Its server's program is not there.
    home.damaged.insert("zig".into());
    assert_eq!(page(&home), (true, true, true));
    home.damaged.clear();
    // Its folder cannot be read.
    let manifest = home.tmp.path().join("plugins/zig/hive-plugin.json");
    std::fs::write(manifest, "{").unwrap();
    assert_eq!(page(&home), (true, true, true));

    // The user's own, from the same address.
    let of = json!({"source": git("v1", COMMIT)});
    home.has(&dusk("1.0.0", json!({})), of);
    let dusk = home.page(entry_of(&dusk("1.0.0", json!({})), at("v1")));
    assert_eq!((dusk.installed.is_some(), dusk.listed), (true, false));
}

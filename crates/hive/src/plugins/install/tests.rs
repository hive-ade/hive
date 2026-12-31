use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use hive_protocol::plugin::Permissions;
use serde_json::{Value as Json, json};

use super::super::listed::List;
use super::*;

/// No `hive-plugins` there: the code is not checked, as `hive plugin check` without it.
const NO_CHECKER: &str = "/nonexistent/hive-plugins";

/// A grammar the service accepts (31.2b).
const GRAMMAR: &str = r#"{"name": "Hivetest", "files": ["*.hivetest"], "states": {"start": [{"match": "model", "token": "keyword"}]}}"#;

/// A valid manifest of `id` at `version` with `extra`'s keys on top.
fn manifest_text(id: &str, version: &str, extra: &Json) -> String {
    let mut base = json!({"schema": 1, "api": "1.0", "id": id, "name": "Dusk", "version": version});
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base.to_string()
}

/// Writes `files` (relative path → content) under `dir`.
fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// A plugin folder of `id` at `version` asking `permissions`, with a grammar, a README and a
/// file it does not declare.
fn plugin(dir: &Path, id: &str, version: &str, permissions: Json) {
    let extra = json!({"grammars": ["grammars/prisma.json"], "permissions": permissions});
    write(
        dir,
        &[
            (manifest::FILE, &manifest_text(id, version, &extra)),
            ("grammars/prisma.json", GRAMMAR),
            ("README.md", "# Dusk"),
            ("notes.txt", "not declared"),
        ],
    );
}

/// `~/.hive` in a temporary folder: the plugins folder, `plugins.json` and the data folder.
struct Home {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    dir: PathBuf,
    file: PathBuf,
    data: PathBuf,
}

fn home() -> Home {
    let tmp = tempfile::tempdir().unwrap();
    let root = crate::paths::canonical(tmp.path()).unwrap();
    let dir = root.join("hive/plugins");
    fs::create_dir_all(&dir).unwrap();
    Home {
        file: root.join("hive/plugins.json"),
        data: root.join("hive/plugins-data"),
        dir,
        root,
        _tmp: tmp,
    }
}

fn none(_: &str) -> Option<Before> {
    None
}

fn texts(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

/// What is in `dir`, relative, sorted (folders too).
fn listed(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_owned()];
    while let Some(at) = pending.pop() {
        for entry in fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            found.push(
                path.strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
            if path.is_dir() {
                pending.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The review of the folder `folder`.
fn review_folder(
    home: &Home,
    folder: &Path,
    before: &dyn Fn(&str) -> Option<Before>,
    n: u64,
) -> (PluginReview, Option<Pending>) {
    let from = PluginFrom::Folder {
        path: folder.to_string_lossy().into_owned(),
    };
    review(
        &home.dir,
        &home.file,
        &from,
        before,
        (n, Path::new(NO_CHECKER)),
        &System { env: &[] },
    )
    .unwrap()
}

#[test]
fn only_https_urls_without_credentials_are_fetched() {
    for good in [
        "https://github.com/hive-ade/dusk",
        "https://example.com:8443/dusk.git",
        "https://[::1]/x",
    ] {
        assert_eq!(git_url(good), Ok(()), "{good}");
    }
    let long = format!("https://example.com/{}", "a".repeat(URL_LIMIT));
    for (bad, why) in [
        ("http://example.com/dusk", "only https://"),
        ("ssh://example.com/dusk", "only https://"),
        ("git@github.com:a/b.git", "only https://"),
        ("file:///tmp/dusk", "only https://"),
        ("ext::sh -c x", "only https://"),
        ("-uhttps://x/y", "only https://"),
        ("HTTPS://example.com/dusk", "only https://"),
        ("https://user:pw@example.com/dusk", "user name or password"),
        ("https://token@example.com/dusk", "user name or password"),
        ("https:///dusk", "not a host name"),
        ("https://", "not a host name"),
        ("https://exa_mple.com/dusk", "not a host name"),
        ("https://example.com/a b", "no spaces"),
        ("https://example.com/a\nb", "no spaces"),
        ("https://example.com\\@evil/x", "no spaces"),
        (long.as_str(), "longer than 512"),
    ] {
        let refused = git_url(bad).unwrap_err();
        assert!(refused.contains(why), "{bad}: {refused}");
    }
    // At the limit.
    let at = format!("https://e.co/{}", "a".repeat(URL_LIMIT - 13));
    assert_eq!(at.len(), URL_LIMIT);
    assert_eq!(git_url(&at), Ok(()));
}

#[test]
fn tags_git_may_be_asked_for() {
    for good in [
        "v1.2.3",
        "release_2",
        "a",
        "v1.0.0-rc.1",
        "team/v1",
        &"a".repeat(REF_LIMIT),
    ] {
        assert!(is_tag(good), "{good}");
    }
    for bad in [
        "",
        "-v1",
        ".v1",
        "/v1",
        "v1..2",
        "a//b",
        "v1/",
        "v1.",
        "v1.lock",
        "v 1",
        "v1:2",
        "v1~1",
        "v1^",
        "v1@{0}",
        &"a".repeat(REF_LIMIT + 1),
    ] {
        assert!(!is_tag(bad), "{bad}");
    }
}

#[test]
fn git_runs_with_separate_arguments_and_only_https() {
    let into = Path::new("/h/.hive/plugins/.fetch-1");
    let args = clone_args("https://example.com/dusk", "v1.2.0", into);
    let expected: Vec<OsString> = [
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "clone",
        "--depth",
        "1",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-checkout",
        "--branch",
        "v1.2.0",
        "--",
        "https://example.com/dusk",
        "/h/.hive/plugins/.fetch-1",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    assert_eq!(args, expected);
    let local: Vec<OsString> = [
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "rev-parse",
        "HEAD",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    assert_eq!(local_args(&["rev-parse", "HEAD"]), local);
    let list = list_args("https://example.com/dusk");
    let expected: Vec<OsString> = [
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "ls-remote",
        "--tags",
        "--refs",
        "--",
        "https://example.com/dusk",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    assert_eq!(list, expected);
}

#[test]
fn the_highest_stable_version_tag_is_picked() {
    let listed = "\
a1\trefs/tags/v1.2.0
a2\trefs/tags/v1.10.0
a3\trefs/tags/v2.0.0-rc.1
a4\trefs/tags/v0.9.9
a5\trefs/tags/release
a6\trefs/tags/v1.2
a7\trefs/heads/v9.9.9
a8\trefs/tags/1.11.0
a9\trefs/tags/v01.0.0
no tab here
";
    assert_eq!(latest(listed).as_deref(), Some("v1.10.0"));
    assert_eq!(latest(""), None);
    assert_eq!(latest("a\trefs/tags/release\n"), None);
    assert_eq!(tag_version("v1.2.3"), Some((1, 2, 3)));
    assert_eq!(tag_version("1.2.3"), None);
    assert_eq!(tag_version("v1.2.3-rc.1"), None);
    assert_eq!(rank("10.0.7"), Some(((10, 0, 7), true)));
    assert_eq!(rank("2.0.0-rc.1"), Some(((2, 0, 0), false)));
    // A release comes after its pre-releases, which come after the release before.
    assert!(rank("2.0.0") > rank("2.0.0-rc.1"));
    assert!(rank("2.0.0-rc.1") > rank("1.99.0"));
    assert_eq!(rank("1.2"), None);
    // Ordered by number, not by text.
    assert!(tag_version("v1.10.0") > tag_version("v1.9.0"));
    assert!(tag_version("v2.0.0") > tag_version("v1.99.99"));
    assert!(tag_version("v1.0.1") > tag_version("v1.0.0"));
}

#[test]
fn permissions_add_and_take_away() {
    let a = Permissions {
        files: true,
        network: texts(&["a.com", "b.com"]),
        process: texts(&["docker"]),
        agents: true,
        notify: false,
    };
    let b = Permissions {
        files: true,
        network: texts(&["b.com", "c.com"]),
        process: Vec::new(),
        agents: false,
        notify: true,
    };
    let a_only = Permissions {
        files: false,
        network: texts(&["a.com"]),
        process: texts(&["docker"]),
        agents: true,
        notify: false,
    };
    assert_eq!(minus(&a, &b), a_only);
    assert_eq!(minus(&a, &a), Permissions::default());
    let both = Permissions {
        files: true,
        network: texts(&["a.com", "b.com", "c.com"]),
        process: texts(&["docker"]),
        agents: true,
        notify: true,
    };
    assert_eq!(union(&a, &b), both);
    assert_eq!(
        union(&Permissions::default(), &Permissions::default()),
        Permissions::default()
    );
}

#[test]
fn a_folder_is_reviewed_then_installed_with_its_declared_files_only() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(
        &source,
        "dusk",
        "1.0.0",
        json!({"process": ["docker"], "notify": true}),
    );
    let (shown, pending) = review_folder(&home, &source, &none, 7);
    let pending = pending.unwrap();
    assert_eq!(shown.review, 7);
    assert_eq!(
        (
            shown.id.as_str(),
            shown.name.as_str(),
            shown.version.as_str()
        ),
        ("dusk", "Dusk", "1.0.0")
    );
    assert_eq!(shown.adds, "1 grammar");
    assert_eq!(
        shown.asks,
        texts(&[
            "Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can",
            "Show notifications"
        ])
    );
    assert_eq!(shown.problems, Vec::<String>::new());
    assert_eq!(shown.update, None);
    let path = source.to_string_lossy().into_owned();
    assert_eq!(shown.source, PluginSource::Folder { path });
    // Nothing installed yet: a hidden copy, which the catalog skips.
    let staged = pending.staged.clone().unwrap();
    assert!(
        staged
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".install-")
    );
    assert_eq!(
        listed(&staged),
        texts(&[
            "README.md",
            "grammars",
            "grammars/prisma.json",
            "hive-plugin.json"
        ])
    );
    assert!(!home.file.exists());
    assert_eq!(pending.newly, pending.asked);
    confirm(&home.dir, &home.file, &pending).unwrap();
    assert!(!staged.exists());
    let installed = home.dir.join("dusk");
    assert_eq!(
        listed(&installed),
        texts(&[
            "README.md",
            "grammars",
            "grammars/prisma.json",
            "hive-plugin.json"
        ])
    );
    let (read, problems) = Installed::load(&home.file);
    assert_eq!(problems, Vec::<String>::new());
    let entry = &read.plugins["dusk"];
    assert!(entry.enabled);
    assert_eq!(entry.granted, pending.asked);
    // The catalog reads it as usable, switched on and granted.
    let catalog = super::super::Catalog::read(&home.dir, &home.file);
    let info = &catalog.plugins()[0].info;
    assert!(info.usable && info.enabled);
    assert_eq!(info.granted.process, texts(&["docker"]));
}

#[cfg(unix)]
#[test]
fn the_copy_and_plugins_json_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let (_, pending) = review_folder(&home, &source, &none, 1);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&home.dir.join("dusk")), 0o700);
    assert_eq!(mode(&home.dir.join("dusk/grammars")), 0o700);
    assert_eq!(mode(&home.dir.join("dusk/hive-plugin.json")), 0o600);
    assert_eq!(mode(&home.file), 0o600);
}

#[test]
fn an_update_shows_what_it_asks_more_and_keeps_what_the_user_revoked() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(
        &source,
        "dusk",
        "1.0.0",
        json!({"process": ["docker"], "notify": true}),
    );
    let (_, pending) = review_folder(&home, &source, &none, 1);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    // The user revokes notify and switches it off.
    let asked = Permissions {
        process: texts(&["docker"]),
        notify: true,
        ..Permissions::default()
    };
    grant(&home.file, "dusk", &asked, PluginPermission::Notify, false).unwrap();
    enable(&home.file, "dusk", false).unwrap();
    // 1.1.0 asks for kubectl too and no longer for docker.
    plugin(
        &source,
        "dusk",
        "1.1.0",
        json!({"process": ["kubectl"], "notify": true}),
    );
    let before = |id: &str| {
        (id == "dusk").then(|| Before {
            version: "1.0.0".into(),
            asked: asked.clone(),
        })
    };
    let (shown, pending) = review_folder(&home, &source, &before, 2);
    let change = shown.update.clone().unwrap();
    assert_eq!(change.version, "1.0.0");
    assert_eq!(
        change.asks,
        texts(&[
            "Run kubectl with any arguments: kubectl runs any program or code it is given, so the plugin can do anything you can"
        ])
    );
    assert_eq!(
        change.drops,
        texts(&[
            "Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can"
        ])
    );
    assert_eq!(
        shown.asks,
        texts(&[
            "Run kubectl with any arguments: kubectl runs any program or code it is given, so the plugin can do anything you can",
            "Show notifications"
        ])
    );
    let pending = pending.unwrap();
    confirm(&home.dir, &home.file, &pending).unwrap();
    let (read, _) = Installed::load(&home.file);
    let entry = &read.plugins["dusk"];
    // Kubectl granted (approved in the dialog), notify still revoked, still off.
    assert!(!entry.enabled);
    let kept = Permissions {
        process: texts(&["kubectl"]),
        ..Permissions::default()
    };
    assert_eq!(entry.granted, kept);
    let text = fs::read_to_string(home.dir.join("dusk").join(manifest::FILE)).unwrap();
    assert!(text.contains("1.1.0"));
    // Nothing hidden left.
    assert_eq!(
        listed(&home.dir)
            .iter()
            .filter(|n| n.starts_with('.'))
            .count(),
        0
    );
}

#[test]
fn an_installed_plugin_the_catalog_lost_is_compared_with_its_grants() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({"notify": true}));
    let (_, pending) = review_folder(&home, &source, &none, 1);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    plugin(
        &source,
        "dusk",
        "1.1.0",
        json!({"notify": true, "agents": "read"}),
    );
    let (shown, pending) = review_folder(&home, &source, &none, 2);
    let change = shown.update.unwrap();
    assert_eq!(change.version, "");
    assert_eq!(
        change.asks,
        texts(&["See your agents' states, titles and activity"])
    );
    assert_eq!(change.drops, Vec::<String>::new());
    assert!(pending.unwrap().newly.agents);
}

#[test]
fn a_plugin_with_problems_is_shown_but_never_copied() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    fs::remove_file(source.join("grammars/prisma.json")).unwrap();
    let (shown, pending) = review_folder(&home, &source, &none, 1);
    assert_eq!(pending, None);
    assert_eq!(shown.problems.len(), 1, "{:?}", shown.problems);
    assert!(shown.problems[0].contains("grammars/prisma.json"));
    assert_eq!(listed(&home.dir), Vec::<String>::new());
    // A manifest whose id is not an id: shown with its problem, nothing copied.
    let bad = home.root.join("src").join("bad");
    write(
        &bad,
        &[(manifest::FILE, &manifest_text("Bad", "1.0.0", &json!({})))],
    );
    let (shown, pending) = review_folder(&home, &bad, &none, 2);
    assert_eq!(pending, None);
    assert!(!shown.problems.is_empty());
    assert_eq!(listed(&home.dir), Vec::<String>::new());
    // No manifest at all: not a plugin.
    let empty = home.root.join("src").join("empty");
    fs::create_dir_all(&empty).unwrap();
    let from = PluginFrom::Folder {
        path: empty.to_string_lossy().into_owned(),
    };
    let refused = review(
        &home.dir,
        &home.file,
        &from,
        &none,
        (3, Path::new(NO_CHECKER)),
        &System { env: &[] },
    )
    .unwrap_err();
    assert_eq!(refused, "Not a plugin: hive-plugin.json: there is none");
    // A relative or missing folder.
    for path in ["dusk", "/no/such/folder"] {
        let from = PluginFrom::Folder { path: path.into() };
        let refused = review(
            &home.dir,
            &home.file,
            &from,
            &none,
            (4, Path::new(NO_CHECKER)),
            &System { env: &[] },
        )
        .unwrap_err();
        assert!(refused.starts_with(path), "{refused}");
    }
}

#[test]
fn an_id_installed_from_elsewhere_is_taken() {
    let home = home();
    let first = home.root.join("src").join("one");
    let second = home.root.join("src").join("two");
    plugin(&first, "dusk", "1.0.0", json!({}));
    plugin(&second, "dusk", "1.0.0", json!({}));
    let (_, pending) = review_folder(&home, &first, &none, 1);
    let pending_first = pending.unwrap();
    // A second review of another folder, kept before the first is confirmed.
    let (_, pending) = review_folder(&home, &second, &none, 2);
    let pending_second = pending.unwrap();
    confirm(&home.dir, &home.file, &pending_first).unwrap();
    // Confirmed after: refused, its copy dropped.
    let refused = confirm(&home.dir, &home.file, &pending_second).unwrap_err();
    assert!(refused.contains("already installed from"), "{refused}");
    assert!(!pending_second.staged.unwrap().exists());
    // Reviewed now: a problem.
    let (shown, pending) = review_folder(&home, &second, &none, 3);
    assert_eq!(pending, None);
    assert!(shown.problems[0].contains("already installed from"));
}

#[test]
fn a_dev_plugin_is_loaded_in_place_and_never_deleted() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({"notify": true}));
    let folder = source.to_string_lossy().into_owned();
    let (shown, pending) = review_dev(
        &home.dir,
        &home.file,
        &folder,
        &none,
        (1, Path::new(NO_CHECKER)),
    )
    .unwrap();
    let pending = pending.unwrap();
    assert_eq!(
        shown.source,
        PluginSource::Dev {
            path: folder.clone()
        }
    );
    assert_eq!(pending.staged, None);
    assert_eq!(listed(&home.dir), Vec::<String>::new());
    confirm(&home.dir, &home.file, &pending).unwrap();
    let (read, _) = Installed::load(&home.file);
    assert_eq!(
        read.plugins["dusk"].source,
        PluginSource::Dev {
            path: folder.clone()
        }
    );
    assert!(read.plugins["dusk"].granted.notify);
    // A folder of the same id copied into ~/.hive/plugins by hand is not the dev plugin's.
    write(&home.dir.join("dusk"), &[(manifest::FILE, "{}")]);
    remove(&home.dir, &home.file, &home.data, "dusk").unwrap();
    assert!(source.join(manifest::FILE).exists());
    assert!(home.dir.join("dusk").join(manifest::FILE).exists());
    assert!(Installed::load(&home.file).0.plugins.is_empty());
    let refused = review_dev(
        &home.dir,
        &home.file,
        "relative",
        &none,
        (2, Path::new(NO_CHECKER)),
    )
    .unwrap_err();
    assert!(refused.contains("not an absolute folder"));
}

#[test]
fn removing_takes_the_folder_the_data_and_the_entry() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let (_, pending) = review_folder(&home, &source, &none, 1);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    write(&home.data.join("dusk"), &[("store.json", "{}")]);
    write(&home.data.join("other"), &[("store.json", "{}")]);
    remove(&home.dir, &home.file, &home.data, "dusk").unwrap();
    assert_eq!(listed(&home.dir), Vec::<String>::new());
    assert!(!home.data.join("dusk").exists());
    assert!(home.data.join("other").exists());
    assert!(Installed::load(&home.file).0.plugins.is_empty());
    assert_eq!(
        remove(&home.dir, &home.file, &home.data, "dusk"),
        Err("No plugin dusk".into())
    );
    // Never a path.
    let refused = remove(&home.dir, &home.file, &home.data, "../hive").unwrap_err();
    assert!(refused.contains("not a plugin's id"));
    // A folder copied by hand, with no entry: removed, plugins.json not written.
    write(&home.dir.join("byhand"), &[(manifest::FILE, "{}")]);
    let before = fs::read(&home.file).unwrap();
    remove(&home.dir, &home.file, &home.data, "byhand").unwrap();
    assert!(!home.dir.join("byhand").exists());
    assert_eq!(fs::read(&home.file).unwrap(), before);
}

/// A plugin folder of `id` at `version` declaring the secrets `keys` and a setting `size`.
fn with_secrets(dir: &Path, id: &str, version: &str, keys: &[&str]) {
    let mut settings = vec![json!({"key": "size", "type": "boolean", "label": "Size"})];
    let secret = |key: &&str| json!({"key": key, "type": "secret", "label": "Secret"});
    settings.extend(keys.iter().map(secret));
    let extra = json!({ "settings": settings });
    write(
        dir,
        &[(manifest::FILE, &manifest_text(id, version, &extra))],
    );
}

/// The keys of the secrets `plugins.json` records for `id`.
fn recorded(home: &Home, id: &str) -> Vec<String> {
    let (read, _) = Installed::load(&home.file);
    read.plugins[id].secrets.iter().cloned().collect()
}

#[test]
fn the_secrets_a_plugin_declares_are_recorded_until_it_is_removed() {
    // R32.5.13: what Hive deletes from the Keychain is what it recorded, never only what the
    // manifest says at that moment.
    let home = home();
    let source = home.root.join("src").join("dusk");
    with_secrets(&source, "dusk", "1.0.0", &["token", "old"]);
    let (_, pending) = review_folder(&home, &source, &none, 1);
    let pending = pending.unwrap();
    assert_eq!(
        pending.secrets,
        BTreeSet::from(["old".into(), "token".into()])
    );
    // A new plugin has nothing to drop.
    assert_eq!(
        confirm(&home.dir, &home.file, &pending),
        Ok(BTreeSet::new())
    );
    assert_eq!(recorded(&home, "dusk"), ["old", "token"]);
    // 1.1.0 no longer declares `old` and declares `key`: `old` is given back to delete, and
    // stays recorded until it is.
    with_secrets(&source, "dusk", "1.1.0", &["token", "key"]);
    let (_, pending) = review_folder(&home, &source, &none, 2);
    let dropped = confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    assert_eq!(dropped, BTreeSet::from(["old".into()]));
    assert_eq!(recorded(&home, "dusk"), ["key", "old", "token"]);
    // Deleted: no longer recorded. One of another plugin, or not recorded, changes nothing.
    forgotten(&home.file, "dusk", &BTreeSet::from(["old".into()])).unwrap();
    assert_eq!(recorded(&home, "dusk"), ["key", "token"]);
    let before = fs::read(&home.file).unwrap();
    forgotten(&home.file, "dusk", &BTreeSet::from(["gone".into()])).unwrap();
    forgotten(&home.file, "other", &BTreeSet::from(["key".into()])).unwrap();
    assert_eq!(fs::read(&home.file).unwrap(), before);
    // The folder broken (no longer a plugin): removal gives back every recorded key.
    fs::write(home.dir.join("dusk").join(manifest::FILE), "{").unwrap();
    let keys = remove(&home.dir, &home.file, &home.data, "dusk").unwrap();
    assert_eq!(keys, BTreeSet::from(["key".into(), "token".into()]));
    // One with no entry (copied by hand) has none recorded.
    with_secrets(&home.dir.join("byhand"), "byhand", "1.0.0", &["token"]);
    let keys = remove(&home.dir, &home.file, &home.data, "byhand").unwrap();
    assert_eq!(keys, BTreeSet::new());
}

#[test]
fn recorded_secrets_never_pass_their_limit() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    let keys: Vec<String> = (0..31).map(|i| format!("k{i:02}")).collect();
    let first: Vec<&str> = keys.iter().map(String::as_str).collect();
    with_secrets(&source, "dusk", "1.0.0", &first);
    let (_, pending) = review_folder(&home, &source, &none, 1);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    // Each update drops every key, none deleted: its own are recorded first, then those
    // recorded before, in key order, up to the limit.
    for version in 1..4 {
        let keys: Vec<String> = (0..31).map(|i| format!("v{version}-{i:02}")).collect();
        let next: Vec<&str> = keys.iter().map(String::as_str).collect();
        with_secrets(&source, "dusk", &format!("1.{version}.0"), &next);
        let (_, pending) = review_folder(&home, &source, &none, version + 1);
        let pending = pending.unwrap();
        let dropped = confirm(&home.dir, &home.file, &pending).unwrap();
        assert!(dropped.iter().all(|key| !pending.secrets.contains(key)));
        let now = recorded(&home, "dusk");
        assert_eq!(now.len(), (31 * (version as usize + 1)).min(SECRETS_LIMIT));
        assert!(pending.secrets.iter().all(|key| now.contains(key)));
    }
    assert!(Installed::load(&home.file).1.is_empty());
}

#[test]
fn switches_and_grants_need_an_installed_plugin() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    let permissions = json!({"files": "read", "network": ["api.github.com"], "process": ["docker"], "agents": "read", "notify": true});
    plugin(&source, "dusk", "1.0.0", permissions);
    let (_, pending) = review_folder(&home, &source, &none, 1);
    let pending = pending.unwrap();
    let asked = pending.asked.clone();
    confirm(&home.dir, &home.file, &pending).unwrap();
    let granted = || {
        Installed::load(&home.file).0.plugins["dusk"]
            .granted
            .clone()
    };
    assert_eq!(granted(), asked);
    for (permission, left) in [
        (
            PluginPermission::Files,
            Permissions {
                files: false,
                ..asked.clone()
            },
        ),
        (
            PluginPermission::Network,
            Permissions {
                network: Vec::new(),
                ..asked.clone()
            },
        ),
        (
            PluginPermission::Process,
            Permissions {
                process: Vec::new(),
                ..asked.clone()
            },
        ),
        (
            PluginPermission::Agents,
            Permissions {
                agents: false,
                ..asked.clone()
            },
        ),
        (
            PluginPermission::Notify,
            Permissions {
                notify: false,
                ..asked.clone()
            },
        ),
    ] {
        grant(&home.file, "dusk", &asked, permission, false).unwrap();
        assert_eq!(granted(), left, "{permission:?}");
        grant(&home.file, "dusk", &asked, permission, true).unwrap();
        assert_eq!(granted(), asked, "{permission:?}");
    }
    // Granted only what is asked.
    let none_asked = Permissions::default();
    for permission in [
        PluginPermission::Files,
        PluginPermission::Agents,
        PluginPermission::Notify,
        PluginPermission::Network,
    ] {
        grant(&home.file, "dusk", &none_asked, permission, true).unwrap();
    }
    assert_eq!(
        granted(),
        Permissions {
            process: texts(&["docker"]),
            ..Permissions::default()
        }
    );
    enable(&home.file, "dusk", false).unwrap();
    assert!(!Installed::load(&home.file).0.plugins["dusk"].enabled);
    enable(&home.file, "dusk", true).unwrap();
    assert!(Installed::load(&home.file).0.plugins["dusk"].enabled);
    let refused = enable(&home.file, "other", true).unwrap_err();
    assert_eq!(
        refused,
        "other was not installed by Hive: install it from its folder"
    );
    let refused = grant(&home.file, "other", &asked, PluginPermission::Files, true).unwrap_err();
    assert!(refused.contains("not installed by Hive"));
}

#[test]
fn reviews_wait_up_to_a_limit_and_a_cancel_drops_the_copy() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let mut reviews = Reviews::default();
    assert!(reviews.is_empty());
    let mut copies = Vec::new();
    for n in 1..=(REVIEW_LIMIT as u64 + 1) {
        let (_, pending) = review_folder(&home, &source, &none, n);
        let pending = pending.unwrap();
        copies.push(pending.staged.clone().unwrap());
        reviews.keep(n, pending);
    }
    assert_eq!(reviews.len(), REVIEW_LIMIT);
    assert!(!reviews.is_empty());
    // The oldest dropped with its copy.
    assert!(!copies[0].exists());
    assert_eq!(reviews.take(1), None);
    assert!(copies[1].exists());
    reviews.cancel(2);
    assert!(!copies[1].exists());
    assert_eq!(reviews.take(2), None);
    assert_eq!(reviews.len(), REVIEW_LIMIT - 1);
    // Cancelling one that is not there does nothing.
    reviews.cancel(99);
    let kept = reviews.take(3).unwrap();
    assert_eq!(kept.staged.as_ref(), Some(&copies[2]));
    // What a service that ended left is swept at the next start; plugins are kept.
    fs::create_dir_all(home.dir.join(".fetch-1-1/x")).unwrap();
    fs::create_dir_all(home.dir.join(".remove-1-1")).unwrap();
    fs::create_dir_all(home.dir.join("dusk")).unwrap();
    fs::write(home.dir.join(".DS_Store"), "").unwrap();
    sweep(&home.dir);
    assert_eq!(listed(&home.dir), texts(&[".DS_Store", "dusk"]));
    sweep(&home.root.join("gone"));
}

#[test]
fn a_copy_that_is_not_what_was_checked_is_refused() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let manifest = crate::plugins::check(&source).manifest.unwrap();
    let into = home.dir.join(".install-a");
    assert_eq!(
        stage((&source, Origin::Outside), &manifest, false, &into),
        Vec::<String>::new()
    );
    // The manifest read differs from the one copied: as if it changed in between.
    let mut changed = manifest.clone();
    changed.version = "9.9.9".into();
    let problems = stage(
        (&source, Origin::Outside),
        &changed,
        false,
        &home.dir.join(".install-b"),
    );
    assert_eq!(
        problems,
        texts(&["the plugin changed while it was copied: try again"])
    );
    // A copy that can't be made: its folder is taken by a file.
    let blocked = home.dir.join(".install-c");
    fs::write(&blocked, "").unwrap();
    let problems = stage((&source, Origin::Outside), &manifest, false, &blocked);
    assert!(
        problems[0].starts_with("cannot copy the plugin: "),
        "{problems:?}"
    );
    // A declared file gone since the check.
    let problems = stage(
        (&source, Origin::Outside),
        &manifest,
        true,
        &home.dir.join(".install-d"),
    );
    assert!(
        problems[0].starts_with("cannot copy the plugin: "),
        "{problems:?}"
    );
}

#[test]
fn placing_over_an_installed_folder_swaps_it() {
    let home = home();
    write(&home.dir.join("dusk"), &[("old.txt", "old")]);
    let staged = home.dir.join(".install-x");
    write(&staged, &[("new.txt", "new")]);
    place(&home.dir, "dusk", &staged).unwrap();
    assert_eq!(listed(&home.dir), texts(&["dusk", "dusk/new.txt"]));
    // A copy that is gone: the installed folder is put back.
    let refused = place(&home.dir, "dusk", &home.dir.join(".install-gone"));
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(listed(&home.dir), texts(&["dusk", "dusk/new.txt"]));
}

/// Git as the tests run it: no user or system config, a fixed identity.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// A bare repository of plugin `dusk` with a commit tagged by each of `tags` (its version the
/// tag's), and the git config that serves it as `https://plugins.test/dusk` (the tests' only
/// way to a local repository: production allows `https` alone).
struct Remote {
    _tmp: tempfile::TempDir,
    config: PathBuf,
    work: PathBuf,
}

const URL: &str = "https://plugins.test/dusk";

fn remote(tags: &[&str]) -> Remote {
    let tmp = tempfile::tempdir().unwrap();
    let root = crate::paths::canonical(tmp.path()).unwrap();
    let work = root.join("work");
    let bare = root.join("dusk.git");
    fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    for tag in tags {
        let version = tag.trim_start_matches('v');
        plugin(&work, "dusk", version, json!({"notify": true}));
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", tag]);
        git(&work, &["tag", tag]);
    }
    git(&root, &["clone", "-q", "--bare", "work", "dusk.git"]);
    let config = root.join("gitconfig");
    // A URL's path: `/...` on Unix, `/C:/...` on Windows.
    let path = bare.to_string_lossy().replace('\\', "/");
    let slash = if path.starts_with('/') { "" } else { "/" };
    let base = format!("file://{slash}{path}");
    fs::write(
        &config,
        format!("[url \"{base}\"]\n\tinsteadOf = {URL}\n[protocol \"file\"]\n\tallow = always\n"),
    )
    .unwrap();
    Remote {
        _tmp: tmp,
        config,
        work,
    }
}

impl Remote {
    fn env(&self) -> Vec<(&'static str, &OsStr)> {
        vec![
            ("GIT_CONFIG_GLOBAL", self.config.as_os_str()),
            ("GIT_CONFIG_NOSYSTEM", OsStr::new("1")),
        ]
    }
}

#[test]
fn a_git_url_is_cloned_at_its_highest_tag_without_its_git_folder() {
    let remote = remote(&["v1.0.0", "v1.2.0", "v1.10.0"]);
    let home = home();
    let from = PluginFrom::Git {
        url: URL.into(),
        reference: None,
    };
    let (shown, pending) = review(
        &home.dir,
        &home.file,
        &from,
        &none,
        (1, Path::new(NO_CHECKER)),
        &System { env: &remote.env() },
    )
    .unwrap();
    assert_eq!(shown.version, "1.10.0");
    let PluginSource::Git {
        url,
        reference,
        commit,
    } = &shown.source
    else {
        panic!("{:?}", shown.source);
    };
    assert_eq!((url.as_str(), reference.as_str()), (URL, "v1.10.0"));
    assert_eq!(commit.len(), 40);
    let pending = pending.unwrap();
    // The clone is gone; only the copy is left, without `.git` or what is not declared.
    let left: Vec<String> = listed(&home.dir)
        .into_iter()
        .filter(|n| !n.contains('/'))
        .collect();
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].starts_with(".install-"));
    let staged = pending.staged.clone().unwrap();
    assert_eq!(
        listed(&staged),
        texts(&[
            "README.md",
            "grammars",
            "grammars/prisma.json",
            "hive-plugin.json"
        ])
    );
    confirm(&home.dir, &home.file, &pending).unwrap();
    // A named tag.
    let from = PluginFrom::Git {
        url: URL.into(),
        reference: Some("v1.0.0".into()),
    };
    let (shown, pending) = review(
        &home.dir,
        &home.file,
        &from,
        &none,
        (2, Path::new(NO_CHECKER)),
        &System { env: &remote.env() },
    )
    .unwrap();
    assert_eq!(shown.version, "1.0.0");
    // An older version than the one installed, from the same URL: an update, dropped here.
    assert_eq!(shown.update.as_ref().map(|u| u.asks.len()), Some(0));
    drop_staged(&pending.unwrap());
    // A newer tag than the installed version is an update; the same one is not.
    let older = |_: &str| Some("1.2.0".to_owned());
    let (found, problems) = updates(
        &home.dir,
        &home.file,
        &older,
        &System { env: &remote.env() },
    );
    assert_eq!(problems, Vec::<String>::new());
    let update = PluginUpdate {
        id: "dusk".into(),
        url: URL.into(),
        reference: "v1.10.0".into(),
    };
    assert_eq!(found, vec![update]);
    let same = |_: &str| Some("1.10.0".to_owned());
    assert_eq!(
        updates(&home.dir, &home.file, &same, &System { env: &remote.env() }).0,
        vec![]
    );
    // A tag that is not there, a tag git must never be asked for, a refused URL: nothing left.
    let missing = PluginFrom::Git {
        url: URL.into(),
        reference: Some("v9.0.0".into()),
    };
    let refused = review(
        &home.dir,
        &home.file,
        &missing,
        &none,
        (3, Path::new(NO_CHECKER)),
        &System { env: &remote.env() },
    )
    .unwrap_err();
    assert!(refused.contains("v9.0.0"), "{refused}");
    let bad = PluginFrom::Git {
        url: URL.into(),
        reference: Some("--upload-pack=x".into()),
    };
    let refused = review(
        &home.dir,
        &home.file,
        &bad,
        &none,
        (4, Path::new(NO_CHECKER)),
        &System { env: &remote.env() },
    )
    .unwrap_err();
    assert!(refused.contains("not a tag's name"), "{refused}");
    let http = PluginFrom::Git {
        url: "http://plugins.test/dusk".into(),
        reference: None,
    };
    let refused = review(
        &home.dir,
        &home.file,
        &http,
        &none,
        (5, Path::new(NO_CHECKER)),
        &System { env: &remote.env() },
    )
    .unwrap_err();
    assert!(refused.contains("only https://"), "{refused}");
    assert_eq!(
        listed(&home.dir)
            .iter()
            .filter(|n| n.starts_with('.'))
            .count(),
        0
    );
    drop(remote.work);
}

#[test]
fn many_tags_are_read_whole() {
    let remote = remote(&["v1.0.0"]);
    // Tags enough to print more than a few KiB.
    for n in 1..=100 {
        git(&remote.work, &["tag", &format!("v0.0.{n}")]);
    }
    let bare = remote.config.with_file_name("dusk.git");
    git(
        &remote.work,
        &["push", "-q", "--tags", &bare.to_string_lossy()],
    );
    let home = home();
    let tag = latest_tag(&home.dir, URL, &System { env: &remote.env() }).unwrap();
    assert_eq!(tag, "v1.0.0");
}

#[test]
fn a_repository_with_no_version_tag_or_out_of_reach_is_a_problem() {
    let remote = remote(&["release"]);
    let home = home();
    let from = PluginFrom::Git {
        url: URL.into(),
        reference: None,
    };
    let refused = review(
        &home.dir,
        &home.file,
        &from,
        &none,
        (1, Path::new(NO_CHECKER)),
        &System { env: &remote.env() },
    )
    .unwrap_err();
    assert_eq!(
        refused,
        "https://plugins.test/dusk has no version tag (v1.2.3)"
    );
    // A Git plugin whose remote can't be reached: its problem, the others still asked.
    let mut installed = Installed::default();
    installed.plugins.insert(
        "gone".into(),
        super::super::Entry {
            enabled: true,
            source: PluginSource::Git {
                url: "https://plugins.test/gone".into(),
                reference: "v1.0.0".into(),
                commit: "a".into(),
            },
            granted: Permissions::default(),
            secrets: BTreeSet::new(),
            from_list: false,
        },
    );
    installed.plugins.insert(
        "local".into(),
        super::super::Entry {
            enabled: true,
            source: PluginSource::Folder { path: "/p".into() },
            granted: Permissions::default(),
            secrets: BTreeSet::new(),
            from_list: false,
        },
    );
    installed.save(&home.file).unwrap();
    let unknown = |_: &str| None;
    let (found, problems) = updates(
        &home.dir,
        &home.file,
        &unknown,
        &System { env: &remote.env() },
    );
    assert_eq!(found, vec![]);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("gone: "), "{problems:?}");
}

#[test]
fn a_protocol_other_than_https_is_refused_by_git_itself() {
    // The user's config rewrites the URL to `file://` without allowing it: git refuses.
    let remote = remote(&["v1.0.0"]);
    let home = home();
    let config = remote.config.with_file_name("strict");
    let text = fs::read_to_string(&remote.config).unwrap();
    fs::write(
        &config,
        text.replace("[protocol \"file\"]\n\tallow = always\n", ""),
    )
    .unwrap();
    let env = [
        ("GIT_CONFIG_GLOBAL", config.as_os_str()),
        ("GIT_CONFIG_NOSYSTEM", OsStr::new("1")),
    ];
    let refused = latest_tag(&home.dir, URL, &System { env: &env }).unwrap_err();
    assert!(
        refused.contains("transport 'file' not allowed"),
        "{refused}"
    );
}

#[test]
fn every_review_and_hidden_folder_has_its_own_number() {
    assert_ne!(number(), number());
    let dir = Path::new("/h");
    assert_ne!(hidden(dir, STAGING), hidden(dir, STAGING));
}

#[test]
fn what_can_not_be_moved_or_removed_says_why() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    // A copy gone before it is confirmed: nothing installed.
    let (_, pending) = review_folder(&home, &source, &none, 1);
    let pending = pending.unwrap();
    fs::remove_dir_all(pending.staged.as_ref().unwrap()).unwrap();
    let refused = confirm(&home.dir, &home.file, &pending).unwrap_err();
    assert!(refused.starts_with("Cannot install dusk: "), "{refused}");
    assert!(!home.file.exists());
    // A plugins folder that is a file.
    let file = home.root.join("a-file");
    fs::write(&file, "").unwrap();
    let refused = place(&file, "dusk", &home.dir.join(".install-x")).unwrap_err();
    #[cfg(unix)]
    assert_eq!(refused.kind(), io::ErrorKind::NotADirectory);
    #[cfg(windows)]
    assert_eq!(refused.kind(), io::ErrorKind::NotFound);
    // Its data that can't be removed: a file where its folder would be.
    write(&home.dir.join("byhand"), &[(manifest::FILE, "{}")]);
    write(&home.data, &[("byhand", "not a folder")]);
    let refused = remove(&home.dir, &home.file, &home.data, "byhand").unwrap_err();
    assert!(
        refused.starts_with("Cannot remove byhand's data: "),
        "{refused}"
    );
}

#[test]
fn a_long_git_error_is_cut() {
    assert_eq!(clip_long(&"é".repeat(512)), "é".repeat(512));
    assert_eq!(clip_long(&"é".repeat(600)), format!("{}…", "é".repeat(512)));
}

#[test]
fn a_folder_of_the_copy_that_cannot_be_made_stops_it() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let manifest = crate::plugins::check(&source).manifest.unwrap();
    // Where its grammars go, a file.
    let into = home.dir.join(".install-a");
    write(&into, &[("grammars", "")]);
    let refused = copy(&source, &manifest, false, &into).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
}

#[test]
fn a_plugins_json_that_cannot_be_written_says_why() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let folder = source.to_string_lossy().into_owned();
    let (_, pending) = review_dev(
        &home.dir,
        &home.file,
        &folder,
        &none,
        (1, Path::new(NO_CHECKER)),
    )
    .unwrap();
    // Its folder is a file.
    let blocked = home.root.join("a-file");
    fs::write(&blocked, "").unwrap();
    let file = blocked.join("plugins.json");
    let refused = confirm(&home.dir, &file, &pending.unwrap()).unwrap_err();
    assert!(
        refused.starts_with("Cannot save plugins.json: "),
        "{refused}"
    );
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_moved_aside_is_not_removed() {
    use std::os::unix::fs::PermissionsExt;
    let home = home();
    write(&home.dir.join("byhand"), &[(manifest::FILE, "{}")]);
    let mode = |m: u32| fs::set_permissions(&home.dir, fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    let refused = remove(&home.dir, &home.file, &home.data, "byhand");
    mode(0o700);
    let refused = refused.unwrap_err();
    assert!(refused.starts_with("Cannot remove byhand: "), "{refused}");
    assert!(home.dir.join("byhand").join(manifest::FILE).exists());
}

/// A runner that records each git call and fails the one whose arguments hold `fail` (or the
/// removal of a `.git` when `fail` is `.git`), the others run by the system's git.
struct Failing<'a> {
    real: System<'a>,
    fail: &'static str,
    calls: std::cell::RefCell<Vec<String>>,
}

impl Runner for Failing<'_> {
    fn git(
        &self,
        dir: &Path,
        args: &[OsString],
        time: std::time::Duration,
    ) -> Result<Vec<u8>, String> {
        let shown: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let shown = shown.join(" ");
        self.calls.borrow_mut().push(shown.clone());
        if shown.contains(self.fail) {
            return Err(format!("{} failed", self.fail));
        }
        self.real.git(dir, args, time)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        if self.fail == ".git" && path.ends_with(".git") {
            return Err(io::Error::other(".git failed"));
        }
        self.real.remove(path)
    }
}

#[test]
fn each_step_of_a_clone_says_why_it_failed_and_leaves_nothing() {
    let remote = remote(&["v1.0.0"]);
    let env = remote.env();
    let home = home();
    let from = PluginFrom::Git {
        url: URL.into(),
        reference: Some("v1.0.0".into()),
    };
    for (fail, said) in [
        (
            " clone ",
            "Cannot clone https://plugins.test/dusk at v1.0.0: ",
        ),
        (
            "rev-parse",
            "Cannot read the commit of https://plugins.test/dusk at v1.0.0: ",
        ),
        (
            "ls-tree",
            "Cannot list the files of https://plugins.test/dusk at v1.0.0: ",
        ),
        (
            "checkout -q",
            "Cannot write the files of https://plugins.test/dusk at v1.0.0: ",
        ),
        (
            ".git",
            "Cannot remove the .git of https://plugins.test/dusk at v1.0.0: ",
        ),
    ] {
        let git = Failing {
            real: System { env: &env },
            fail,
            calls: Default::default(),
        };
        let refused = review(
            &home.dir,
            &home.file,
            &from,
            &none,
            (1, Path::new(NO_CHECKER)),
            &git,
        )
        .unwrap_err();
        assert!(refused.starts_with(said), "{fail}: {refused}");
        assert!(refused.ends_with(" failed"), "{fail}: {refused}");
        assert_eq!(listed(&home.dir), Vec::<String>::new(), "{fail}");
    }
}

#[test]
fn a_tree_past_the_limits_is_refused_before_a_file_is_written() {
    let entry = |mode: &str, kind: &str, size: &str, path: &str| {
        format!("{mode} {kind} 0123456789abcdef {size:>7}\t{path}\0")
    };
    let fine = [
        entry("100644", "blob", "100", "hive-plugin.json"),
        entry("100644", "blob", "20", "grammars/prisma.json"),
        entry("100755", "blob", "20", "a/b/c/run"),
    ]
    .concat();
    assert_eq!(tree(fine.as_bytes()), Ok(()));
    assert_eq!(tree(b""), Ok(()));
    let refused = |listed: String| tree(listed.as_bytes()).unwrap_err();
    assert_eq!(
        refused(entry("120000", "blob", "4", "link")),
        "link: a link (a plugin holds no links)"
    );
    assert_eq!(
        refused(entry("160000", "commit", "-", "vendor")),
        "vendor: a submodule (a plugin holds none)"
    );
    let big = (WASM_LIMIT + 1).to_string();
    assert_eq!(
        refused(entry("100644", "blob", &big, "plugin.wasm")),
        format!("plugin.wasm: larger than {WASM_LIMIT} bytes")
    );
    // Within each file's limit, too many bytes in all.
    let third = (FOLDER_LIMIT / 3 + 1).to_string();
    let two = [
        entry("100644", "blob", &third, "a"),
        entry("100644", "blob", &third, "b"),
        entry("100644", "blob", &third, "c"),
    ]
    .concat();
    assert_eq!(refused(two), format!("larger than {FOLDER_LIMIT} bytes"));
    // At both limits: a file of the largest size, and the whole folder's.
    let largest = WASM_LIMIT.to_string();
    let rest = (FOLDER_LIMIT - WASM_LIMIT).to_string();
    let full = [
        entry("100644", "blob", &largest, "plugin.wasm"),
        entry("100644", "blob", &rest, "b"),
    ]
    .concat();
    assert_eq!(tree(full.as_bytes()), Ok(()));
    // Files and the folders they are in count, as the walk counts them.
    let many: String = (0..FILE_COUNT)
        .map(|n| entry("100644", "blob", "1", &format!("d/{n}")))
        .collect();
    assert_eq!(
        refused(many),
        format!("more than {FILE_COUNT} files and folders")
    );
    let at: String = (0..FILE_COUNT - 1)
        .map(|n| entry("100644", "blob", "1", &format!("d/{n}")))
        .collect();
    assert_eq!(tree(at.as_bytes()), Ok(()));
    assert!(refused("garbage".into()).ends_with("not a file git lists"));
    assert!(refused(entry("100644", "tree", "-", "d")).ends_with("not a file git lists"));
    // As deep as the walk reads, and no deeper: refused before its folders are counted.
    let deep = |levels: usize| {
        let folders: String = (0..levels).map(|n| format!("d{n}/")).collect();
        entry("100644", "blob", "1", &format!("{folders}f"))
    };
    assert_eq!(tree(deep(DEPTH_LIMIT).as_bytes()), Ok(()));
    let too_deep = refused(deep(DEPTH_LIMIT + 1));
    let said = format!(": more than {DEPTH_LIMIT} folders deep");
    assert!(too_deep.ends_with(&said), "{too_deep}");
    // As long as a path may be, and no longer.
    let long = |len: usize| entry("100644", "blob", "1", &"a".repeat(len));
    assert_eq!(tree(long(PATH_LIMIT).as_bytes()), Ok(()));
    let too_long = refused(long(PATH_LIMIT + 1));
    let said = format!(": a path longer than {PATH_LIMIT} bytes");
    assert!(too_long.ends_with(&said), "{too_long}");
    // Folders count as they are found, each once: 85 files each in two folders of its own fill
    // 255 of the 256, and one more is past it.
    let chain = |n: usize| entry("100644", "blob", "1", &format!("x{n}/y/f"));
    let filled: String = (0..FILE_COUNT / 3).map(chain).collect();
    assert_eq!(tree(filled.as_bytes()), Ok(()));
    let over: String = (0..=FILE_COUNT / 3).map(chain).collect();
    assert_eq!(
        refused(over),
        format!("more than {FILE_COUNT} files and folders")
    );
    // Shared folders are counted once: 255 files under one folder fill it to the limit.
    let shared: String = (0..FILE_COUNT - 1)
        .map(|n| entry("100644", "blob", "1", &format!("p/q/{n}")))
        .collect();
    assert_eq!(
        refused(shared),
        format!("more than {FILE_COUNT} files and folders")
    );
    let shared: String = (0..FILE_COUNT - 2)
        .map(|n| entry("100644", "blob", "1", &format!("p/q/{n}")))
        .collect();
    assert_eq!(tree(shared.as_bytes()), Ok(()));
    // From a repository: its tree is listed, never checked out.
    #[cfg(unix)]
    {
        let remote = remote(&["v1.0.0"]);
        std::os::unix::fs::symlink("hive-plugin.json", remote.work.join("link")).unwrap();
        git(&remote.work, &["add", "-A"]);
        git(&remote.work, &["commit", "-q", "-m", "link"]);
        git(&remote.work, &["tag", "v1.1.0"]);
        let bare = remote.config.with_file_name("dusk.git");
        git(
            &remote.work,
            &["push", "-q", "--tags", &bare.to_string_lossy()],
        );
        let env = remote.env();
        let git = Failing {
            real: System { env: &env },
            fail: "no step fails",
            calls: Default::default(),
        };
        let home = home();
        let from = PluginFrom::Git {
            url: URL.into(),
            reference: Some("v1.1.0".into()),
        };
        let refused = review(
            &home.dir,
            &home.file,
            &from,
            &none,
            (1, Path::new(NO_CHECKER)),
            &git,
        )
        .unwrap_err();
        assert_eq!(
            refused,
            "https://plugins.test/dusk at v1.1.0 is not installed: link: a link (a plugin holds no links)"
        );
        let calls = git.calls.borrow();
        assert!(
            calls
                .iter()
                .any(|c| c.contains(" clone ") && c.contains("--no-checkout"))
        );
        assert!(
            !calls.iter().any(|c| c.contains("checkout -q")),
            "{calls:?}"
        );
        assert_eq!(listed(&home.dir), Vec::<String>::new());
    }
}

#[test]
fn an_update_keeps_off_a_kind_the_user_turned_off() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    let first = json!({"network": ["a.com"], "process": ["docker"]});
    plugin(&source, "dusk", "1.0.0", first);
    let (_, pending) = review_folder(&home, &source, &none, 1);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    let asked = Permissions {
        network: texts(&["a.com"]),
        process: texts(&["docker"]),
        ..Permissions::default()
    };
    grant(&home.file, "dusk", &asked, PluginPermission::Network, false).unwrap();
    // 1.1.0 asks for b.com and kubectl too.
    let second = json!({"network": ["a.com", "b.com"], "process": ["docker", "kubectl"]});
    plugin(&source, "dusk", "1.1.0", second);
    let before = |_: &str| {
        Some(Before {
            version: "1.0.0".into(),
            asked: asked.clone(),
        })
    };
    let (shown, pending) = review_folder(&home, &source, &before, 2);
    let change = shown.update.unwrap();
    assert_eq!(
        change.asks,
        texts(&[
            "Run kubectl with any arguments: kubectl runs any program or code it is given, so the plugin can do anything you can"
        ])
    );
    assert_eq!(change.off, texts(&["Connect to a.com and b.com"]));
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    let granted = Installed::load(&home.file).0.plugins["dusk"]
        .granted
        .clone();
    let kept = Permissions {
        process: texts(&["docker", "kubectl"]),
        ..Permissions::default()
    };
    assert_eq!(granted, kept);
    // Flags too: one turned off stays off, and the turned-off kinds are only those.
    let before = Permissions {
        files: true,
        agents: true,
        notify: true,
        ..asked.clone()
    };
    let had = Permissions {
        agents: true,
        ..Permissions::default()
    };
    let now = Permissions {
        files: true,
        agents: true,
        notify: false,
        network: texts(&["a.com"]),
        process: Vec::new(),
    };
    let off = Permissions {
        files: true,
        network: texts(&["a.com"]),
        ..Permissions::default()
    };
    assert_eq!(turned_off(&before, &had, &now), off);
    // A flag granted is never off; one asked before and not granted is.
    let flags = Permissions {
        agents: true,
        notify: true,
        ..Permissions::default()
    };
    let notify = Permissions {
        notify: true,
        ..Permissions::default()
    };
    let agents = Permissions {
        agents: true,
        ..Permissions::default()
    };
    assert_eq!(turned_off(&flags, &notify, &flags), agents);
    assert_eq!(turned_off(&flags, &agents, &flags), notify);
    assert_eq!(
        except(&now, &off),
        Permissions {
            agents: true,
            ..Permissions::default()
        }
    );
}

#[test]
fn a_folder_copied_by_hand_is_never_installed_over() {
    let home = home();
    write(&home.dir.join("dusk"), &[("mine.txt", "the user's")]);
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let (shown, pending) = review_folder(&home, &source, &none, 1);
    assert_eq!(pending, None);
    let said = "~/.hive/plugins/dusk exists and was not installed by Hive: remove it first";
    assert_eq!(shown.problems, texts(&[said]));
    // Copied there after the review: refused when confirmed, the user's folder kept.
    fs::remove_dir_all(home.dir.join("dusk")).unwrap();
    let (_, pending) = review_folder(&home, &source, &none, 2);
    let pending = pending.unwrap();
    write(&home.dir.join("dusk"), &[("mine.txt", "the user's")]);
    assert_eq!(
        confirm(&home.dir, &home.file, &pending),
        Err(said.to_owned())
    );
    assert!(home.dir.join("dusk").join("mine.txt").exists());
    // A dev plugin is loaded from its own folder: the one there is not replaced.
    let folder = source.to_string_lossy().into_owned();
    let (shown, _) = review_dev(
        &home.dir,
        &home.file,
        &folder,
        &none,
        (3, Path::new(NO_CHECKER)),
    )
    .unwrap();
    assert_eq!(shown.problems, Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_plugins_folder_that_cannot_be_searched_is_an_error_not_an_empty_one() {
    use std::os::unix::fs::PermissionsExt;
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let (_, pending) = review_folder(&home, &source, &none, 1);
    let pending = pending.unwrap();
    confirm(&home.dir, &home.file, &pending).unwrap();
    let mode = |m: u32| fs::set_permissions(&home.dir, fs::Permissions::from_mode(m)).unwrap();
    mode(0o600);
    let staged = home.root.join("staged");
    fs::create_dir(&staged).unwrap();
    let placed = place(&home.dir, "dusk", &staged);
    let removed = remove(&home.dir, &home.file, &home.data, "dusk");
    mode(0o700);
    assert_eq!(placed.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    let removed = removed.unwrap_err();
    assert!(
        removed.starts_with("Cannot look at ~/.hive/plugins/dusk: "),
        "{removed}"
    );
    // Nothing was dropped: the entry and the folder are there.
    assert!(Installed::load(&home.file).0.plugins.contains_key("dusk"));
    assert!(home.dir.join("dusk").join(manifest::FILE).exists());
}

#[test]
fn an_update_is_offered_only_past_a_known_installed_version() {
    let remote = remote(&["v1.0.0", "v1.5.0"]);
    let env = remote.env();
    let home = home();
    let from = PluginFrom::Git {
        url: URL.into(),
        reference: Some("v1.0.0".into()),
    };
    let (_, pending) = review(
        &home.dir,
        &home.file,
        &from,
        &none,
        (1, Path::new(NO_CHECKER)),
        &System { env: &env },
    )
    .unwrap();
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    let offered = |installed: Option<&'static str>| {
        let version = move |_: &str| installed.map(str::to_owned);
        let (found, _) = updates(&home.dir, &home.file, &version, &System { env: &env });
        found.into_iter().map(|u| u.reference).collect::<Vec<_>>()
    };
    assert_eq!(offered(Some("1.0.0")), texts(&["v1.5.0"]));
    // The release of a pre-release installed is newer; an older release is no update.
    assert_eq!(offered(Some("1.5.0-rc.1")), texts(&["v1.5.0"]));
    assert_eq!(offered(Some("2.0.0-rc.1")), Vec::<String>::new());
    assert_eq!(offered(Some("1.5.0")), Vec::<String>::new());
    // An installed version not known: nothing offered.
    assert_eq!(offered(None), Vec::<String>::new());
}

/// A `hive-plugins` `name` in `dir` that writes the `plugin.wasm` it checks into
/// `dir/checked`, then runs `body`.
#[cfg(unix)]
fn checker(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    let script = format!(
        "#!/bin/sh\nprintf '%s' \"$2\" > '{}'\n{body}\n",
        dir.join("checked").display()
    );
    crate::program::write_program(&path, script);
    path
}

#[cfg(unix)]
#[test]
fn a_plugins_code_is_checked_last_in_the_folder_installed() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    let code = json!({"commands": [{"id": "go", "label": "Go"}]});
    write(
        &source,
        &[
            (manifest::FILE, &manifest_text("dusk", "1.0.0", &code)),
            ("plugin.wasm", "\0asm"),
        ],
    );
    let from = PluginFrom::Folder {
        path: source.to_string_lossy().into_owned(),
    };
    let tools = home.root.join("tools");
    fs::create_dir_all(&tools).unwrap();
    let checked = || fs::read_to_string(tools.join("checked")).unwrap();
    // A component that does not fit: a problem, nothing kept.
    let refusing = checker(
        &tools,
        "refusing",
        "echo 'an import outside the plugin world' >&2; exit 1",
    );
    let git = System { env: &[] };
    let (shown, pending) =
        review(&home.dir, &home.file, &from, &none, (1, &refusing), &git).unwrap();
    let why = "plugin.wasm: an import outside the plugin world";
    assert_eq!(shown.problems, texts(&[why]));
    assert!(pending.is_none());
    // The copy's code, never the source's.
    assert!(checked().starts_with(&home.dir.join(".").to_string_lossy().into_owned()));
    assert!(checked().ends_with("plugin.wasm"), "{}", checked());
    assert_eq!(listed(&home.dir), Vec::<String>::new());
    // One that fits installs.
    let fitting = checker(&tools, "fitting", "exit 0");
    let (shown, pending) =
        review(&home.dir, &home.file, &from, &none, (2, &fitting), &git).unwrap();
    assert_eq!(shown.problems, Vec::<String>::new());
    let staged = pending.as_ref().unwrap().staged.clone().unwrap();
    assert_eq!(checked(), staged.join("plugin.wasm").to_string_lossy());
    // Another problem first: the code is not looked at.
    fs::remove_file(tools.join("checked")).unwrap();
    let other = home.root.join("src").join("other");
    write(
        &other,
        &[
            (manifest::FILE, &manifest_text("dusk", "1.0.0", &code)),
            ("plugin.wasm", "\0asm"),
            ("link-target", "x"),
        ],
    );
    std::os::unix::fs::symlink(other.join("link-target"), other.join("link")).unwrap();
    let from = PluginFrom::Folder {
        path: other.to_string_lossy().into_owned(),
    };
    let (shown, _) = review(&home.dir, &home.file, &from, &none, (3, &fitting), &git).unwrap();
    assert!(!shown.problems.is_empty());
    assert!(!tools.join("checked").exists());
    // A dev plugin's own folder is checked, and with no code nothing runs.
    let folder = source.to_string_lossy().into_owned();
    let (shown, _) = review_dev(&home.dir, &home.file, &folder, &none, (4, &refusing)).unwrap();
    assert_eq!(shown.problems, texts(&[why]));
    assert_eq!(checked(), source.join("plugin.wasm").to_string_lossy());
    fs::remove_file(tools.join("checked")).unwrap();
    let data = home.root.join("src").join("data");
    plugin(&data, "data", "1.0.0", json!({}));
    let folder = data.to_string_lossy().into_owned();
    let (shown, _) = review_dev(&home.dir, &home.file, &folder, &none, (5, &refusing)).unwrap();
    assert_eq!(shown.problems, Vec::<String>::new());
    assert!(!tools.join("checked").exists());
}

/// The entry `id` of a list whose manifest is `text`, at `source`; withdrawn when `gone`.
fn listed_as(id: &str, text: &str, source: Option<(&str, &str, &str)>, gone: bool) -> List {
    let source = source
        .map(|(url, tag, commit)| json!({"source": {"url": url, "tag": tag, "commit": commit}}));
    let mut more = source.unwrap_or(json!({}));
    if gone {
        let versions = json!(["1.0.0"]);
        let why = json!({"date": "2026-12-30", "reason": "Bad.", "versions": versions});
        more["withdrawn"] = why;
    }
    let mut entry = json!({"id": id, "kind": "theme", "added": "2026-12-01", "manifest": text});
    let more = more.as_object().unwrap().clone();
    entry.as_object_mut().unwrap().extend(more);
    let body = super::super::listed::tests::body(1, &[entry]);
    List::read(format!("signature\n{body}").as_bytes(), |_, _| Ok(())).unwrap()
}

/// `id` of `list` installed from it: what is recorded, or why not.
fn install_from(home: &Home, list: &List, id: &str, git: &dyn Runner) -> Result<Pending, String> {
    let entry = list.find(id).unwrap();
    assert!(entry.manifest.is_ok(), "{:?}", entry.manifest);
    let review = (1, Path::new(NO_CHECKER));
    let pending = review_listed(&home.dir, &home.file, entry, &none, review, git)?;
    confirm(&home.dir, &home.file, &pending)?;
    Ok(pending)
}

/// The commit `tag` of `remote` is.
fn commit_of(remote: &Remote, tag: &str) -> String {
    let mut git = Command::new("git");
    let git = git.arg("-C").arg(&remote.work).args(["rev-parse", tag]);
    let out = git.output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn a_listed_plugin_is_installed_at_its_commit_with_its_very_manifest() {
    let remote = remote(&["v1.0.0", "v1.1.0"]);
    let env = remote.env();
    let git = System { env: &env };
    let first = commit_of(&remote, "v1.0.0");
    let text = |version: &str| {
        let extra = json!({"grammars": ["grammars/prisma.json"], "permissions": {"notify": true}});
        manifest_text("dusk", version, &extra)
    };
    let home = home();
    // The tag was moved, or its manifest is another: nothing is installed, nor left behind.
    let moved = "v1.1.0 is not the commit Hive's list names any more, so it was not installed";
    let changed = "Its manifest is not the one in Hive's list, so it was not installed";
    let spaced = text("1.0.0").replacen('{', "{ ", 1);
    assert_ne!(spaced, text("1.0.0"));
    for (tag, commit, text, why) in [
        ("v1.1.0", first.as_str(), text("1.1.0"), moved),
        ("v1.0.0", &first, spaced, changed),
        ("v1.0.0", &first, text("1.0.1"), changed),
    ] {
        let list = listed_as("dusk", &text, Some((URL, tag, commit)), false);
        assert_eq!(install_from(&home, &list, "dusk", &git).unwrap_err(), why);
        assert_eq!(listed(&home.dir), texts(&[]));
        assert!(!home.file.exists());
    }

    let list = listed_as("dusk", &text("1.0.0"), Some((URL, "v1.0.0", &first)), false);
    install_from(&home, &list, "dusk", &git).unwrap();
    let source = |reference: &str, commit: &str| PluginSource::Git {
        url: URL.into(),
        reference: reference.into(),
        commit: commit.into(),
    };
    let entry = |home: &Home| Installed::load(&home.file).0.plugins["dusk"].clone();
    assert_eq!(entry(&home).source, source("v1.0.0", &first));
    assert!(entry(&home).listed());
    // Told as granted: its page said what it asks.
    assert!(entry(&home).granted.notify);

    // Updated by hand from its Git address, it is the list's no more; and the list's again next, at
    // the address it was installed from.
    let from = PluginFrom::Git {
        url: URL.into(),
        reference: None,
    };
    let (_, pending) = review_with(&home, &from, (2, Path::new(NO_CHECKER)), &git);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    assert!(!entry(&home).listed());
    let second = commit_of(&remote, "v1.1.0");
    let other = "https://Plugins.test/dusk.git";
    let list = listed_as(
        "dusk",
        &text("1.1.0"),
        Some((other, "v1.1.0", &second)),
        false,
    );
    // Its files are fetched from the list's address, which this test's git does not serve.
    let why = install_from(&home, &list, "dusk", &git).unwrap_err();
    let start = "Cannot clone https://Plugins.test/dusk.git at v1.1.0: ";
    assert!(why.starts_with(start), "{why}");
    assert_eq!(entry(&home).source, source("v1.1.0", &second));
    let (mut installed, _) = Installed::load(&home.file);
    let written = PluginSource::Git {
        url: other.into(),
        reference: "v1.1.0".into(),
        commit: second.clone(),
    };
    installed.plugins.get_mut("dusk").unwrap().source = written.clone();
    installed.save(&home.file).unwrap();
    let source = Some((URL, "v1.1.0", second.as_str()));
    let list = listed_as("dusk", &text("1.1.0"), source, false);
    install_from(&home, &list, "dusk", &git).unwrap();
    assert_eq!(entry(&home).source, written);
    assert!(entry(&home).listed());
}

#[test]
fn a_listed_plugin_with_no_files_is_its_manifest() {
    let home = home();
    let zig = super::super::listed::tests::zig("1.0.0").to_string();
    let list = listed_as("zig", &zig, None, false);
    let offline = System { env: &[] };
    install_from(&home, &list, "zig", &offline).unwrap();
    assert_eq!(listed(&home.dir), texts(&["zig", "zig/hive-plugin.json"]));
    let (installed, problems) = Installed::load(&home.file);
    assert_eq!(problems, texts(&[]));
    assert_eq!(installed.plugins["zig"].source, PluginSource::List {});
    assert_eq!(installed.listed(), ["zig".to_owned()].into());
    // Loaded again, what only the list may say is still right.
    let catalog = super::super::Catalog::read(&home.dir, &home.file);
    let plugin = catalog.find("zig").unwrap();
    assert!(
        plugin.info.listed && plugin.enabled().is_some(),
        "{catalog:?}"
    );
    let languages = catalog.languages();
    let zig = languages.iter().find(|l| l.plugin == "zig").unwrap();
    assert!(zig.stored() && !zig.shipped && zig.reads());

    // The same id from anywhere else is another plugin.
    let elsewhere = home.root.join("src");
    plugin_of(&elsewhere, "zig");
    let (shown, pending) = review_folder(&home, &elsewhere, &none, 3);
    let taken = "zig is already installed from Hive's list: remove it first";
    assert_eq!((shown.problems, pending), (texts(&[taken]), None));
    // Where nothing can be written.
    fs::remove_dir_all(&home.dir).unwrap();
    let why = install_from(&home, &list, "zig", &offline).unwrap_err();
    assert!(why.starts_with("Cannot write the plugin: "), "{why}");
}

#[test]
fn the_list_does_not_replace_a_plugin_from_elsewhere() {
    let home = home();
    let elsewhere = home.root.join("src");
    plugin_of(&elsewhere, "zig");
    let (_, pending) = review_folder(&home, &elsewhere, &none, 3);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    let kept = listed(&home.dir);
    let zig = super::super::listed::tests::zig("1.0.0").to_string();
    let list = listed_as("zig", &zig, None, false);
    let why = install_from(&home, &list, "zig", &System { env: &[] }).unwrap_err();
    let start = "zig is already installed from ";
    assert!(why.starts_with(start), "{why}");
    assert_eq!(listed(&home.dir), kept);
}

/// The plugin `id` with nothing asked in the folder `dir`.
fn plugin_of(dir: &Path, id: &str) {
    plugin(dir, id, "1.0.0", json!({}));
}

#[test]
fn a_withdrawn_plugin_is_not_installed_from_its_git_address() {
    let remote = remote(&["v1.0.0", "v1.1.0"]);
    let env = remote.env();
    let home = home();
    let text = manifest_text("dusk", "1.0.0", &json!({}));
    let source = ("https://Plugins.test/dusk.git", "v1.0.0", &*"0".repeat(40));
    let list = listed_as("dusk", &text, Some(source), true);
    let made = |tag: &str| {
        let from = PluginFrom::Git {
            url: URL.into(),
            reference: Some(tag.into()),
        };
        let review = (1, Path::new(NO_CHECKER));
        let git = System { env: &env };
        let made = review_with(&home, &from, review, &git);
        unless_withdrawn(&list, &BTreeSet::new(), made)
    };
    let (shown, pending) = made("v1.0.0");
    let why = "Withdrawn from Hive's list on 2026-12-30: Bad.";
    assert_eq!((shown.problems, pending), (texts(&[why]), None));
    assert_eq!(listed(&home.dir), texts(&[]));
    // Another version of it was not.
    let (shown, pending) = made("v1.1.0");
    assert!(shown.problems.is_empty() && pending.is_some());
}

/// `remote`'s git, which serves it at `url` too.
fn also_at(remote: &Remote, url: &str) {
    let config = fs::read_to_string(&remote.config).unwrap();
    let served = format!("\tinsteadOf = {URL}\n");
    let both = config.replace(&served, &format!("{served}\tinsteadOf = {url}\n"));
    assert_ne!(config, both);
    fs::write(&remote.config, both).unwrap();
}

#[test]
fn a_listed_plugin_follows_the_list_to_another_address() {
    let moved = "https://moved.test/dusk";
    let remote = remote(&["v1.0.0", "v1.1.0"]);
    also_at(&remote, moved);
    let env = remote.env();
    let git = System { env: &env };
    let home = home();
    let list = |url: &str, version: &str, gone: bool| {
        let text = manifest_text(
            "dusk",
            version,
            &json!({"grammars": ["grammars/prisma.json"], "permissions": {"notify": true}}),
        );
        let tag = format!("v{version}");
        let commit = commit_of(&remote, &tag);
        listed_as("dusk", &text, Some((url, &tag, &commit)), gone)
    };
    install_from(&home, &list(URL, "1.0.0", false), "dusk", &git).unwrap();
    let withdrawn = |list: &List| {
        let mut catalog = super::super::Catalog::read(&home.dir, &home.file);
        catalog.set_withdrawn(list);
        catalog.find("dusk").unwrap().info.withdrawn.clone()
    };
    // Taken back since it moved: off, wherever it came from; and its first address does not bring
    // it back.
    let why = "Withdrawn from Hive's list on 2026-12-30: Bad.";
    let gone = list(moved, "1.1.0", true);
    assert_eq!(withdrawn(&gone).as_deref(), Some(why));
    let from = PluginFrom::Git {
        url: URL.into(),
        reference: Some("v1.0.0".into()),
    };
    let review = |listed: BTreeSet<String>| {
        let made = review_with(&home, &from, (1, Path::new(NO_CHECKER)), &git);
        unless_withdrawn(&gone, &listed, made).0.problems
    };
    assert_eq!(review(["dusk".to_owned()].into()), texts(&[why]));
    assert_eq!(review(BTreeSet::new()), texts(&[]));

    // Its next version is installed from there.
    install_from(&home, &gone, "dusk", &git).unwrap();
    let (installed, _) = Installed::load(&home.file);
    let there = installed.plugins["dusk"].source.clone();
    assert!(matches!(there, PluginSource::Git { url, .. } if url == moved));
    assert_eq!(withdrawn(&gone), None);

    // One the user installed is never moved by the list.
    let mine = home_with(&from, &git);
    let why = "dusk is already installed from https://plugins.test/dusk: remove it first";
    let refused = install_from(&mine, &gone, "dusk", &git).unwrap_err();
    assert_eq!(refused, why);
}

/// A home where the user installed `from`.
fn home_with(from: &PluginFrom, git: &dyn Runner) -> Home {
    let home = home();
    let (_, pending) = review_with(&home, from, (1, Path::new(NO_CHECKER)), git);
    confirm(&home.dir, &home.file, &pending.unwrap()).unwrap();
    home
}

fn review_with(
    home: &Home,
    from: &PluginFrom,
    at: (u64, &Path),
    git: &dyn Runner,
) -> (PluginReview, Option<Pending>) {
    review(&home.dir, &home.file, from, &none, at, git).unwrap()
}

#[cfg(unix)]
#[test]
fn an_install_cancelled_while_git_runs_ends_it() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let hung = git::fake::on("clone", git::fake::Act::Hang);
    let home = home();
    let text = manifest_text("dusk", "1.0.0", &json!({}));
    let list = listed_as("dusk", &text, Some((URL, "v1.0.0", &"0".repeat(40))), false);
    let asked = AtomicU32::new(0);
    let cancelled = || asked.fetch_add(1, Ordering::Relaxed) >= 3;
    let git = Cancellable {
        system: System { env: &[] },
        cancelled: &cancelled,
    };
    let started = std::time::Instant::now();
    let why = install_from(&home, &list, "dusk", &git).unwrap_err();
    assert!(why.ends_with(CANCELLED), "{why}");
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(git::fake::ended(hung.hung()));
    assert_eq!(listed(&home.dir), texts(&[]));
}

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use hive_protocol::plugin::Permissions;
use serde_json::{Value as Json, json};

use super::*;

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
            ("grammars/prisma.json", "{}"),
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
    review(&home.dir, &home.file, &from, before, n, &[]).unwrap()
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
    assert_eq!(version("10.0.7"), Some((10, 0, 7)));
    assert_eq!(version("1.2"), None);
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
    assert_eq!(shown.asks, texts(&["Run docker", "Show notifications"]));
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
    assert_eq!(change.asks, texts(&["Run kubectl"]));
    assert_eq!(change.drops, texts(&["Run docker"]));
    assert_eq!(shown.asks, texts(&["Run kubectl", "Show notifications"]));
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
    let refused = review(&home.dir, &home.file, &from, &none, 3, &[]).unwrap_err();
    assert_eq!(refused, "Not a plugin: hive-plugin.json: there is none");
    // A relative or missing folder.
    for path in ["dusk", "/no/such/folder"] {
        let from = PluginFrom::Folder { path: path.into() };
        let refused = review(&home.dir, &home.file, &from, &none, 4, &[]).unwrap_err();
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
    let (shown, pending) = review_dev(&home.dir, &home.file, &folder, &none, 1).unwrap();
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
    let refused = review_dev(&home.dir, &home.file, "relative", &none, 2).unwrap_err();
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
    let manifest = check(&source).manifest.unwrap();
    let into = home.dir.join(".install-a");
    assert_eq!(
        stage(&source, &manifest, false, &into),
        Vec::<String>::new()
    );
    // The manifest read differs from the one copied: as if it changed in between.
    let mut changed = manifest.clone();
    changed.version = "9.9.9".into();
    let problems = stage(&source, &changed, false, &home.dir.join(".install-b"));
    assert_eq!(
        problems,
        texts(&["the plugin changed while it was copied: try again"])
    );
    // A copy that can't be made: its folder is taken by a file.
    let blocked = home.dir.join(".install-c");
    fs::write(&blocked, "").unwrap();
    let problems = stage(&source, &manifest, false, &blocked);
    assert!(
        problems[0].starts_with("can't copy the plugin: "),
        "{problems:?}"
    );
    // A declared file gone since the check.
    let problems = stage(&source, &manifest, true, &home.dir.join(".install-d"));
    assert!(
        problems[0].starts_with("can't copy the plugin: "),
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
    assert!(refused.is_err());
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
    let (shown, pending) = review(&home.dir, &home.file, &from, &none, 1, &remote.env()).unwrap();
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
    let (shown, pending) = review(&home.dir, &home.file, &from, &none, 2, &remote.env()).unwrap();
    assert_eq!(shown.version, "1.0.0");
    // An older version than the one installed, from the same URL: an update, dropped here.
    assert_eq!(shown.update.as_ref().map(|u| u.asks.len()), Some(0));
    drop_staged(&pending.unwrap());
    // A newer tag than the installed version is an update; the same one is not.
    let older = |_: &str| Some("1.2.0".to_owned());
    let (found, problems) = updates(&home.dir, &home.file, &older, &remote.env());
    assert_eq!(problems, Vec::<String>::new());
    let update = PluginUpdate {
        id: "dusk".into(),
        url: URL.into(),
        reference: "v1.10.0".into(),
    };
    assert_eq!(found, vec![update]);
    let same = |_: &str| Some("1.10.0".to_owned());
    assert_eq!(
        updates(&home.dir, &home.file, &same, &remote.env()).0,
        vec![]
    );
    // A tag that is not there, a tag git must never be asked for, a refused URL: nothing left.
    let missing = PluginFrom::Git {
        url: URL.into(),
        reference: Some("v9.0.0".into()),
    };
    let refused = review(&home.dir, &home.file, &missing, &none, 3, &remote.env()).unwrap_err();
    assert!(refused.contains("v9.0.0"), "{refused}");
    let bad = PluginFrom::Git {
        url: URL.into(),
        reference: Some("--upload-pack=x".into()),
    };
    let refused = review(&home.dir, &home.file, &bad, &none, 4, &remote.env()).unwrap_err();
    assert!(refused.contains("not a tag's name"), "{refused}");
    let http = PluginFrom::Git {
        url: "http://plugins.test/dusk".into(),
        reference: None,
    };
    let refused = review(&home.dir, &home.file, &http, &none, 5, &remote.env()).unwrap_err();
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
    let tag = latest_tag(&home.dir, URL, &remote.env()).unwrap();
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
    let refused = review(&home.dir, &home.file, &from, &none, 1, &remote.env()).unwrap_err();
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
        },
    );
    installed.plugins.insert(
        "local".into(),
        super::super::Entry {
            enabled: true,
            source: PluginSource::Folder { path: "/p".into() },
            granted: Permissions::default(),
        },
    );
    installed.save(&home.file).unwrap();
    let unknown = |_: &str| None;
    let (found, problems) = updates(&home.dir, &home.file, &unknown, &remote.env());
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
    let refused = latest_tag(&home.dir, URL, &env).unwrap_err();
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
    assert!(refused.starts_with("Can't install dusk: "), "{refused}");
    assert!(!home.file.exists());
    // A plugins folder that is a file.
    let file = home.root.join("a-file");
    fs::write(&file, "").unwrap();
    assert!(place(&file, "dusk", &home.dir.join(".install-x")).is_err());
    // Its data that can't be removed: a file where its folder would be.
    write(&home.dir.join("byhand"), &[(manifest::FILE, "{}")]);
    write(&home.data, &[("byhand", "not a folder")]);
    let refused = remove(&home.dir, &home.file, &home.data, "byhand").unwrap_err();
    assert!(
        refused.starts_with("Can't remove byhand's data: "),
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
    let manifest = check(&source).manifest.unwrap();
    // Where its grammars go, a file.
    let into = home.dir.join(".install-a");
    write(&into, &[("grammars", "")]);
    assert!(copy(&source, &manifest, false, &into).is_err());
}

#[test]
fn a_plugins_json_that_cannot_be_written_says_why() {
    let home = home();
    let source = home.root.join("src").join("dusk");
    plugin(&source, "dusk", "1.0.0", json!({}));
    let folder = source.to_string_lossy().into_owned();
    let (_, pending) = review_dev(&home.dir, &home.file, &folder, &none, 1).unwrap();
    // Its folder is a file.
    let blocked = home.root.join("a-file");
    fs::write(&blocked, "").unwrap();
    let file = blocked.join("plugins.json");
    let refused = confirm(&home.dir, &file, &pending.unwrap()).unwrap_err();
    assert!(
        refused.starts_with("Can't save plugins.json: "),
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
    assert!(refused.starts_with("Can't remove byhand: "), "{refused}");
    assert!(home.dir.join("byhand").join(manifest::FILE).exists());
}

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::plugins::tests::abs;

fn temp() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("hive").join("plugins.json");
    (dir, file)
}

fn entry(source: PluginSource) -> Entry {
    Entry {
        enabled: true,
        source,
        granted: Permissions::default(),
        secrets: BTreeSet::new(),
        from_list: false,
    }
}

fn folder(path: &str) -> PluginSource {
    PluginSource::Folder { path: path.into() }
}

fn git(url: &str) -> PluginSource {
    PluginSource::Git {
        url: url.into(),
        reference: "v1.0.0".into(),
        commit: "abc".into(),
    }
}

#[test]
fn a_missing_file_has_no_plugin() {
    let (_dir, file) = temp();
    assert_eq!(Installed::load(&file), (Installed::default(), Vec::new()));
}

#[cfg(unix)]
#[test]
fn it_is_saved_private_and_read_back() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, file) = temp();
    let mut installed = Installed::default();
    let granted = Permissions {
        network: vec!["api.github.com".into()],
        process: vec!["docker".into()],
        notify: true,
        ..Permissions::default()
    };
    installed.plugins.insert(
        "dusk".into(),
        Entry {
            enabled: false,
            source: git("https://example.com/dusk"),
            granted,
            secrets: BTreeSet::from(["token".to_owned(), "api-key".to_owned()]),
            from_list: false,
        },
    );
    installed.plugins.insert(
        "dev-one".into(),
        entry(PluginSource::Dev { path: "/d".into() }),
    );
    installed.save(&file).unwrap();
    let meta = std::fs::metadata(&file).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    let folder_mode = std::fs::metadata(file.parent().unwrap()).unwrap();
    assert_eq!(folder_mode.permissions().mode() & 0o777, 0o700);
    assert_eq!(Installed::load(&file), (installed.clone(), Vec::new()));
    // No secret recorded: no key (a file of before 32.8h reads the same).
    let written: Json = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        written["plugins"]["dusk"]["secrets"],
        json!(["api-key", "token"])
    );
    assert_eq!(written["plugins"]["dev-one"].get("secrets"), None);
    // Written again over itself, whole.
    installed.plugins.remove("dev-one");
    installed.save(&file).unwrap();
    assert_eq!(Installed::load(&file).0, installed);
    assert!(!file.with_extension("tmp").exists());
}

#[test]
fn a_file_that_cannot_be_used_is_ignored_with_why() {
    let (_dir, file) = temp();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{").unwrap();
    let (read, problems) = Installed::load(&file);
    assert_eq!(read, Installed::default());
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with("Ignoring ~/.hive/plugins.json: EOF while parsing"),
        "{problems:?}"
    );
    assert!(problems[0].ends_with(". Every plugin is off until it is saved again."));
    // Too large: never read past the limit.
    std::fs::write(&file, vec![b' '; FILE_LIMIT as usize + 1]).unwrap();
    let (read, problems) = Installed::load(&file);
    assert_eq!(read, Installed::default());
    assert_eq!(
        problems,
        [
            "Ignoring ~/.hive/plugins.json: input larger than 262144 bytes. Every plugin is off until it is saved again."
        ]
    );
    // At the limit, it is read.
    let mut text = b"{}".to_vec();
    text.resize(FILE_LIMIT as usize, b' ');
    std::fs::write(&file, text).unwrap();
    assert_eq!(Installed::load(&file), (Installed::default(), Vec::new()));
    // A folder is not the file.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let (_, problems) = Installed::load(&file);
    assert_eq!(problems.len(), 1, "{problems:?}");
    std::fs::remove_dir(&file).unwrap();
    // JSON, but not the file's shape.
    for shape in ["[1]", "{\"plugins\": []}", "7"] {
        std::fs::write(&file, shape).unwrap();
        assert_eq!(
            Installed::load(&file),
            (
                Installed::default(),
                vec![ignoring("not a JSON object with a \"plugins\" object")]
            ),
            "{shape}"
        );
    }
}

#[test]
fn a_file_that_cannot_be_used_is_moved_aside_by_the_next_save() {
    let (_dir, file) = temp();
    let aside = file.with_extension("json.corrupt");
    let mut installed = Installed::default();
    installed
        .plugins
        .insert("dusk".into(), entry(folder(&abs("p"))));
    // A good file is written over, nothing set aside.
    installed.save(&file).unwrap();
    installed.save(&file).unwrap();
    assert!(!aside.exists());
    std::fs::write(&file, "{ broken").unwrap();
    installed.save(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ broken");
    assert_eq!(Installed::load(&file), (installed, Vec::new()));
}

#[cfg(unix)]
#[test]
fn a_link_is_never_followed() {
    let (dir, file) = temp();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let elsewhere = dir.path().join("elsewhere.json");
    std::fs::write(
        &elsewhere,
        json!({"plugins": {"x": {"enabled": true, "source": {"kind": "folder", "path": "/x"}}}})
            .to_string(),
    )
    .unwrap();
    std::os::unix::fs::symlink(&elsewhere, &file).unwrap();
    let (read, problems) = Installed::load(&file);
    assert_eq!(read, Installed::default());
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[cfg(unix)]
#[test]
fn a_fifo_is_never_waited_on() {
    let (_dir, file) = temp();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    nix::unistd::mkfifo(&file, nix::sys::stat::Mode::S_IRWXU).unwrap();
    let (read, problems) = Installed::load(&file);
    assert_eq!(read, Installed::default());
    assert_eq!(
        problems,
        [
            "Ignoring ~/.hive/plugins.json: not a regular file. Every plugin is off until it is saved again."
        ]
    );
}

/// `n` keys of secrets.
fn many(n: usize) -> Json {
    (0..n).map(|i| json!(format!("k{i}"))).collect()
}

#[test]
fn an_entry_that_is_not_right_is_dropped() {
    let (_dir, file) = temp();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let source = |source: Json| json!({"enabled": true, "source": source});
    let plugins = json!({
        "ok": source(json!({"kind": "folder", "path": abs("p")})),
        "Bad": source(json!({"kind": "folder", "path": abs("p")})),
        "relative": source(json!({"kind": "folder", "path": "p"})),
        "empty": source(json!({"kind": "dev", "path": ""})),
        "control": source(json!({"kind": "dev", "path": "/a\nb"})),
        "long": source(json!({"kind": "dev", "path": format!("{}{}", abs(""), "a".repeat(4096))})),
        "plain-http": source(json!({"kind": "git", "url": "http://x.com/a", "ref": "v1", "commit": "c"})),
        "no-ref": source(json!({"kind": "git", "url": "https://x.com/a", "ref": "", "commit": "c"})),
        "no-commit": source(json!({"kind": "git", "url": "https://x.com/a", "ref": "v1", "commit": ""})),
        "git": source(json!({"kind": "git", "url": "https://x.com/a", "ref": "v1", "commit": "c"})),
        "host": {"enabled": true, "source": {"kind": "folder", "path": abs("p")}, "granted": {"network": ["localhost"]}},
        "program": {"enabled": true, "source": {"kind": "folder", "path": abs("p")}, "granted": {"process": ["/bin/sh"]}},
        "shape": {"enabled": "yes", "source": {"kind": "folder", "path": abs("p")}},
        "secret": {"enabled": true, "source": {"kind": "folder", "path": abs("p")}, "secrets": ["a.b"]},
        "secrets": {"enabled": true, "source": {"kind": "folder", "path": abs("p")}, "secrets": many(65)},
        "kept": {"enabled": true, "source": {"kind": "folder", "path": abs("p")}, "secrets": many(64)},
    });
    std::fs::write(&file, json!({ "plugins": plugins }).to_string()).unwrap();
    let (read, problems) = Installed::load(&file);
    let kept: Vec<&str> = read.plugins.keys().map(String::as_str).collect();
    assert_eq!(kept, ["git", "kept", "ok"]);
    assert_eq!(read.plugins["kept"].secrets.len(), 64);
    let source_problem = |id: &str| {
        format!(
            "plugins.json: {id} is ignored: its source is not an absolute folder or an https URL"
        )
    };
    let grant = |id: &str| {
        format!("plugins.json: {id} is ignored: a grant is not a host or a program's name")
    };
    let secret = |id: &str| {
        format!("plugins.json: {id} is ignored: its secrets are not at most 64 settings' keys")
    };
    assert_eq!(
        problems,
        [
            "plugins.json: Bad is ignored: not a plugin's id".to_owned(),
            source_problem("control"),
            source_problem("empty"),
            grant("host"),
            source_problem("long"),
            source_problem("no-commit"),
            source_problem("no-ref"),
            source_problem("plain-http"),
            grant("program"),
            source_problem("relative"),
            secret("secret"),
            secret("secrets"),
            "plugins.json: shape is ignored: invalid type: string \"yes\", expected a boolean"
                .to_owned(),
        ]
    );
}

#[test]
fn only_the_first_plugins_are_read() {
    let (_dir, file) = temp();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let plugins: serde_json::Map<String, Json> = (0..PLUGIN_LIMIT + 1)
        .map(|i| {
            let entry = json!({"enabled": true, "source": {"kind": "folder", "path": abs("p")}});
            (format!("p{i:03}"), entry)
        })
        .collect();
    std::fs::write(&file, json!({ "plugins": plugins }).to_string()).unwrap();
    let (read, problems) = Installed::load(&file);
    assert_eq!(read.plugins.len(), PLUGIN_LIMIT);
    assert!(!read.plugins.contains_key("p064"));
    assert_eq!(
        problems,
        ["plugins.json: only the first 64 plugins are read"]
    );
    let exactly: serde_json::Map<String, Json> = plugins.into_iter().take(PLUGIN_LIMIT).collect();
    std::fs::write(&file, json!({ "plugins": exactly }).to_string()).unwrap();
    let (read, problems) = Installed::load(&file);
    assert_eq!((read.plugins.len(), problems.len()), (PLUGIN_LIMIT, 0));
}

#[test]
fn too_much_is_never_saved() {
    let (_dir, file) = temp();
    let mut installed = Installed::default();
    let granted = Permissions {
        network: (0..20_000).map(|i| format!("h{i}.example.com")).collect(),
        ..Permissions::default()
    };
    installed.plugins.insert(
        "big".into(),
        Entry {
            enabled: true,
            source: folder("/p"),
            granted,
            secrets: BTreeSet::new(),
            from_list: false,
        },
    );
    let err = installed.save(&file).unwrap_err();
    assert_eq!(
        err.to_string(),
        "plugins.json would be larger than 262144 bytes"
    );
    assert!(!file.exists());
    // Exactly at the limit, it is saved.
    let sized = |n: usize| {
        let mut installed = Installed::default();
        let path = format!("/{}", "a".repeat(n));
        installed.plugins.insert("p".into(), entry(folder(&path)));
        installed
    };
    let base = serde_json::to_vec_pretty(&sized(0)).unwrap().len();
    let at_limit = sized(FILE_LIMIT as usize - base);
    assert_eq!(
        serde_json::to_vec_pretty(&at_limit).unwrap().len() as u64,
        FILE_LIMIT
    );
    at_limit.save(&file).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().len(), FILE_LIMIT);
}

#[test]
fn a_source_is_at_most_4096_characters() {
    let (_dir, file) = temp();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let path = |n: usize| format!("{}{}", abs(""), "a".repeat(n - abs("").len()));
    let plugins = json!({
        "at": {"enabled": true, "source": {"kind": "dev", "path": path(4096)}},
        "over": {"enabled": true, "source": {"kind": "dev", "path": path(4097)}},
    });
    std::fs::write(&file, json!({ "plugins": plugins }).to_string()).unwrap();
    let (read, problems) = Installed::load(&file);
    let kept: Vec<&str> = read.plugins.keys().map(String::as_str).collect();
    assert_eq!(kept, ["at"]);
    assert_eq!(problems.len(), 1);
}

#[test]
fn an_id_is_taken_by_another_source_only() {
    let mut installed = Installed::default();
    installed
        .plugins
        .insert("dusk".into(), entry(git("https://example.com/dusk")));
    installed
        .plugins
        .insert("dev".into(), entry(PluginSource::Dev { path: "/d".into() }));
    assert_eq!(installed.taken("other", (&folder("/x"), false)), None);
    // An update from the same place.
    assert_eq!(
        installed.taken("dusk", (&git("https://example.com/dusk"), false)),
        None
    );
    assert_eq!(installed.taken("dev", (&folder("/d"), false)), None);
    assert_eq!(
        installed.taken("dusk", (&folder("/x"), false)),
        Some("dusk is already installed from https://example.com/dusk: remove it first".into())
    );
    assert_eq!(
        installed.taken("dev", (&git("https://example.com/dev"), false)),
        Some("dev is already installed from /d: remove it first".into())
    );
    assert_eq!(place(&folder("/f")), "/f");
    // What the list installed follows the list, and nobody else.
    let moved = git("https://example.com/moved");
    let taken = Some("dusk is already installed from https://example.com/dusk: remove it first");
    assert_eq!(installed.taken("dusk", (&moved, true)).as_deref(), taken);
    installed.plugins.get_mut("dusk").unwrap().from_list = true;
    assert_eq!(installed.taken("dusk", (&moved, true)), None);
    assert_eq!(installed.taken("dusk", (&moved, false)).as_deref(), taken);
}

use serde_json::Value as Json;

#[test]
fn a_language_is_recorded_as_offered_once_and_the_rest_of_the_file_stays() {
    let (_dir, file) = temp();
    let offered = || Installed::load(&file).0.offered;
    // No file yet: it is made, private.
    offer(&file, "rust").unwrap();
    assert_eq!(offered(), BTreeSet::from(["rust".to_owned()]));
    // Whatever this Hive does not read is kept: an entry that is not right, a newer Hive's key.
    let text = json!({"plugins": {"x": {"enabled": 1}}, "newer": [1], "offered": ["go", 7]});
    std::fs::write(&file, text.to_string()).unwrap();
    offer(&file, "rust").unwrap();
    let written = || serde_json::from_slice::<Json>(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        written(),
        json!({"plugins": {"x": {"enabled": 1}}, "newer": [1], "offered": ["go", 7, "rust"]})
    );
    assert_eq!(offered(), BTreeSet::from(["go".into(), "rust".into()]));
    // Again: nothing is written.
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    offer(&file, "go").unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        before
    );
    // A plugin's change keeps them.
    let (installed, _) = Installed::load(&file);
    installed.save(&file).unwrap();
    assert_eq!(offered(), BTreeSet::from(["go".into(), "rust".into()]));
    assert_eq!(written()["offered"], json!(["go", "rust"]));
}

#[test]
fn an_offer_never_writes_over_a_file_that_cannot_be_used() {
    let (_dir, file) = temp();
    std::fs::create_dir(file.parent().unwrap()).unwrap();
    for text in ["{", "[]", r#"{"offered": {}}"#, r#"{"offered": null}"#] {
        std::fs::write(&file, text).unwrap();
        assert!(offer(&file, "rust").is_err(), "{text}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        assert_eq!(Installed::load(&file).0.offered, BTreeSet::new());
    }
    // Nor past the most, read or written.
    let ids = |n: usize| (0..n).map(|i| format!("l{i}")).collect::<Vec<_>>();
    std::fs::write(
        &file,
        json!({"offered": ids(OFFERED_LIMIT - 1)}).to_string(),
    )
    .unwrap();
    offer(&file, "rust").unwrap();
    assert_eq!(Installed::load(&file).0.offered.len(), OFFERED_LIMIT);
    let full = offer(&file, "go").unwrap_err().to_string();
    assert_eq!(full, "plugins.json already names 256 languages offered");
    std::fs::write(
        &file,
        json!({"offered": ids(OFFERED_LIMIT + 9)}).to_string(),
    )
    .unwrap();
    assert_eq!(Installed::load(&file).0.offered.len(), OFFERED_LIMIT);
    // A name that is no id is not one.
    std::fs::write(&file, json!({"offered": ["../x", "go"]}).to_string()).unwrap();
    assert_eq!(
        Installed::load(&file).0.offered,
        BTreeSet::from(["go".to_owned()])
    );
    // Something that is not a file is left there.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(offer(&file, "rust").is_err());
    assert!(file.is_dir());
}

#[test]
fn the_change_of_the_settings_is_recorded_once_beside_the_plugins() {
    let (_dir, file) = temp();
    assert!(!Installed::load(&file).0.languages_changed);
    changed(&file, &["swift".into()]).unwrap();
    let written = || serde_json::from_slice::<Json>(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        written(),
        json!({"languages_changed": true, "offered": ["swift"]})
    );
    assert!(Installed::load(&file).0.languages_changed);
    // A plugin's change keeps it; one that never changed says nothing.
    let (installed, _) = Installed::load(&file);
    installed.save(&file).unwrap();
    assert_eq!(written()["languages_changed"], json!(true));
    Installed::default().save(&file).unwrap();
    assert_eq!(written(), json!({"plugins": {}}));
    // Only `true` is it, and the rest of the file stays.
    let text = json!({"languages_changed": "yes", "newer": 1, "plugins": {}});
    std::fs::write(&file, text.to_string()).unwrap();
    assert!(!Installed::load(&file).0.languages_changed);
    changed(&file, &[]).unwrap();
    assert_eq!(
        written(),
        json!({"languages_changed": true, "newer": 1, "plugins": {}})
    );
}

#[test]
fn a_file_there_that_cannot_be_used_says_no_plugins() {
    let (_dir, file) = temp();
    assert!(usable(&file).is_ok());
    std::fs::create_dir(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{}").unwrap();
    assert!(usable(&file).is_ok());
    for text in ["{", r#"{"plugins": []}"#] {
        std::fs::write(&file, text).unwrap();
        assert!(usable(&file).is_err(), "{text}");
    }
}

use std::time::Duration;

use hive_protocol::theme::{Appearance, ONE_DARK, ONE_LIGHT, Shown};
use hive_protocol::{AppearanceSettings, Control};
use serde_json::json;

use super::*;

/// A folder holding `files` (name → contents) and its catalog.
fn folder(files: &[(&str, serde_json::Value)]) -> (tempfile::TempDir, Catalog) {
    let dir = tempfile::tempdir().unwrap();
    for (name, contents) in files {
        std::fs::write(dir.path().join(name), contents.to_string()).unwrap();
    }
    let catalog = Catalog::read(dir.path());
    (dir, catalog)
}

/// The catalog of `dir` with the plugin `dusk-pack` in use, holding the themes `dawn` and
/// `noon` (in `pack`, kept by the caller).
fn with_pack(dir: &std::path::Path, pack: &std::path::Path) -> Catalog {
    std::fs::create_dir_all(pack.join("themes")).unwrap();
    for name in ["dawn", "noon"] {
        let theme = json!({"appearance": "dark"}).to_string();
        std::fs::write(pack.join(format!("themes/{name}.json")), theme).unwrap();
    }
    let plugins = crate::theme::Plugins {
        themes: vec![crate::theme::PluginThemes {
            id: "dusk-pack".into(),
            name: "Dusk Pack".into(),
            dir: pack.to_owned(),
            files: vec!["themes/dawn.json".into(), "themes/noon.json".into()],
        }],
        known: vec!["dusk-pack".into()],
    };
    Catalog::read_with(dir, &plugins)
}

fn showing(theme: &str) -> AppearanceSettings {
    AppearanceSettings {
        theme: theme.into(),
        ..Default::default()
    }
}

#[test]
fn only_what_changed_since_the_last_message_is_sent_again() {
    let mut sent = Sent::default();
    let [list, theme] = sent.messages().map(Clone::clone);
    let built_ins = Catalog::default();
    assert_eq!(list, built_ins.list());
    assert_eq!(theme, built_ins.message(&AppearanceSettings::default()));
    // The same catalog and settings: nothing.
    let defaults = AppearanceSettings::default();
    assert_eq!(sent.update(Some(Catalog::default()), &defaults), vec![]);
    // A new file: the list only, the theme shown being the same.
    let (_dir, dusk) = folder(&[("dusk.json", json!({"name": "Dusk", "extends": ONE_DARK}))]);
    let changed = sent.update(Some(dusk.clone()), &defaults);
    assert_eq!(changed, vec![dusk.list()]);
    assert_eq!(sent.messages()[0], &dusk.list());
    assert_eq!(sent.catalog().list(), dusk.list());
    // Another theme chosen, the catalog kept: the theme only, once.
    let changed = sent.update(None, &showing("dusk"));
    assert_eq!(changed, vec![dusk.message(&showing("dusk"))]);
    assert_eq!(sent.messages()[1], &dusk.message(&showing("dusk")));
    assert_eq!(sent.update(None, &showing("dusk")), vec![]);
    // The file gone while in use: both, the theme falling back.
    let changed = sent.update(Some(Catalog::default()), &showing("dusk"));
    let [Control::Themes { .. }, Control::Theme { shown, dark, .. }] = &changed[..] else {
        panic!("{changed:?}")
    };
    assert_eq!(*shown, Shown::Dark);
    let dark = dark.as_ref().unwrap();
    assert!(dark.fallback);
    assert_eq!(
        dark.problems,
        ["dusk cannot be used: there is no dusk.json in ~/.hive/themes. Showing One Dark."]
    );
}

#[test]
fn a_changed_theme_setting_must_name_a_theme_and_an_unchanged_one_never_blocks_a_save() {
    let (_dir, catalog) = folder(&[
        ("dusk.json", json!({"extends": ONE_DARK})),
        ("broken.json", json!([])),
    ]);
    let old = AppearanceSettings {
        theme: "gone".into(),
        dark_theme: "gone".into(),
        light_theme: "gone".into(),
        ..Default::default()
    };
    // Unchanged: fine, though there is no such theme.
    assert_eq!(missing(&catalog, &old, &old), None);
    let with = |key: usize, id: &str| {
        let mut new = old.clone();
        *[&mut new.theme, &mut new.dark_theme, &mut new.light_theme][key] = id.into();
        new
    };
    for key in 0..3 {
        // A file (even one that can't be used: it shows its fallback) or a built-in.
        for id in ["dusk", "broken", ONE_DARK, ONE_LIGHT] {
            assert_eq!(missing(&catalog, &old, &with(key, id)), None, "{key} {id}");
        }
        assert_eq!(
            missing(&catalog, &old, &with(key, "dawn")).as_deref(),
            Some("No theme dawn in ~/.hive/themes"),
            "{key}"
        );
        // A dotted id no plugin has: a file of yours that is not there (31.2c).
        assert_eq!(
            missing(&catalog, &old, &with(key, "my.dawn")).as_deref(),
            Some("No theme my.dawn in ~/.hive/themes"),
            "{key}"
        );
        // Not an id: `settings::check` says so.
        assert_eq!(missing(&catalog, &old, &with(key, "Dawn")), None, "{key}");
    }
    // A plugin's theme is a theme; one of a plugin read that has no such theme is told so.
    let (dir, pack) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let packed = with_pack(dir.path(), pack.path());
    assert_eq!(missing(&packed, &old, &with(0, "dusk-pack.dawn")), None);
    assert_eq!(
        missing(&packed, &old, &with(0, "dusk-pack.gone")).as_deref(),
        Some("No theme dusk-pack.gone: no plugin in use has it")
    );
    // `system` is a choice of `theme` only.
    assert_eq!(missing(&catalog, &old, &with(0, SYSTEM)), None);
    for key in [1, 2] {
        assert_eq!(
            missing(&catalog, &old, &with(key, SYSTEM)).as_deref(),
            Some("No theme system in ~/.hive/themes")
        );
    }
}

#[cfg(unix)]
#[test]
fn the_folder_is_made_private_and_one_there_keeps_its_mode() {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("hive").join("themes");
    make(&dir).unwrap();
    let mode = |dir: &Path| std::fs::metadata(dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o750)).unwrap();
    make(&dir).unwrap();
    assert_eq!(mode(&dir), 0o750);
    // A file in its place: why.
    let file = home.path().join("file");
    std::fs::write(&file, "").unwrap();
    assert!(make(&file).is_err());
}

#[test]
fn only_a_user_themes_own_regular_file_is_opened() {
    // The folder inside the test's own one, so a file beside it is the test's too.
    let (outer, _) = folder(&[("dusk-out.json", json!({}))]);
    let dir = &outer.path().join("themes");
    std::fs::create_dir(dir).unwrap();
    std::fs::write(dir.join("dusk.json"), "{}").unwrap();
    // Yours wins over the plugin's theme of the same id (31.2c).
    std::fs::write(dir.join("dusk-pack.dawn.json"), "{}").unwrap();
    let pack = tempfile::tempdir().unwrap();
    let catalog = &with_pack(dir, pack.path());
    assert_eq!(file(dir, catalog, "dusk"), Ok(dir.join("dusk.json")));
    assert_eq!(
        file(dir, catalog, ONE_DARK),
        Err("one-dark is a built-in theme: make a new theme that extends it".into())
    );
    assert_eq!(
        file(dir, catalog, "dawn"),
        Err("No theme dawn in ~/.hive/themes".into())
    );
    assert_eq!(
        file(dir, catalog, "dusk-pack.dawn"),
        Ok(dir.join("dusk-pack.dawn.json"))
    );
    // A plugin's theme is the plugin's file, never opened as one of yours.
    assert_eq!(
        file(dir, catalog, "dusk-pack.noon"),
        Err(
            "dusk-pack.noon is the plugin dusk-pack's theme: make a new theme that extends it"
                .into()
        )
    );
    // A folder named as a theme, or a name that is not an id (out of the folder here).
    std::fs::create_dir(dir.join("dir.json")).unwrap();
    std::fs::write(dir.join("Upper.json"), "{}").unwrap();
    for bad in ["dir", "Upper", "../dusk-out"] {
        assert!(file(dir, catalog, bad).is_err(), "{bad}");
    }
    assert!(dir.join("../dusk-out.json").is_file());
    assert_eq!(
        file(dir, catalog, "../dusk-out"),
        Err("No theme ../dusk-out in ~/.hive/themes".into())
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("dusk.json"), dir.join("link.json")).unwrap();
        assert!(file(dir, catalog, "link").is_err());
    }
}

#[test]
fn a_new_theme_extends_the_one_asked_for_and_sets_nothing_yet() {
    let (dir, catalog) = folder(&[("dusk.json", json!({"name": "Dusk", "extends": ONE_LIGHT}))]);
    let dir = dir.path();
    let path = create(dir, &catalog, "dawn", " Dawn \"1\" ", "dusk").unwrap();
    assert_eq!(path, dir.join("dawn.json"));
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        "{\n  \"name\": \"Dawn \\\"1\\\"\",\n  \"extends\": \"dusk\",\n  \"colors\": {}\n}\n"
    );
    // Nothing but the theme is left in the folder.
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    assert_eq!(names, ["dawn.json", "dusk.json"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // It is its parent, under its own name, with no problem.
    let read = Catalog::read(dir);
    let dawn = read.resolve("dawn", Appearance::Dark);
    let dusk = read.resolve("dusk", Appearance::Dark);
    assert_eq!(
        (dawn.name.as_str(), dawn.appearance),
        ("Dawn \"1\"", Appearance::Light)
    );
    // Its hints are its parent's: the identity's only, both being on One Light (33.20).
    assert_eq!(
        (dawn.vars, dawn.problems, dawn.hints),
        (dusk.vars, vec![], dusk.hints)
    );
    // A missing folder is made.
    let gone = dir.join("made");
    create(&gone, &catalog, "dawn", "Dawn", ONE_DARK).unwrap();
    assert!(gone.join("dawn.json").is_file());
}

#[test]
fn a_new_theme_is_refused_with_nothing_written_when_its_id_name_or_parent_is_wrong() {
    let (dir, catalog) = folder(&[("dusk.json", json!({"name": "Dusk"}))]);
    let dir = dir.path();
    let id = "A theme's id is lower case letters, digits, '.', '_' and '-', at most 64 characters";
    let name = "A theme's name is 1 to 64 characters, without control characters";
    let long = "é".repeat(super::super::NAME_LIMIT + 1);
    for (id_, name_, extends, why) in [
        ("Dawn", "Dawn", ONE_DARK, id.to_owned()),
        ("../dawn", "Dawn", ONE_DARK, id.to_owned()),
        ("", "Dawn", ONE_DARK, id.to_owned()),
        (
            "dawn",
            "Dawn",
            "dusk-pack.gone",
            "No theme dusk-pack.gone in ~/.hive/themes".into(),
        ),
        (
            ONE_DARK,
            "Dawn",
            ONE_DARK,
            "one-dark is a built-in name: choose another".into(),
        ),
        (
            ONE_LIGHT,
            "Dawn",
            ONE_DARK,
            "one-light is a built-in name: choose another".into(),
        ),
        (
            SYSTEM,
            "Dawn",
            ONE_DARK,
            "system is a built-in name: choose another".into(),
        ),
        ("dawn", " ", ONE_DARK, name.to_owned()),
        ("dawn", "a\nb", ONE_DARK, name.to_owned()),
        ("dawn", &long, ONE_DARK, name.to_owned()),
        (
            "dawn",
            "Dawn",
            "noon",
            "No theme noon in ~/.hive/themes".into(),
        ),
        (
            "dawn",
            "Dawn",
            SYSTEM,
            "No theme system in ~/.hive/themes".into(),
        ),
        (
            "dusk",
            "Dusk 2",
            ONE_DARK,
            "dusk.json already exists".into(),
        ),
    ] {
        assert_eq!(
            create(dir, &catalog, id_, name_, extends),
            Err(why),
            "{id_} {name_}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("dusk.json")).unwrap(),
        json!({"name": "Dusk"}).to_string()
    );
    // A file the catalog has not seen yet is never written over either.
    std::fs::write(dir.join("noon.json"), "mine").unwrap();
    assert_eq!(
        create(dir, &catalog, "noon", "Noon", ONE_DARK),
        Err("noon.json already exists".into())
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("noon.json")).unwrap(),
        "mine"
    );
    assert!(!dir.join(".noon.json.tmp").exists());
}

#[cfg(unix)]
#[test]
fn a_new_theme_that_cannot_be_written_says_why() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, catalog) = folder(&[]);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let refused = create(dir.path(), &catalog, "dawn", "Dawn", ONE_DARK);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let why = refused.unwrap_err();
    assert!(why.starts_with("Cannot write dawn.json: "), "{why}");
    assert!(!dir.path().join("dawn.json").exists());
}

/// How long a test waits for the watch to see a change (FSEvents' latency, a loaded machine).
const SEEN: Duration = Duration::from_secs(10);

#[tokio::test]
async fn the_watch_wakes_once_a_burst_of_changes_is_over_and_not_for_reading() {
    let (dir, _) = folder(&[("dusk.json", json!({}))]);
    let mut watch = Watch::new(dir.path()).unwrap();
    // FSEvents may still report the file written just before the watch: past those first.
    let quiet = Duration::from_millis(500);
    for _ in 0..20 {
        if tokio::time::timeout(quiet, watch.changed()).await.is_err() {
            break;
        }
    }
    // Reading the folder's files is no change (inotify reports it as an access).
    let _ = Catalog::read(dir.path());
    let woke = tokio::time::timeout(quiet, watch.changed()).await;
    assert!(woke.is_err(), "woke for reading");
    // An editor saving by rename.
    std::fs::write(dir.path().join(".dusk.json.swp"), "{\"name\": \"x\"}").unwrap();
    std::fs::rename(
        dir.path().join(".dusk.json.swp"),
        dir.path().join("dusk.json"),
    )
    .unwrap();
    let started = tokio::time::Instant::now();
    tokio::time::timeout(SEEN, watch.changed()).await.unwrap();
    // The burst's events ended, so at least the quiet time passed since the first.
    assert!(started.elapsed() >= QUIET, "{:?}", started.elapsed());
    std::fs::remove_file(dir.path().join("dusk.json")).unwrap();
    tokio::time::timeout(SEEN, watch.changed()).await.unwrap();
}

#[tokio::test]
async fn a_watch_without_events_waits_forever_and_a_missing_folder_is_not_watched() {
    let (tx, events) = mpsc::channel(1);
    drop(tx);
    let watcher = RecommendedWatcher::new(|_| {}, files::watch_config()).unwrap();
    let mut watch = Watch {
        _watcher: watcher,
        events,
    };
    let waited = tokio::time::timeout(QUIET * 3, watch.changed()).await;
    assert!(waited.is_err());
    let dir = tempfile::tempdir().unwrap();
    assert!(Watch::new(&dir.path().join("gone")).is_err());
}

#[tokio::test]
async fn a_recursive_watch_sees_a_change_in_a_folder_inside() {
    let dir = tempfile::tempdir().unwrap();
    let inner = dir.path().join("themes");
    std::fs::create_dir(&inner).unwrap();
    let mut watch = Watch::recursive(dir.path()).unwrap();
    // FSEvents may still report the folder made just before the watch: past those first.
    let quiet = Duration::from_millis(500);
    for _ in 0..20 {
        if tokio::time::timeout(quiet, watch.changed()).await.is_err() {
            break;
        }
    }
    std::fs::write(inner.join("dusk.json"), "{}").unwrap();
    tokio::time::timeout(SEEN, watch.changed()).await.unwrap();
}

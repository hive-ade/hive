use std::path::{Path, PathBuf};

use hive_protocol::plugin::Contributions;
use serde_json::{Value as Json, json};

use super::*;

/// A valid manifest with `extra`'s keys on top.
fn manifest(id: &str, extra: Json) -> String {
    let mut base = json!({"schema": 1, "api": "1.0", "id": id, "name": "Dusk", "version": "1.0.0"});
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base.to_string()
}

/// Writes `files` (relative path → content) under `dir`.
fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// A plugin folder `dir` holding a valid manifest of `id`, with `extra` keys.
fn plugin(dir: &Path, id: &str, extra: Json) {
    write(dir, &[(manifest::FILE, &manifest(id, extra))]);
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// An absolute folder `name` on this system (`plugins.json` refuses any other).
#[cfg(unix)]
pub(super) fn abs(name: &str) -> String {
    format!("/{name}")
}

#[cfg(windows)]
pub(super) fn abs(name: &str) -> String {
    format!("C:\\{name}")
}

#[test]
fn ids_names_and_paths() {
    for good in ["a", "9", "dusk-pack", &"a".repeat(48)] {
        assert!(is_id(good), "{good}");
    }
    for bad in ["", "-a", "A", "a_b", "a.b", "a/b", &"a".repeat(49)] {
        assert!(!is_id(bad), "{bad}");
    }
    let settings = Path::new("/h/.hive/settings.json");
    assert_eq!(dir(settings), Path::new("/h/.hive/plugins"));
    assert_eq!(file(settings), Path::new("/h/.hive/plugins.json"));
    assert_eq!(clip(&"x".repeat(80)), "x".repeat(80));
    assert_eq!(clip(&"é".repeat(81)), format!("{}…", "é".repeat(80)));
}

#[cfg(unix)]
#[test]
fn the_folder_is_made_private() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp();
    let dir = home.path().join("hive/plugins");
    make(&dir).unwrap();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    // Again: already there.
    make(&dir).unwrap();
}

#[test]
fn a_valid_folder_passes() {
    let home = temp();
    let dir = home.path();
    plugin(
        dir,
        "dusk",
        json!({"grammars": ["grammars/a.json"], "themes": ["themes/dusk.json"]}),
    );
    write(
        dir,
        &[
            ("grammars/a.json", &grammar("Dusk", "*.dusk")),
            ("themes/dusk.json", DUSK),
            ("README.md", "r"),
        ],
    );
    let checked = check(dir);
    assert_eq!(checked.problems, Vec::<String>::new());
    assert!(checked.usable());
    assert!(!checked.code);
    assert_eq!(checked.manifest.unwrap().grammars, ["grammars/a.json"]);
    let read: Vec<(&str, &str, &str)> = (checked.grammars.iter())
        .map(|g| (g.plugin.as_str(), g.file.as_str(), g.name.as_str()))
        .collect();
    assert_eq!(read, [("dusk", "grammars/a.json", "Dusk")]);
}

/// A valid grammar named `name` for the files `files`.
fn grammar(name: &str, files: &str) -> String {
    let start = json!([{"match": "#.*", "token": "comment"}]);
    json!({"name": name, "files": [files], "states": {"start": start}}).to_string()
}

#[test]
fn a_grammar_is_checked_whole() {
    let home = temp();
    let dir = home.path();
    let grammars = [
        "grammars/a.json",
        "grammars/b.json",
        "grammars/c.json",
        "grammars/d.json",
    ];
    plugin(dir, "dusk", json!({"grammars": grammars}));
    let slow = json!({"name": "Slow", "files": ["*.slow"],
                      "states": {"start": [{"match": "(a+)+b", "token": "plain"}]}});
    write(
        dir,
        &[
            ("grammars/a.json", &grammar("Dusk", "*.dusk")),
            ("grammars/b.json", &slow.to_string()),
            ("grammars/c.json", &grammar("dusk", "*.dawn")),
            ("grammars/d.json", &grammar("Dawn", "*.dawn")),
        ],
    );
    let checked = check(dir);
    assert_eq!(
        checked.problems,
        [
            "grammars/b.json: states.start[0].match nests quantifiers, as (a+)+ does, which can take very long",
            "grammars/c.json: another grammar of this plugin is named dusk",
            "grammars/d.json: *.dawn is grammars/c.json's already",
        ]
    );
    assert!(!checked.usable());
    // What passed is kept, for the problems' sake only: an unusable plugin's grammars are
    // never used.
    assert_eq!(checked.grammars.len(), 3);
}

#[cfg(unix)]
#[test]
fn a_grammar_that_cannot_be_opened_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp();
    let dir = home.path();
    plugin(dir, "dusk", json!({"grammars": ["grammars/a.json"]}));
    write(dir, &[("grammars/a.json", &grammar("Dusk", "*.dusk"))]);
    let file = dir.join("grammars/a.json");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let checked = check(dir);
    if nix::unistd::geteuid().is_root() {
        assert_eq!(checked.problems, Vec::<String>::new());
    } else {
        assert_eq!(checked.problems.len(), 1, "{:?}", checked.problems);
        assert!(checked.problems[0].starts_with("grammars/a.json: "));
        assert!(checked.grammars.is_empty());
    }
}

/// A valid theme file.
const DUSK: &str = r##"{"name": "Dusk", "extends": "one-dark", "colors": {"bg": "#101010"}}"##;

#[test]
fn a_theme_is_checked_as_the_themes_folders_are() {
    let home = temp();
    let dir = home.path();
    let themes = json!({"themes": ["themes/dusk.json", "themes/bad.json", "themes/value.json"]});
    plugin(dir, "dusk", themes);
    write(
        dir,
        &[
            ("themes/dusk.json", DUSK),
            ("themes/bad.json", r#"{"name": "Bad"}"#),
            (
                "themes/value.json",
                r#"{"extends": "one-dark", "colors": {"bg": "red"}}"#,
            ),
        ],
    );
    assert_eq!(
        check(dir).problems,
        [
            "themes/bad.json: a theme without \"extends\" needs \"appearance\": \"dark\" or \"light\"",
            "themes/value.json: colors.bg must be a color like #rrggbb (got \"red\")",
        ]
    );
}

#[cfg(unix)]
#[test]
fn a_theme_that_cannot_be_opened_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp();
    let dir = home.path();
    plugin(dir, "dusk", json!({"themes": ["themes/dusk.json"]}));
    write(dir, &[("themes/dusk.json", DUSK)]);
    let file = dir.join("themes/dusk.json");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let problems = check(dir).problems;
    if nix::unistd::geteuid().is_root() {
        // Root opens it anyway: it is read and passes.
        assert_eq!(problems, Vec::<String>::new());
    } else {
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with("themes/dusk.json: "),
            "{problems:?}"
        );
    }
}

#[test]
fn a_declared_file_must_be_there_and_within_its_limit() {
    let home = temp();
    let dir = home.path();
    plugin(
        dir,
        "dusk",
        json!({
            "grammars": ["grammars/a.json", "grammars/b.json"],
            "themes": ["themes/dusk.json", "themes/big.json"],
            "commands": [{"id": "c", "label": "C"}],
        }),
    );
    // A grammar padded to the limit is read; one byte more is not.
    let valid = grammar("Dusk", "*.dusk");
    let at_limit = valid.clone() + &" ".repeat(GRAMMAR_FILE_LIMIT as usize - valid.len());
    let over = "x".repeat(crate::theme::FILE_LIMIT as usize + 1);
    write(
        dir,
        &[
            ("grammars/a.json", &at_limit),
            ("grammars/b.json", &format!("{at_limit} ")),
            ("themes/big.json", &over),
        ],
    );
    let checked = check(dir);
    assert_eq!(
        checked.problems,
        [
            "grammars/b.json: larger than 65536 bytes",
            "themes/dusk.json: there is none, and hive-plugin.json names it",
            "themes/big.json: larger than 65536 bytes",
            "plugin.wasm: there is none, and the manifest's commands, views, status items or events need it",
        ]
    );
    assert!(!checked.usable());
    assert!(checked.manifest.is_some());
    assert_eq!(checked.grammars.len(), 1);
}

#[test]
fn the_code_is_within_its_limit() {
    let home = temp();
    let dir = home.path();
    plugin(
        dir,
        "dusk",
        json!({"status": [{"id": "s", "side": "left"}]}),
    );
    let wasm = std::fs::File::create(dir.join(WASM)).unwrap();
    wasm.set_len(WASM_LIMIT).unwrap();
    let checked = check(dir);
    assert_eq!(checked.problems, Vec::<String>::new());
    assert!(checked.code);
    wasm.set_len(WASM_LIMIT + 1).unwrap();
    assert_eq!(
        check(dir).problems,
        ["plugin.wasm: larger than 33554432 bytes"]
    );
    // Code a data plugin does not need is still counted, never refused.
    plugin(dir, "dusk", json!({}));
    wasm.set_len(1).unwrap();
    let checked = check(dir);
    assert!(checked.usable() && checked.code);
}

#[test]
fn a_manifest_that_cannot_be_read_is_said() {
    let home = temp();
    let dir = home.path();
    assert_eq!(check(dir).problems, ["hive-plugin.json: there is none"]);
    write(dir, &[(manifest::FILE, "not json")]);
    let checked = check(dir);
    assert_eq!(checked.manifest, None);
    assert!(!checked.usable());
    assert_eq!(
        checked.problems,
        ["hive-plugin.json line 1, column 2: expected ident"]
    );
    let big = format!("{{\"id\": \"{}\"}}", "a".repeat(MANIFEST_LIMIT as usize));
    write(dir, &[(manifest::FILE, &big)]);
    assert_eq!(
        check(dir).problems,
        ["hive-plugin.json: larger than 65536 bytes"]
    );
    // At the limit it is read (and then found wanting).
    let mut text = manifest("dusk", json!({})).into_bytes();
    text.resize(MANIFEST_LIMIT as usize, b' ');
    std::fs::write(dir.join(manifest::FILE), text).unwrap();
    assert_eq!(check(dir).problems, Vec::<String>::new());
}

#[test]
fn a_plugin_is_a_folder() {
    let home = temp();
    let file = home.path().join("file");
    write(home.path(), &[("file", "x")]);
    assert_eq!(
        check(&file).problems,
        [
            "the plugin is not a folder (links are not followed)",
            "hive-plugin.json: there is none"
        ]
    );
    let missing = check(&home.path().join("missing")).problems;
    assert!(
        missing[0].starts_with("cannot read the plugin's folder: "),
        "{missing:?}"
    );
}

#[cfg(unix)]
mod hostile {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_link_anywhere_is_refused_and_never_followed() {
        let home = temp();
        let dir = home.path().join("p");
        let outside = home.path().join("outside");
        write(&outside, &[("secret.json", "{}"), ("big", "x")]);
        plugin(&dir, "dusk", json!({"themes": ["themes/dusk.json"]}));
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        symlink(outside.join("secret.json"), dir.join("themes/dusk.json")).unwrap();
        symlink(&outside, dir.join("folder")).unwrap();
        let checked = check(&dir);
        assert_eq!(
            checked.problems,
            [
                "folder: a link (a plugin holds no links)",
                "themes/dusk.json: a link (a plugin holds no links)",
                "themes/dusk.json: there is none, and hive-plugin.json names it",
            ]
        );
        // The manifest itself, and the plugin's folder.
        let manifest_dir = home.path().join("m");
        std::fs::create_dir_all(&manifest_dir).unwrap();
        let real = home.path().join("real.json");
        std::fs::write(&real, manifest("dusk", json!({}))).unwrap();
        symlink(&real, manifest_dir.join(manifest::FILE)).unwrap();
        assert_eq!(
            check(&manifest_dir).problems,
            [
                "hive-plugin.json: a link (a plugin holds no links)",
                "hive-plugin.json: there is none"
            ]
        );
        let linked = home.path().join("linked");
        symlink(&dir, &linked).unwrap();
        assert_eq!(
            check(&linked).problems[0],
            "the plugin is not a folder (links are not followed)"
        );
    }

    #[test]
    fn a_fifo_or_a_socket_is_not_a_file() {
        let home = temp();
        let dir = home.path();
        plugin(dir, "dusk", json!({}));
        nix::unistd::mkfifo(&dir.join("pipe"), nix::sys::stat::Mode::S_IRWXU).unwrap();
        assert_eq!(check(dir).problems, ["pipe: not a regular file"]);
    }

    #[test]
    fn a_manifest_swapped_for_a_fifo_is_not_waited_on() {
        let home = temp();
        let path = home.path().join("fifo");
        nix::unistd::mkfifo(&path, nix::sys::stat::Mode::S_IRWXU).unwrap();
        let err = read(&path, 10).unwrap_err();
        assert_eq!(err.to_string(), "not a regular file");
    }

    #[test]
    fn a_name_that_is_not_utf8_is_said() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let home = temp();
        let dir = home.path();
        plugin(dir, "dusk", json!({}));
        // A name read with a replacement character is refused, whether the system wrote one or
        // the bytes were not UTF-8 (macOS' APFS refuses those).
        std::fs::write(dir.join("odd\u{fffd}"), "x").unwrap();
        let name = OsStr::from_bytes(b"bad\xff");
        let bytes = std::fs::write(dir.join(name), "x").is_ok();
        let mut want = vec!["odd\u{fffd}: a file name that is not UTF-8"];
        if bytes {
            want.insert(0, "bad\u{fffd}: a file name that is not UTF-8");
        }
        assert_eq!(check(dir).problems, want);
    }

    #[test]
    fn an_unreadable_folder_is_said() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let home = temp();
        let dir = home.path().join("p");
        plugin(&dir, "dusk", json!({}));
        let shut = dir.join("shut");
        std::fs::create_dir(&shut).unwrap();
        mode(&shut, 0o000);
        let problems = check(&dir).problems;
        mode(&shut, 0o700);
        mode(&dir, 0o000);
        let whole = check(&dir).problems;
        mode(&dir, 0o700);
        // Root reads anything: both folders are read, and the plugin passes.
        if nix::unistd::geteuid().is_root() {
            assert_eq!(problems, Vec::<String>::new());
            assert_eq!(whole, Vec::<String>::new());
            return;
        }
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with("shut: "), "{problems:?}");
        // The plugin's folder itself.
        let problems = whole;
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems[0].starts_with("the plugin's folder: "),
            "{problems:?}"
        );
        assert!(
            problems[1].starts_with("hive-plugin.json: "),
            "{problems:?}"
        );
    }
}

#[test]
fn at_most_256_files_and_folders() {
    let home = temp();
    let dir = home.path();
    plugin(dir, "dusk", json!({}));
    // The manifest, a folder and 254 files: 256.
    for i in 0..254 {
        write(dir, &[(&format!("data/f{i:03}"), "")]);
    }
    assert_eq!(check(dir).problems, Vec::<String>::new());
    write(dir, &[("data/f254", "")]);
    assert_eq!(check(dir).problems, ["more than 256 files and folders"]);
}

#[test]
fn a_flat_folder_of_257_files_stops_the_walk() {
    let home = temp();
    let dir = home.path();
    // A theme it names that is not there: the walk stopped before it could know.
    plugin(dir, "dusk", json!({"themes": ["themes/gone.json"]}));
    for i in 0..256 {
        write(dir, &[(&format!("f{i:03}"), "")]);
    }
    let checked = check(dir);
    assert_eq!(checked.problems, ["more than 256 files and folders"]);
    // Its manifest is still read, past the entries the walk never reached.
    assert_eq!(checked.manifest.unwrap().id, "dusk");
    std::fs::remove_file(dir.join(manifest::FILE)).unwrap();
    write(dir, &[("f256", "")]);
    let problems = check(dir).problems;
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(
        problems[1].starts_with("hive-plugin.json: "),
        "{problems:?}"
    );
    assert!(!problems[1].contains("there is none"), "{problems:?}");
}

#[test]
fn at_most_64_mib_in_all() {
    let home = temp();
    let dir = home.path();
    plugin(dir, "dusk", json!({}));
    let size = std::fs::metadata(dir.join(manifest::FILE)).unwrap().len();
    // Sparse: the size counts, never the disk.
    let big = std::fs::File::create(dir.join("big")).unwrap();
    big.set_len(FOLDER_LIMIT - size).unwrap();
    assert_eq!(check(dir).problems, Vec::<String>::new());
    big.set_len(FOLDER_LIMIT - size + 1).unwrap();
    assert_eq!(
        check(dir).problems,
        ["the plugin is larger than 67108864 bytes"]
    );
}

#[test]
fn at_most_8_folders_deep() {
    let home = temp();
    let dir = home.path();
    plugin(dir, "dusk", json!({}));
    write(dir, &[("a/b/c/d/e/f/g/h/file", "")]);
    assert_eq!(check(dir).problems, Vec::<String>::new());
    write(dir, &[("a/b/c/d/e/f/g/h/i/file", "")]);
    assert_eq!(
        check(dir).problems,
        ["a/b/c/d/e/f/g/h/i: more than 8 folders deep"]
    );
}

#[test]
fn problems_are_capped() {
    let many: Vec<String> = (0..40).map(|i| format!("p{i}")).collect();
    let capped = capped(many.clone());
    assert_eq!(capped.len(), PROBLEM_LIMIT + 1);
    assert_eq!(capped[..PROBLEM_LIMIT], many[..PROBLEM_LIMIT]);
    assert_eq!(capped[PROBLEM_LIMIT], "… and 8 more");
    assert_eq!(super::capped(many[..32].to_vec()).len(), 32);
}

/// A Hive folder: `plugins/` and `plugins.json`.
struct Hive {
    _home: tempfile::TempDir,
    dir: PathBuf,
    file: PathBuf,
}

impl Hive {
    fn new() -> Self {
        let home = temp();
        let dir = home.path().join("plugins");
        let file = home.path().join("plugins.json");
        std::fs::create_dir(&dir).unwrap();
        Self {
            _home: home,
            dir,
            file,
        }
    }

    fn install(&self, entries: Json) {
        std::fs::write(&self.file, json!({ "plugins": entries }).to_string()).unwrap();
    }

    fn read(&self) -> Catalog {
        Catalog::read(&self.dir, &self.file)
    }
}

fn problems(catalog: &Catalog) -> Vec<(String, String)> {
    let Control::PluginProblems { problems } = catalog.problems() else {
        unreachable!()
    };
    let pairs = problems.into_iter().map(|p| (p.plugin, p.message));
    pairs.collect()
}

fn pair(plugin: &str, message: &str) -> (String, String) {
    (plugin.to_owned(), message.to_owned())
}

#[test]
fn the_commands_of_the_plugins_in_use_are_the_keymaps() {
    let hive = Hive::new();
    let commands = json!({"commands": [
        {"id": "restart", "label": "Restart container"},
        {"id": "logs", "label": "Show logs"},
    ]});
    for id in ["docker", "off", "second"] {
        plugin(&hive.dir.join(id), id, commands.clone());
        write(&hive.dir.join(id), &[(WASM, "\0asm")]);
    }
    // Its manifest read but not usable: its commands listed, never in use.
    plugin(&hive.dir.join("broken"), "broken", commands.clone());
    let source = json!({"kind": "folder", "path": abs("p")});
    hive.install(json!({
        "docker": {"enabled": true, "source": source},
        "off": {"enabled": false, "source": source},
        "second": {"enabled": true, "source": source},
        "broken": {"enabled": true, "source": source},
    }));
    let catalog = hive.read();
    assert_eq!(
        catalog.commands(),
        [
            "docker.restart",
            "docker.logs",
            "second.restart",
            "second.logs"
        ]
    );
    assert_eq!(
        catalog.command("docker", "logs"),
        Some(("Dusk", "Show logs"))
    );
    assert_eq!(catalog.command("docker", "gone"), None);
    assert_eq!(catalog.command("off", "logs"), None);
    assert_eq!(catalog.command("broken", "logs"), None);
    assert_eq!(catalog.command("nowhere", "logs"), None);
    // Every plugin's list says its commands, in the manifest's order.
    let broken = &catalog.plugins()[0].info;
    assert!(!broken.usable);
    let ids: Vec<&str> = broken.commands.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["restart", "logs"]);
    assert_eq!(broken.commands[0].label, "Restart container");
    assert_eq!(Catalog::default().commands(), Vec::<String>::new());
}

#[test]
fn the_catalog_lists_every_plugin_with_its_state() {
    let hive = Hive::new();
    let asks = json!({"permissions": {"process": ["docker"], "notify": true}});
    plugin(&hive.dir.join("on"), "on", asks.clone());
    plugin(&hive.dir.join("off"), "off", json!({}));
    plugin(
        &hive.dir.join("by-hand"),
        "by-hand",
        json!({"description": "d"}),
    );
    write(&hive.dir.join("broken"), &[(manifest::FILE, "{}")]);
    hive.install(json!({
        "on": {"enabled": true, "source": {"kind": "folder", "path": abs("src-on")},
               "granted": {"process": ["docker", "rm"], "files": true, "notify": true}},
        "off": {"enabled": false, "source": {"kind": "git", "url": "https://x.com/off", "ref": "v1", "commit": "c"}},
        "broken": {"enabled": true, "source": {"kind": "folder", "path": abs("src-broken")}},
    }));
    let catalog = hive.read();
    let ids: Vec<&str> = catalog
        .plugins()
        .iter()
        .map(|p| p.info.id.as_str())
        .collect();
    assert_eq!(ids, ["broken", "by-hand", "off", "on"]);
    let info = |id: &str| {
        let plugin = catalog.plugins().iter().find(|p| p.info.id == id).unwrap();
        plugin.info.clone()
    };
    let on = info("on");
    assert!(on.enabled && on.usable);
    assert_eq!(on.name, "Dusk");
    assert_eq!(on.version, "1.0.0");
    assert_eq!(
        on.source,
        Some(PluginSource::Folder {
            path: abs("src-on")
        })
    );
    // Only what the manifest asks.
    assert_eq!(
        on.granted,
        Permissions {
            process: vec!["docker".into()],
            notify: true,
            ..Permissions::default()
        }
    );
    assert_eq!(on.permissions.process, ["docker"]);
    let off = info("off");
    assert!(!off.enabled && off.usable);
    let by_hand = info("by-hand");
    assert!(!by_hand.enabled && by_hand.usable);
    assert_eq!(by_hand.source, None);
    assert_eq!(by_hand.description, "d");
    assert_eq!(by_hand.granted, Permissions::default());
    let broken = info("broken");
    // The user's switch as stored, though it can't be used: never in use.
    assert!(broken.enabled && !broken.usable);
    assert_eq!(catalog.plugins()[0].enabled(), None);
    assert_eq!(broken.name, "broken");
    assert_eq!(broken.version, "");
    assert_eq!(broken.contributes, Contributions::default());
    let enabled: Vec<&str> = catalog.enabled().map(|p| p.info.id.as_str()).collect();
    assert_eq!(enabled, ["on"]);
    let on_plugin = catalog.enabled().next().unwrap();
    assert_eq!(on_plugin.dir, hive.dir.join("on"));
    assert_eq!(on_plugin.enabled().unwrap().id, "on");
    assert_eq!(on_plugin.granted().process, ["docker"]);
    assert_eq!(catalog.plugins()[2].enabled(), None);
    assert_eq!(catalog.plugins()[0].manifest, None);
    let found = problems(&catalog);
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(found.iter().all(|(plugin, _)| plugin == "broken"));
    assert_eq!(
        found[0].1,
        "hive-plugin.json: schema is missing: write \"schema\": 1"
    );
    let Control::Plugins { plugins } = catalog.list() else {
        unreachable!()
    };
    assert_eq!(plugins.len(), 4);
    assert_eq!(plugins[3], on);
}

#[test]
fn the_folder_and_the_manifest_name_the_same_id() {
    let hive = Hive::new();
    plugin(
        &hive.dir.join("dusk"),
        "dawn",
        json!({"description": "d", "permissions": {"notify": true}}),
    );
    let catalog = hive.read();
    let info = &catalog.plugins()[0].info;
    assert!(!info.usable);
    // What its manifest says is still shown.
    assert_eq!(
        (
            info.name.as_str(),
            info.version.as_str(),
            info.description.as_str()
        ),
        ("Dusk", "1.0.0", "d")
    );
    assert!(info.permissions.notify);
    assert_eq!(catalog.plugins()[0].manifest, None);
    assert_eq!(
        problems(&catalog),
        [pair(
            "dusk",
            "hive-plugin.json: id is dawn, but the plugin's folder is dusk"
        )]
    );
    // A bad id is said once, by the manifest's own problem.
    plugin(&hive.dir.join("dusk"), "Dusk", json!({}));
    let found = problems(&hive.read());
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.starts_with("hive-plugin.json: id must be"));
}

#[test]
fn the_folder_holds_plugins_named_by_their_ids() {
    let hive = Hive::new();
    plugin(&hive.dir.join("ok"), "ok", json!({}));
    write(&hive.dir, &[(".DS_Store", ""), ("Bad Name/x", "")]);
    std::fs::create_dir(hive.dir.join(".installing")).unwrap();
    hive.install(
        json!({"gone": {"enabled": true, "source": {"kind": "folder", "path": abs("g")}}}),
    );
    let catalog = hive.read();
    let ids: Vec<&str> = catalog
        .plugins()
        .iter()
        .map(|p| p.info.id.as_str())
        .collect();
    assert_eq!(ids, ["ok"]);
    assert_eq!(
        problems(&catalog),
        [
            pair(
                "",
                "~/.hive/plugins/Bad Name: a plugin's folder is named by its id: lower case letters, digits and '-'"
            ),
            pair(
                "gone",
                "plugins.json names gone, which is not in ~/.hive/plugins"
            ),
        ]
    );
    let folder = |hive: &Hive| -> Vec<String> {
        let found = problems(&hive.read());
        let named = found.into_iter().filter(|(plugin, _)| plugin.is_empty());
        named.map(|(_, message)| message).collect()
    };
    // Every bad name is named up to the limit (with `gone`'s problem, which is a plugin's)…
    for i in 0..31 {
        std::fs::create_dir(hive.dir.join(format!("Bad{i:02}"))).unwrap();
    }
    let at_limit = folder(&hive);
    assert_eq!(at_limit.len(), PROBLEM_LIMIT);
    assert!(at_limit.iter().all(|line| !line.starts_with('…')));
    // …and counted past it.
    for i in 31..40 {
        std::fs::create_dir(hive.dir.join(format!("Bad{i:02}"))).unwrap();
    }
    let past = folder(&hive);
    assert_eq!(past.len(), PROBLEM_LIMIT + 1);
    assert_eq!(past[PROBLEM_LIMIT], "… and 9 more");
}

#[test]
fn a_missing_folder_has_no_plugin() {
    let hive = Hive::new();
    std::fs::remove_dir(&hive.dir).unwrap();
    assert_eq!(hive.read(), Catalog::default());
    // A file where the folder should be.
    std::fs::write(&hive.dir, "").unwrap();
    let found = problems(&hive.read());
    assert_eq!(found.len(), 1);
    assert!(
        found[0].1.starts_with("Cannot read ~/.hive/plugins: "),
        "{found:?}"
    );
}

#[test]
fn a_bad_plugins_file_leaves_every_plugin_off() {
    let hive = Hive::new();
    plugin(&hive.dir.join("ok"), "ok", json!({}));
    std::fs::write(&hive.file, "[").unwrap();
    let catalog = hive.read();
    assert!(!catalog.plugins()[0].info.enabled);
    let found = problems(&catalog);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "");
    assert!(found[0].1.starts_with("Ignoring ~/.hive/plugins.json"));
}

#[test]
fn a_dev_plugin_is_read_in_place() {
    let hive = Hive::new();
    let src = temp();
    plugin(src.path(), "dusk", json!({}));
    plugin(
        &hive.dir.join("dusk"),
        "dusk",
        json!({"description": "installed"}),
    );
    let path = src.path().to_string_lossy().into_owned();
    hive.install(json!({"dusk": {"enabled": true, "source": {"kind": "dev", "path": path}}}));
    let catalog = hive.read();
    assert_eq!(catalog.plugins().len(), 1);
    let dusk = &catalog.plugins()[0];
    assert_eq!(dusk.dir, src.path());
    assert_eq!(dusk.info.description, "");
    assert!(dusk.info.enabled);
    assert_eq!(
        problems(&catalog),
        [pair(
            "dusk",
            "~/.hive/plugins/dusk is not read while dusk is loaded from its own folder (dev)"
        )]
    );
}

#[test]
fn at_most_64_plugins_are_read() {
    let hive = Hive::new();
    for i in 0..PLUGIN_LIMIT {
        let id = format!("p{i:03}");
        std::fs::create_dir(hive.dir.join(&id)).unwrap();
    }
    let catalog = hive.read();
    assert_eq!(catalog.plugins().len(), PLUGIN_LIMIT);
    assert!(
        problems(&catalog)
            .iter()
            .all(|(plugin, _)| !plugin.is_empty())
    );
    for i in PLUGIN_LIMIT..PLUGIN_LIMIT + 40 {
        std::fs::create_dir(hive.dir.join(format!("p{i:03}"))).unwrap();
    }
    let catalog = hive.read();
    assert_eq!(catalog.plugins().len(), PLUGIN_LIMIT);
    assert_eq!(catalog.plugins()[63].info.id, "p063");
    let folder: Vec<String> = problems(&catalog)
        .into_iter()
        .filter(|(plugin, _)| plugin.is_empty())
        .map(|(_, message)| message)
        .collect();
    // 32 named (clipped), 8 counted.
    assert_eq!(folder.len(), 1);
    assert!(
        folder[0].starts_with("Only 64 plugins are read: p064, p065, "),
        "{folder:?}"
    );
    assert!(folder[0].ends_with("… and 8 more ignored"), "{folder:?}");
    // One past the limit: named, none counted.
    for i in PLUGIN_LIMIT + 1..PLUGIN_LIMIT + 40 {
        std::fs::remove_dir(hive.dir.join(format!("p{i:03}"))).unwrap();
    }
    let folder: Vec<String> = problems(&hive.read())
        .into_iter()
        .filter(|(plugin, _)| plugin.is_empty())
        .map(|(_, message)| message)
        .collect();
    assert_eq!(folder, ["Only 64 plugins are read: p064 ignored"]);
}

#[test]
fn a_dev_plugin_is_never_pushed_out_by_folders() {
    let hive = Hive::new();
    for i in 0..PLUGIN_LIMIT {
        std::fs::create_dir(hive.dir.join(format!("p{i:03}"))).unwrap();
    }
    let src = temp();
    plugin(src.path(), "zz-dev", json!({}));
    let path = src.path().to_string_lossy().into_owned();
    hive.install(json!({
        "zz-dev": {"enabled": true, "source": {"kind": "dev", "path": path}},
        "p063": {"enabled": true, "source": {"kind": "folder", "path": abs("p063")}},
    }));
    let catalog = hive.read();
    let ids: Vec<&str> = catalog
        .plugins()
        .iter()
        .map(|p| p.info.id.as_str())
        .collect();
    assert_eq!(ids.len(), PLUGIN_LIMIT);
    assert_eq!(ids.last(), Some(&"zz-dev"));
    assert!(!ids.contains(&"p063"));
    let found = problems(&catalog);
    assert!(
        found.contains(&pair("", "Only 64 plugins are read: p063 ignored")),
        "{found:?}"
    );
    // Its folder is there: past the plugins read, not missing.
    assert!(
        found.contains(&pair("p063", "p063 is not read: only 64 plugins are read")),
        "{found:?}"
    );
}

#[test]
fn a_layout_change_naming_a_plugin_not_in_use_is_its_problem() {
    let hive = Hive::new();
    let moves = json!({"layout": [{"move": "dock.n", "to": "statusbar.right"}]});
    plugin(&hive.dir.join("mover"), "mover", moves);
    let dock = json!({"status": [{"id": "n", "side": "left"}]});
    plugin(&hive.dir.join("dock"), "dock", dock);
    write(&hive.dir.join("dock"), &[(WASM, "\0asm")]);
    let on = |dock: bool| {
        json!({
            "mover": {"enabled": true, "source": {"kind": "folder", "path": abs("m")}},
            "dock": {"enabled": dock, "source": {"kind": "folder", "path": abs("d")}},
        })
    };
    hive.install(on(false));
    let catalog = hive.read();
    assert_eq!(
        problems(&catalog),
        [pair(
            "mover",
            "hive-plugin.json: layout[0].move: no plugin in use has dock.n"
        )]
    );
    // Still in use: only that change is left out.
    assert_eq!(catalog.enabled().count(), 1);
    hive.install(on(true));
    assert_eq!(problems(&hive.read()), Vec::<(String, String)>::new());
}

#[test]
fn a_plugin_turned_off_for_its_crashes_gives_up_its_grammars_and_elements() {
    let hive = Hive::new();
    // `dock` comes first: its grammar and its status item.
    let dock = json!({"status": [{"id": "n", "side": "left"}], "grammars": ["grammars/a.json"]});
    plugin(&hive.dir.join("dock"), "dock", dock);
    let a = ("grammars/a.json", grammar("Dusk", "*.dusk"));
    write(&hive.dir.join("dock"), &[(WASM, "\0asm"), (a.0, &a.1)]);
    let mover = json!({"layout": [{"move": "dock.n", "to": "statusbar.right"}],
        "grammars": ["grammars/a.json"]});
    plugin(&hive.dir.join("mover"), "mover", mover);
    write(&hive.dir.join("mover"), &[(a.0, &a.1)]);
    let on = json!({"enabled": true, "source": {"kind": "folder", "path": abs("p")}});
    hive.install(json!({"dock": on, "mover": on}));
    let mut catalog = hive.read();
    let taken = "grammars/a.json: not used: Dusk is dock's (Dusk)";
    assert_eq!(problems(&catalog), [pair("mover", taken)]);
    assert_eq!(used(&catalog), ["dock/Dusk"]);
    // Turned off: its grammar is no longer used (the other one's is), and its element is no
    // plugin's in use.
    let stopped = BTreeMap::from([("dock".to_owned(), "it crashed".to_owned())]);
    catalog.set_stopped(&stopped);
    let moved = "hive-plugin.json: layout[0].move: no plugin in use has dock.n";
    assert_eq!(problems(&catalog), [pair("mover", moved)]);
    assert_eq!(used(&catalog), ["mover/Dusk"]);
    // On again: as read.
    catalog.set_stopped(&BTreeMap::new());
    assert_eq!(catalog, hive.read());
}

#[test]
fn only_a_plugin_turned_off_for_its_crashes_changes_nothing_read_of_the_others() {
    let hive = Hive::new();
    plugin(&hive.dir.join("dock"), "dock", json!({}));
    let on = json!({"enabled": true, "source": {"kind": "folder", "path": abs("p")}});
    hive.install(json!({ "dock": on }));
    let running = hive.read().find("dock").cloned().unwrap();
    let mut stopped = running.clone();
    stopped.info.stopped = Some("it crashed".into());
    assert!(only_stopped(Some(&running), Some(&stopped)));
    // Turned on again, or anything else changed with it: a change.
    assert!(!only_stopped(Some(&stopped), Some(&running)));
    let mut granted = stopped.clone();
    granted.info.granted.notify = true;
    assert!(!only_stopped(Some(&running), Some(&granted)));
    // Nor one that came or went.
    assert!(!only_stopped(None, Some(&stopped)));
    assert!(!only_stopped(Some(&running), None));
}

#[test]
fn sent_tells_only_what_changed() {
    let hive = Hive::new();
    let mut sent = Sent::default();
    let none = json!([]);
    let [list, problems, grammars, layout] = sent.messages();
    assert_eq!(*list, Control::Plugins { plugins: vec![] });
    assert_eq!(*problems, Control::PluginProblems { problems: vec![] });
    assert_eq!(*grammars, Control::PluginGrammars { grammars: vec![] });
    assert!(matches!(layout, Control::Layout { changes, .. } if changes.is_empty()));
    assert_eq!(sent.update(hive.read(), &none), Vec::<Control>::new());
    plugin(&hive.dir.join("ok"), "ok", json!({}));
    let changed = sent.update(hive.read(), &none);
    assert_eq!(changed.len(), 1);
    assert!(matches!(&changed[0], Control::Plugins { plugins } if plugins.len() == 1));
    assert_eq!(sent.catalog().plugins().len(), 1);
    write(&hive.dir.join("ok"), &[(manifest::FILE, "{")]);
    let changed = sent.update(hive.read(), &none);
    assert_eq!(changed.len(), 2);
    assert!(matches!(&changed[1], Control::PluginProblems { problems } if problems.len() == 1));
    assert_eq!(*sent.messages()[1], changed[1]);
    assert_eq!(sent.update(hive.read(), &none), Vec::<Control>::new());
    // A grammar of a plugin switched on: the list and the grammars change.
    plugin(
        &hive.dir.join("ok"),
        "ok",
        json!({"grammars": ["grammars/a.json"]}),
    );
    write(
        &hive.dir.join("ok"),
        &[("grammars/a.json", &grammar("Dusk", "*.dusk"))],
    );
    hive.install(json!({"ok": {"enabled": true, "source": {"kind": "folder", "path": abs("ok")}}}));
    let changed = sent.update(hive.read(), &none);
    assert_eq!(changed.len(), 3, "{changed:?}");
    assert!(matches!(&changed[2], Control::PluginGrammars { grammars } if grammars.len() == 1));
    assert_eq!(*sent.messages()[2], changed[2]);
    assert_eq!(sent.update(hive.read(), &none), Vec::<Control>::new());
    // The user's own layout changed: only the layout.
    let hidden = json!([{"hide": "titlebar.update"}]);
    let changed = sent.update(hive.read(), &hidden);
    assert!(matches!(&changed[..], [Control::Layout { changes, .. }] if changes.len() == 1));
    assert_eq!(*sent.messages()[3], changed[0]);
}

/// The names of the grammars `catalog` sends, each `<plugin>/<name>`.
fn used(catalog: &Catalog) -> Vec<String> {
    let Control::PluginGrammars { grammars } = catalog.grammars() else {
        unreachable!()
    };
    grammars
        .iter()
        .map(|g| format!("{}/{}", g.plugin, g.name))
        .collect()
}

#[test]
fn only_the_plugins_in_use_bring_grammars() {
    let hive = Hive::new();
    let with = |files: &[&str]| json!({"grammars": files});
    for id in ["a-on", "b-off", "c-broken", "d-clash", "e-on"] {
        let files = ["grammars/one.json", "grammars/two.json"];
        plugin(&hive.dir.join(id), id, with(&files));
    }
    let dir = |id: &str| hive.dir.join(id);
    write(
        &dir("a-on"),
        &[
            ("grammars/one.json", &grammar("Dusk", "*.dusk")),
            ("grammars/two.json", &grammar("Dawn", "*.dawn")),
        ],
    );
    write(
        &dir("b-off"),
        &[
            ("grammars/one.json", &grammar("Noon", "*.noon")),
            ("grammars/two.json", &grammar("Night", "*.night")),
        ],
    );
    write(
        &dir("c-broken"),
        &[
            ("grammars/one.json", &grammar("Moon", "*.moon")),
            ("grammars/two.json", "{"),
        ],
    );
    // Another plugin's name (in any case), and a file name another plugin's `*.dawn` takes
    // first (the editor would never use this one for it).
    write(
        &dir("d-clash"),
        &[
            ("grammars/one.json", &grammar("DUSK", "*.eve")),
            ("grammars/two.json", &grammar("Eve", "x.dawn")),
        ],
    );
    write(
        &dir("e-on"),
        &[
            ("grammars/one.json", &grammar("Sun", "*.sun")),
            ("grammars/two.json", &grammar("Star", "*.star")),
        ],
    );
    let on = |id: &str, enabled: bool| {
        (
            id.to_owned(),
            json!({"enabled": enabled, "source": {"kind": "folder", "path": abs(id)}}),
        )
    };
    let entries: serde_json::Map<String, Json> = [
        on("a-on", true),
        on("b-off", false),
        on("c-broken", true),
        on("d-clash", true),
        on("e-on", true),
    ]
    .into_iter()
    .collect();
    hive.install(Json::Object(entries));
    let catalog = hive.read();
    assert_eq!(
        used(&catalog),
        ["a-on/Dusk", "a-on/Dawn", "e-on/Sun", "e-on/Star"]
    );
    let clash: Vec<_> = problems(&catalog)
        .into_iter()
        .filter(|(p, _)| p == "d-clash")
        .collect();
    assert_eq!(
        clash,
        [
            pair(
                "d-clash",
                "grammars/one.json: not used: DUSK is a-on's (Dusk)"
            ),
            pair(
                "d-clash",
                "grammars/two.json: not used: x.dawn is never used: a-on's *.dawn takes those files first"
            ),
        ]
    );
    // An unusable plugin keeps no grammar.
    let broken = catalog
        .plugins()
        .iter()
        .find(|p| p.info.id == "c-broken")
        .unwrap();
    assert!(broken.grammars.is_empty());
}

/// How many of `the_grammars_in_use_are_capped_in_all`'s 48 grammars of about 60 KiB fit in
/// [`GRAMMARS_SENT_LIMIT`].
const KEPT_GRAMMARS: usize = 39;

#[test]
fn the_grammars_in_use_are_capped_in_all() {
    let hive = Hive::new();
    // About 60 KiB each: 64 rules of a 250-byte pattern in each of 3 states.
    let rules: Vec<Json> = (0..64)
        .map(|i| json!({"match": format!("{i:03}{}", "a".repeat(247)), "token": "plain"}))
        .collect();
    let big = |name: &str| {
        let states = json!({"start": rules, "s1": rules, "s2": rules});
        json!({"name": name, "files": [format!("*.{}", name.to_lowercase())], "states": states})
            .to_string()
    };
    let mut entries = serde_json::Map::new();
    let mut sizes = 0;
    for p in 0..3 {
        let id = format!("big-{p}");
        let files: Vec<String> = (0..16).map(|g| format!("grammars/g{g}.json")).collect();
        plugin(&hive.dir.join(&id), &id, json!({"grammars": files}));
        for g in 0..16 {
            let text = big(&format!("L{p}x{g}"));
            assert!(text.len() <= GRAMMAR_FILE_LIMIT as usize);
            sizes += text.len();
            write(
                &hive.dir.join(&id),
                &[(format!("grammars/g{g}.json").as_str(), text.as_str())],
            );
        }
        entries.insert(
            id.clone(),
            json!({"enabled": true, "source": {"kind": "folder", "path": abs(&id)}}),
        );
    }
    assert!(sizes > GRAMMARS_SENT_LIMIT);
    hive.install(Json::Object(entries));
    let catalog = hive.read();
    let Control::PluginGrammars { grammars } = catalog.grammars() else {
        unreachable!()
    };
    let sent = serde_json::to_vec(&grammars).unwrap().len();
    assert!(sent <= GRAMMARS_SENT_LIMIT, "{sent}");
    // As many as fit, in order: the next one would not have.
    let all: Vec<&PluginGrammar> = (catalog.plugins().iter())
        .flat_map(|p| &p.grammars)
        .collect();
    let size = |g: &PluginGrammar| serde_json::to_vec(g).unwrap().len();
    let kept: usize = all[..grammars.len()].iter().map(|g| size(g)).sum();
    assert!(kept <= GRAMMARS_SENT_LIMIT);
    assert!(kept + size(all[grammars.len()]) > GRAMMARS_SENT_LIMIT);
    assert_eq!(grammars.len(), KEPT_GRAMMARS);
    let over: Vec<_> = problems(&catalog);
    assert_eq!(over.len(), 48 - grammars.len());
    let cap =
        format!("not used: the grammars in use are at most {GRAMMARS_SENT_LIMIT} bytes in all");
    assert!(
        over.iter()
            .all(|(p, m)| p.starts_with("big-") && m.ends_with(&cap)),
        "{over:?}"
    );
    // The first ones by plugin id and file are kept: the last plugin's last grammar is not.
    assert_eq!(over.last().unwrap().1, format!("grammars/g15.json: {cap}"));
}

#[test]
fn permissions_in_the_install_dialogs_words() {
    assert_eq!(describe(&Permissions::default()), Vec::<String>::new());
    let all = Permissions {
        files: true,
        network: vec!["api.github.com".into(), "*.sentry.io".into()],
        process: vec!["docker".into(), "kubectl".into(), "helm".into()],
        agents: true,
        notify: true,
    };
    assert_eq!(
        describe(&all),
        [
            "Read files in your projects' worktrees",
            "Connect to api.github.com and *.sentry.io",
            "Run docker, kubectl and helm with any arguments: they run any program or code \
             they are given, so the plugin can do anything you can",
            "See your agents' states, titles and activity",
            "Show notifications",
        ]
    );
    assert_eq!(and(&[]), "");
    assert_eq!(and(&["a".into()]), "a");
}

#[test]
fn a_process_grant_says_the_plugin_can_do_what_the_program_can() {
    // 32.7's Q14 (R32.5.7): the arguments are the plugin's, so `git -c alias.x='!sh …'` runs
    // any command; the grant stays, and the dialog says so.
    let run = |programs: &[&str]| {
        let process = programs.iter().map(|p| (*p).to_owned()).collect();
        describe(&Permissions {
            process,
            ..Permissions::default()
        })
    };
    assert_eq!(
        run(&["git"]),
        [
            "Run git with any arguments: the plugin can do whatever git can, including running \
          other commands"
        ]
    );
    assert_eq!(
        run(&["git", "gh"]),
        [
            "Run git and gh with any arguments: the plugin can do whatever they can, including \
          running other commands"
        ]
    );
    // A shell, an interpreter or a build tool: a stronger warning, naming it.
    assert_eq!(
        run(&["sh"]),
        [
            "Run sh with any arguments: sh runs any program or code it is given, so the plugin \
          can do anything you can"
        ]
    );
    assert_eq!(
        run(&["git", "python3.12", "make"]),
        [
            "Run git, python3.12 and make with any arguments: python3.12 and make run any \
          program or code they are given, so the plugin can do anything you can"
        ]
    );
    for program in [
        "bash",
        "zsh",
        "fish",
        "Python",
        "python3",
        "node",
        "node20",
        "ruby",
        "perl",
        "npm",
        "npx",
        "yarn",
        "make",
        "cargo",
        "go",
        "docker",
        "kubectl",
        "env",
        "xargs",
        "osascript",
        "cmd.exe",
        "CMD.EXE",
        "powershell.exe",
        "pwsh",
        "python3.12.EXE",
        "npm.cmd",
        "gradlew.bat",
        "Script.ps1",
        "wsl",
        "busybox",
        "launchctl",
        "nvim",
        "docker-compose",
        "nix-shell",
        "xcrun",
    ] {
        assert!(runs_anything(program), "{program}");
    }
    for program in [
        "git",
        "gh",
        "rg",
        "jq",
        "prisma-language-server",
        "7z",
        "3",
        "shellcheck",
        "git.exe",
        "rg.CMD",
        "bash.exe.txt",
        "cmd.exe.bak",
        "exe",
        "vimdiff",
    ] {
        assert!(!runs_anything(program), "{program}");
    }
}

#[test]
fn what_a_manifest_adds_in_words() {
    let home = temp();
    let dir = home.path();
    plugin(dir, "dusk", json!({}));
    let empty = check(dir).manifest.unwrap();
    assert_eq!(adds(&empty, false), "nothing");
    assert_eq!(adds(&empty, true), "code");
    plugin(
        dir,
        "dusk",
        json!({
            "grammars": ["grammars/a.json"],
            "themes": ["themes/a.json", "themes/b.json"],
            "permissions": {"process": ["pls"]},
            "servers": [{"language": "p", "files": ["*.p"], "program": "pls"}],
            "commands": [{"id": "c", "label": "C"}],
            "views": [{"id": "v", "label": "V", "icon": "box", "place": "tab"}],
            "status": [{"id": "s", "side": "left"}],
            "layout": [{"hide": "titlebar.pending"}],
            "settings": [{"key": "k", "type": "boolean", "label": "K"}],
            "api": "1.1",
            "languages": [language("p", "pls")],
        }),
    );
    let full = check(dir).manifest.unwrap();
    assert_eq!(
        adds(&full, true),
        "1 grammar, 2 themes, 1 language server, 1 language, 1 command, 1 view, 1 status item, 1 layout change, 1 setting, code"
    );
}

#[test]
fn check_command_says_what_it_found() {
    let hive = Hive::new();
    let src = temp();
    let dir = src.path();
    let run = |dir: &Path| {
        let mut out = Vec::new();
        let ok = check_command(
            dir,
            &hive.file,
            Path::new("/nonexistent/hive-plugins"),
            &mut out,
        )
        .unwrap();
        (ok, String::from_utf8(out).unwrap())
    };
    plugin(
        dir,
        "dusk",
        json!({"name": "Dusk \u{202e}pack", "permissions": {"files": "read", "process": ["docker"]}}),
    );
    // A name that turns the text around is refused (31.2c's review), and a value quoted in a
    // problem prints its invisible characters as spaces.
    assert_eq!(
        run(dir),
        (
            false,
            "dusk 1.0.0: \nadds: nothing\nasks: Read files in your projects' worktrees\nasks: Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can\nproblem: hive-plugin.json: name must be 1 to 64 characters, without control or invisible characters (got \"Dusk  pack\")\n1 problem\n"
                .to_owned()
        )
    );
    plugin(
        dir,
        "dusk",
        json!({"name": "Dusk pack", "permissions": {"files": "read", "process": ["docker"]}}),
    );
    assert_eq!(
        run(dir),
        (
            true,
            "dusk 1.0.0: Dusk pack\nadds: nothing\nasks: Read files in your projects' worktrees\nasks: Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can\nok\n"
                .to_owned()
        )
    );
    // Installed from this very folder: an update.
    let here = crate::paths::canonical(dir).unwrap();
    let path = here.to_string_lossy().into_owned();
    hive.install(json!({"dusk": {"enabled": true, "source": {"kind": "folder", "path": path}}}));
    assert!(run(dir).0);
    // From elsewhere: taken.
    hive.install(
        json!({"dusk": {"enabled": true, "source": {"kind": "folder", "path": abs("other")}}}),
    );
    let (ok, out) = run(dir);
    assert!(!ok);
    let other = abs("other");
    let taken = format!("problem: dusk is already installed from {other}: remove it first\n");
    assert!(out.ends_with(&format!("{taken}1 problem\n")), "{out}");
    let empty = temp();
    assert_eq!(
        run(empty.path()),
        (
            false,
            "problem: hive-plugin.json: there is none\n1 problem\n".to_owned()
        )
    );
    write(empty.path(), &[(manifest::FILE, "{\"schema\": 1}")]);
    let (ok, out) = run(empty.path());
    assert!(!ok);
    assert!(out.ends_with("4 problems\n"), "{out}");
    assert!(out.starts_with(" : \nadds: nothing\nproblem: "), "{out}");
    let (ok, out) = run(&empty.path().join("missing"));
    assert!(!ok);
    assert!(
        out.starts_with("problem: cannot read the plugin's folder: "),
        "{out}"
    );
}

#[test]
fn hive_plugin_dev_says_what_the_service_answered() {
    let review = hive_protocol::plugin::PluginReview {
        review: 1,
        id: "dusk".into(),
        name: "Dusk\u{1b}[2J".into(),
        version: "1.0.0".into(),
        description: String::new(),
        source: PluginSource::Dev { path: "/d".into() },
        adds: "1 grammar".into(),
        asks: vec!["Run docker".into()],
        problems: Vec::new(),
        update: None,
    };
    let report = |answer: &Control| {
        let mut out = Vec::new();
        let waiting = dev_report(answer, &mut out).unwrap();
        (waiting, String::from_utf8(out).unwrap())
    };
    let shown = Control::PluginReview {
        review: review.clone(),
    };
    let (waiting, text) = report(&shown);
    assert!(waiting);
    assert_eq!(
        text,
        "dusk 1.0.0: Dusk [2J\nadds: 1 grammar\nasks: Run docker\nConfirm it in Hive: it is loaded from this folder and read again when its files change.\n"
    );
    for (problems, last) in [(1, "1 problem"), (2, "2 problems")] {
        let review = hive_protocol::plugin::PluginReview {
            problems: vec!["x: no".into(); problems],
            ..review.clone()
        };
        let (waiting, text) = report(&Control::PluginReview { review });
        assert!(!waiting);
        assert!(text.contains("problem: x: no\n"), "{text}");
        assert!(text.ends_with(&format!("{last}\n")), "{text}");
    }
    let failed = Control::PluginFailed {
        message: "no".into(),
    };
    assert_eq!(report(&failed), (false, "hive: no\n".to_owned()));
    let odd = report(&Control::Resync);
    assert_eq!(
        odd,
        (
            false,
            "hive: unexpected answer from the Hive service\n".to_owned()
        )
    );
}

#[test]
fn each_kind_asked_says_how_much_of_it_is_granted() {
    use hive_protocol::plugin::{Granted, PluginAsk, PluginPermission};
    let asked = Permissions {
        files: true,
        network: vec!["a.com".into(), "b.com".into()],
        process: vec!["docker".into()],
        agents: true,
        notify: true,
    };
    let granted = Permissions {
        files: true,
        network: vec!["a.com".into()],
        process: Vec::new(),
        agents: false,
        notify: true,
    };
    let ask = |permission, text: &str, granted| PluginAsk {
        permission,
        text: text.into(),
        granted,
    };
    let files = "Read files in your projects' worktrees";
    let agents = "See your agents' states, titles and activity";
    assert_eq!(
        asks(&asked, &granted),
        vec![
            ask(PluginPermission::Files, files, Granted::Whole),
            ask(
                PluginPermission::Network,
                "Connect to a.com and b.com",
                Granted::Part
            ),
            ask(
                PluginPermission::Process,
                "Run docker with any arguments: docker runs any program or code it is given, so the plugin can do anything you can",
                Granted::Nothing
            ),
            ask(PluginPermission::Agents, agents, Granted::Nothing),
            ask(
                PluginPermission::Notify,
                "Show notifications",
                Granted::Whole
            ),
        ]
    );
    let all = asks(&asked, &asked);
    assert!(all.iter().all(|ask| ask.granted == Granted::Whole));
    assert_eq!(asks(&Permissions::default(), &asked), vec![]);
}

#[test]
fn a_walk_that_reached_a_limit_is_not_bounded() {
    let home = temp();
    let dir = home.path();
    plugin(dir, "dusk", json!({}));
    assert!(check(dir).bounded);
    // Deeper than the walk goes.
    let deep: String = (0..=DEPTH_LIMIT).map(|n| format!("d{n}/")).collect();
    std::fs::create_dir_all(dir.join(&deep)).unwrap();
    assert!(!check(dir).bounded);
    // More files than it reads.
    let other = temp();
    plugin(other.path(), "dusk", json!({}));
    for n in 0..FILE_COUNT {
        std::fs::write(other.path().join(format!("f{n}")), "").unwrap();
    }
    assert!(!check(other.path()).bounded);
    // Not a folder: nothing to walk, nothing past a limit.
    assert!(check(&dir.join("gone")).bounded);
}

#[test]
fn only_dev_plugins_whose_folder_was_walked_whole_are_watched() {
    let home = temp();
    let dir = home.path().join("plugins");
    plugin(&dir.join("copied"), "copied", json!({}));
    let (small, large) = (home.path().join("small"), home.path().join("large"));
    plugin(&small, "small", json!({}));
    plugin(&large, "large", json!({}));
    for n in 0..FILE_COUNT {
        std::fs::write(large.join(format!("f{n}")), "").unwrap();
    }
    let dev = |path: &Path| Entry {
        enabled: true,
        source: PluginSource::Dev {
            path: path.to_string_lossy().into_owned(),
        },
        granted: Permissions::default(),
        secrets: Default::default(),
        from_list: false,
    };
    let folder = Entry {
        enabled: true,
        source: PluginSource::Folder {
            path: abs("copied"),
        },
        granted: Permissions::default(),
        secrets: Default::default(),
        from_list: false,
    };
    let mut installed = Installed::default();
    installed.plugins.insert("small".into(), dev(&small));
    installed.plugins.insert("large".into(), dev(&large));
    installed.plugins.insert("copied".into(), folder);
    let file = home.path().join("plugins.json");
    installed.save(&file).unwrap();
    let catalog = Catalog::read(&dir, &file);
    assert_eq!(catalog.plugins().len(), 3);
    assert_eq!(catalog.watched(), vec![small]);
}

#[test]
fn a_themes_id_fits_a_themes_and_names_it_by_the_plugin() {
    assert_eq!(
        theme_of("dusk", "themes/dawn.json").as_deref(),
        Some("dusk.dawn")
    );
    assert_eq!(theme_of("dusk", "grammars/dawn.json"), None);
    assert_eq!(theme_of("dusk", "themes/dawn.toml"), None);
    let home = temp();
    let dir = home.path();
    // 48 + "." + 15 = 64: the longest id a setting names; one more is a problem.
    let id = "a".repeat(48);
    let fits = format!("themes/{}.json", "b".repeat(15));
    let over = format!("themes/{}.json", "b".repeat(16));
    plugin(dir, &id, json!({ "themes": [fits, over] }));
    write(dir, &[(fits.as_str(), DUSK), (over.as_str(), DUSK)]);
    assert_eq!(
        check(dir).problems,
        [format!(
            "{over}: its theme's id {id}.{} is longer than 64 characters: name the file shorter",
            "b".repeat(16)
        )]
    );
}

#[test]
fn a_theme_extends_a_built_in_one_of_yours_or_one_of_its_own() {
    let home = temp();
    let dir = home.path();
    let files = ["a", "b", "c", "d", "e"].map(|n| format!("themes/{n}.json"));
    plugin(dir, "dusk", json!({ "themes": files }));
    let extending = |parent: &str| format!(r#"{{"extends": "{parent}"}}"#);
    let (a, b, c, d) = (
        extending("dusk.b"),
        extending("yours"),
        extending("other.x"),
        extending("dusk.gone"),
    );
    write(
        dir,
        &[
            ("themes/a.json", &a),
            ("themes/b.json", &b),
            ("themes/c.json", &c),
            ("themes/d.json", &d),
            ("themes/e.json", DUSK),
        ],
    );
    assert_eq!(
        check(dir).problems,
        [
            "themes/c.json: extends other.x, another plugin's theme: a plugin's theme extends a built-in, a theme of yours or one of its own",
            "themes/d.json: extends dusk.gone, which is not one of the hive-plugin.json file's themes",
        ]
    );
}

#[test]
fn only_the_plugins_in_use_give_their_themes_and_granted_servers() {
    let hive = Hive::new();
    let server = |program: &str| json!({"language": "prisma", "files": ["*.prisma"], "program": program, "args": ["--stdio"]});
    let asks = json!({
        "themes": ["themes/dawn.json"],
        "servers": [server("prisma-ls"), server("other-ls")],
        "permissions": {"process": ["prisma-ls", "other-ls"]},
    });
    for id in ["on", "off", "bare"] {
        let extra = if id == "bare" {
            json!({})
        } else {
            asks.clone()
        };
        plugin(&hive.dir.join(id), id, extra);
        write(&hive.dir.join(id), &[("themes/dawn.json", DUSK)]);
    }
    plugin(
        &hive.dir.join("broken"),
        "broken",
        json!({"themes": ["themes/gone.json"]}),
    );
    hive.install(json!({
        "on": {"enabled": true, "source": {"kind": "folder", "path": abs("on")},
               "granted": {"process": ["prisma-ls"]}},
        "off": {"enabled": false, "source": {"kind": "folder", "path": abs("off")},
                "granted": {"process": ["prisma-ls"]}},
        "bare": {"enabled": true, "source": {"kind": "folder", "path": abs("bare")}},
        "broken": {"enabled": true, "source": {"kind": "folder", "path": abs("broken")}},
    }));
    let catalog = hive.read();
    // Only an enabled, usable plugin with themes; every plugin read is known.
    let themes = catalog.themes();
    assert_eq!(
        themes.themes,
        [crate::theme::PluginThemes {
            id: "on".into(),
            name: "Dusk".into(),
            dir: hive.dir.join("on"),
            files: vec!["themes/dawn.json".into()],
        }]
    );
    assert_eq!(themes.known, ["bare", "broken", "off", "on"]);
    // Only the program the user granted runs.
    let granted = serde_json::from_value(server("prisma-ls")).unwrap();
    let theirs = PluginServer {
        plugin: "on".into(),
        name: "Dusk".into(),
        server: granted,
    };
    assert_eq!(catalog.servers(), [theirs]);
}

/// A manifest's language `id` for `*.<id>` files, served by `program`.
fn language(id: &str, program: &str) -> Json {
    json!({"id": id, "name": id, "files": [format!("*.{id}")],
           "server": {"name": id, "access": "project", "existing": [program]}})
}

#[test]
fn only_the_plugins_in_use_give_their_languages_with_the_programs_granted() {
    let hive = Hive::new();
    let asks = json!({
        "api": "1.1",
        "languages": [language("aa", "one"), language("bb", "two")],
        "permissions": {"process": ["one", "two"]},
    });
    for id in ["off", "on"] {
        plugin(&hive.dir.join(id), id, asks.clone());
    }
    let clash = json!({
        "api": "1.1",
        "languages": [language("aa", "one"), language("rust", "one")],
        "permissions": {"process": ["one"]},
    });
    plugin(&hive.dir.join("other"), "other", clash);
    let entry = |id: &str, enabled: bool| {
        json!({"enabled": enabled, "source": {"kind": "folder", "path": abs(id)},
               "granted": {"process": ["one"]}})
    };
    hive.install(json!({
        "off": entry("off", false), "on": entry("on", true), "other": entry("other", true),
    }));
    let mut catalog = hive.read();
    let used = |catalog: &Catalog| -> Vec<(String, String)> {
        (catalog.languages().iter())
            .filter(|l| !l.shipped)
            .map(|l| (l.plugin.clone(), l.language.id.clone()))
            .collect()
    };
    // `bb`'s program is not granted: it is not in use, and takes no file from another.
    assert_eq!(used(&catalog), [pair("on", "aa")]);
    assert_eq!(
        problems(&catalog),
        [
            pair("other", "languages: aa (aa) is not used: aa (aa) is on's"),
            pair(
                "other",
                "languages: rust (rust) is not used: rust (Rust) is Hive's"
            ),
        ]
    );
    // One turned off for its crashes gives its languages up, to the next one that has them.
    catalog.set_stopped(&BTreeMap::from([("on".into(), "crashed".into())]));
    assert_eq!(used(&catalog), [pair("other", "aa")]);
    assert_eq!(problems(&catalog).len(), 1);
    // None: Hive's own alone.
    catalog.set_stopped(&BTreeMap::from([
        ("on".into(), "crashed".into()),
        ("other".into(), "crashed".into()),
    ]));
    assert_eq!(catalog.languages(), &Languages::default());
}

#[test]
fn only_a_folder_loaded_in_place_may_name_an_archive_and_on_this_disk() {
    let hive = Hive::new();
    let mut language = language("aa", "one");
    language["server"]["version"] = json!("1");
    language["server"]["license"] = json!("MIT");
    language["server"]["home"] = json!("https://a.example");
    language["server"]["get"] = json!({"darwin-arm64": {
        "url": "file:///tmp/one.gz", "format": "gz", "size": 1, "unpacked": 1,
        "program": "one", "sha256": "0".repeat(64),
    }});
    let extra = json!({
        "api": "1.1", "languages": [language], "permissions": {"process": ["one"]},
    });
    let dev = hive.dir.with_file_name("dev");
    plugin(&dev, "dev", extra.clone());
    plugin(&hive.dir.join("copy"), "copy", extra);
    let path = dev.to_string_lossy();
    let empty = hive.file.with_file_name("none.json");
    hive.install(json!({
        "dev": {"enabled": true, "source": {"kind": "dev", "path": path}},
        "copy": {"enabled": true, "source": {"kind": "folder", "path": abs("copy")}},
    }));
    let catalog = hive.read();
    assert!(catalog.find("dev").unwrap().info.usable);
    assert!(!catalog.find("copy").unwrap().info.usable);
    assert_eq!(
        problems(&catalog),
        [pair(
            "copy",
            "hive-plugin.json: languages[0].server.get: Only plugins of Hive's list may download a program"
        )]
    );
    // `hive plugin dev` takes it, `hive plugin check` does not.
    let checker = Path::new("/nowhere");
    let (shown, pending) =
        install::review_dev(&hive.dir, &empty, &path, &|_| None, (1, checker)).unwrap();
    assert_eq!(shown.problems, Vec::<String>::new());
    assert_eq!(shown.adds, "1 language");
    assert!(pending.is_some());
    let mut said = Vec::new();
    assert!(!check_command(&dev, &empty, checker, &mut said).unwrap());
}

/// A stand-in for `hive-plugins` in `dir`: a `sh` script that runs `body` with `check
/// <wasm>` as `$1 $2`.
#[cfg(unix)]
fn checker(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("hive-plugins");
    crate::program::write_program(&path, format!("#!/bin/sh\n{body}\n"));
    path
}

#[cfg(unix)]
#[test]
fn the_code_is_checked_by_hive_plugins() {
    let dir = temp();
    let wasm = dir.path().join(WASM);
    // With nothing of the service's environment, in the temporary folder.
    let tmp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    let fits = checker(
        dir.path(),
        &format!(
            r#"[ "$1" = check ] && [ "$2" = "$(dirname "$0")/plugin.wasm" ] && [ -z "$HOME" ] && [ "$(pwd -P)" = '{}' ] && echo ok >&2"#,
            tmp.display()
        ),
    );
    assert_eq!(check_code(&fits, &wasm), Ok(()));
    let missing = checker(
        dir.path(),
        "printf 'an export of the plugin world is missing:\\n  on-event\\n' >&2; exit 1",
    );
    let why = "plugin.wasm: an export of the plugin world is missing: on-event";
    assert_eq!(check_code(&missing, &wasm), Err(why.into()));
    // What it says is cut, and so is what is read of it.
    let long = checker(
        dir.path(),
        "head -c 100000 /dev/zero | tr '\\0' x >&2; exit 1",
    );
    let why = check_code(&long, &wasm).unwrap_err();
    assert_eq!(why, format!("plugin.wasm: {}…", "x".repeat(300)));
    let none = dir.path().join("none");
    let why = check_code(&none, &wasm).unwrap_err();
    let start = format!("plugin.wasm: cannot be checked: {}: ", none.display());
    assert!(why.starts_with(&start), "{why}");
    let slow = checker(dir.path(), "exec sleep 30");
    let started = std::time::Instant::now();
    let briefly = Watch {
        time: std::time::Duration::from_millis(100),
        ..Watch::default()
    };
    let why = check_code_within(&slow, &wasm, &briefly);
    assert_eq!(
        why,
        Err("plugin.wasm: checking it took longer than 100ms".into())
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(CODE_CHECK_TIME, std::time::Duration::from_secs(60));
    let watch = Watch::default();
    assert_eq!(watch.time, CODE_CHECK_TIME);
    assert_eq!(watch.most, host::MEMORY_LIMIT);
}

/// Where [`huge_once_it_has_a_child`]'s checker writes the id of its child.
#[cfg(unix)]
static CHILD_PID: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The memory of the group `pgid`: past any limit once its checker has started its child, and
/// only when it is a group of its own, led by `pgid`.
#[cfg(unix)]
fn huge_once_it_has_a_child(pgid: u32) -> u64 {
    use nix::unistd::{Pid, getpgid};
    let child = CHILD_PID
        .get()
        .and_then(|file| std::fs::read_to_string(file).ok());
    let pid = Pid::from_raw(i32::try_from(pgid).unwrap());
    let ready = child.is_some_and(|child| child.ends_with('\n')) && getpgid(Some(pid)) == Ok(pid);
    // On one line: whether a poll comes before the child is started depends on timing.
    u64::MAX * u64::from(ready)
}

#[cfg(unix)]
#[test]
fn a_check_past_the_memory_a_plugin_may_use_is_ended_with_its_group() {
    let dir = temp();
    let wasm = dir.path().join(WASM);
    // It starts a child of its own, then waits for it.
    let pid = dir.path().join("pid");
    CHILD_PID.set(pid.clone()).unwrap();
    let script = format!("sleep 30 & echo $! > '{}'; wait", pid.display());
    let growing = checker(dir.path(), &script);
    let watch = Watch {
        time: std::time::Duration::from_secs(10),
        memory: huge_once_it_has_a_child,
        ..Watch::default()
    };
    let why =
        "plugin.wasm: compiling it takes more than 256 MiB of memory, more than a plugin may use";
    assert_eq!(check_code_within(&growing, &wasm, &watch), Err(why.into()));
    // Its child went with it.
    let child = std::fs::read_to_string(&pid).unwrap();
    let child = nix::unistd::Pid::from_raw(child.trim().parse().unwrap());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while nix::sys::signal::kill(child, None).is_ok() {
        assert!(std::time::Instant::now() < deadline, "its child still runs");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // At the limit, it is not.
    let fits = checker(dir.path(), "exit 0");
    let at_most = Watch {
        memory: |_| host::MEMORY_LIMIT,
        ..Watch::default()
    };
    assert_eq!(check_code_within(&fits, &wasm, &at_most), Ok(()));
}

/// `hive plugin check --listed` (39.12f): what the repository of Hive's list runs.
#[test]
fn a_plugin_is_checked_as_the_list_takes_it() {
    use super::listed::tests::{body, entry_of, zig};
    let hive = Hive::new();
    let src = temp();
    let run = |path: &Path, listed: bool| {
        let mut out = Vec::new();
        let none = Path::new("/nonexistent/hive-plugins");
        let check = if listed { check_listed } else { check_command };
        let ok = check(path, &hive.file, none, &mut out).unwrap();
        (ok, String::from_utf8(out).unwrap())
    };
    let folder = src.path().join("zig");
    write(&folder, &[(manifest::FILE, &zig("1.0.0").to_string())]);
    let right = "zig 1.0.0: Zig\nadds: 1 language\nok\n";
    assert_eq!(run(&folder, true), (true, right.to_owned()));
    let (ok, out) = run(&folder, false);
    assert!(
        !ok && out.contains("Only plugins of Hive's list may download"),
        "{out}"
    );

    let file = src.path().join("index.json");
    let list = |plugins: &[Json]| {
        std::fs::write(&file, body(1, plugins)).unwrap();
        run(&file, true)
    };
    let zig_is = entry_of(&zig("1.0.0"), json!({}));
    assert_eq!(
        list(std::slice::from_ref(&zig_is)),
        (true, right.to_owned())
    );
    let mut newer = zig("1.0.0");
    (newer["id"], newer["name"], newer["api"]) = (json!("ada"), json!("Ada"), json!("1.99"));
    let (ok, out) = list(&[zig_is.clone(), entry_of(&newer, json!({}))]);
    let end = "problem: ada: It needs a newer Hive\n1 problem\n";
    assert!(
        !ok && out.starts_with("zig 1.0.0") && out.ends_with(end),
        "{out}"
    );
    // What Hive would refuse whole.
    let (ok, out) = list(&[zig_is.clone(), zig_is]);
    assert!(
        !ok && out.starts_with("problem: ") && out.ends_with("\n1 problem\n"),
        "{out}"
    );
    std::fs::write(&file, " ".repeat(super::listed::LIMIT - 100)).unwrap();
    assert!(!run(&file, true).0);
    std::fs::remove_file(&file).unwrap();
    assert!(!run(&file, true).0);
}

#[cfg(unix)]
#[test]
fn check_command_has_the_code_checked_once_nothing_else_is_wrong() {
    let hive = Hive::new();
    let src = temp();
    let dir = src.path();
    let tools = temp();
    let refusing = checker(
        tools.path(),
        "echo 'an import Hive does not give: evil' >&2; exit 1",
    );
    let run = |checker: &Path| {
        let mut out = Vec::new();
        let ok = check_command(dir, &hive.file, checker, &mut out).unwrap();
        (ok, String::from_utf8(out).unwrap())
    };
    plugin(
        dir,
        "dusk",
        json!({"commands": [{"id": "go", "label": "Go"}]}),
    );
    write(dir, &[(WASM, "\0asm")]);
    let (ok, out) = run(&refusing);
    assert!(!ok);
    let problem = "problem: plugin.wasm: an import Hive does not give: evil\n1 problem\n";
    assert!(out.ends_with(problem), "{out}");
    let fits = checker(tools.path(), "exit 0");
    let (ok, out) = run(&fits);
    assert!(ok, "{out}");
    assert!(out.ends_with("adds: 1 command, code\nok\n"), "{out}");
    // No `hive-plugins` here: not checked, said so, and no problem.
    let (ok, out) = run(&tools.path().join("none"));
    assert!(ok, "{out}");
    let note = "adds: 1 command, code\nnote: plugin.wasm not checked: hive-plugins is not installed here\nok\n";
    assert!(out.ends_with(note), "{out}");
    // Another problem first: the code is not looked at.
    write(dir, &[("link-target", "x")]);
    std::os::unix::fs::symlink(dir.join("link-target"), dir.join("link")).unwrap();
    let (ok, out) = run(&refusing);
    assert!(!ok);
    assert!(!out.contains("an import"), "{out}");
}

/// The mock transport's plugin grammars (31.2b, `src/transport/mockGrammars.json`), written by
/// the service's own check so the app's tests and the e2e run a grammar the service accepts:
/// `dusk-lang`'s Dusk, for `*.dusk`, with a token of every kind and a state of each change (a
/// block comment pushed and popped, a function's name after `fn`).
#[test]
fn the_mock_transports_grammars_are_written_by_the_service() {
    let hive = Hive::new();
    let dusk = json!({
        "name": "Dusk",
        "files": ["*.dusk"],
        "comment": {"line": "#", "block": {"open": "/*", "close": "*/"}},
        "states": {
            "start": [
                {"match": "#.*", "token": "comment"},
                {"match": "/\\*", "token": "comment", "push": "comment"},
                {"match": "\"(?:[^\"\\\\]|\\\\.)*\"", "token": "string"},
                {"match": "\\bfn\\b", "token": "keyword", "push": "fname"},
                {"match": "\\b(?:let|if|else|return)\\b", "token": "keyword"},
                {"match": "\\b(?:true|false|nil)\\b", "token": "constant"},
                {"match": "\\b\\d+(?:\\.\\d+)?\\b", "token": "constant"},
                {"match": "\\b[A-Z]\\w*", "token": "type"},
                {"match": "[a-z_]\\w*", "token": "name"},
                {"match": "[-+*/=<>!:]+", "token": "operator"},
            ],
            "comment": [
                {"match": "\\*/", "token": "comment", "pop": true},
                {"match": "[^*]+", "token": "comment"},
                {"match": "\\*", "token": "comment"},
            ],
            "fname": [
                {"match": "\\s+", "token": "plain"},
                {"match": "[A-Za-z_]\\w*", "token": "function", "pop": true},
                {"match": "[^\\sA-Za-z_]", "token": "plain", "pop": true},
            ],
        },
    });
    let id = "dusk-lang";
    let dir = hive.dir.join(id);
    plugin(&dir, id, json!({"grammars": ["grammars/dusk.json"]}));
    write(&dir, &[("grammars/dusk.json", &dusk.to_string())]);
    hive.install(json!({id: {"enabled": true, "source": {"kind": "folder", "path": abs(id)}}}));
    let catalog = hive.read();
    assert_eq!(problems(&catalog), Vec::<(String, String)>::new());
    let Control::PluginGrammars { grammars } = catalog.grammars() else {
        unreachable!()
    };
    assert_eq!(grammars.len(), 1);
    let fixture = json!({ "grammars": grammars });
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/transport/mockGrammars.json"
    );
    let before = std::fs::read_to_string(path).unwrap_or_default();
    let now = serde_json::to_string_pretty(&fixture).unwrap() + "\n";
    // Written only when it changed, as the mock's themes are.
    let stale = before != now;
    stale.then(|| std::fs::write(path, &now).unwrap());
    assert!(!stale, "{path} was stale and has been rewritten: commit it");
}

/// Hive's example plugin (31.2k, spike §12): `plugins/example-prisma-dusk`, data only.
const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/example-prisma-dusk"
);

/// The example plugin's files, copied into `hive`'s plugins as an install copies them, and
/// read as installed from `/home/mock/plugins/example-prisma-dusk` and switched on.
fn example_installed(hive: &Hive) -> Catalog {
    let id = "prisma-dusk";
    let files = [manifest::FILE, "grammars/prisma.json", "themes/dusk.json"];
    for file in files {
        let text = std::fs::read_to_string(Path::new(EXAMPLE).join(file)).unwrap();
        write(&hive.dir.join(id), &[(file, &text)]);
    }
    let path = abs("home/mock/plugins/example-prisma-dusk");
    hive.install(json!({id: {"enabled": true, "source": {"kind": "folder", "path": path}}}));
    hive.read()
}

/// The example plugin passes the check whole, adds what its manifest says and asks nothing:
/// a data plugin (no code, no permission).
#[test]
fn the_example_plugin_is_data_only_and_passes_its_check() {
    let checked = check(Path::new(EXAMPLE));
    assert_eq!(checked.problems, Vec::<String>::new());
    assert!(checked.usable());
    assert!(!checked.code);
    let manifest = checked.manifest.unwrap();
    assert!(manifest.permissions.is_empty());
    assert!(!manifest.has_logic());
    assert_eq!(
        adds(&manifest, false),
        "1 grammar, 1 theme, 1 layout change"
    );
    let names: Vec<&str> = checked.grammars.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Prisma"]);
}

/// The mock transport's example plugin (31.2k, `src/transport/mockExample.json`), written by
/// the service's own code from `plugins/example-prisma-dusk`, so the app's tests and the e2e
/// run what the service would send once it is installed: the plugin as listed (its source left
/// to the mock), its grammar as checked, its theme listed and resolved, and the layout with its
/// one change.
#[test]
fn the_mock_transports_example_plugin_is_written_by_the_service() {
    let hive = Hive::new();
    let catalog = example_installed(&hive);
    assert_eq!(problems(&catalog), Vec::<(String, String)>::new());
    let Control::Plugins { plugins } = catalog.list() else {
        unreachable!()
    };
    let Control::PluginGrammars { grammars } = catalog.grammars() else {
        unreachable!()
    };
    let empty = temp();
    let themes = crate::theme::Catalog::read_with(empty.path(), &catalog.themes());
    let Control::Themes { themes: listed, .. } = themes.list() else {
        unreachable!()
    };
    let id = "prisma-dusk.dusk";
    let info = listed.into_iter().find(|t| t.id == id).unwrap();
    let resolved = themes.resolve(id, hive_protocol::theme::Appearance::Dark);
    // A theme of its own, readable: every colour it sets passes the contrast checks.
    assert_eq!(info.problems, 0);
    assert!(!resolved.fallback);
    assert_eq!(resolved.problems, Vec::<String>::new());
    assert_eq!(resolved.warnings, []);
    assert_eq!(
        resolved.vars.get("--bg").map(String::as_str),
        Some("#24212e")
    );
    // The settings' own `layout` as a new settings file has it (`LayoutSettings::default()`).
    let user = hive_protocol::plugin::LayoutSettings::default().0;
    let layout = layout::resolve(&catalog, &user);
    let Control::Layout {
        ref changes,
        ref problems,
        ..
    } = layout
    else {
        unreachable!()
    };
    assert_eq!(problems, &Vec::<String>::new());
    let made: Vec<(&str, &str, Option<&str>, u64)> = (changes.iter())
        .map(|c| (c.id.as_str(), c.by.as_str(), c.to.as_deref(), c.order))
        .collect();
    assert_eq!(
        made,
        [("panel.scripts", "prisma-dusk", Some("panel.rail"), 1)]
    );

    let mut plugin = serde_json::to_value(&plugins[0]).unwrap();
    // Where it was installed from is the mock's, which installs it from any folder so named.
    plugin["source"] = Json::Null;
    let mut layout = serde_json::to_value(&layout).unwrap();
    layout.as_object_mut().unwrap().remove("type");
    let fixture = json!({
        "plugin": plugin,
        "grammars": grammars,
        "theme": {"info": info, "resolved": resolved},
        "layout": layout,
    });
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/transport/mockExample.json"
    );
    let before = std::fs::read_to_string(path).unwrap_or_default();
    let now = serde_json::to_string_pretty(&fixture).unwrap() + "\n";
    // Written only when it changed, as the mock's themes are.
    let stale = before != now;
    stale.then(|| std::fs::write(path, &now).unwrap());
    assert!(!stale, "{path} was stale and has been rewritten: commit it");
}

/// A plugin of API 1.0 named as one of Hive's, installed before those came, is as it was.
#[test]
fn a_1_0_plugin_with_the_id_of_one_of_hives_goes_on() {
    let hive = Hive::new();
    for id in ["typescript", "deno", "rust", "python"] {
        let extra = json!({
            "api": "1.0",
            "servers": [{"language": id, "files": ["*.zz"], "program": "zz-ls"}],
            "permissions": {"process": ["zz-ls"]},
            "views": [{"id": "v", "label": "V", "icon": "box", "place": "tab"}],
        });
        plugin(&hive.dir.join(id), id, extra);
        write(&hive.dir.join(id), &[(WASM, "code")]);
        hive.install(json!({id: {
            "enabled": true, "source": {"kind": "folder", "path": abs(id)},
            "granted": {"process": ["zz-ls"]},
        }}));
        let catalog = hive.read();
        assert_eq!(problems(&catalog), [], "{id}");
        let servers: Vec<_> = catalog.servers().into_iter().map(|s| s.plugin).collect();
        assert_eq!(servers, [id]);
        let used = catalog
            .enabled()
            .find(|plugin| plugin.info.id == id)
            .unwrap();
        assert_eq!(used.enabled().unwrap().views.len(), 1);
        std::fs::remove_dir_all(hive.dir.join(id)).unwrap();
    }
}

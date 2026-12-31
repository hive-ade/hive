use std::collections::BTreeSet;

use hive_protocol::CodeServerSetting;
use serde_json::json;

use super::*;
use crate::plugins::manifest::{Origin, parse_from};

/// A language `id` of the plugin `plugin`, for `files` in folders with one of `markers`.
fn plugged(plugin: &str, id: &str, files: &[&str], markers: &[&str]) -> Plugged {
    let manifest = json!({
        "schema": 1, "api": "1.1", "id": plugin, "name": plugin.to_uppercase(), "version": "1.0.0",
        "permissions": {"process": [format!("{id}-ls")]},
        "languages": [{
            "id": id, "name": id.to_uppercase(), "files": files, "markers": markers,
            "server": {"name": id, "access": "project", "existing": [format!("{id}-ls")]},
        }],
    });
    let (manifest, problems) = parse_from(manifest.to_string().as_bytes(), Origin::Outside);
    assert_eq!(problems, Vec::<String>::new());
    let mut manifest = manifest.unwrap();
    Plugged {
        plugin: manifest.id,
        plugin_name: manifest.name,
        shipped: false,
        listed: false,
        language: manifest.languages.remove(0),
    }
}

/// A plugin's language with markers, as Deno (`docs/spike/plugins-languages.md` §3.4).
fn dino() -> Plugged {
    let files = ["*.ts", "*.tsx", "*.js"];
    plugged("dino-pack", "dino", &files, &["dino.json", "dino.jsonc"])
}

fn languages(theirs: Vec<Plugged>) -> Languages {
    let (languages, refused) = Languages::new(theirs);
    assert_eq!(refused, []);
    languages
}

fn own(language: &str, files: &[&str]) -> CodeServerSetting {
    CodeServerSetting {
        language: language.to_owned(),
        files: files.iter().map(|&f| f.to_owned()).collect(),
        program: "mine".to_owned(),
        args: Vec::new(),
        ..Default::default()
    }
}

/// Writes the empty file `path` of `root`.
fn touch(root: &Path, path: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "").unwrap();
}

/// The languages and endings of the table of servers before 38.21b, word for word.
const BEFORE: &[(&str, &[&str])] = &[
    (
        "typescript",
        &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
    ),
    ("rust", &["rs"]),
    ("python", &["py", "pyi"]),
    ("go", &["go"]),
];

#[test]
fn hives_own_languages_take_the_files_they_took_before() {
    let languages = Languages::default();
    let ids: Vec<&str> = languages.iter().map(|l| &*l.language.id).collect();
    assert_eq!(ids, ["typescript", "rust", "python", "go", "deno"]);
    assert!(languages.iter().all(|l| l.shipped));
    let stems = ["a", "", "a.b", "é", "ts", ".x", "a.d", "A B", "rs."];
    let endings = [
        "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "rs", "py", "pyi", "go", "TS",
        "json", "t", "sx", "", "gomod", "pyc", "md",
    ];
    for stem in stems {
        for ending in endings {
            for name in [format!("{stem}.{ending}"), format!("{stem}{ending}")] {
                let before = name.rsplit_once('.').and_then(|(_, ext)| {
                    let known = BEFORE.iter().find(|(_, exts)| exts.contains(&ext));
                    known.map(|(id, _)| (*id).to_owned())
                });
                let path = format!("src/x.go/{name}");
                let code = CodeSettings::default();
                let now = languages.pick(&code, Path::new("/nowhere"), &path);
                assert_eq!(now, before, "{path}");
            }
        }
    }
}

/// Hive's own Deno (38.21e): picked by its marker alone, for the files TypeScript takes, and not
/// where the user turned TypeScript off.
#[test]
fn hives_deno_takes_the_files_of_a_deno_folder() {
    let dir = tempfile::tempdir().unwrap();
    let languages = Languages::default();
    let mut code = CodeSettings::default();
    touch(dir.path(), "api/deno.json");
    touch(dir.path(), "tool/deno.jsonc");
    let pick = |code: &CodeSettings, path: &str| languages.pick(code, dir.path(), path);
    for ending in BEFORE[0].1 {
        for (folder, id) in [("api/src", "deno"), ("tool", "deno"), ("web", "typescript")] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
            let path = format!("{folder}/a.{ending}");
            assert_eq!(pick(&code, &path).as_deref(), Some(id), "{path}");
        }
    }
    assert_eq!(pick(&code, "api/a.py").as_deref(), Some("python"));
    code.off = vec!["deno".into()];
    assert_eq!(pick(&code, "api/a.ts").as_deref(), Some("deno"));
    code.off = vec!["typescript".into()];
    assert_eq!(pick(&code, "api/a.ts").as_deref(), Some("typescript"));
    assert_eq!(languages.get(&code, "deno"), None);
}

#[test]
fn a_marker_picks_its_language_in_its_folder_and_below() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    let languages = languages(vec![dino()]);
    let code = CodeSettings::default();
    let pick = |path: &str| languages.pick(&code, &root, path);
    let is = |id: &str| Some(id.to_owned());
    // Above the worktree, one is not looked at.
    touch(dir.path(), "dino.json");
    for path in [
        "web/a.ts",
        "tools/deep/er/b.ts",
        "tools/c.ts",
        "d.ts",
        "tools/e.mts",
        "tools/f.py",
    ] {
        touch(&root, path);
    }
    assert_eq!(pick("tools/c.ts"), is("typescript"));
    // A worktree uses both, one for each folder.
    touch(&root, "tools/dino.jsonc");
    assert_eq!(pick("tools/c.ts"), is("dino"));
    assert_eq!(pick("tools/deep/er/b.ts"), is("dino"));
    assert_eq!(pick("web/a.ts"), is("typescript"));
    assert_eq!(pick("d.ts"), is("typescript"));
    // Only for the files it takes: the others are as anywhere.
    assert_eq!(pick("tools/e.mts"), is("typescript"));
    assert_eq!(pick("tools/f.py"), is("python"));
    assert_eq!(pick("tools/g.txt"), None);
    // At the worktree's own folder: all of it.
    touch(&root, "dino.json");
    assert_eq!(pick("web/a.ts"), is("dino"));
    assert_eq!(pick("d.ts"), is("dino"));
    // A folder of that name marks nothing.
    let other = dir.path().join("other");
    std::fs::create_dir_all(other.join("dino.json")).unwrap();
    assert_eq!(languages.pick(&code, &other, "a.ts"), is("typescript"));
    // Nor a path that leaves the worktree, which `code_open` refuses before.
    assert_eq!(
        languages.pick(&code, &other, "../w/tools/c.ts"),
        is("typescript")
    );
    let outside = root.join("tools/c.ts");
    let outside = languages.pick(&code, &other, outside.to_str().unwrap());
    assert_eq!(outside, is("typescript"));
    // Without Hive's own, a language with markers takes no file outside its folders.
    let vue = languages_of(&[plugged("v", "vue", &["*.vue"], &["vue.config.js"])]);
    assert_eq!(vue.pick(&code, &other, "a.vue"), None);
    touch(&other, "vue.config.js");
    assert_eq!(vue.pick(&code, &other, "a.vue"), is("vue"));
}

#[test]
fn no_link_out_of_the_worktree_picks_a_language() {
    let dir = tempfile::tempdir().unwrap();
    let (root, out) = (dir.path().join("w"), dir.path().join("out"));
    let link = |to: &Path, at: &str| std::os::unix::fs::symlink(to, root.join(at)).unwrap();
    let languages = languages(vec![dino()]);
    let pick = |root: &Path, path: &str| languages.pick(&CodeSettings::default(), root, path);
    let is = |id: &str| Some(id.to_owned());
    touch(&out, "dino.json");
    touch(&out, "sub/a.ts");
    touch(&root, "a/b.ts");
    // A linked marker is none, one inside the worktree neither.
    link(&out.join("dino.json"), "a/dino.json");
    assert_eq!(pick(&root, "a/b.ts"), is("typescript"));
    touch(&root, "c/dino.jsonc");
    link(&root.join("c/dino.jsonc"), "a/dino.jsonc");
    assert_eq!(pick(&root, "a/b.ts"), is("typescript"));
    // A folder linked out of it: neither its markers nor, for its files, those above the link.
    link(&out, "linked");
    assert_eq!(pick(&root, "linked/a.ts"), is("typescript"));
    assert_eq!(pick(&root, "linked/sub/a.ts"), is("typescript"));
    touch(&root, "dino.json");
    assert_eq!(pick(&root, "linked/sub/a.ts"), is("typescript"));
    assert_eq!(pick(&root, "a/b.ts"), is("dino"));
    // One linked inside it is as any other, and a folder not there yet holds nothing.
    std::fs::remove_file(root.join("dino.json")).unwrap();
    link(&root.join("c"), "inner");
    assert_eq!(pick(&root, "inner/a.ts"), is("dino"));
    assert_eq!(pick(&root, "c/new/er/a.ts"), is("dino"));
    // The worktree itself may be reached by a link.
    let other = dir.path().join("other");
    std::os::unix::fs::symlink(&root, &other).unwrap();
    assert_eq!(pick(&other, "c/a.ts"), is("dino"));
}

fn languages_of(theirs: &[Plugged]) -> Languages {
    languages(theirs.to_vec())
}

#[test]
fn the_nearest_marker_wins_over_one_above_and_the_first_plugin_in_one_folder() {
    let dir = tempfile::tempdir().unwrap();
    let bun = plugged("bun", "bun", &["*.ts"], &["bunfig.toml"]);
    let languages = languages(vec![bun, dino()]);
    let pick = |path: &str| languages.pick(&CodeSettings::default(), dir.path(), path);
    touch(dir.path(), "dino.json");
    touch(dir.path(), "apps/shop/bunfig.toml");
    assert_eq!(pick("apps/a.ts").as_deref(), Some("dino"));
    assert_eq!(pick("apps/shop/src/a.ts").as_deref(), Some("bun"));
    touch(dir.path(), "apps/shop/src/dino.json");
    assert_eq!(pick("apps/shop/src/a.ts").as_deref(), Some("dino"));
    touch(dir.path(), "apps/shop/src/bunfig.toml");
    assert_eq!(pick("apps/shop/src/a.ts").as_deref(), Some("bun"));
}

#[test]
fn the_settings_own_servers_come_before_a_marker_and_a_plugin_before_hives_own() {
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "dino.json");
    let vue = plugged("vue", "vue", &["*.js", "*.vue"], &[]);
    let languages = languages(vec![dino(), vue]);
    let mut code = CodeSettings::default();
    let pick = |code: &CodeSettings, path: &str| languages.pick(code, dir.path(), path);
    assert_eq!(pick(&code, "a.ts").as_deref(), Some("dino"));
    // The marker before the name, the plugin before Hive's.
    assert_eq!(pick(&code, "a.js").as_deref(), Some("dino"));
    std::fs::remove_file(dir.path().join("dino.json")).unwrap();
    assert_eq!(pick(&code, "a.js").as_deref(), Some("vue"));
    assert_eq!(pick(&code, "a.cjs").as_deref(), Some("typescript"));
    touch(dir.path(), "dino.json");
    code.servers = vec![own("mine", &["*.ts"])];
    assert_eq!(pick(&code, "a.ts").as_deref(), Some("mine"));
    assert_eq!(pick(&code, "a.tsx").as_deref(), Some("dino"));
}

#[test]
fn a_plugin_never_turns_on_a_language_the_user_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let ferris = plugged("ferris", "ferris", &["*.rs", "*.fe"], &[]);
    let languages = languages(vec![dino(), ferris]);
    let mut code = CodeSettings::default();
    let pick = |code: &CodeSettings, path: &str| languages.pick(code, dir.path(), path);
    assert_eq!(pick(&code, "a.rs").as_deref(), Some("ferris"));
    assert_eq!(languages.get(&code, "ferris").unwrap().plugin, "ferris");
    code.off = vec!["rust".into()];
    // Hive's own, which is off, answers for the file.
    assert_eq!(pick(&code, "a.rs").as_deref(), Some("rust"));
    assert_eq!(pick(&code, "a.fe"), None);
    assert_eq!(languages.get(&code, "ferris"), None);
    assert_eq!(languages.program(&code, "ferris"), "");
    // Hive's own is itself still: its state says it is off.
    assert!(languages.get(&code, "rust").is_some());
    // By a marker neither.
    touch(dir.path(), "dino.json");
    assert_eq!(pick(&code, "a.ts").as_deref(), Some("dino"));
    code.off = vec!["typescript".into()];
    assert_eq!(pick(&code, "a.ts").as_deref(), Some("typescript"));
}

#[test]
fn a_language_already_there_is_not_used_and_its_plugin_is_told() {
    let named = |plugin: &str, id: &str, name: &str| {
        let mut plugged = plugged(plugin, id, &["*.x"], &[]);
        plugged.language.name = name.to_owned();
        plugged
    };
    let (languages, refused) = Languages::new(vec![
        named("a", "zig", "Zig"),
        named("b", "rust", "Oxide"),
        named("c", "crab", "RUST"),
        named("d", "zig", "Ziggy"),
        named("e", "zag", "zig"),
        named("f", "zog", "Zog"),
    ]);
    let ids: Vec<&str> = languages.iter().map(|l| &*l.language.id).collect();
    let hives = ["typescript", "rust", "python", "go", "deno"];
    assert_eq!(ids[..2], ["zig", "zog"]);
    assert_eq!(ids[2..], hives);
    let refused: Vec<(&str, &str)> = refused.iter().map(|(p, w)| (&**p, &**w)).collect();
    assert_eq!(
        refused,
        [
            (
                "b",
                "languages: rust (Oxide) is not used: rust (Rust) is Hive's"
            ),
            (
                "c",
                "languages: crab (RUST) is not used: rust (Rust) is Hive's"
            ),
            ("d", "languages: zig (Ziggy) is not used: zig (Zig) is a's"),
            ("e", "languages: zag (zig) is not used: zig (Zig) is a's"),
        ]
    );
    assert_eq!(languages.name("zog"), "Zog");
    assert_eq!(languages.name("prisma"), "prisma");
}

#[test]
fn a_plugins_server_is_found_named_and_listed_as_its_manifest_says() {
    let dir = tempfile::tempdir().unwrap();
    let (root, bin) = (dir.path().join("w"), dir.path().join("bin"));
    let write = |path: &Path| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::program::write_program(path, "#!/bin/sh\necho 1.0\n");
    };
    let mut vue = plugged("vue-pack", "vue", &["*.vue"], &[]);
    vue.language.server.args = vec!["--stdio".into()];
    let languages = languages_of(&[vue.clone()]);
    let code = CodeSettings::default();
    let find = |languages: &Languages| {
        languages.look(&code, ("vue", Some(&root)), bin.as_os_str(), &|_| true)
    };
    assert_eq!(find(&languages), None);
    assert_eq!(languages.program(&code, "vue"), "vue-ls");
    write(&bin.join("vue-ls"));
    let found = find(&languages).unwrap();
    assert_eq!((found.program, found.own), (bin.join("vue-ls"), None));
    // The project's own first, with the server's arguments; never one of its name on the PATH.
    vue.language.server.project = Some("node_modules/.bin/vue-own".into());
    write(&bin.join("vue-own"));
    let languages = languages_of(&[vue.clone()]);
    assert_eq!(find(&languages).unwrap().program, bin.join("vue-ls"));
    let project = root.join("node_modules/.bin/vue-own");
    write(&project);
    let found = find(&languages).unwrap();
    assert_eq!(
        (found.program, found.args),
        (project, vec!["--stdio".into()])
    );
    let list = languages.list(&code, &[], bin.as_os_str());
    let theirs: Vec<(&str, &str, Option<&str>)> = (list.iter().take(2))
        .map(|s| (&*s.name, &*s.program, s.note.as_deref()))
        .collect();
    assert_eq!(
        theirs,
        [
            (
                "VUE",
                "vue-own",
                Some(
                    "From the plugin VUE-PACK (vue-pack). Looked for in each project's node_modules only"
                )
            ),
            ("VUE", "vue-ls", Some("From the plugin VUE-PACK (vue-pack)")),
        ]
    );
    // With no program the user may have, the server's own name is said.
    vue.language.server.existing.clear();
    let languages = languages_of(&[vue]);
    assert_eq!(languages.program(&code, "vue"), "vue");
}

/// A small deterministic generator (no `proptest` in the workspace), as `fingerprint`'s.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as usize % n
    }
}

/// Random worktrees, plugins and settings: which language is picked is told by a rule of its
/// own, from the list of the markers written.
#[test]
fn whatever_the_worktree_the_order_is_the_users_the_nearest_marker_the_files() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let folders = ["", "a", "a/b", "a/b/c", "a/d", "e", "e/a", "e/a/b"];
    let markers = ["dino.json", "dino.jsonc", "bunfig.toml", "Cargo.toml"];
    let names = [
        "x.ts",
        "x.tsx",
        "x.js",
        "x.rs",
        "x.vue",
        "x.txt",
        "dino.json",
    ];
    let theirs = [
        dino(),
        plugged("bun", "bun", &["*.ts", "*.rs"], &["bunfig.toml"]),
        plugged("vue", "vue", &["*.vue", "*.js"], &[]),
        plugged("ws", "workspace", &["*.rs", "dino.json"], &["Cargo.toml"]),
    ];
    let mut seen = BTreeSet::new();
    for _ in 0..150 {
        let dir = tempfile::tempdir().unwrap();
        let mut written = BTreeSet::new();
        for _ in 0..rng.below(6) {
            let (folder, marker) = (folders[rng.below(8)], markers[rng.below(4)]);
            touch(
                dir.path(),
                &format!("{folder}/{marker}").replacen('/', "", usize::from(folder.is_empty())),
            );
            written.insert((folder, marker));
        }
        let some = rng.below(16);
        let used = (0..4).filter(|n| some & (1 << n) != 0);
        let used: Vec<Plugged> = used.map(|n| theirs[n].clone()).collect();
        let languages = languages_of(&used);
        let mut code = CodeSettings::default();
        if rng.below(3) == 0 {
            code.servers = vec![own("mine", &["*.ts", "x.rs"])];
        }
        for folder in folders {
            for name in names {
                let path = match folder {
                    "" => name.to_owned(),
                    folder => format!("{folder}/{name}"),
                };
                let takes = |l: &Plugged| {
                    let ending = name.rsplit_once('.').map(|(_, ext)| format!("*.{ext}"));
                    let files = &l.language.files;
                    files
                        .iter()
                        .any(|f| *f == name || Some(f) == ending.as_ref())
                };
                let mine = !code.servers.is_empty() && (name == "x.ts" || name == "x.rs");
                // The deepest folder on the file's way with a marker of one that takes it.
                let above = |at: &str| {
                    at.is_empty() || folder == at || folder.starts_with(&format!("{at}/"))
                };
                let marked = |at: &str, l: &Plugged| {
                    let mut markers = l.language.markers.iter();
                    takes(l) && markers.any(|m| written.contains(&(at, m.as_str())))
                };
                let deepest = (folders.iter())
                    .filter(|at| above(at) && used.iter().any(|l| marked(at, l)))
                    .max_by_key(|at| at.len());
                let by_marker = deepest.and_then(|at| used.iter().find(|l| marked(at, l)));
                let hive = Languages::default();
                let mut plain = used.iter().chain(hive.iter().map(AsRef::as_ref));
                let by_files = plain.find(|l| l.language.markers.is_empty() && takes(l));
                let (expected, how) = match (mine, by_marker, by_files) {
                    (true, ..) => (Some("mine"), "own"),
                    (_, Some(l), _) => (Some(&*l.language.id), "marker"),
                    (_, _, Some(l)) => (Some(&*l.language.id), "files"),
                    _ => (None, "none"),
                };
                seen.insert(how);
                let picked = languages.pick(&code, dir.path(), &path);
                assert_eq!(picked.as_deref(), expected, "{path} with {written:?}");
            }
        }
    }
    assert_eq!(seen, BTreeSet::from(["own", "marker", "files", "none"]));
}

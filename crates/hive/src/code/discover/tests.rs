use std::time::Instant;

use super::*;

/// An executable script at `dir/name` printing `version` for `--version` (exiting with `code`).
fn script(dir: &Path, name: &str, version: &str, code: i32) -> PathBuf {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let script = format!("#!/bin/sh\necho '{version}'\necho second line\nexit {code}\n");
    crate::program::write_program(&path, script);
    path
}

fn own(language: &str, files: &[&str], program: &str) -> CodeServerSetting {
    CodeServerSetting {
        language: language.to_owned(),
        files: files.iter().map(|&f| f.to_owned()).collect(),
        program: program.to_owned(),
        args: vec!["--stdio".to_owned(), "a b".to_owned()],
        ..Default::default()
    }
}

#[test]
fn a_files_language_comes_from_the_settings_first_then_hives_table() {
    let mut settings = CodeSettings::default();
    for (path, language) in [
        ("src/main.rs", Some("rust")),
        ("a/b.tsx", Some("typescript")),
        ("x.mjs", Some("typescript")),
        ("tool.py", Some("python")),
        ("main.go", Some("go")),
        ("README.md", None),
        ("Makefile", None),
        ("rs", None),
    ] {
        assert_eq!(language_of(&settings, path).as_deref(), language, "{path}");
    }
    settings.servers = vec![
        own("zig", &["*.zig", "build.zig.zon"], "zls"),
        own("rust2", &["*.rs"], "ra"),
    ];
    assert_eq!(language_of(&settings, "src/a.zig").as_deref(), Some("zig"));
    assert_eq!(
        language_of(&settings, "build.zig.zon").as_deref(),
        Some("zig")
    );
    assert_eq!(
        language_of(&settings, "x/build.zig.zon").as_deref(),
        Some("zig")
    );
    // The settings' own wins over Hive's.
    assert_eq!(language_of(&settings, "main.rs").as_deref(), Some("rust2"));
    // `*.zig` is an ending, not the whole name.
    assert_eq!(language_of(&settings, ".zig"), None);
    assert_eq!(language_of(&settings, "zig"), None);
}

fn language_of(settings: &CodeSettings, path: &str) -> Option<String> {
    language(settings, path)
}

#[test]
fn names_programs_and_language_ids_for_lsp() {
    assert_eq!(name("rust"), "Rust");
    assert_eq!(name("typescript"), "TypeScript");
    assert_eq!(name("zig"), "zig");
    let mut settings = CodeSettings::default();
    assert_eq!(program(&settings, "rust"), "rust-analyzer");
    assert_eq!(program(&settings, "go"), "gopls");
    assert_eq!(program(&settings, "zig"), "");
    settings.servers = vec![own("zig", &["*.zig"], "zls")];
    assert_eq!(program(&settings, "zig"), "zls");
    for (path, id) in [
        ("a.ts", "typescript"),
        ("a.tsx", "typescriptreact"),
        ("a.js", "javascript"),
        ("a.mjs", "javascript"),
        ("a.cjs", "javascript"),
        ("a.jsx", "javascriptreact"),
    ] {
        assert_eq!(language_id("typescript", path), id, "{path}");
        assert_eq!(language_id("deno", path), id, "{path}");
    }
    assert_eq!(language_id("deno", "a.mts"), "typescript");
    assert_eq!(language_id("rust", "a.rs"), "rust");
    assert_eq!(language_id("zig", "Makefile"), "zig");
}

#[test]
fn node_names_systems_and_processors_its_own_way() {
    assert_eq!(node_name("macos"), "darwin");
    assert_eq!(node_name("windows"), "win32");
    assert_eq!(node_name("linux"), "linux");
    assert_eq!(node_name("aarch64"), "arm64");
    assert_eq!(node_name("x86_64"), "x64");
    assert!(platform().contains('-'));
}

#[test]
fn programs_are_found_on_the_path_executable_and_by_name_only() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    script(&b, "tool", "1", 0);
    std::fs::create_dir_all(&a).unwrap();
    // Not executable: skipped.
    std::fs::write(a.join("tool"), "").unwrap();
    let path =
        std::env::join_paths(["relative", a.to_str().unwrap(), b.to_str().unwrap()]).unwrap();
    assert_eq!(which("tool", &path), Some(b.join("tool")));
    assert_eq!(which("", &path), None);
    assert_eq!(which("b/tool", dir.path().as_os_str()), None);
    assert_eq!(which("missing", &path), None);
    // A folder named as it is no program.
    std::fs::create_dir(a.join("dir")).unwrap();
    assert_eq!(which("dir", &path), None);
    assert_eq!(
        absolute(b.join("tool").to_str().unwrap(), OsStr::new("")),
        Some(b.join("tool"))
    );
    assert_eq!(absolute(a.join("tool").to_str().unwrap(), &path), None);
    assert_eq!(absolute("tool", &path), Some(b.join("tool")));
}

#[test]
fn versions_are_a_first_line_clipped_or_none_when_it_fails_or_hangs() {
    let dir = tempfile::tempdir().unwrap();
    let good = script(dir.path(), "good", "tool 1.2\u{7}", 0);
    assert_eq!(version(&good).as_deref(), Some("tool 1.2"));
    let long = script(dir.path(), "long", &"v".repeat(300), 0);
    assert_eq!(version(&long).map(|v| v.len()), Some(VERSION_LINE));
    let failing = script(dir.path(), "failing", "proxy", 1);
    assert_eq!(version(&failing), None);
    assert_eq!(version(&dir.path().join("nothing")), None);
    let slow = dir.path().join("slow");
    crate::program::write_program(&slow, "#!/bin/sh\nexec sleep 30\n");
    let start = Instant::now();
    assert_eq!(check(&slow), Check::Unsaid);
    assert_eq!(check(&dir.path().join("nothing")), Check::Unsaid);
    assert_eq!(check(&failing), Check::Wrong);
    let took = start.elapsed();
    // Cut off, well before it would end on its own.
    assert!(
        took >= VERSION_TIME && took < Duration::from_secs(25),
        "{took:?}"
    );
}

#[test]
fn servers_are_found_in_the_project_first_then_on_the_path_and_checked_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (root, bin) = (dir.path().join("root"), dir.path().join("bin"));
    std::fs::create_dir_all(&root).unwrap();
    let path = bin.as_os_str();
    let settings = CodeSettings::default();
    assert_eq!(find(&settings, "typescript", &root, path), None);
    assert_eq!(find(&settings, "zig", &root, path), None);
    // An older TypeScript's `tsc` on the `PATH` is no server.
    script(&bin, "tsc", "Version 5.9", 0);
    assert_eq!(find(&settings, "typescript", &root, path), None);
    assert_eq!(
        program(&settings, "typescript"),
        "typescript-language-server"
    );
    script(&bin, "vtsls", "1", 0);
    let found = find(&settings, "typescript", &root, path).unwrap();
    assert_eq!(found.program, bin.join("vtsls"));
    assert_eq!(found.args, ["--stdio"]);
    script(&bin, "typescript-language-server", "1", 0);
    let found = find(&settings, "typescript", &root, path).unwrap();
    assert_eq!(found.program, bin.join("typescript-language-server"));
    let rel = format!("node_modules/@typescript/typescript-{}/lib/tsc", platform());
    let tsc = script(&root, &rel, "Version 7.0", 0);
    let found = find(&settings, "typescript", &root, path).unwrap();
    assert_eq!(
        found,
        Server {
            program: tsc,
            args: vec!["--lsp".into(), "--stdio".into()],
            own: None,
        }
    );
    // A rustup proxy without the component fails `--version`.
    script(&bin, "rust-analyzer", "error: unknown proxy", 1);
    assert_eq!(find(&settings, "rust", &root, path), None);
    script(&bin, "rust-analyzer", "rust-analyzer 1.95.0", 0);
    let found = find(&settings, "rust", &root, path).unwrap();
    assert_eq!(
        (found.program, found.args.len()),
        (bin.join("rust-analyzer"), 0)
    );
    script(&bin, "pyright-langserver", "1", 0);
    let found = find(&settings, "python", &root, path).unwrap();
    assert_eq!(found.program, bin.join("pyright-langserver"));
    let venv = script(&root, ".venv/bin/pyright-langserver", "1", 0);
    assert_eq!(
        find(&settings, "python", &root, path).unwrap().program,
        venv
    );
    let based = script(&bin, "basedpyright-langserver", "1", 0);
    assert_eq!(
        find(&settings, "python", &root, path).unwrap().program,
        based
    );
}

fn plugin(id: &str, name: &str, server: CodeServerSetting) -> PluginServer {
    PluginServer {
        plugin: id.into(),
        name: name.into(),
        server,
    }
}

#[test]
fn the_users_servers_win_over_a_plugins_and_a_plugin_never_turns_on_a_language_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    let mine = script(&bin, "mine-ls", "1", 0);
    script(&bin, "theirs-ls", "1", 0);
    let path = bin.as_os_str();
    // The same language and pattern: the user's program is the one started.
    let settings = CodeSettings {
        servers: vec![own("fake", &["*.fk"], "mine-ls")],
        ..CodeSettings::default()
    };
    let theirs = [plugin("p", "P", own("fake", &["*.fk"], "theirs-ls"))];
    let both = view(&settings, &theirs);
    let plugins: Vec<bool> = both.servers.iter().map(|s| s.plugin).collect();
    assert_eq!(plugins, [false, true]);
    assert_eq!(language_of(&both, "a.fk").as_deref(), Some("fake"));
    let found = find(&both, "fake", dir.path(), path).unwrap();
    assert_eq!(
        (found.program, found.own),
        (mine, Some(settings.servers[0].clone()))
    );
    // Another language on the same pattern: the user's still decides the file's language.
    let other = [plugin("p", "P", own("fake-x", &["*.fk"], "theirs-ls"))];
    assert_eq!(
        language_of(&view(&settings, &other), "a.fk").as_deref(),
        Some("fake")
    );
    // A plugin's server on Rust's files while Rust is off is left out, by its pattern…
    let rust = [plugin("p", "P", own("rust-x", &["*.rs"], "theirs-ls"))];
    let mut off = CodeSettings {
        off: vec!["rust".into()],
        ..CodeSettings::default()
    };
    assert_eq!(view(&off, &rust).servers, vec![]);
    assert_eq!(
        language_of(&view(&off, &rust), "a.rs").as_deref(),
        Some("rust")
    );
    // …or a whole file name of Rust's extension; on again, it is taken.
    let named = [plugin(
        "p",
        "P",
        own("rust-x", &["build.rs", "*.fk"], "theirs-ls"),
    )];
    assert_eq!(view(&off, &named).servers, vec![]);
    off.off.clear();
    let taken = CodeServerSetting {
        plugin: true,
        ..rust[0].server.clone()
    };
    assert_eq!(view(&off, &rust).servers, [taken]);
    assert_eq!(
        language_of(&view(&off, &rust), "a.rs").as_deref(),
        Some("rust-x")
    );
    // Another language off leaves it in.
    off.off = vec!["go".into()];
    assert_eq!(view(&off, &rust).servers.len(), 1);
    // An ending without its dot takes them too: `*rs` Rust's, `*x` TypeScript's `.tsx`.
    let bare = [plugin("p", "P", own("rust-x", &["*rs"], "theirs-ls"))];
    off.off = vec!["rust".into()];
    assert_eq!(view(&off, &bare).servers, vec![]);
    let x = [plugin("p", "P", own("tsx-x", &["*x"], "theirs-ls"))];
    off.off = vec!["typescript".into()];
    assert_eq!(view(&off, &x).servers, vec![]);
    assert_eq!(
        language_of(&view(&off, &x), "a.tsx").as_deref(),
        Some("typescript")
    );
    // Neither takes the other's: Rust off leaves `*x` in, TypeScript off `*rs`.
    assert_eq!(view(&off, &bare).servers.len(), 1);
    off.off = vec!["rust".into()];
    assert_eq!(view(&off, &x).servers.len(), 1);
}

#[test]
fn a_program_is_in_a_folder_by_its_name_or_by_where_it_leads() {
    let dir = tempfile::tempdir().unwrap();
    let (root, bin) = (dir.path().join("root"), dir.path().join("bin"));
    let (mine, theirs) = (
        script(&bin, "mine", "1", 0),
        script(&root, "theirs", "1", 0),
    );
    assert!(inside(&root, &theirs) && !inside(&root, &mine));
    let link = |to: &Path, at: PathBuf| {
        std::os::unix::fs::symlink(to, &at).unwrap();
        at
    };
    // A link out of the folder is in it still; one into it leads there.
    assert!(inside(&root, &link(&mine, root.join("out"))));
    assert!(inside(&root, &link(&theirs, bin.join("in"))));
    let other = link(&root, dir.path().join("other"));
    assert!(inside(&other, &theirs));
    // One that is gone cannot be told.
    assert!(inside(&root, &bin.join("gone")));
    // A folder that is gone, or not mounted, holds only what is under it by name.
    let gone = dir.path().join("volume/shop");
    assert!(!inside(&gone, &mine) && inside(&gone, &gone.join("bin/ls")));
}

#[test]
fn the_settings_own_servers_are_found_by_name_or_absolute_path() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    let zls = script(&bin, "zls", "0.1", 0);
    let mut settings = CodeSettings {
        servers: vec![own("zig", &["*.zig"], "zls")],
        ..CodeSettings::default()
    };
    let found = find(&settings, "zig", dir.path(), bin.as_os_str()).unwrap();
    assert_eq!(found.program, zls);
    assert_eq!(found.args, ["--stdio", "a b"]);
    // The entry it was found from, so a server whose entry goes is never started again.
    assert_eq!(found.own.as_ref(), Some(&settings.servers[0]));
    assert_eq!(find(&settings, "zig", dir.path(), OsStr::new("")), None);
    settings.servers[0].program = zls.to_string_lossy().into_owned();
    assert!(find(&settings, "zig", dir.path(), OsStr::new("")).is_some());
}

#[test]
fn settings_list_every_server_found_or_not_with_its_version() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    script(&bin, "gopls", "golang.org/x/tools/gopls v0.18", 0);
    script(&bin, "rust-analyzer", "nope", 1);
    // Not TypeScript 7's: never listed as found.
    script(&bin, "tsc", "Version 5.9", 0);
    let settings = CodeSettings {
        servers: vec![own("zig", &["*.zig"], "zls")],
        ..CodeSettings::default()
    };
    script(&bin, "prisma-ls", "prisma 6", 0);
    let plugins = [
        plugin("dusk", "Dusk", own("prisma", &["*.prisma"], "prisma-ls")),
        plugin("gone", "Gone", own("nix", &["*.nix"], "nil")),
    ];
    let list = list(&settings, &plugins, bin.as_os_str());
    assert_eq!(list.len(), 1 + 2 + 3 + 1 + 2 + 1 + 1);
    // The settings' own first, then the plugins', each saying whose.
    let programs: Vec<&str> = list.iter().take(4).map(|s| s.program.as_str()).collect();
    assert_eq!(programs, ["zls", "prisma-ls", "nil", "tsc"]);
    assert_eq!(list[1].note.as_deref(), Some("From the plugin Dusk (dusk)"));
    assert_eq!(list[1].version.as_deref(), Some("prisma 6"));
    assert_eq!(
        list[2].note.as_deref(),
        Some("From the plugin Gone (gone). Not found on PATH")
    );
    let row = |program: &str| list.iter().find(|s| s.program == program).unwrap().clone();
    assert_eq!(row("zls").note.as_deref(), Some("Not found on PATH"));
    assert_eq!(
        (row("zls").language.as_str(), row("zls").name.as_str()),
        ("zig", "zig")
    );
    let gopls = row("gopls");
    assert_eq!(
        gopls.version.as_deref(),
        Some("golang.org/x/tools/gopls v0.18")
    );
    assert_eq!(
        gopls.path,
        Some(bin.join("gopls").to_string_lossy().into_owned())
    );
    assert_eq!((gopls.note, gopls.name.as_str()), (None, "Go"));
    assert_eq!(
        row("rust-analyzer").note.as_deref(),
        Some("Its --version failed")
    );
    let tsc = row("tsc");
    assert_eq!(
        tsc.note.as_deref(),
        Some("Looked for in each project's node_modules only")
    );
    assert_eq!(tsc.path, None);
    let based = row("basedpyright-langserver");
    assert_eq!(
        based.note.as_deref(),
        Some("Looked for in each project's .venv first")
    );
}

#[test]
fn servers_are_looked_for_on_the_login_path_once_known() {
    assert_eq!(search_path(Some("/login".into())), OsString::from("/login"));
    let service = std::env::var_os("PATH").unwrap_or_default();
    assert_eq!(search_path(Some(OsString::new())), service);
    assert_eq!(search_path(None), service);
}

/// A server of the table before 38.21b: its program, its path in the project, whether it is
/// looked for on the `PATH`, its arguments, and whether its `--version` must succeed.
type Before = (
    &'static str,
    Option<&'static str>,
    bool,
    &'static [&'static str],
    bool,
);

/// The table of languages before 38.21b (`LANGUAGES`), word for word: id, name, endings and
/// servers, in order.
const BEFORE: &[(&str, &str, &[&str], &[Before])] = &[
    (
        "typescript",
        "TypeScript",
        &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
        &[
            (
                "tsc",
                Some("node_modules/@typescript/typescript-{platform}/lib/tsc"),
                false,
                &["--lsp", "--stdio"],
                false,
            ),
            (
                "typescript-language-server",
                None,
                true,
                &["--stdio"],
                false,
            ),
            ("vtsls", None, true, &["--stdio"], false),
        ],
    ),
    (
        "rust",
        "Rust",
        &["rs"],
        &[("rust-analyzer", None, true, &[], true)],
    ),
    (
        "python",
        "Python",
        &["py", "pyi"],
        &[
            (
                "basedpyright-langserver",
                Some(".venv/bin/basedpyright-langserver"),
                true,
                &["--stdio"],
                false,
            ),
            (
                "pyright-langserver",
                Some(".venv/bin/pyright-langserver"),
                true,
                &["--stdio"],
                false,
            ),
        ],
    ),
    ("go", "Go", &["go"], &[("gopls", None, true, &[], false)]),
];

#[test]
fn hives_own_servers_start_as_the_table_before_them_said() {
    let languages = Languages::default();
    let languages: Vec<&Language> = languages.iter().map(|l| &l.language).collect();
    // Deno came after them (38.21e).
    assert_eq!(languages.len(), BEFORE.len() + 1);
    for (language, (id, name, extensions, servers)) in languages.iter().zip(BEFORE) {
        assert_eq!((&*language.id, &*language.name), (*id, *name));
        let files: Vec<String> = extensions.iter().map(|ext| format!("*.{ext}")).collect();
        assert_eq!(language.files, files, "{id}");
        assert!(language.markers.is_empty() && language.server.init.is_none());
        let now: Vec<_> = candidates(&language.server)
            .map(|c| {
                let args: Vec<&str> = c.args.iter().map(String::as_str).collect();
                (c.program, c.project, c.on_path, args, c.check)
            })
            .collect();
        let before: Vec<_> = (servers.iter())
            .map(|&(program, project, on_path, args, check)| {
                (program, project, on_path, args.to_vec(), check)
            })
            .collect();
        assert_eq!(now, before, "{id}");
    }
}

#[test]
fn a_language_of_hives_with_markers_turned_off_takes_no_file_from_a_plugin() {
    let hive = |markers: &[&str]| {
        let manifest = serde_json::json!({
            "schema": 1, "api": "1.1", "id": "deno", "name": "Deno", "version": "1.0.0",
            "languages": [{
                "id": "deno", "name": "Deno", "files": ["*.ts"], "markers": markers,
                "server": {"name": "Deno", "access": "project", "existing": ["deno"]},
            }],
        });
        let bytes = manifest.to_string();
        let origin = crate::plugins::manifest::Origin::Shipped;
        let (manifest, problems) = crate::plugins::manifest::parse_from(bytes.as_bytes(), origin);
        assert_eq!(problems, Vec::<String>::new());
        manifest.unwrap().languages
    };
    let off = |id: &str| CodeSettings {
        off: vec![id.into()],
        ..CodeSettings::default()
    };
    let files = ["*.ts".to_owned()];
    // TypeScript may be on: Deno off says nothing about `*.ts`.
    assert!(!takes_off(
        hive(&["deno.json"]).iter(),
        &off("deno"),
        &files
    ));
    assert!(takes_off(hive(&[]).iter(), &off("deno"), &files));
    assert!(!takes_off(hive(&[]).iter(), &off("rust"), &files));
    assert!(!takes_off(
        hive(&[]).iter(),
        &off("deno"),
        &["*.rs".to_owned()]
    ));
}

#[test]
fn a_listing_runs_the_version_of_one_program_once() {
    let dir = tempfile::tempdir().unwrap();
    let (bin, log) = (dir.path().join("bin"), dir.path().join("log"));
    std::fs::create_dir_all(&bin).unwrap();
    let counted = format!("#!/bin/sh\necho x >> '{}'\necho one 1\n", log.display());
    crate::program::write_program(&bin.join("one"), counted);
    script(&bin, "two", "two 2", 0);
    let by_path = bin.join("one").to_string_lossy().into_owned();
    let settings = CodeSettings {
        servers: vec![own("a", &["*.a"], "one"), own("b", &["*.b"], &by_path)],
        ..CodeSettings::default()
    };
    let plugins = [
        plugin("c", "C", own("c", &["*.c"], "one")),
        plugin("d", "D", own("d", &["*.d"], "two")),
    ];
    let listed = || {
        let list = list(&settings, &plugins, bin.as_os_str());
        let versions = list.into_iter().take(4).map(|s| s.version.unwrap());
        versions.collect::<Vec<_>>()
    };
    assert_eq!(listed(), ["one 1", "one 1", "one 1", "two 2"]);
    let runs = || std::fs::read_to_string(&log).unwrap().lines().count();
    assert_eq!(runs(), 1);
    // Another listing asks again: it may have been updated.
    listed();
    assert_eq!(runs(), 2);
}

/// `gopls` is where `go install` puts it when no shell config says so (38.21e), after the `PATH`.
#[test]
fn a_server_is_looked_for_in_its_tools_own_folder_of_the_home_last() {
    let dir = tempfile::tempdir().unwrap();
    let (home, bin) = (dir.path().join("home"), dir.path().join("bin"));
    let languages = Languages::default();
    let reach = |id: Option<&str>, home: Option<&Path>| languages.reach(id, bin.as_os_str(), home);
    let both = std::env::join_paths([&bin, &home.join("go/bin")]).unwrap();
    assert_eq!(reach(Some("go"), Some(&home)), both);
    assert_eq!(reach(None, Some(&home)), both);
    assert_eq!(reach(Some("rust"), Some(&home)), bin);
    assert_eq!(reach(Some("go"), None), bin);
    let odd = dir.path().join("a:b");
    assert_eq!(reach(Some("go"), Some(&odd)), bin);
    let gopls = script(&home, "go/bin/gopls", "v0.25.0", 0);
    let look = |id: &str| {
        let path = reach(Some(id), Some(&home));
        let found = languages.look(&CodeSettings::default(), (id, None), &path, &|_| true);
        found.map(|found| found.program)
    };
    assert_eq!(look("go"), Some(gopls));
    let first = script(&bin, "gopls", "v0.24.0", 0);
    assert_eq!(look("go"), Some(first));
}

#[test]
fn this_computers_own_server_is_the_settings_then_one_on_the_path_and_none_is_run() {
    let tmp = tempfile::tempdir().unwrap();
    let (bin, home) = (tmp.path().join("bin"), tmp.path().join("home"));
    let hive = Languages::default();
    let of = |settings: &CodeSettings, id: &str| {
        let language = hive.iter().find(|l| l.language.id == id).unwrap();
        of_this_computer(settings, &language.language, bin.as_os_str(), Some(&home))
    };
    let mut settings = CodeSettings::default();
    assert_eq!(of(&settings, "rust"), None);
    // Its `--version` fails: only running it would tell.
    let ran = tmp.path().join("ran");
    let found = bin.join("rust-analyzer");
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!("#!/bin/sh\ntouch '{}'\nexit 1\n", ran.display());
    crate::program::write_program(&found, script);
    assert_eq!(of(&settings, "rust"), Some((found.clone(), false)));
    // In its tools' own folder of the home; TypeScript's `tsc` is only a project's.
    let gopls = script_in(&home.join("go/bin"), "gopls");
    assert_eq!(of(&settings, "go"), Some((gopls, false)));
    script_in(&bin, "tsc");
    assert_eq!(of(&settings, "typescript"), None);

    // A plugin's entry of the settings is not the user's; one of theirs that is gone is none.
    let mine = script_in(tmp.path(), "my-server");
    let mut entry = own("rust", &["*.rs"], mine.to_str().unwrap());
    entry.plugin = true;
    settings.servers = vec![entry.clone()];
    assert_eq!(of(&settings, "rust"), Some((found, false)));
    entry.plugin = false;
    settings.servers.push(entry);
    assert_eq!(of(&settings, "rust"), Some((mine.clone(), true)));
    std::fs::remove_file(mine).unwrap();
    assert_eq!(of(&settings, "rust"), None);
    assert!(!ran.exists());
}

fn script_in(dir: &Path, name: &str) -> PathBuf {
    script(dir, name, "1", 0)
}

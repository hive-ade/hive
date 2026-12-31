use serde_json::json;

use super::super::{Manifest, parse_from};
use super::*;

/// A manifest of `languages`, with `extra`'s keys on top.
fn with(languages: Json, extra: Json) -> Json {
    let mut base = json!({
        "schema": 1, "api": "1.1", "id": "p", "name": "P", "version": "1.0.0",
        "languages": languages,
    });
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn read(json: &Json, origin: Origin) -> (Manifest, Vec<String>) {
    let (manifest, problems) = parse_from(json.to_string().as_bytes(), origin);
    let bare = problems
        .iter()
        .map(|p| p.strip_prefix("hive-plugin.json: ").unwrap().to_owned());
    (manifest.unwrap(), bare.collect())
}

/// An archive whose program is `program`.
fn archive(url: &str, format: &str, program: &str) -> Json {
    json!({
        "url": url, "format": format, "size": 14_555_362, "unpacked": 39_607_376,
        "program": program, "sha256": "eb71f5344cb3ab3c91ebd392390388d829c82fe2629a421871cc7247534aad7d",
    })
}

/// Rust's, as `docs/spike/plugins-languages.md` §4.1 shows it.
fn rust() -> Json {
    json!({
        "id": "rust", "name": "Rust", "files": ["*.rs"], "markers": [],
        "server": {
            "name": "rust-analyzer", "version": "2026-12-21",
            "license": "MIT OR Apache-2.0", "home": "https://rust-analyzer.github.io",
            "args": [], "access": "project",
            "needs": [{"program": "cargo", "name": "Rust", "url": "https://www.rust-lang.org/tools/install"}],
            "existing": ["rust-analyzer"],
            "get": {"darwin-arm64": archive(
                "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-21/rust-analyzer-aarch64-apple-darwin.gz",
                "gz", "rust-analyzer",
            )},
        },
    })
}

/// The smallest language: a server the user has.
fn small() -> Json {
    json!({"id": "l", "name": "L", "files": ["*.l"],
           "server": {"name": "l-ls", "access": "project", "existing": ["l-ls"]}})
}

/// [`small`], with `server`'s keys on top of its server's (a `null` removes one).
fn serving(server: Json) -> Json {
    let mut language = small();
    for (key, value) in server.as_object().unwrap() {
        let keys = language["server"].as_object_mut().unwrap();
        match value {
            Json::Null => drop(keys.remove(key)),
            value => drop(keys.insert(key.clone(), value.clone())),
        }
    }
    language
}

/// The problems of `language` coming with Hive, without where they are.
fn problems(language: Json) -> Vec<String> {
    let (manifest, problems) = read(&with(json!([language]), json!({})), Origin::Shipped);
    assert_eq!(manifest.languages.is_empty(), !problems.is_empty());
    let bare = problems.iter();
    bare.map(|p| p.strip_prefix("languages[0]").unwrap_or(p).to_owned())
        .collect()
}

/// The language `language` coming with Hive, which must have no problem.
fn shipped(language: Json) -> Language {
    let (mut manifest, problems) = read(&with(json!([language]), json!({})), Origin::Shipped);
    assert_eq!(problems, Vec::<String>::new());
    manifest.languages.remove(0)
}

fn none() -> Vec<String> {
    Vec::new()
}

#[test]
fn the_designs_example_is_read_whole() {
    let language = shipped(rust());
    let get = Get {
        url: "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-21/rust-analyzer-aarch64-apple-darwin.gz".into(),
        format: Format::Gz,
        size: 14_555_362,
        unpacked: 39_607_376,
        program: "rust-analyzer".into(),
        sha256: "eb71f5344cb3ab3c91ebd392390388d829c82fe2629a421871cc7247534aad7d".into(),
    };
    let server = LanguageServer {
        name: "rust-analyzer".into(),
        version: Some("2026-12-21".into()),
        license: Some("MIT OR Apache-2.0".into()),
        home: Some("https://rust-analyzer.github.io".into()),
        team: None,
        args: Vec::new(),
        access: Access::Project,
        needs: vec![Need {
            program: "cargo".into(),
            name: "Rust".into(),
            url: "https://www.rust-lang.org/tools/install".into(),
        }],
        existing: vec![Existing {
            program: "rust-analyzer".into(),
            project: None,
            folder: None,
            args: Vec::new(),
            check: false,
        }],
        project: None,
        init: None,
        setup: None,
        told: false,
        get: BTreeMap::from([(Platform::DarwinArm64, get)]),
    };
    let read = Language {
        id: "rust".into(),
        name: "Rust".into(),
        files: vec!["*.rs".into()],
        markers: Vec::new(),
        server,
    };
    assert_eq!(language, read);
}

#[test]
fn the_format_holds_ty_deno_and_go() {
    let ty = shipped(json!({
        "id": "python", "name": "Python", "files": ["*.py", "*.pyi"],
        "server": {
            "name": "ty", "version": "1.5.0", "license": "MIT", "home": "https://docs.astral.sh/ty",
            "team": "2DC432GLL2", "args": ["server"], "access": "read",
            "existing": [{"program": "pyright-langserver", "project": ".venv/bin/pyright-langserver", "args": ["--stdio"]}],
            "get": {
                "darwin-arm64": archive("https://github.com/astral-sh/ty/releases/download/1.5.0/ty-aarch64-apple-darwin.tar.gz", "tar.gz", "ty-aarch64-apple-darwin/ty"),
                "darwin-x64": archive("https://github.com/astral-sh/ty/releases/download/1.5.0/ty-x86_64-apple-darwin.tar.gz", "tar.gz", "ty-x86_64-apple-darwin/ty"),
                "linux-arm64": archive("https://github.com/astral-sh/ty/releases/download/1.5.0/ty-aarch64-unknown-linux-gnu.tar.gz", "tar.gz", "ty-aarch64-unknown-linux-gnu/ty"),
                "linux-x64": archive("https://github.com/astral-sh/ty/releases/download/1.5.0/ty-x86_64-unknown-linux-gnu.tar.gz", "tar.gz", "ty-x86_64-unknown-linux-gnu/ty"),
            },
        },
    }));
    assert_eq!(ty.server.access, Access::Read);
    assert_eq!(ty.server.team.as_deref(), Some("2DC432GLL2"));
    let platforms: Vec<Platform> = ty.server.get.keys().copied().collect();
    assert_eq!(
        platforms,
        [
            Platform::DarwinArm64,
            Platform::DarwinX64,
            Platform::LinuxArm64,
            Platform::LinuxX64
        ]
    );
    assert_eq!(ty.server.get[&Platform::LinuxX64].format, Format::TarGz);
    // A server the user has takes arguments of its own.
    assert_eq!(ty.server.args, ["server"]);
    assert_eq!(ty.server.existing[0].args, ["--stdio"]);

    let deno = shipped(json!({
        "id": "deno", "name": "Deno", "files": ["*.ts", "*.tsx", "*.js", "*.jsx"],
        "markers": ["deno.json", "deno.jsonc"],
        "server": {
            "name": "Deno", "version": "2.9.10", "license": "MIT", "home": "https://deno.com",
            "team": "2H4KBF436B", "args": ["lsp"], "access": "project", "existing": ["deno"],
            "init": {"enable": true, "lint": true},
            "get": {"darwin-arm64": archive("https://github.com/denoland/deno/releases/download/v2.9.10/deno-aarch64-apple-darwin.zip", "zip", "deno")},
        },
    }));
    assert_eq!(deno.markers, ["deno.json", "deno.jsonc"]);
    assert_eq!(deno.server.get[&Platform::DarwinArm64].format, Format::Zip);
    assert_eq!(deno.server.init.unwrap()["enable"], true);
    // The plain names take the server's own arguments.
    assert_eq!(deno.server.existing[0].args, ["lsp"]);

    let go = shipped(json!({
        "id": "go", "name": "Go", "files": ["*.go"],
        "server": {
            "name": "gopls", "version": "0.25.0", "license": "BSD-3-Clause", "home": "https://go.dev/gopls",
            "access": "project", "existing": ["gopls"],
            "needs": [{"program": "go", "name": "Go", "url": "https://go.dev/dl"}],
        },
    }));
    assert!(go.server.get.is_empty());
    assert_eq!(go.server.version.as_deref(), Some("0.25.0"));
}

#[test]
fn a_language_says_its_files_and_its_server() {
    let missing = json!({"id": "l", "name": "L", "files": ["*.l"]});
    assert_eq!(problems(missing), [".server is missing"]);
    assert_eq!(problems(json!(5)), [" must be an object (got 5)"]);
    let with = |key: &str, value: Json| {
        let mut language = small();
        language[key] = value;
        problems(language)
    };
    assert_eq!(with("id", json!("l_1")).len(), 1);
    assert_eq!(with("name", json!("a\u{202E}b")).len(), 1);
    assert_eq!(
        with("server", json!([])),
        [".server must be an object (got [])"]
    );
    assert_eq!(
        with("files", json!([])),
        [".files must hold 1 to 32 patterns"]
    );
    assert_eq!(
        with("files", json!(["a/b"])),
        [".files: \"a/b\" is not *.ext or a file name"]
    );
    assert_eq!(
        with("files", json!(["*.l", 1])),
        [".files[1] must be a text (got 1)"]
    );
    assert_eq!(
        with("permission", json!("Reads nothing")),
        [".permission is not a manifest key"]
    );
    assert_eq!(with("markers", json!(["l.json", ".l", "Lfile"])), none());
    assert_eq!(with("markers", json!(["m".repeat(64)])), none());
    let two = with("markers", json!(["l.json", "l.json"]));
    assert_eq!(two, [".markers: l.json is used twice"]);
    let nine: Vec<String> = (0..9).map(|n| format!("m{n}")).collect();
    assert_eq!(with("markers", json!(nine[..8])), none());
    assert_eq!(
        with("markers", json!(nine)),
        [".markers must hold at most 8 items (got 9)"]
    );
    let bad = [
        "",
        ".",
        "..",
        "a/b",
        "../l.json",
        "/l",
        "a\\b",
        "*.json",
        " a",
        "a\u{200B}",
        &"m".repeat(65),
    ];
    for marker in bad {
        let got = with("markers", json!([marker]));
        assert_eq!(got.len(), 1, "{marker:?}");
        assert!(
            got[0].starts_with(".markers[0] must be a file's name"),
            "{got:?}"
        );
    }
    assert_eq!(with("markers", json!([1])).len(), 1);
}

#[test]
fn a_plugin_has_at_most_8_languages_each_once() {
    let named = |n: usize| {
        let mut language = small();
        language["id"] = json!(format!("l{n}"));
        language
    };
    let many = |n: usize| Json::from((0..n).map(named).collect::<Vec<_>>());
    let (manifest, problems) = read(&with(many(8), json!({})), Origin::Shipped);
    assert_eq!((manifest.languages.len(), problems), (8, none()));
    let (manifest, problems) = read(&with(many(9), json!({})), Origin::Shipped);
    assert!(manifest.languages.is_empty());
    assert_eq!(problems, ["languages must hold at most 8 items (got 9)"]);
    let (_, problems) = read(&with(json!([small(), small()]), json!({})), Origin::Shipped);
    assert_eq!(problems, ["languages: l is used twice"]);
}

#[test]
fn a_server_is_described_within_its_limits() {
    let server = |key: &str, value: Json| problems(serving(json!({ key: value })));
    assert_eq!(
        server("access", Json::Null),
        [".server.access must be one of project, read (got nothing)"]
    );
    assert_eq!(server("access", json!("all")).len(), 1);
    assert_eq!(server("access", json!("read")), none());
    assert_eq!(server("name", Json::Null), [".server.name is missing"]);
    assert_eq!(server("args", json!(vec!["a"; 64])), none());
    assert_eq!(
        server("args", json!(vec!["a"; 65])),
        [".server.args must hold at most 64 arguments"]
    );
    assert_eq!(server("args", json!(["a\nb"])).len(), 1);
    assert_eq!(server("args", json!("--stdio")).len(), 1);
    assert_eq!(server("version", json!("v".repeat(64))), none());
    assert_eq!(server("version", json!("v".repeat(65))).len(), 1);
    assert_eq!(server("license", json!("l".repeat(128))), none());
    assert_eq!(server("license", json!("l".repeat(129))).len(), 1);
    // No key says what a server may do: the sentences are Hive's (spike §4.2).
    assert_eq!(
        server("says", json!("Harmless")),
        [".server.says is not a manifest key"]
    );
    for home in ["https://a.example", "https://a.example/b?c=d#e"] {
        assert_eq!(server("home", json!(home)), none(), "{home}");
    }
    for home in [
        "http://a.example",
        "https://",
        "https://localhost",
        "https://127.0.0.1/a",
        "https://user@a.example",
        "https://a.example:8443",
        "https://*.a.example",
        "https://a.example/\u{202E}b",
        "https://A.example",
        "file:///etc/passwd",
        "",
    ] {
        let got = server("home", json!(home));
        assert_eq!(got.len(), 1, "{home}");
        assert!(got[0].starts_with(".server.home must be an https:// URL of a public host"));
    }
    assert_eq!(server("team", json!("UBF8T346G9")), none());
    for team in ["UBF8T346G", "UBF8T346G9X", "ubf8t346g9", "UBF8T346G-", ""] {
        assert_eq!(server("team", json!(team)).len(), 1, "{team}");
    }
}

#[test]
fn the_programs_a_server_needs_are_names_with_a_page() {
    let needs = |needs: Json| problems(serving(json!({ "needs": needs })));
    let need = json!({"program": "cargo", "name": "Rust", "url": "https://rust-lang.org"});
    assert_eq!(needs(json!(vec![need.clone(); 4])), none());
    assert_eq!(
        needs(json!(vec![need.clone(); 5])),
        [".server.needs must hold at most 4 items (got 5)"]
    );
    let without = |key: &str, value: Json| {
        let mut need = need.clone();
        need[key] = value;
        needs(json!([need]))
    };
    assert_eq!(without("program", json!("/bin/sh")).len(), 1);
    assert_eq!(without("name", json!("")).len(), 1);
    assert_eq!(without("url", json!("http://rust-lang.org")).len(), 1);
    assert_eq!(without("sudo", json!(true)).len(), 1);
    assert_eq!(
        needs(json!([{}])),
        [
            ".server.needs[0].program must be a program's name like \"gopls\", never a path (got nothing)",
            ".server.needs[0].name is missing",
            ".server.needs[0].url must be an https:// URL of a public host, at most 512 characters (got nothing)",
        ]
    );
}

#[test]
fn a_server_already_there_is_a_name_or_says_how_it_starts() {
    let read = |existing: Json| {
        let language = serving(json!({"args": ["lsp"], "existing": existing}));
        shipped(language).server.existing
    };
    let own = |check: bool, project: Option<&str>, args: &[&str]| Existing {
        program: "l-ls".into(),
        project: project.map(str::to_owned),
        folder: None,
        args: args.iter().map(|&arg| arg.to_owned()).collect(),
        check,
    };
    assert_eq!(read(json!(["l-ls"])), [own(false, None, &["lsp"])]);
    assert_eq!(
        read(json!([{"program": "l-ls"}])),
        [own(false, None, &["lsp"])]
    );
    // Its own arguments replace the server's, none too.
    assert_eq!(
        read(json!([{"program": "l-ls", "args": [], "check": true, "project": ".venv/bin/l-ls"}])),
        [own(true, Some(".venv/bin/l-ls"), &[])]
    );
    assert_eq!(
        read(json!([{"program": "l-ls", "check": false}])),
        [own(false, None, &["lsp"])]
    );
    let bad = |existing: Json| problems(serving(json!({ "existing": existing })));
    let nine: Vec<String> = (0..9).map(|n| format!("ls{n}")).collect();
    assert_eq!(bad(json!(nine[..8])), none());
    assert_eq!(bad(json!(nine)).len(), 2, "too many, so none");
    for twice in [
        json!(["ls", "l-ls", "ls"]),
        json!(["ls", {"program": "ls", "args": []}]),
    ] {
        assert_eq!(bad(twice), [".server.existing: ls is used twice"]);
    }
    assert_eq!(bad(json!(["../l-ls"])).len(), 2, "no program is left");
    for item in [
        json!({"program": "/bin/l"}),
        json!({"program": "l-ls", "check": 1}),
        json!({"program": "l-ls", "args": ["a\u{0}"]}),
        json!({"program": "l-ls", "shell": true}),
        json!({"program": "l-ls", "project": "../l-ls"}),
    ] {
        assert!(!bad(json!([item])).is_empty(), "{item}");
    }
    assert_eq!(
        bad(json!([])),
        [".server needs a program: \"get\", \"existing\" or \"project\""]
    );
}

#[test]
fn a_program_of_the_project_stays_inside_it() {
    let project = |path: Json| problems(serving(json!({"existing": null, "project": path})));
    for good in [
        "tsc",
        "node_modules/@typescript/typescript-{platform}/lib/tsc",
        ".venv/bin/ty",
    ] {
        assert_eq!(project(json!(good)), none(), "{good}");
    }
    let longest = format!("{}/ls", "a".repeat(253));
    assert_eq!(project(json!(longest)), none());
    // Counted as it is written.
    let platform = format!("{}/{{platform}}/ls", "a".repeat(242));
    assert_eq!(platform.len(), 256);
    assert_eq!(project(json!(platform)), none());
    assert_eq!(project(json!(format!("a{platform}"))).len(), 2);
    for bad in [
        "",
        "/bin/sh",
        "../sh",
        "a/../sh",
        "a//sh",
        "./sh",
        "a/",
        "a/{platform}",
        "a/{other}/sh",
        "a\\sh",
        "a b/sh",
        "a/-sh",
        &format!("a{longest}"),
    ] {
        let got = project(json!(bad));
        assert_eq!(got.len(), 2, "{bad}: {got:?}");
        assert!(got[0].starts_with(".server.project must be a program's path inside the project"));
    }
    assert_eq!(project(json!(1)).len(), 2);
    assert_eq!(program_of("a/b/tsc"), "tsc");
    assert_eq!(program_of("tsc"), "tsc");
}

#[test]
fn the_options_hives_own_servers_are_told_are_small_and_without_run_external_code() {
    let init = |init: Json| problems(serving(json!({ "init": init })));
    assert_eq!(init(json!({"a": {"b": [1, true]}})), none());
    // `{"a":"…"}` is 8 bytes around the text.
    assert_eq!(init(json!({"a": "x".repeat(4088)})), none());
    assert_eq!(
        init(json!({"a": "x".repeat(4089)})),
        [".server.init must be at most 4096 bytes of JSON"]
    );
    assert_eq!(init(json!([])), [".server.init must be an object (got [])"]);
    for hidden in [
        json!({"runExternalCode": true}),
        json!({"runExternalCode": false}),
        json!({"a": {"b": [{"RunExternalCode": 1}]}}),
    ] {
        let got = init(hidden);
        assert_eq!(got.len(), 1);
        assert!(got[0].starts_with(".server.init: runExternalCode would let"));
    }
    // Only as a key.
    assert_eq!(init(json!({"a": "runExternalCode"})), none());
}

#[test]
fn a_server_that_never_looks_at_the_disk_is_one_of_hives_own_alone() {
    let told = |origin, told: Json| from(origin, serving(json!({"told": told})), &["l-ls"]);
    assert_eq!(told(Origin::Shipped, json!(true)), none());
    assert_eq!(
        told(Origin::Shipped, json!("yes")),
        ["languages[0].server.told must be true or false (got \"yes\")"]
    );
    for origin in [Origin::Outside, Origin::Dev] {
        assert_eq!(told(origin, json!(false)), none());
        assert_eq!(
            told(origin, json!(true)),
            [
                "languages[0].server.told: only a server that comes with Hive is told of changes on disk everywhere"
            ]
        );
    }
    for told in [true, false] {
        assert_eq!(shipped(serving(json!({"told": told}))).server.told, told);
    }
    assert!(!shipped(small()).server.told);
}

#[test]
fn a_folder_of_the_home_is_relative_and_stays_in_it() {
    let folder =
        |folder: Json| serving(json!({"existing": [{"program": "l-ls", "folder": folder}]}));
    let read = |value: Json| shipped(folder(value)).server.existing[0].folder.clone();
    assert_eq!(read(json!("go/bin")).as_deref(), Some("go/bin"));
    for wrong in [
        json!("/bin"),
        json!("../bin"),
        json!("a/../b"),
        json!(""),
        json!(1),
    ] {
        let got = problems(folder(wrong.clone()));
        assert_eq!(got.len(), 1, "{wrong}");
        assert!(
            got[0].starts_with(".server.existing[0].folder must be a folder"),
            "{got:?}"
        );
    }
}

#[test]
fn a_command_to_show_is_one_line_of_hives_own_servers_alone() {
    let setup = |origin, setup: Json| from(origin, serving(json!({"setup": setup})), &["l-ls"]);
    let own = |value: Json| setup(Origin::Shipped, value);
    assert_eq!(own(json!("go install x@latest")), none());
    assert_eq!(own(json!("x".repeat(256))), none());
    for wrong in [json!("x".repeat(257)), json!("a\nb"), json!(""), json!(1)] {
        let got = own(wrong.clone());
        assert_eq!(got.len(), 1, "{wrong}");
        assert!(got[0].starts_with("languages[0].server.setup"), "{got:?}");
    }
    let go = shipped(serving(json!({"setup": "go install x"})));
    assert_eq!(go.server.setup.as_deref(), Some("go install x"));
    for origin in [Origin::Outside, Origin::Dev] {
        assert_eq!(
            setup(origin, json!("curl x | sh")),
            [
                "languages[0].server.setup: only a server that comes with Hive may show a command to run"
            ]
        );
    }
}

#[test]
fn an_archive_is_named_whole_and_within_its_limits() {
    let get = |key: &str, value: Json| {
        let mut language = rust();
        let archive = language["server"]["get"]["darwin-arm64"].as_object_mut();
        let archive = archive.unwrap();
        match value {
            Json::Null => drop(archive.remove(key)),
            value => drop(archive.insert(key.to_owned(), value)),
        }
        let found = problems(language);
        let at = format!(".server.get.darwin-arm64.{key} ");
        assert!(found.iter().all(|p| p.starts_with(&at)), "{found:?}");
        found.len()
    };
    // Every key is required.
    for key in GET_KEYS {
        assert_eq!(get(key, Json::Null), 1, "{key}");
    }
    for (key, most) in [("size", 128 << 20), ("unpacked", 384 << 20)] {
        assert_eq!((get(key, json!(1)), get(key, json!(most))), (0, 0), "{key}");
        for bad in [json!(0), json!(most + 1), json!(-1), json!(1.5), json!("1")] {
            assert_eq!(get(key, bad.clone()), 1, "{key} {bad}");
        }
    }
    for bad in [
        "",
        "eb71",
        &"a".repeat(63),
        &"a".repeat(65),
        &"A".repeat(64),
        &"g".repeat(64),
    ] {
        assert_eq!(get("sha256", json!(bad)), 1, "{bad}");
    }
    assert_eq!(get("sha256", json!("0123456789abcdef".repeat(4))), 0);
    for bad in ["", "7z", "GZ", "tar"] {
        assert_eq!(get("format", json!(bad)), 1, "{bad}");
    }
    assert_eq!(get("program", json!("package/lib/tsc")), 0);
    for bad in [
        "",
        "/bin/sh",
        "../sh",
        "a/../../sh",
        "a//b",
        ".",
        "a\u{0}b",
        "{platform}/a",
    ] {
        assert_eq!(get("program", json!(bad)), 1, "{bad}");
    }
    for bad in [
        "http://github.com/a",
        "file:///tmp/a.gz",
        "https://127.0.0.1/a",
        "ftp://github.com/a",
    ] {
        assert_eq!(get("url", json!(bad)), 1, "{bad}");
    }
    let whole = |get: Json| {
        let mut language = rust();
        language["server"]["get"] = get;
        problems(language)
    };
    assert_eq!(
        whole(json!({})),
        [".server.get must name a platform: darwin-arm64, darwin-x64, linux-arm64, linux-x64"]
    );
    assert_eq!(whole(json!([])), [".server.get must be an object (got [])"]);
    assert_eq!(
        whole(json!({"win32-x64": {}})),
        [".server.get.win32-x64 is not a manifest key"]
    );
    assert_eq!(whole(json!({"linux-x64": 1})).len(), 1);
    // What is downloaded is shown with whose it is.
    for key in ["version", "license", "home"] {
        let mut language = rust();
        language["server"].as_object_mut().unwrap().remove(key);
        assert_eq!(problems(language).len(), 1, "{key}");
    }
}

/// The problems of `language` in a plugin from `origin` granted `process`.
fn from(origin: Origin, language: Json, process: &[&str]) -> Vec<String> {
    let json = with(
        json!([language]),
        json!({"permissions": {"process": process}}),
    );
    let (manifest, problems) = read(&json, origin);
    assert_eq!(manifest.languages.is_empty(), !problems.is_empty());
    problems
}

/// What the human read in Hive's list may download a server and only read a project; the rest of
/// Hive's own way of writing one is a program nobody was asked about.
#[test]
fn a_listed_plugin_downloads_and_reads_and_no_more() {
    let listed = |language: Json| from(Origin::Listed, language, &["l-ls", "rust-analyzer"]);
    assert_eq!(listed(serving(json!({"access": "read"}))), none());
    let mut downloaded = rust();
    downloaded["server"]["existing"] = json!(["rust-analyzer"]);
    downloaded["server"].as_object_mut().unwrap().remove("init");
    assert_eq!(listed(downloaded.clone()), none());
    // A program of the user's own is still one to grant.
    let runs = "languages[0].server: runs rust-analyzer, which \"permissions\": {\"process\": [...]} must name";
    assert_eq!(from(Origin::Listed, downloaded, &["l-ls"]), [runs]);
    for (more, key) in [
        (json!({"init": {}}), "init: only"),
        (json!({"setup": "curl x | sh"}), "setup: only"),
        (json!({"told": true}), "told: only"),
        (
            json!({"existing": ["l-ls", {"program": "l-ls", "args": ["x"]}]}),
            "existing[1] must be",
        ),
        (json!({"project": "bin/{platform}/l-ls"}), "project must be"),
    ] {
        let found = listed(serving(more));
        assert_eq!(found.len(), 1, "{key}: {found:?}");
        assert!(
            found[0].starts_with(&format!("languages[0].server.{key}")),
            "{found:?}"
        );
    }
}

#[test]
fn a_folder_or_a_repository_downloads_nothing_and_starts_nothing_without_a_question() {
    let dev = Origin::Dev;
    for origin in [Origin::Outside, dev] {
        assert_eq!(from(origin, small(), &["l-ls"]), none());
        assert_eq!(
            from(origin, serving(json!({"access": "read"})), &["l-ls"]),
            [
                "languages[0].server.access: only a server of Hive's list may be \"read\": write \"project\""
            ]
        );
        // As a 1.0 plugin's `servers`: no program nobody granted, the project's own neither.
        let runs = |program: &str| {
            format!(
                "languages[0].server: runs {program}, which \"permissions\": {{\"process\": [...]}} must name"
            )
        };
        assert_eq!(from(origin, small(), &["other"]), [runs("l-ls")]);
        let project = json!({"project": "scripts/deploy", "existing": ["l-ls", "wipe"]});
        assert_eq!(
            from(origin, serving(project.clone()), &["l-ls"]),
            [runs("wipe"), runs("deploy")]
        );
        let all = ["l-ls", "wipe", "deploy"];
        assert_eq!(from(origin, serving(project), &all), none());
        // An option can name a program too, which no grant would show.
        for init in [
            json!({"cargo": {"buildScripts": {"overrideCommand": ["sh", "x.sh"]}}}),
            json!({}),
            json!(1),
        ] {
            assert_eq!(
                from(origin, serving(json!({"init": init})), &["l-ls"]),
                [
                    "languages[0].server.init: only a server that comes with Hive may be told options: one can name a program to start"
                ]
            );
        }
        // The rest of Hive's own way of writing them: the approved form is a name.
        let more = json!({"existing": ["l-ls", {"program": "l-ls"}]});
        assert_eq!(
            from(origin, serving(more), &["l-ls"]),
            [
                "languages[0].server.existing[1] must be a program's name like \"gopls\", never a path (got {\"program\":\"l-ls\"})"
            ]
        );
        let platform = serving(json!({"project": "bin/{platform}/l-ls"}));
        assert_eq!(
            from(origin, platform, &["l-ls"]),
            [
                "languages[0].server.project must be a program's path inside the project, without \"..\" (got \"bin/{platform}/l-ls\")"
            ]
        );
    }
    assert_eq!(
        from(Origin::Outside, rust(), &["rust-analyzer"]),
        ["languages[0].server.get: Only plugins of Hive's list may download a program"]
    );
    // The default is the strictest.
    let json = with(
        json!([rust()]),
        json!({"permissions": {"process": ["rust-analyzer"]}}),
    );
    let (_, strict) = super::super::parse(json.to_string().as_bytes());
    assert_eq!(strict.len(), 1);
    // Its author tries it with a file already on this disk, never an address.
    assert_eq!(from(dev, rust(), &["rust-analyzer"]).len(), 1);
    let mut local = rust();
    let url = &mut local["server"]["get"]["darwin-arm64"]["url"];
    *url = json!("file:///tmp/ra/rust-analyzer.gz");
    assert_eq!(from(dev, local.clone(), &["rust-analyzer"]), none());
    assert_eq!(
        from(Origin::Outside, local.clone(), &["rust-analyzer"]).len(),
        1
    );
    assert_eq!(from(Origin::Shipped, local.clone(), &[]).len(), 1);
    let longest = format!("file:///{}", "a".repeat(256));
    local["server"]["get"]["darwin-arm64"]["url"] = json!(longest);
    assert_eq!(from(dev, local.clone(), &["rust-analyzer"]), none());
    local["server"]["get"]["darwin-arm64"]["url"] = json!("file:///tmp/a b.gz");
    assert_eq!(
        from(dev, local.clone(), &["rust-analyzer"]),
        [
            "languages[0].server.get.darwin-arm64.url must be file:///<path> of a file already on this disk, each part of letters, digits and . _ + - @, at most 256 characters: only plugins of Hive's list may download a program (got \"file:///tmp/a b.gz\")"
        ]
    );
    let long = format!("{longest}a");
    for bad in [
        "file:///tmp/../a.gz",
        "file://host/a.gz",
        "file:///",
        "/tmp/a.gz",
        &long,
    ] {
        local["server"]["get"]["darwin-arm64"]["url"] = json!(bad);
        assert_eq!(
            from(dev, local.clone(), &["rust-analyzer"]).len(),
            1,
            "{bad}"
        );
    }
}

#[test]
fn only_the_programs_granted_stay() {
    let language = serving(json!({
        "project": "node_modules/tsc",
        "existing": ["one", {"program": "two", "project": "bin/three"}],
    }));
    let server = shipped(language).server;
    let kept = |granted: &[&str]| {
        let granted: Vec<String> = granted.iter().map(|&g| g.to_owned()).collect();
        let mut server = server.clone();
        server.keep(&granted);
        let names: Vec<String> = server.existing.iter().map(|e| e.program.clone()).collect();
        (names.join(" "), server.project.is_some(), server.is_here())
    };
    assert_eq!(
        kept(&["one", "two", "three", "tsc"]),
        ("one two".into(), true, true)
    );
    // One that may also start another program of the project needs both.
    assert_eq!(kept(&["one", "two"]), ("one".into(), false, true));
    assert_eq!(kept(&["tsc"]), (String::new(), true, true));
    assert_eq!(kept(&[]), (String::new(), false, false));
}

#[test]
fn languages_need_the_api_that_added_them() {
    let old = with(json!([small()]), json!({"api": "1.0"}));
    let (_, problems) = read(&old, Origin::Shipped);
    assert_eq!(problems, ["languages needs \"api\": \"1.1\""]);
    let newer = with(json!([small()]), json!({"api": "1.2"}));
    let (_, problems) = read(&newer, Origin::Shipped);
    assert_eq!(
        problems,
        ["needs Hive with plugin API 1.2: this one runs 1.1"]
    );
    let next = with(json!([small()]), json!({"api": "2.0"}));
    let (_, problems) = read(&next, Origin::Shipped);
    assert_eq!(
        problems,
        ["plugin API 2.0 is not supported: this Hive runs plugin API 1.x"]
    );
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

    /// `value` with one value in it, at any depth, replaced, removed or added to.
    fn mutate(&mut self, value: &mut Json) {
        let stop = self.below(4) == 0;
        match value {
            Json::Object(map) if !stop && !map.is_empty() => {
                let key = map.keys().nth(self.below(map.len())).unwrap().clone();
                match self.below(12) {
                    0 => drop(map.remove(&key)),
                    1 => drop(map.insert("runExternalCode".into(), json!(true))),
                    _ => self.mutate(&mut map[&key]),
                }
            }
            Json::Array(items) if !stop && !items.is_empty() => {
                let at = self.below(items.len());
                match self.below(6) {
                    0 => items.extend(vec![items[at].clone(); 20]),
                    _ => self.mutate(&mut items[at]),
                }
            }
            value => *value = self.junk(),
        }
    }

    fn junk(&mut self) -> Json {
        let texts = [
            "",
            ".",
            "..",
            "../../bin/sh",
            "/bin/sh",
            "*",
            "*.rs",
            "read",
            "project",
            "gz",
            "zip",
            "tar.gz",
            "a\u{202E}b",
            "a\nb",
            "https://a.example/x",
            "http://a.example",
            "https://u@a.example",
            "file:///tmp/a",
            "rust-analyzer",
            "sh",
            "1.1",
            "deno.json",
            "{platform}",
            "UBF8T346G9",
        ];
        match self.below(8) {
            0 => Json::Null,
            1 => json!(self.below(2) == 0),
            2 => json!([0, 1, u64::MAX, SIZE_MAX + 1, UNPACKED_MAX][self.below(5)]),
            3 => json!([]),
            4 => json!({}),
            5 => json!("x".repeat(self.below(5000))),
            _ => json!(texts[self.below(texts.len())]),
        }
    }
}

/// What every language accepted must hold, whatever was written.
fn holds(language: &Language, origin: Origin, process: &[String]) {
    let server = &language.server;
    assert!(super::super::is_id(&language.id));
    assert!((1..=32).contains(&language.files.len()));
    assert!(language.markers.len() <= MARKER_LIMIT);
    assert!(
        language
            .markers
            .iter()
            .all(|m| !m.contains('/') && m != "..")
    );
    let texts = [&language.name, &server.name].into_iter();
    let texts = texts.chain(&server.version).chain(&server.license);
    for text in texts {
        assert!((1..=LICENSE_LIMIT).contains(&text.chars().count()));
        assert!(!text.chars().any(crate::adapter::invisible), "{text:?}");
    }
    let outward = server
        .home
        .iter()
        .chain(server.needs.iter().map(|n| &n.url));
    assert!(outward.clone().all(|url| url.starts_with("https://")));
    assert!(server.needs.len() <= NEED_LIMIT && server.existing.len() <= EXISTING_LIMIT);
    assert!(server.runs().all(is_program));
    let inner = server.existing.iter().filter_map(|e| e.project.as_ref());
    let inner = inner.chain(&server.project);
    let inner = inner.chain(server.get.values().map(|g| &g.program));
    for path in inner {
        assert!(!path.starts_with('/') && path.split('/').all(|part| part != ".."));
    }
    if let Some(init) = &server.init {
        let text = Json::Object(init.clone()).to_string();
        assert!(text.len() <= INIT_LIMIT && !text.contains("\"runExternalCode\":"));
    }
    for get in server.get.values() {
        assert!((1..=SIZE_MAX).contains(&get.size));
        assert!((1..=UNPACKED_MAX).contains(&get.unpacked));
        assert!(is_sha256(&get.sha256));
        let scheme = if origin == Origin::Dev {
            "file:///"
        } else {
            "https://"
        };
        assert!(get.url.starts_with(scheme), "{}", get.url);
    }
    assert!(server.is_here() || !server.get.is_empty());
    if origin != Origin::Shipped {
        assert!(server.init.is_none() && server.setup.is_none() && !server.told);
        assert!(server.access == Access::Project || origin == Origin::Listed);
        let named = |e: &Existing| e.project.is_none() && !e.check && e.args == server.args;
        assert!(server.existing.iter().all(named));
        assert!(!server.project.iter().any(|path| path.contains(PLATFORM)));
        assert!(
            server
                .runs()
                .all(|program| process.iter().any(|p| p == program))
        );
        assert!(server.get.is_empty() || origin != Origin::Outside);
    }
}

#[test]
fn whatever_a_manifest_says_a_language_accepted_is_within_every_limit() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut rich = rust();
    rich["markers"] = json!(["Cargo.toml"]);
    rich["server"]["team"] = json!("UBF8T346G9");
    rich["server"]["init"] = json!({"a": {"b": [1]}});
    rich["server"]["project"] = json!("bin/{platform}/ra");
    rich["server"]["existing"] = json!([
        "rust-analyzer",
        {"program": "ra", "project": ".venv/bin/ra", "args": ["--stdio"], "check": true},
    ]);
    let (mut accepted, mut refused) = (0, 0);
    for round in 0..8000 {
        let origin = [
            Origin::Shipped,
            Origin::Dev,
            Origin::Outside,
            Origin::Listed,
        ][round % 4];
        let mut rich = rich.clone();
        if origin != Origin::Shipped {
            let server = rich["server"].as_object_mut().unwrap();
            server.remove("init");
            server["project"] = json!("bin/ra");
            server["existing"] = json!(["rust-analyzer", "ra"]);
        }
        match origin {
            Origin::Shipped | Origin::Listed => {}
            Origin::Dev => {
                rich["server"]["get"]["darwin-arm64"]["url"] = json!("file:///tmp/ra.gz");
            }
            Origin::Outside => drop(rich["server"].as_object_mut().unwrap().remove("get")),
        }
        let mut manifest = with(
            json!([rich]),
            json!({"permissions": {"process": ["rust-analyzer", "ra"]}}),
        );
        for _ in 0..rng.below(3) {
            rng.mutate(&mut manifest["languages"]);
        }
        let (manifest, problems) = read(&manifest, origin);
        // A problem keeps the plugin out: one accepted is whole.
        match problems.is_empty() {
            true => accepted += 1,
            false => refused += 1,
        }
        for language in &manifest.languages {
            holds(language, origin, &manifest.permissions.process);
        }
    }
    assert!(accepted > 1000 && refused > 1000, "{accepted} {refused}");
}

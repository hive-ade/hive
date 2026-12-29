use serde_json::json;

use super::*;

/// The smallest valid manifest, with `extra`'s keys on top (a `null` removes one).
fn with(extra: Json) -> Json {
    let mut base = json!({
        "schema": 1,
        "api": "1.0",
        "id": "dusk-pack",
        "name": "Dusk",
        "version": "1.2.3",
    });
    for (key, value) in extra.as_object().unwrap() {
        if value.is_null() {
            base.as_object_mut().unwrap().remove(key);
        } else {
            base[key] = value.clone();
        }
    }
    base
}

fn read(json: &Json) -> (Option<Manifest>, Vec<String>) {
    parse(json.to_string().as_bytes())
}

/// The problems of `extra` on the smallest manifest, without the file's name.
fn problems(extra: Json) -> Vec<String> {
    let (_, problems) = read(&with(extra));
    let bare = problems
        .iter()
        .map(|p| p.strip_prefix("hive-plugin.json: ").unwrap().to_owned());
    bare.collect()
}

/// The manifest of `extra`, which must have no problem.
fn ok(extra: Json) -> Manifest {
    let (manifest, problems) = read(&with(extra));
    assert_eq!(problems, Vec::<String>::new());
    manifest.unwrap()
}

fn none() -> Vec<String> {
    Vec::new()
}

#[test]
fn the_smallest_manifest_has_nothing_but_its_identity() {
    let manifest = ok(json!({}));
    assert_eq!(manifest.id, "dusk-pack");
    assert_eq!(manifest.name, "Dusk");
    assert_eq!(manifest.version, "1.2.3");
    assert_eq!(manifest.api, (1, 0));
    assert_eq!(manifest.description, "");
    assert_eq!(manifest.repository, None);
    assert!(manifest.permissions.is_empty());
    assert!(!manifest.has_logic());
    assert_eq!(manifest.contributions(false), Contributions::default());
}

#[test]
fn every_key_is_read() {
    let manifest = ok(json!({
        "$schema": "https://example.com/schema.json",
        "description": "  Dusk colours  ",
        "authors": ["Ana", "Bo"],
        "repository": "https://github.com/a/dusk",
        "permissions": {
            "files": "read",
            "network": ["api.github.com", "*.sentry.io"],
            "process": ["docker", "prisma-language-server"],
            "agents": "read",
            "notify": true,
        },
        "grammars": ["grammars/prisma.json"],
        "themes": ["themes/dusk.json", "themes/dawn_2.json"],
        "servers": [{"language": "prisma", "files": ["*.prisma"], "program": "prisma-language-server", "args": ["--stdio"]}],
        "views": [{"id": "containers", "label": "Containers", "icon": "box", "place": "panel"}],
        "status": [{"id": "running", "side": "left"}],
        "commands": [
            {"id": "restart", "label": "Restart container…"},
            {"id": "show", "label": "Show containers", "view": "containers"},
        ],
        "layout": [
            {"hide": "titlebar.pending"},
            {"move": "statusbar.version", "to": "statusbar.left", "order": 3},
            {"move": "panel.scripts", "to": "panel.rail"},
        ],
        "events": {"worktree-shown": true, "file-saved": true, "agent-state": false, "timer": 60},
        // In the author's order, as Settings → Plugins shows them.
        "settings": [
            {"key": "compose-file", "type": "text", "label": "Compose file", "default": "compose.yaml"},
            {"key": "refresh", "type": "number", "label": "Refresh", "min": 10, "max": 600, "default": 30},
            {"key": "show-stopped", "type": "boolean", "label": "Show stopped", "default": true},
            {"key": "mode", "type": "choice", "label": "Mode", "choices": ["all", "running"], "default": "running"},
            {"key": "token", "type": "secret", "label": "Token"},
        ],
    }));
    assert_eq!(manifest.description, "Dusk colours");
    assert_eq!(manifest.authors, ["Ana", "Bo"]);
    assert_eq!(
        manifest.repository.as_deref(),
        Some("https://github.com/a/dusk")
    );
    let permissions = &manifest.permissions;
    assert!(permissions.files && permissions.agents && permissions.notify);
    assert_eq!(permissions.network, ["api.github.com", "*.sentry.io"]);
    assert_eq!(permissions.process, ["docker", "prisma-language-server"]);
    assert_eq!(manifest.grammars, ["grammars/prisma.json"]);
    assert_eq!(manifest.themes, ["themes/dusk.json", "themes/dawn_2.json"]);
    assert_eq!(manifest.servers[0].program, "prisma-language-server");
    assert_eq!(manifest.servers[0].args, ["--stdio"]);
    assert_eq!(
        manifest.views,
        [View {
            id: "containers".into(),
            label: "Containers".into(),
            icon: "box".into(),
            place: Place::Panel,
        }]
    );
    assert_eq!(
        manifest.status,
        [Status {
            id: "running".into(),
            side: Side::Left
        }]
    );
    assert_eq!(
        manifest.commands,
        [
            Command {
                id: "restart".into(),
                label: "Restart container…".into(),
                view: None
            },
            Command {
                id: "show".into(),
                label: "Show containers".into(),
                view: Some("containers".into())
            },
        ]
    );
    assert_eq!(
        manifest.layout,
        [
            Layout::Hide {
                id: "titlebar.pending".into()
            },
            Layout::Move {
                id: "statusbar.version".into(),
                to: "statusbar.left".into(),
                order: 3
            },
            Layout::Move {
                id: "panel.scripts".into(),
                to: "panel.rail".into(),
                order: 0
            },
        ]
    );
    assert_eq!(
        manifest.events,
        Events {
            worktree_shown: true,
            file_saved: true,
            agent_state: false,
            timer: Some(60),
        }
    );
    // In the manifest's order, never sorted.
    let kinds: Vec<(&str, &SettingKind)> = manifest
        .settings
        .iter()
        .map(|s| (s.key.as_str(), &s.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                "compose-file",
                &SettingKind::Text {
                    default: "compose.yaml".into()
                }
            ),
            (
                "refresh",
                &SettingKind::Number {
                    min: 10.0,
                    max: 600.0,
                    default: 30.0
                }
            ),
            ("show-stopped", &SettingKind::Boolean { default: true }),
            (
                "mode",
                &SettingKind::Choice {
                    choices: vec!["all".into(), "running".into()],
                    default: "running".into()
                }
            ),
            ("token", &SettingKind::Secret),
        ]
    );
    assert_eq!(manifest.settings[0].label, "Compose file");
    assert!(manifest.has_logic());
    assert_eq!(
        manifest.contributions(true),
        Contributions {
            grammars: 1,
            themes: 2,
            servers: 1,
            commands: 2,
            views: 1,
            status: 1,
            layout: 3,
            settings: 5,
            code: true,
        }
    );
}

#[test]
fn a_manifest_that_is_not_a_json_object_cannot_be_read() {
    let (manifest, problems) = parse(b"{\"id\": ");
    assert_eq!(manifest, None);
    assert_eq!(
        problems,
        ["hive-plugin.json line 1, column 7: EOF while parsing a value"]
    );
    let (manifest, problems) = parse(b"[1]");
    assert_eq!(manifest, None);
    assert_eq!(problems, ["hive-plugin.json: a manifest is a JSON object"]);
}

#[test]
fn the_identity_is_required_and_checked() {
    let missing = json!({"schema": null, "api": null, "id": null, "name": null, "version": null});
    assert_eq!(
        problems(missing),
        [
            "schema is missing: write \"schema\": 1",
            "api is missing: write \"api\": \"1.0\"",
            "id is missing",
            "name is missing",
            "version is missing",
        ]
    );
    let (manifest, _) = read(&with(json!({"id": null})));
    assert_eq!(manifest.unwrap().id, "");
    assert_eq!(
        problems(json!({"schema": 2})),
        ["schema must be 1, the only one this Hive reads (got 2)"]
    );
    assert_eq!(
        problems(json!({"schema": "1"})),
        ["schema must be 1, the only one this Hive reads (got \"1\")"]
    );
    let id = |id: Json| problems(json!({ "id": id }));
    let bad_id = |got: &str| {
        vec![format!(
            "id must be lower case letters, digits and '-', starting with a letter or a digit, at most 48 characters (got {got})"
        )]
    };
    for good in ["a", "0", "a-b-9", &"a".repeat(48)] {
        assert_eq!(id(json!(good)), none(), "{good}");
    }
    for bad in ["", "-a", "A", "a_b", "a.b", "a b", "é", &"a".repeat(49)] {
        assert_eq!(
            id(json!(bad)),
            bad_id(&Json::from(bad).to_string()),
            "{bad}"
        );
    }
    assert_eq!(id(json!(1)), bad_id("1"));
    let name = |name: Json| problems(json!({ "name": name }));
    let bad_name = |got: &str| {
        vec![format!(
            "name must be 1 to 64 characters, without control or invisible characters (got {got})"
        )]
    };
    assert_eq!(name(json!("é".repeat(64))), none());
    assert_eq!(ok(json!({"name": "  Dusk  "})).name, "Dusk");
    let long = "é".repeat(65);
    assert_eq!(name(json!(long)), bad_name(&format!("\"{long}\"")));
    // A value quoted in a problem is clipped.
    let longer = "é".repeat(100);
    assert_eq!(
        name(json!(longer)),
        bad_name(&format!("\"{}…", "é".repeat(79)))
    );
    assert_eq!(name(json!("   ")), bad_name("\"   \""));
    assert_eq!(name(json!("a\u{7}b")), bad_name("\"a\\u0007b\""));
    // A format character (Cf) that turns the text around, or one that shows nothing.
    assert_eq!(name(json!("a\u{202E}b")), bad_name("\"a\u{202E}b\""));
    assert_eq!(name(json!("a\u{200B}b")), bad_name("\"a\u{200B}b\""));
    assert_eq!(name(json!(5)), bad_name("5"));
}

#[test]
fn the_api_must_be_one_this_hive_runs() {
    let api = |api: Json| problems(json!({ "api": api }));
    assert_eq!(api(json!("1.0")), none());
    assert_eq!(api(json!("1.1")), none());
    assert_eq!(
        api(json!("1.2")),
        ["needs Hive with plugin API 1.2: this one runs 1.1"]
    );
    assert_eq!(
        api(json!("2.0")),
        ["plugin API 2.0 is not supported: this Hive runs plugin API 1.x"]
    );
    assert_eq!(
        api(json!("0.9")),
        ["plugin API 0.9 is not supported: this Hive runs plugin API 1.x"]
    );
    for bad in ["1", "1.", ".0", "1.0.0", "01.0", "1.00", "1.x", "", "1.-1"] {
        assert_eq!(
            api(json!(bad)),
            [format!(
                "api must be like \"1.0\" (got {})",
                Json::from(bad)
            )],
            "{bad}"
        );
    }
    assert_eq!(api(json!(1.0)), ["api must be like \"1.0\" (got 1.0)"]);
    let (manifest, _) = read(&with(json!({"api": "1.7"})));
    assert_eq!(manifest.unwrap().api, (1, 7));
}

#[test]
fn a_version_is_semver() {
    for good in [
        "0.0.0",
        "1.2.3",
        "10.20.30",
        "1.2.3-beta.1",
        "1.2.3-rc-1",
        "1.0.0-a.b.1",
    ] {
        assert!(is_version(good), "{good}");
    }
    let long = format!("1.2.3-{}", "a".repeat(58));
    assert!(is_version(&long));
    let longer = format!("{long}a");
    for bad in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "01.2.3",
        "1.02.3",
        "1.2.03",
        "1.2.3-",
        "1.2.3-a b",
        "1.2.3+build",
        "1.0.0-a..b",
        "1.0.0-a.",
        "1.0.0-.a",
        "v1.2.3",
        "a.b.c",
        &longer,
    ] {
        assert!(!is_version(bad), "{bad}");
    }
    assert_eq!(
        problems(json!({"version": "1.2"})),
        ["version must be like 1.2.3 or 1.2.3-beta.1, at most 64 characters (got \"1.2\")"]
    );
    assert_eq!(number("0"), Some(0));
    assert_eq!(number("10"), Some(10));
    assert_eq!(number("99999999999999999999999"), None);
}

#[test]
fn the_description_authors_and_repository_are_checked() {
    assert_eq!(problems(json!({"description": "d".repeat(256)})), none());
    assert_eq!(
        problems(json!({"description": "d".repeat(257)}))[0][..40],
        *"description must be 1 to 256 characters,"
    );
    let authors: Vec<String> = (0..16).map(|i| format!("a{i}")).collect();
    assert_eq!(ok(json!({ "authors": authors })).authors.len(), 16);
    let more: Vec<String> = (0..17).map(|i| format!("a{i}")).collect();
    assert_eq!(
        problems(json!({ "authors": more })),
        ["authors must hold at most 16 items (got 17)"]
    );
    assert_eq!(problems(json!({"authors": ["a".repeat(128)]})), none());
    let (manifest, found) = read(&with(json!({"authors": ["a", "b".repeat(129)]})));
    assert_eq!(manifest.unwrap().authors, ["a"]);
    assert_eq!(found.len(), 1);
    assert!(found[0].starts_with("hive-plugin.json: authors[1] must be 1 to 128"));
    assert_eq!(
        problems(json!({"authors": "Ana"})),
        ["authors must be an array (got \"Ana\")"]
    );
    let url = |url: &str| problems(json!({ "repository": url }));
    for good in ["https://github.com/a/b", "https://x"] {
        assert_eq!(url(good), none(), "{good}");
    }
    let max = format!("https://{}", "a".repeat(504));
    assert_eq!(url(&max), none());
    for bad in [
        "http://github.com/a",
        "https://",
        "https:///x",
        "https://a b",
        "https://a\tb",
        "github.com/a",
        &format!("{max}a"),
    ] {
        let found = url(bad);
        assert_eq!(found.len(), 1, "{bad}");
        assert!(
            found[0].starts_with("repository must be an https:// URL of at most 512 characters")
        );
    }
    assert_eq!(ok(json!({"repository": null})).repository, None);
}

#[test]
fn an_unknown_key_is_a_problem() {
    assert_eq!(
        problems(json!({"permisions": {}, "zzz": 1})),
        [
            "permisions is not a manifest key",
            "zzz is not a manifest key"
        ]
    );
    let long = "k".repeat(100);
    assert_eq!(
        problems(json!({ long.clone(): 1 })),
        [format!("{}… is not a manifest key", "k".repeat(80))]
    );
}

#[test]
fn permissions_are_named_and_shaped() {
    let permissions = |value: Json| problems(json!({ "permissions": value }));
    assert_eq!(
        permissions(json!("all")),
        ["permissions must be an object (got \"all\")"]
    );
    assert_eq!(
        permissions(json!({"files": "write", "agents": true, "notify": "yes", "shell": true})),
        [
            "permissions.shell is not a manifest key",
            "permissions.files must be \"read\" (got \"write\")",
            "permissions.agents must be \"read\" (got true)",
            "permissions.notify must be true or false (got \"yes\")",
        ]
    );
    let read = ok(json!({"permissions": {"notify": false}})).permissions;
    assert!(read.is_empty());
    let hosts = |hosts: Json| permissions(json!({ "network": hosts }));
    assert_eq!(
        hosts(json!(["api.github.com", "api.github.com"])),
        ["permissions.network: api.github.com is used twice"]
    );
    let many: Vec<String> = (0..33).map(|i| format!("h{i}.example.com")).collect();
    assert_eq!(
        hosts(json!(many)),
        ["permissions.network must hold at most 32 items (got 33)"]
    );
    assert_eq!(hosts(json!(many[..32])), none());
    let bad = hosts(json!(["localhost", "ok.example.com", 5]));
    assert_eq!(bad.len(), 2);
    assert!(bad[0].starts_with("permissions.network[0] must be a host name"));
    assert!(bad[1].starts_with("permissions.network[2] must be a host name"));
    let programs = |programs: Json| permissions(json!({ "process": programs }));
    assert_eq!(
        programs(json!(["/bin/sh"])),
        [
            "permissions.process[0] must be a program's name like \"docker\", never a path (got \"/bin/sh\")"
        ]
    );
    assert_eq!(
        programs(json!(["git", "git"])),
        ["permissions.process: git is used twice"]
    );
    let many: Vec<String> = (0..17).map(|i| format!("p{i}")).collect();
    assert_eq!(
        programs(json!(many)),
        ["permissions.process must hold at most 16 items (got 17)"]
    );
    assert_eq!(programs(json!(many[..16])), none());
}

#[test]
fn a_host_is_a_public_name() {
    for good in [
        "api.github.com",
        "*.sentry.io",
        "a-b.example.co",
        "x1.io",
        "123.example.com",
        "0x7f.example.com",
        "a.b0x",
        "a.io1",
    ] {
        assert!(is_host(good), "{good}");
    }
    let label = "a".repeat(63);
    assert!(is_host(&format!("{label}.io")));
    // 253 characters in all.
    let long = format!("{label}.{label}.{label}.{}", "a".repeat(61));
    assert_eq!(long.len(), 253);
    assert!(is_host(&long));
    for bad in [
        "",
        "com",
        "*.com",
        "*",
        "localhost",
        "a.localhost",
        "printer.local",
        "db.internal",
        "127.0.0.1",
        "127.1",
        "0x7f.0x1",
        "127.0.0.0x1",
        "a.0x1",
        "10.0.0.1",
        "[::1]",
        "Api.github.com",
        "api.github.com:443",
        "api..com",
        "-a.com",
        "a-.com",
        "a.com.",
        "*.*.a.com",
        "a.*.com",
        "a_b.com",
        "https://a.com",
        &format!("{}.io", "a".repeat(64)),
        &format!("{long}a"),
    ] {
        assert!(!is_host(bad), "{bad}");
    }
}

#[test]
fn a_program_is_a_name_never_a_path() {
    for good in [
        "docker",
        "kubectl",
        "g++",
        "_x",
        "a.b-c",
        "9p",
        &"a".repeat(64),
    ] {
        assert!(is_program(good), "{good}");
    }
    for bad in [
        "",
        "/bin/sh",
        "./x",
        "a/b",
        "a\\b",
        ".hidden",
        "-rf",
        "a b",
        "a;b",
        "é",
        &"a".repeat(65),
    ] {
        assert!(!is_program(bad), "{bad}");
    }
}

#[test]
fn grammars_and_themes_are_files_of_their_folder() {
    let files = |key: &str, value: Json| problems(json!({ key: value }));
    for good in [
        "grammars/prisma.json",
        "grammars/a_b-1.json",
        "grammars/0.json",
    ] {
        assert_eq!(files("grammars", json!([good])), none(), "{good}");
    }
    assert_eq!(
        files(
            "grammars",
            json!([format!("grammars/{}.json", "a".repeat(48))])
        ),
        none()
    );
    for bad in [
        "grammars/.json",
        "grammars/../x.json",
        "grammars/sub/x.json",
        "grammars/X.json",
        "grammars/.x.json",
        "grammars/x.txt",
        "grammars/x",
        "themes/x.json",
        "/grammars/x.json",
        "grammarsx.json",
        "grammars\\x.json",
        "grammars/-x.json",
        &format!("grammars/{}.json", "a".repeat(49)),
    ] {
        assert_eq!(
            files("grammars", json!([bad])),
            [format!(
                "grammars[0] must name a .json file of the grammars/ folder, like \"grammars/name.json\" (got {})",
                Json::from(bad)
            )],
            "{bad}"
        );
    }
    assert_eq!(
        files("themes", json!(["themes/a.json", "themes/a.json"])),
        ["themes: themes/a.json is used twice"]
    );
    let many: Vec<String> = (0..17).map(|i| format!("themes/t{i}.json")).collect();
    assert_eq!(
        files("themes", json!(many)),
        ["themes must hold at most 16 items (got 17)"]
    );
    assert_eq!(files("themes", json!(many[..16])), none());
    let many: Vec<String> = (0..17).map(|i| format!("grammars/g{i}.json")).collect();
    assert_eq!(
        files("grammars", json!(many)),
        ["grammars must hold at most 16 items (got 17)"]
    );
}

#[test]
fn a_server_runs_a_program_the_plugin_may_run() {
    let server = json!({"language": "prisma", "files": ["*.prisma"], "program": "pls"});
    let with_process = |servers: Json, process: Json| {
        problems(json!({"servers": servers, "permissions": {"process": process}}))
    };
    assert_eq!(with_process(json!([server]), json!(["pls"])), none());
    // A long value is quoted clipped, however it is escaped: every line stays short, so many
    // such plugins never push `plugin_problems` past a frame.
    let marks = "a\u{301}".repeat(2500);
    let long_arg = json!({"language": "p", "files": ["*.p"], "program": "pls", "args": [marks]});
    let long_language = json!({"language": "é".repeat(2500), "files": ["*.p"], "program": "pls"});
    for (server, starts) in [
        (long_arg, "servers[0].args: \"a\\u{301}a"),
        (long_language, "servers[0].language: \"éé"),
    ] {
        let found = with_process(json!([server]), json!(["pls"]));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(starts), "{found:?}");
        assert!(found[0].len() < 1024, "{}", found[0].len());
    }
    assert_eq!(
        with_process(json!([server]), json!(["other"])),
        ["servers[0]: runs pls, which \"permissions\": {\"process\": [...]} must name"]
    );
    let path = json!({"language": "prisma", "files": ["*.prisma"], "program": "/usr/bin/pls"});
    assert_eq!(
        with_process(json!([path]), json!(["pls"])),
        [
            "servers[0].program must be a program's name, found on the login PATH (got \"/usr/bin/pls\")"
        ]
    );
    let bad = json!({"language": "a b", "files": ["*.prisma"], "program": "pls"});
    assert_eq!(
        with_process(json!([bad]), json!(["pls"])),
        ["servers[0].language: \"a b\" is not a language id (letters, digits, - and _)"]
    );
    let unknown = json!({"language": "prisma", "files": ["*.prisma"], "program": "pls", "env": {}});
    assert_eq!(
        with_process(json!([unknown]), json!(["pls"])),
        ["servers[0].env is not a manifest key"]
    );
    let shape = json!({"language": "prisma", "files": "*.prisma", "program": "pls"});
    let found = with_process(json!([shape]), json!(["pls"]));
    assert_eq!(found.len(), 1);
    assert!(
        found[0].starts_with("servers[0]: invalid type"),
        "{found:?}"
    );
    assert_eq!(
        with_process(json!(["pls"]), json!(["pls"])),
        ["servers[0] must be an object (got \"pls\")"]
    );
    let many = vec![server.clone(); 9];
    assert_eq!(
        with_process(json!(many), json!(["pls"])),
        ["servers must hold at most 8 items (got 9)"]
    );
    assert_eq!(with_process(json!(many[..8]), json!(["pls"])), none());
}

#[test]
fn commands_views_and_status_items_are_checked() {
    let view = json!({"id": "v", "label": "V", "icon": "box", "place": "tab"});
    assert_eq!(ok(json!({ "views": [view] })).views[0].place, Place::Tab);
    assert_eq!(
        problems(json!({"views": [{"id": "v", "label": "V", "place": "side", "x": 1}]})),
        [
            "views[0].x is not a manifest key",
            "views[0].icon must name an icon of Hive's set, such as \"box\" (got nothing)",
            "views[0].place must be one of panel, tab (got \"side\")",
        ]
    );
    // Only Hive's icons (31.2h), each of them.
    for bad in ["", "Box", "a b", "rocketship", "git-branch-2"] {
        let found =
            problems(json!({"views": [{"id": "v", "label": "V", "icon": bad, "place": "tab"}]}));
        assert_eq!(found.len(), 1, "{bad}");
    }
    for icon in crate::plugins::view::ICONS {
        let view = json!({"id": "v", "label": "V", "icon": icon, "place": "tab"});
        assert_eq!(problems(json!({ "views": [view] })), none(), "{icon}");
    }
    assert_eq!(
        problems(json!({"views": [{"label": "V", "icon": "box", "place": "tab"}]})),
        ["views[0].id is missing"]
    );
    assert_eq!(
        problems(json!({"views": [{"id": "v", "icon": "box", "place": "tab"}]})),
        ["views[0].label is missing"]
    );
    assert_eq!(
        problems(json!({"status": [{"id": "s", "side": "top"}]})),
        ["status[0].side must be one of left, right (got \"top\")"]
    );
    assert_eq!(
        problems(json!({"status": [{"id": "s"}]})),
        ["status[0].side must be one of left, right (got nothing)"]
    );
    assert_eq!(
        problems(json!({"status": [{"id": "S", "side": "left"}]})),
        [
            "status[0].id must be lower case letters, digits and '-', at most 48 characters (got \"S\")"
        ]
    );
    assert_eq!(
        ok(json!({"status": [{"id": "s", "side": "right"}]})).status[0].side,
        Side::Right
    );
    assert_eq!(
        problems(json!({"views": [view], "status": [{"id": "v", "side": "left"}]})),
        ["views and status: v is used twice"]
    );
    let many: Vec<Json> = (0..9)
        .map(|i| json!({"id": format!("s{i}"), "side": "left"}))
        .collect();
    assert_eq!(
        problems(json!({ "status": many })),
        ["status must hold at most 8 items (got 9)"]
    );
    let many: Vec<Json> = (0..17)
        .map(|i| json!({"id": format!("v{i}"), "label": "V", "icon": "box", "place": "tab"}))
        .collect();
    assert_eq!(
        problems(json!({ "views": many })),
        ["views must hold at most 16 items (got 17)"]
    );
    assert_eq!(
        problems(
            json!({"commands": [{"id": "c", "label": "C", "view": "nope", "key": "x"}], "views": [view]})
        ),
        [
            "commands[0].key is not a manifest key",
            "commands[0].view must name one of the plugin's views (got \"nope\")",
        ]
    );
    assert_eq!(
        problems(
            json!({"commands": [{"id": "c"}, {"id": "c", "label": "C"}, {"id": "c", "label": "D"}]})
        ),
        ["commands[0].label is missing", "commands: c is used twice"]
    );
    assert_eq!(
        problems(json!({"commands": [{"label": "C"}]})),
        ["commands[0].id is missing"]
    );
    let many: Vec<Json> = (0..65)
        .map(|i| json!({"id": format!("c{i}"), "label": "C"}))
        .collect();
    assert_eq!(
        problems(json!({ "commands": many })),
        ["commands must hold at most 64 items (got 65)"]
    );
    assert_eq!(problems(json!({ "commands": many[..64] })), none());
    assert_eq!(
        problems(json!({"commands": [1]})),
        ["commands[0] must be an object (got 1)"]
    );
}

#[test]
fn layout_changes_hide_or_move() {
    let layout = |entry: Json| problems(json!({ "layout": [entry] }));
    assert_eq!(
        layout(json!({"move": "panel.files", "to": "panel.rail", "order": 99})),
        none()
    );
    assert_eq!(
        layout(json!({"move": "panel.files", "to": "panel.rail", "order": 100})),
        ["layout[0].order must be a whole number from 0 to 99 (got 100)"]
    );
    assert_eq!(
        layout(json!({"move": "panel.files", "to": "panel.rail", "order": -1})),
        ["layout[0].order must be a whole number from 0 to 99 (got -1)"]
    );
    assert_eq!(
        layout(json!({"move": "panel.files"})),
        [
            "layout[0].to must be an element's or a slot's id, like \"statusbar.version\" (got nothing)"
        ]
    );
    assert_eq!(
        layout(json!({"hide": "Title"})),
        [
            "layout[0].hide must be an element's or a slot's id, like \"statusbar.version\" (got \"Title\")"
        ]
    );
    assert_eq!(
        layout(json!({"hide": "titlebar.pending", "to": "x"})),
        ["layout[0].to is not a manifest key"]
    );
    assert_eq!(
        layout(json!({"move": "a", "to": "b", "hide": "c"})),
        [
            "layout[0].move is not a manifest key",
            "layout[0].to is not a manifest key",
            // Its element is one Hive knows (31.2e, `layout::Known`).
            "layout[0].hide: c is not an element that can be hidden or moved"
        ]
    );
    assert_eq!(
        layout(json!({"show": "x"})),
        [
            "layout[0] must be {\"hide\": <id>} or {\"move\": <id>, \"to\": <slot>} (got {\"show\":\"x\"})"
        ]
    );
    for good in ["a", "0.a-b", "dusk-pack.containers", &"a".repeat(97)] {
        assert!(is_layout_id(good), "{good}");
    }
    for bad in ["", ".a", "-a", "A", "a_b", "a/b", &"a".repeat(98)] {
        assert!(!is_layout_id(bad), "{bad}");
    }
    let many: Vec<Json> = (0..65)
        .map(|_| json!({"hide": "titlebar.pending"}))
        .collect();
    assert_eq!(
        problems(json!({ "layout": many })),
        ["layout must hold at most 64 items (got 65)"]
    );
    assert_eq!(problems(json!({ "layout": many[..64] })), none());
}

#[test]
fn events_need_their_permissions() {
    let events = |events: Json, permissions: Json| {
        problems(json!({"events": events, "permissions": permissions}))
    };
    assert_eq!(
        events(json!({"file-saved": true, "agent-state": true}), json!({})),
        [
            "events.file-saved needs \"permissions\": {\"files\": \"read\"}",
            "events.agent-state needs \"permissions\": {\"agents\": \"read\"}",
        ]
    );
    let granted = json!({"files": "read", "agents": "read"});
    assert_eq!(
        events(
            json!({"file-saved": true, "agent-state": true}),
            granted.clone()
        ),
        none()
    );
    // Off needs nothing.
    assert_eq!(
        events(
            json!({"file-saved": false, "agent-state": false}),
            json!({})
        ),
        none()
    );
    assert_eq!(
        events(json!({"worktree-shown": 1, "keys": true}), json!({})),
        [
            "events.keys is not a manifest key",
            "events.worktree-shown must be true or false (got 1)",
        ]
    );
    for seconds in [10, 86_400] {
        assert_eq!(events(json!({ "timer": seconds }), json!({})), none());
    }
    for seconds in [json!(9), json!(86_401), json!(10.5), json!("60")] {
        assert_eq!(
            events(json!({ "timer": seconds }), json!({})),
            [format!(
                "events.timer must be a whole number of seconds from 10 to 86400 (got {seconds})"
            )]
        );
    }
    assert_eq!(
        events(json!([]), json!({})),
        ["events must be an object (got [])"]
    );
    let manifest = |events: Json| ok(json!({"events": events, "permissions": granted.clone()}));
    assert!(!manifest(json!({"worktree-shown": false})).has_logic());
    for on in [
        json!({"worktree-shown": true}),
        json!({"file-saved": true}),
        json!({"agent-state": true}),
        json!({"timer": 10}),
    ] {
        assert!(manifest(on.clone()).has_logic(), "{on}");
    }
}

#[test]
fn only_a_command_that_opens_a_view_needs_no_code() {
    let view = json!({"id": "v", "label": "V", "icon": "box", "place": "tab"});
    assert!(
        !ok(json!({"commands": [{"id": "c", "label": "C"}]})).commands[0]
            .view
            .is_some()
    );
    assert!(ok(json!({"commands": [{"id": "c", "label": "C"}]})).has_logic());
    assert!(ok(json!({"status": [{"id": "s", "side": "left"}]})).has_logic());
    assert!(ok(json!({ "views": [view] })).has_logic());
    let only_data = ok(json!({
        "grammars": ["grammars/a.json"],
        "themes": ["themes/a.json"],
        "layout": [{"hide": "titlebar.pending"}],
        "settings": [{"key": "a", "type": "boolean", "label": "A"}],
    }));
    assert!(!only_data.has_logic());
}

#[test]
fn settings_are_typed() {
    // `entry` as the first setting, keyed `key` when it is an object.
    let keyed = |mut entry: Json| {
        if let Some(map) = entry.as_object_mut() {
            map.insert("key".into(), json!("key"));
        }
        json!({ "settings": [entry] })
    };
    let setting = |entry: Json| problems(keyed(entry));
    let kind = |entry: Json| ok(keyed(entry)).settings[0].kind.clone();
    assert_eq!(
        ok(keyed(json!({"type": "secret", "label": "S"}))).settings[0].key,
        "key"
    );
    assert_eq!(
        kind(json!({"type": "boolean", "label": "B"})),
        SettingKind::Boolean { default: false }
    );
    assert_eq!(
        setting(json!({"type": "boolean", "label": "B", "default": "yes"})),
        ["settings[0].default must be true or false (got \"yes\")"]
    );
    assert_eq!(
        kind(json!({"type": "number", "label": "N", "min": -1.5, "max": 2})),
        SettingKind::Number {
            min: -1.5,
            max: 2.0,
            default: -1.5
        }
    );
    assert_eq!(
        kind(json!({"type": "number", "label": "N", "min": 1, "max": 1, "default": 1})),
        SettingKind::Number {
            min: 1.0,
            max: 1.0,
            default: 1.0
        }
    );
    assert_eq!(
        setting(json!({"type": "number", "label": "N", "min": 2, "max": 1})),
        ["settings[0]: min must not be above max"]
    );
    assert_eq!(
        setting(json!({"type": "number", "label": "N", "max": "1"})),
        [
            "settings[0].min must be a number (got nothing)",
            "settings[0].max must be a number (got \"1\")",
        ]
    );
    for out in [json!(0.5), json!(3), json!("1")] {
        assert_eq!(
            setting(json!({"type": "number", "label": "N", "min": 1, "max": 2, "default": out})),
            [format!(
                "settings[0].default must be a number from 1 to 2 (got {out})"
            )]
        );
    }
    assert_eq!(
        kind(json!({"type": "text", "label": "T"})),
        SettingKind::Text {
            default: String::new()
        }
    );
    assert_eq!(
        setting(json!({"type": "text", "label": "T", "default": "x".repeat(256)})),
        none()
    );
    for bad in [json!("x".repeat(257)), json!("a\nb"), json!(1)] {
        let found = setting(json!({"type": "text", "label": "T", "default": bad}));
        assert_eq!(found.len(), 1, "{bad}");
        assert!(found[0].starts_with(
            "settings[0].default must be text of at most 256 bytes, without control characters"
        ));
    }
    assert_eq!(
        kind(json!({"type": "choice", "label": "C", "choices": ["a", "b"]})),
        SettingKind::Choice {
            choices: vec!["a".into(), "b".into()],
            default: "a".into()
        }
    );
    assert_eq!(
        setting(json!({"type": "choice", "label": "C", "choices": []})),
        ["settings[0].choices must hold 1 to 32 choices"]
    );
    assert_eq!(
        setting(json!({"type": "choice", "label": "C"})),
        ["settings[0].choices must hold 1 to 32 choices"]
    );
    assert_eq!(
        setting(json!({"type": "choice", "label": "C", "choices": ["a", "a"], "default": "b"})),
        [
            "settings[0].choices: a is used twice",
            "settings[0].default must be one of the choices (got \"b\")",
        ]
    );
    let found = setting(json!({"type": "choice", "label": "C", "choices": ["a", ""]}));
    assert_eq!(found.len(), 1);
    assert!(found[0].starts_with("settings[0].choices[1] must be 1 to 64 characters"));
    let many: Vec<String> = (0..33).map(|i| format!("c{i}")).collect();
    assert_eq!(
        setting(json!({"type": "choice", "label": "C", "choices": many})),
        [
            "settings[0].choices must hold at most 32 items (got 33)",
            "settings[0].choices must hold 1 to 32 choices",
        ]
    );
    assert_eq!(
        setting(json!({"type": "secret", "label": "S", "default": "hunter2"})),
        ["settings[0].default is not a manifest key"]
    );
    assert_eq!(
        setting(json!({"type": "color", "label": "S"})),
        ["settings[0].type must be one of boolean, number, text, choice, secret (got \"color\")"]
    );
    assert_eq!(
        setting(json!({"type": "boolean"})),
        ["settings[0].label is missing"]
    );
    assert_eq!(
        setting(json!(true)),
        ["settings[0] must be an object (got true)"]
    );
    assert_eq!(
        problems(json!({"settings": [{"key": "Bad", "type": "boolean", "label": "B"}]})),
        [
            "settings[0].key must be lower case letters, digits and '-', at most 48 characters (got \"Bad\")"
        ]
    );
    assert_eq!(
        problems(json!({"settings": [{"type": "boolean", "label": "B"}]})),
        [
            "settings[0].key must be lower case letters, digits and '-', at most 48 characters (got nothing)"
        ]
    );
    let twice = json!({"key": "k", "type": "boolean", "label": "B"});
    assert_eq!(
        problems(json!({"settings": [twice.clone(), twice]})),
        ["settings: k is used twice"]
    );
    let many: Vec<Json> = (0..33)
        .map(|i| json!({"key": format!("k{i}"), "type": "boolean", "label": "B"}))
        .collect();
    assert_eq!(
        problems(json!({ "settings": many })),
        ["settings must hold at most 32 items (got 33)"]
    );
    assert_eq!(problems(json!({ "settings": many[..32] })), none());
    assert_eq!(
        problems(json!({"settings": {}})),
        ["settings must be an array (got {})"]
    );
}

#[test]
fn a_line_is_trimmed_and_code_is_counted() {
    let manifest = ok(json!({}));
    assert!(manifest.contributions(true).code);
    assert_eq!(line("  x  ", 1).as_deref(), Some("x"));
    assert_eq!(line("xy", 1), None);
}

/// `docs/plugins.md`, the plugin authors' documentation (31.2j).
const DOCS: &str = include_str!("../../../../../docs/plugins.md");
/// The plugin API's WIT.
const WIT: &str = include_str!("../../../../hive-plugins/wit/plugin.wit");

/// The first cell of each row of the tables of `docs`.
fn first_cells(docs: &str) -> Vec<&str> {
    let rows = docs.lines().filter_map(|line| line.strip_prefix("| "));
    rows.filter_map(|row| row.split_once(" |").map(|(cell, _)| cell))
        .collect()
}

/// Every manifest key (`views[].icon`) no table row of `docs` starts with: a row of its own
/// (`` | `views[].icon` | ``), or of a group (`` | `layout[].move`, `layout[].to` | ``).
fn keys_without_a_row(docs: &str) -> Vec<String> {
    let cells = first_cells(docs);
    let keys = KEYS
        .iter()
        .flat_map(|(at, keys)| keys.iter().map(move |key| format!("{at}{key}")));
    let has_row = |key: &String| {
        let named = format!("`{key}`");
        cells
            .iter()
            .any(|cell| cell.split(", ").any(|it| it == named))
    };
    keys.filter(|key| !has_row(key)).collect()
}

#[test]
fn the_docs_have_a_row_for_every_manifest_key() {
    assert_eq!(keys_without_a_row(DOCS), Vec::<String>::new());
    // One row gone, or one key gone from a group, is missed.
    let gone = DOCS.replace("| `permissions.agents` | `\"read\"` |\n", "");
    assert_eq!(keys_without_a_row(&gone), ["permissions.agents"]);
    let gone = DOCS.replace("`layout[].to`, ", "");
    assert_eq!(keys_without_a_row(&gone), ["layout[].to"]);
}

/// The functions of the WIT's `interface host`, and the world's exports.
fn wit_functions() -> (Vec<&'static str>, Vec<&'static str>) {
    let (mut host, mut exports, mut inside) = (Vec::new(), Vec::new(), false);
    let name = |line: &'static str| line.split_once(": func").map(|(name, _)| name);
    for line in WIT.lines() {
        inside = (inside || line.starts_with("interface host ")) && line != "}";
        match line.strip_prefix("    ") {
            Some(line) if inside => host.extend(name(line)),
            Some(line) => exports.extend(line.strip_prefix("export ").and_then(name)),
            None => {}
        }
    }
    (host, exports)
}

/// Every host call and export of the WIT no table row of `docs` starts with, by its signature
/// (`` | `list-dir(worktree, path)` | ``).
fn functions_without_a_row(docs: &str) -> Vec<&'static str> {
    let cells = first_cells(docs);
    let (host, exports) = wit_functions();
    let has_row = |f: &&str| cells.iter().any(|cell| cell.starts_with(&format!("`{f}(")));
    host.into_iter()
        .chain(exports)
        .filter(|f| !has_row(f))
        .collect()
}

#[test]
fn the_docs_have_a_row_for_every_host_call_and_export() {
    let (host, exports) = wit_functions();
    assert_eq!(host.len(), 11, "{host:?}");
    assert_eq!(exports.len(), 5, "{exports:?}");
    assert_eq!(functions_without_a_row(DOCS), Vec::<&str>::new());
    // A row gone is missed, though the docs name the call elsewhere.
    let gone = DOCS.replace("| `list-dir(worktree, path)` |", "| list-dir |");
    assert!(gone.contains("`list-dir`"));
    assert_eq!(functions_without_a_row(&gone), ["list-dir"]);
    let gone = DOCS.replace("| `on-event(event, context)` |", "|");
    assert_eq!(functions_without_a_row(&gone), ["on-event"]);
}

#[test]
fn every_manifest_the_docs_show_is_valid() {
    let blocks: Vec<&str> = (DOCS.split("```json\n").skip(1))
        .filter_map(|block| block.split_once("```").map(|(json, _)| json))
        .filter(|json| json.contains("\"schema\": 1"))
        .collect();
    assert_eq!(
        blocks.len(),
        3,
        "the reference's manifest, the languages' and the worked example's"
    );
    for json in blocks {
        let (manifest, problems) = parse(json.as_bytes());
        assert!(manifest.is_some(), "{json}");
        assert!(problems.is_empty(), "{problems:?} in\n{json}");
    }
}

#[test]
fn another_authors_plugin_has_no_id_of_hives_languages() {
    let bytes = |id: &str| {
        let json = json!({
            "schema": 1, "api": "1.1", "id": id, "name": "X", "version": "1.0.0", "languages": [],
        });
        json.to_string().into_bytes()
    };
    for id in ["typescript", "deno", "rust", "python", "go"] {
        let why = format!(
            "{FILE}: id {id} is Hive's own, for a plugin with languages: so are deno, go, python, rust, typescript"
        );
        for origin in [Origin::Outside, Origin::Dev] {
            assert_eq!(parse_from(&bytes(id), origin).1, [why.as_str()]);
        }
        assert_eq!(
            parse_from(&bytes(id), Origin::Shipped).1,
            Vec::<String>::new()
        );
    }
    assert_eq!(parse(&bytes("typescript-tools")).1, Vec::<String>::new());
}

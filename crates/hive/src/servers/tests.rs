use super::*;

fn get() -> Get {
    Get {
        url: "https://github.com/a/b/releases/download/v1/x.tar.gz".into(),
        format: Format::TarGz,
        size: 10,
        unpacked: 20,
        sha256: "ab".repeat(32),
        program: "bin/server".into(),
        team: Some("UBF8T346G9".into()),
    }
}

/// Why `get`, changed by `change`, is refused.
fn refused(change: impl FnOnce(&mut Get)) -> String {
    let mut get = get();
    change(&mut get);
    Download::try_from(get).unwrap_err()
}

#[test]
fn a_platform_is_the_systems_and_the_architectures() {
    let platforms = [
        (
            "macos",
            "aarch64",
            Platform::DarwinArm64,
            "darwin-arm64",
            true,
        ),
        ("macos", "x86_64", Platform::DarwinX64, "darwin-x64", true),
        (
            "linux",
            "aarch64",
            Platform::LinuxArm64,
            "linux-arm64",
            false,
        ),
        ("linux", "x86_64", Platform::LinuxX64, "linux-x64", false),
    ];
    for (os, arch, platform, name, mac) in platforms {
        assert_eq!(Platform::of(os, arch), Some(platform));
        assert_eq!(platform.name(), name);
        // A pin names it the same.
        assert_eq!(serde_json::to_value(platform).unwrap(), name);
        assert_eq!(platform.mac(), mac);
    }
    assert_eq!(Platform::of("windows", "x86_64"), None);
    assert_eq!(Platform::of("macos", "riscv64"), None);
    let here = Platform::of(std::env::consts::OS, std::env::consts::ARCH);
    assert_eq!(Platform::here(), here);
}

#[test]
fn a_format_has_one_name_everywhere() {
    for (name, format) in Format::ALL {
        assert_eq!(format.name(), name);
        assert_eq!(Format::named(name), Some(format));
        assert_eq!(serde_json::to_value(format).unwrap(), name);
    }
    assert_eq!(Format::named("tar.xz"), None);
}

#[test]
fn only_a_checked_download_exists() {
    let download = Download::try_from(get()).unwrap();
    assert_eq!(*download, get());
    assert_eq!(Get::from(download.clone()), get());
    // Its JSON is the manifest's, checked as it is read.
    let json = serde_json::to_value(&download).unwrap();
    assert_eq!(
        serde_json::from_value::<Download>(json.clone()).unwrap(),
        download
    );
    let mut bad = json.clone();
    bad["size"] = 0.into();
    assert!(serde_json::from_value::<Download>(bad).is_err());
    let mut more = json;
    more["hook"] = "x".into();
    assert!(serde_json::from_value::<Download>(more).is_err());

    // The limits, both sides.
    for (size, unpacked) in [(1, 1), (SIZE_LIMIT, UNPACKED_LIMIT)] {
        let get = Get {
            size,
            unpacked,
            ..get()
        };
        assert!(Download::try_from(get).is_ok());
    }
    for size in [0, SIZE_LIMIT + 1] {
        assert_eq!(refused(|get| get.size = size), "size: 1 to 134217728 bytes");
    }
    for unpacked in [0, UNPACKED_LIMIT + 1] {
        let why = refused(|get| get.unpacked = unpacked);
        assert_eq!(why, "unpacked: 1 to 402653184 bytes");
    }
    for sha256 in ["", &"ab".repeat(31), &"AB".repeat(32), &"g".repeat(64)] {
        let why = refused(|get| get.sha256 = sha256.into());
        assert_eq!(why, "sha256: 64 lower-case hex digits");
    }
    for team in ["", "UBF8T346G", "ubf8t346g9", "UBF8T346G\"", "UBF8T346G99"] {
        let why = refused(|get| get.team = Some(team.into()));
        assert_eq!(why, "team: 10 capital letters and digits");
    }
    let no_team = Get {
        team: None,
        ..get()
    };
    assert!(Download::try_from(no_team).is_ok());
    assert!(refused(|get| get.program = "../server".into()).starts_with("program: "));
    assert!(refused(|get| get.program = String::new()).starts_with("program: "));
    // A gz is one file.
    let why = refused(|get| get.format = Format::Gz);
    assert_eq!(why, "program: one name, for gz");
    let gz = Get {
        format: Format::Gz,
        program: "server".into(),
        ..get()
    };
    assert!(Download::try_from(gz).is_ok());
}

#[test]
fn an_address_is_a_file_of_npm_or_of_a_github_release() {
    for url in [
        "https://registry.npmjs.org/@typescript/typescript-linux-x64/-/typescript-linux-x64-7.1.2.tgz",
        "https://registry.npmjs.org/a",
        "https://github.com/a/b/releases/download/v1.0+2/x_y~1.zip",
    ] {
        assert_eq!(address(url), Ok(()), "{url}");
    }
    let long = format!("https://registry.npmjs.org/{}", "a".repeat(URL_LIMIT - 27));
    assert_eq!((long.len(), address(&long)), (URL_LIMIT, Ok(())));
    for url in [
        "",
        "http://registry.npmjs.org/a",
        "HTTPS://registry.npmjs.org/a",
        "https://registry.npmjs.org",
        "https://registry.npmjs.org/",
        "https://registry.npmjs.org/a/",
        "https://registry.npmjs.org//a",
        "https://registry.npmjs.org/a/../b",
        "https://registry.npmjs.org/./b",
        "https://registry.npmjs.org/a?x",
        "https://registry.npmjs.org/a#x",
        "https://registry.npmjs.org/%2e%2e/a",
        "https://registry.npmjs.org/a\\b",
        "https://registry.npmjs.org/a b",
        "https://registry.npmjs.org/a\n",
        "https://registry.npmjs.org/\u{e9}",
        "https://registry.npmjs.org:444/a",
        "https://registry.npmjs.org@evil.example/a",
        "https://me@registry.npmjs.org/a",
        "https://registry.npmjs.org.evil.example/a",
        "https://127.0.0.1/a",
        "https://github.com/a/b/archive/v1.zip",
        "https://github.com/a/b/raw/download/v1/x.zip",
        "https://github.com/a/b/releases/latest/v1/x.zip",
        "https://github.com/a/b/releases/download/v1/x/y.zip",
        // Where GitHub sends its files from: only as a redirect.
        "https://release-assets.githubusercontent.com/a",
        &format!("{long}a"),
    ] {
        assert!(address(url).is_err(), "{url:?}");
    }
    let why = refused(|get| get.url = "https://example.com/x".into());
    assert_eq!(
        why,
        "url: a file of registry.npmjs.org or of a github.com release"
    );
}

#[test]
fn a_download_goes_to_the_child_as_separate_arguments_and_is_checked_again() {
    let download = Download::try_from(get()).unwrap();
    let args = download.args();
    let sha = "ab".repeat(32);
    let url = "https://github.com/a/b/releases/download/v1/x.tar.gz";
    assert_eq!(args, ["tar.gz", "10", &sha, "20", "bin/server", "--", url]);
    let args = args.each_ref().map(String::as_str);
    // The team is the service's to check.
    let without = Get {
        team: None,
        ..get()
    };
    assert_eq!(*Download::from_args(&args).unwrap(), without);

    let changed = |at: usize, to: &'static str| {
        let mut args = args;
        args[at] = to;
        Download::from_args(&args).unwrap_err()
    };
    assert_eq!(changed(0, "rar"), "not a format");
    assert_eq!(changed(1, "x"), "x: invalid digit found in string");
    assert_eq!(changed(1, "0"), "size: 1 to 134217728 bytes");
    assert_eq!(changed(3, "-1"), "-1: invalid digit found in string");
    assert_eq!(changed(5, "x"), "not a download");
    assert!(changed(6, "file:///etc/passwd").starts_with("url: "));
    assert_eq!(
        Download::from_args(&args[1..]).unwrap_err(),
        "not a download"
    );
}

#[test]
fn hives_pins_are_whole() {
    let pins = pins();
    let named: Vec<_> = pins
        .iter()
        .map(|pin| (pin.plugin.as_str(), pin.name.as_str(), pin.version.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("deno", "Deno", "2.9.10"),
            ("python", "ty", "1.5.0"),
            ("rust", "rust-analyzer", "2026-12-21"),
            ("typescript", "TypeScript", "7.1.2"),
        ]
    );
    for pin in &pins {
        assert!(crate::plugins::is_id(&pin.plugin));
        // A build for every platform, each its own file.
        assert_eq!(pin.get.len(), 4, "{}", pin.plugin);
        for (platform, download) in &pin.get {
            assert!(download.url.contains(&pin.version), "{}", download.url);
            // Only a Mac's program is signed by a team; rust-analyzer's by none.
            let signed = platform.mac() && pin.plugin != "rust";
            assert_eq!(download.team.is_some(), signed, "{}", download.url);
            let folder = download.folder(*platform);
            let hash = &download.sha256[..12];
            assert_eq!(folder, format!("{}-{hash}", platform.name()));
        }
    }
    let mut hashes: Vec<_> = pins
        .iter()
        .flat_map(|pin| pin.get.values().map(|get| get.sha256.clone()))
        .collect();
    hashes.sort_unstable();
    hashes.dedup();
    assert_eq!(hashes.len(), 16);
}

#[test]
fn the_child_says_lines_of_json() {
    let why = failure(ServerFailureKind::Mismatch, "m");
    for (said, json) in [
        (Said::Received(3), r#"{"received":3}"#),
        (Said::Unpacked(9), r#"{"unpacked":9}"#),
        (
            Said::Failed(why),
            r#"{"failed":{"kind":"mismatch","message":"m"}}"#,
        ),
    ] {
        assert_eq!(serde_json::to_string(&said).unwrap(), json);
        assert_eq!(serde_json::from_str::<Said>(json).unwrap(), said);
    }
}

#[test]
fn a_version_is_older_by_its_numbers() {
    for (is, than) in [
        ("7.1.2", "7.1.10"),
        ("7.9.0", "10.0.0"),
        ("7.1", "7.1.2"),
        ("2026-12-21", "2027-01-04"),
    ] {
        assert!(older(is, than) && !older(than, is), "{is} {than}");
    }
    for (is, than) in [("7.1.2", "7.1.2"), ("7.1.2-beta", "7.1.3"), ("7.1.2", "x")] {
        assert!(!older(is, than), "{is} {than}");
    }
}

/// What the service looks for beside it is what the release puts there (38.21c).
#[test]
fn the_macos_app_carries_typescript_for_both_kinds_of_mac_under_the_names_looked_for() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src-tauri/tauri.release.macos.conf.json"
    );
    let config: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let resources = config["bundle"]["resources"].as_object().unwrap();
    let named = resources
        .values()
        .filter_map(|to| to.as_str()?.strip_prefix("servers/"));
    let mut named: Vec<_> = named.collect();
    named.sort_unstable();
    let looked = [Platform::DarwinArm64, Platform::DarwinX64];
    let looked = looked.map(|platform| fetch::carried_name("typescript", platform));
    assert_eq!(named, looked);
}

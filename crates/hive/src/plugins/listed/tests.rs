use std::cell::Cell;

use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestRunner};
use serde_json::json;

use super::*;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const URL_OF: &str = "https://github.com/x/dusk";

/// Every signature is right.
fn unchecked(_: &str, _: &[u8]) -> Result<(), Refused> {
    Ok(())
}

/// The manifest of a plugin of Hive's list with a server to download.
pub fn zig(version: &str) -> Json {
    json!({
        "schema": 1, "api": "1.1", "id": "zig", "name": "Zig", "version": version,
        "description": "Zig files.", "authors": ["Ana"],
        "languages": [{
            "id": "zig", "name": "Zig", "files": ["*.zig"],
            "server": {
                "name": "zls", "version": "0.14.0", "license": "MIT",
                "home": "https://zigtools.org", "access": "read",
                "get": { "darwin-arm64": archive("1"), "linux-x64": archive("2") },
            },
        }],
    })
}

fn archive(digit: &str) -> Json {
    json!({
        "url": "https://github.com/zigtools/zls/releases/download/0.14.0/zls.tar.gz",
        "format": "tar.gz", "size": 10, "unpacked": 100, "sha256": digit.repeat(64),
        "program": "zls",
    })
}

/// A plugin with a theme, whose files are in a Git repository.
fn dusk() -> Json {
    json!({
        "schema": 1, "api": "1.0", "id": "dusk", "name": "Dusk", "version": "1.0.0",
        "themes": ["themes/dusk.json"],
    })
}

/// The entry of `manifest`, with `more`.
pub fn entry_of(manifest: &Json, more: Json) -> Json {
    let mut entry = json!({
        "id": manifest["id"], "kind": "language", "added": "2026-12-01", "notes": "New.",
        "manifest": manifest.to_string(),
    });
    let more = more.as_object().unwrap().clone();
    entry.as_object_mut().unwrap().extend(more);
    entry
}

fn at(tag: &str, commit: &str) -> Json {
    json!({ "source": { "url": URL_OF, "tag": tag, "commit": commit } })
}

/// The body of a list of `plugins`.
pub fn body(serial: u64, plugins: &[Json]) -> String {
    let list = json!({
        "schema": 1, "serial": serial, "made": "2026-12-30", "plugins": plugins,
    });
    list.to_string()
}

fn parse(plugins: &[Json]) -> Result<List, Refused> {
    List::read(
        format!("signature\n{}", body(3, plugins)).as_bytes(),
        unchecked,
    )
}

/// The one entry of the list of `entry`.
fn one(entry: Json) -> Entry {
    let list = parse(&[entry]).unwrap();
    list.entries()[0].clone()
}

fn why(entry: Json) -> String {
    one(entry).manifest.unwrap_err()
}

fn broken(entry: Json) -> String {
    match parse(&[entry]) {
        Err(Refused::Broken(why)) => why,
        other => panic!("{other:?}"),
    }
}

/// `value` with what is at `path` now `new`; without it when `new` is null.
fn with(value: &Json, path: &str, new: Json) -> Json {
    let mut value = value.clone();
    let (parent, key) = path.rsplit_once('/').unwrap();
    let parent = value.pointer_mut(parent).unwrap();
    match (parent, new) {
        (Json::Object(parent), Json::Null) => drop(parent.remove(key)),
        (parent, new) => parent[key] = new,
    }
    value
}

#[test]
fn a_list_is_its_signature_then_its_plugins() {
    // Asked of the first line and of every byte after it.
    fn right(signature: &str, body: &[u8]) -> Result<(), Refused> {
        assert_eq!((signature, body.first()), ("signature", Some(&b'{')));
        Ok(())
    }
    let plugins = [
        entry_of(&zig("1.0.0"), json!({ "of a newer list": 1 })),
        entry_of(&dusk(), at("v1", COMMIT)),
    ];
    let file = format!("signature\n{}", body(3, &plugins));
    let list = List::read(file.as_bytes(), right).unwrap();
    assert_eq!((list.serial, list.made.as_str()), (3, "2026-12-30"));
    let zig = list.find("zig").unwrap();
    let manifest = zig.manifest.as_ref().unwrap();
    assert_eq!(
        (manifest.name.as_str(), zig.notes.as_str()),
        ("Zig", "New.")
    );
    assert!(reads(manifest) && !zig.shipped() && zig.source.is_none());
    let pin = zig.pin.as_ref().unwrap();
    assert_eq!((pin.name.as_str(), pin.version.as_str()), ("zls", "0.14.0"));
    let kinds: Vec<_> = pin.get.keys().collect();
    assert_eq!(kinds, [&Platform::DarwinArm64, &Platform::LinuxX64]);
    assert_eq!(pin.get[&Platform::LinuxX64].sha256, "2".repeat(64));

    let dusk = list.find("dusk").unwrap();
    let source = Source {
        url: URL_OF.into(),
        tag: "v1".into(),
        commit: COMMIT.into(),
    };
    assert_eq!((dusk.source.as_ref(), &dusk.pin), (Some(&source), &None));
    assert!(dusk.manifest.is_ok());
    assert_eq!(list.find("nope"), None);
}

#[test]
fn a_file_that_is_no_signed_list_is_refused_whole() {
    fn wrong(_: &str, _: &[u8]) -> Result<(), Refused> {
        Err(Refused::Unsigned)
    }
    let right = format!("signature\n{}", body(3, &[]));
    assert!(List::read(right.as_bytes(), unchecked).is_ok());
    assert_eq!(List::read(right.as_bytes(), wrong), Err(Refused::Unsigned));
    // Hive's own keys: no test's signature is theirs.
    assert_eq!(
        List::read(right.as_bytes(), keys::signed),
        Err(Refused::Unsigned)
    );

    let mut large = right.clone().into_bytes();
    large.resize(LIMIT, b' ');
    assert!(List::read(&large, unchecked).is_ok());
    large.push(b' ');
    // Before its signature is even looked at.
    assert_eq!(List::read(&large, wrong), Err(Refused::TooLarge));

    // No line of its own for the signature, or one that is no text.
    for file in [&b""[..], b"{}", b"\xff\n{}"] {
        assert_eq!(List::read(file, unchecked), Err(Refused::Unsigned));
    }
    let broken = |body: &str| match List::read(format!("s\n{body}").as_bytes(), unchecked) {
        Err(Refused::Broken(why)) => why,
        other => panic!("{body}: {other:?}"),
    };
    for (body, why) in [
        (
            json!({"schema": 2, "serial": 1, "made": "2026-12-30", "plugins": []}),
            "it needs a newer Hive",
        ),
        (
            json!({"schema": 1, "serial": 0, "made": "2026-12-30", "plugins": []}),
            "it has no number",
        ),
        (
            json!({"schema": 1, "serial": 1u64 << 53, "made": "2026-12-30", "plugins": []}),
            "it has no number",
        ),
        (
            json!({"schema": 1, "serial": 1, "made": "today", "plugins": []}),
            "it has no date",
        ),
    ] {
        assert_eq!(broken(&body.to_string()), why);
    }
    // Not JSON, or not of its shape.
    for body in [
        "",
        "nonsense",
        "[]",
        "{}",
        r#"{"schema":1,"serial":-1,"made":"2026-12-30","plugins":[]}"#,
    ] {
        assert!(!broken(body).is_empty());
    }
}

#[test]
fn a_list_names_at_most_512_plugins() {
    let entry = |n: usize| {
        let mut manifest = dusk();
        // Two letters for each number, none like another.
        let letter = |n: usize| char::from(b"abcdefghkmnopqrtuwxyz23467"[n % 26]);
        let id = format!("{}{}x", letter(n / 26), letter(n));
        manifest["id"] = json!(id);
        manifest["name"] = json!(id);
        entry_of(&manifest, at("v1", COMMIT))
    };
    let mut plugins: Vec<_> = (0..ENTRIES).map(entry).collect();
    assert_eq!(parse(&plugins).unwrap().entries().len(), ENTRIES);
    plugins.push(entry(ENTRIES));
    let many = Refused::Broken("it names more than 512 plugins".into());
    assert_eq!(parse(&plugins), Err(many));
}

#[test]
fn an_entry_with_no_id_date_or_right_withdrawal_refuses_the_list() {
    let right = entry_of(&zig("1.0.0"), json!({}));
    let withdrawn = |date: Json, versions: Json| json!({ "date": date, "reason": "Bad.", "versions": versions });
    let which = "zig: withdrawn does not say which versions: \"all\", or a list of them";
    let day = || json!("2026-12-30");
    for (path, new, said) in [
        ("/id", json!("../x"), "\"../x\" is not a plugin's id"),
        ("/id", json!(""), "\"\" is not a plugin's id"),
        ("/added", json!("2026-13-01"), "zig has no date"),
        (
            "/withdrawn",
            withdrawn(json!(""), json!("all")),
            "zig: withdrawn has no date",
        ),
        // Never taken for none: something was to be withdrawn.
        ("/withdrawn", withdrawn(day(), json!([])), which),
        ("/withdrawn", withdrawn(day(), json!("1.0.0")), which),
        ("/withdrawn", withdrawn(day(), json!({})), which),
        (
            "/withdrawn",
            withdrawn(day(), json!(vec!["1"; WITHDRAWN_VERSIONS + 1])),
            which,
        ),
        (
            "/withdrawn",
            withdrawn(day(), json!(["1.0.0", 2])),
            "zig: withdrawn names what is no version",
        ),
        (
            "/withdrawn",
            withdrawn(day(), json!([""])),
            "zig: withdrawn names what is no version",
        ),
        (
            "/withdrawn",
            withdrawn(day(), json!(["1".repeat(WITHDRAWN_VERSION + 1)])),
            "zig: withdrawn names what is no version",
        ),
    ] {
        assert_eq!(broken(with(&right, path, new)), said);
    }
    assert!(broken(with(&right, "/manifest", Json::Null)).contains("manifest"));
    assert!(broken(with(&right, "/withdrawn", json!({"date": "2026-12-30"}))).contains("reason"));
    assert!(
        parse(&[with(
            &right,
            "/withdrawn",
            withdrawn(day(), json!(vec!["1"; WITHDRAWN_VERSIONS]))
        )])
        .is_ok()
    );
}

#[test]
fn two_that_look_the_same_refuse_the_list() {
    let named = |id: &str, name: &str| {
        let manifest = json!({ "id": id, "name": name });
        let mut plugin = dusk();
        plugin
            .as_object_mut()
            .unwrap()
            .extend(manifest.as_object().unwrap().clone());
        entry_of(&plugin, at("v1", COMMIT))
    };
    for (a, b) in [
        (("dusk", "Dusk"), ("dusk", "Other")),
        (("solar", "A"), ("so1ar", "B")),
        (("solar", "A"), ("s0lar", "B")),
        (("dusk", "A"), ("du5k", "B")),
        (("modern", "A"), ("modem", "B")),
        (("a-b", "One"), ("ab", "Two")),
        (("one", "Solar"), ("two", "S o l a r")),
        (("one", "SOLAR"), ("two", "Soiar")),
    ] {
        let list = parse(&[named(a.0, a.1), named(b.0, b.1)]);
        let same = format!("{} and {} look the same", a.0, b.0);
        assert_eq!(list, Err(Refused::Broken(same)));
    }
    assert!(parse(&[named("dusk", "Dusk"), named("dawn", "Dawn")]).is_ok());
}

/// Whatever a newer Hive's entry is called, it never makes this one refuse the list, and with it what
/// the list withdraws.
#[test]
fn an_entry_this_hive_cannot_read_is_like_another_by_its_id_alone() {
    let newer = |id: &str, name: &str| {
        let manifest = with(&dusk(), "/id", json!(id));
        let manifest = with(&manifest, "/name", json!(name));
        entry_of(&with(&manifest, "/api", json!("1.99")), at("v1", COMMIT))
    };
    let right = || entry_of(&with(&dusk(), "/id", json!("other")), at("v1", COMMIT));
    for (id, name) in [("dusk", "Twilight"), ("third", "Dusk"), ("du5k", "x")] {
        let list = parse(&[newer(id, name), right()]).unwrap();
        assert!(list.find(id).unwrap().manifest.is_err());
        assert!(list.find("other").unwrap().manifest.is_ok());
    }
    let list = parse(&[newer("0ther", "x"), right()]);
    let same = Refused::Broken("0ther and other look the same".into());
    assert_eq!(list, Err(same));
}

#[test]
fn an_entry_that_is_not_right_is_listed_and_never_installed() {
    let server = "/languages/0/server";
    let get = "/languages/0/server/get/darwin-arm64";
    let of = |path: &str, new: Json| why(entry_of(&with(&zig("1.0.0"), path, new), json!({})));
    for (path, new) in [
        (format!("{get}/sha256"), json!("")),
        (format!("{get}/sha256"), json!("A".repeat(64))),
        (format!("{get}/size"), json!(0)),
        (format!("{get}/unpacked"), json!(0)),
        (format!("{get}/size"), json!(u64::MAX)),
        (
            format!("{get}/url"),
            json!("http://github.com/a/b/releases/download/1/x.gz"),
        ),
        (format!("{get}/url"), json!("https://evil.example/x")),
        (format!("{get}/program"), json!("../x")),
        (format!("{server}/version"), Json::Null),
        // Hive's own alone.
        (format!("{server}/init"), json!({ "a": 1 })),
        ("/version".into(), json!("")),
    ] {
        let said = of(&path, new);
        assert!(
            said.starts_with("Its entry is not right: "),
            "{path}: {said}"
        );
    }
    let name = "Its entry is not right: its name has letters that can look like others";
    assert_eq!(of("/name", json!("Z\u{456}g")), name);
    assert_eq!(of("/api", json!("1.99")), "It needs a newer Hive");
    assert_eq!(of("/schema", json!(2)), "It needs a newer Hive");

    let mut other = entry_of(&zig("1.0.0"), json!({}));
    other["id"] = json!("zag");
    assert_eq!(why(other), "Its entry is not right: its manifest is zig's");
    let large = " ".repeat(crate::plugins::MANIFEST_LIMIT as usize + 1);
    let large = with(
        &entry_of(&zig("1.0.0"), json!({})),
        "/manifest",
        json!(large),
    );
    assert_eq!(why(large), "Its manifest is too large");

    let mut two = zig("1.0.0");
    let mut second = two["languages"][0].clone();
    second["id"] = json!("zon");
    second["files"] = json!(["*.zon"]);
    two["languages"].as_array_mut().unwrap().push(second);
    let said = why(entry_of(&two, json!({})));
    assert_eq!(
        said,
        "Its entry is not right: it downloads more than one server"
    );

    // Its files, from a commit of a repository.
    let files = "Its entry is not right: it has files, and no address for them";
    assert_eq!(why(entry_of(&dusk(), json!({}))), files);
    let source = "Its entry is not right: its source needs a tag and a commit";
    for (tag, commit) in [
        ("--upload-pack=x", COMMIT),
        ("", COMMIT),
        ("v1", "main"),
        ("v1", &COMMIT[1..]),
        ("v1", &COMMIT.to_uppercase()),
    ] {
        assert_eq!(why(entry_of(&dusk(), at(tag, commit))), source);
    }
    for url in [
        "http://github.com/x/dusk",
        "ext::sh -c x",
        "https://me:pw@github.com/x",
    ] {
        let source = json!({ "source": { "url": url, "tag": "v1", "commit": COMMIT } });
        let said = why(entry_of(&dusk(), source));
        assert!(
            said.starts_with("Its entry is not right: "),
            "{url}: {said}"
        );
    }
}

/// The languages that come with Hive are in the list that does, each as Hive has it; plugins of others,
/// and what was withdrawn, come and go.
#[test]
fn the_list_that_came_with_hive_has_what_hive_ships() {
    let list = List::carried();
    assert!(list.serial > 0);
    let pins = crate::servers::pins();
    let own = shipped::ids();
    assert!(own.len() >= 5);
    for id in own {
        let entry = list.find(id).unwrap();
        assert!(entry.manifest.is_ok() && !entry.carried, "{id}");
        assert!(entry.shipped(), "{id}");
        // The very server of `pins.json`, and not taken back.
        assert_eq!(
            entry.pin.as_ref(),
            pins.iter().find(|pin| pin.plugin == *id)
        );
        let gone = shown::taken(entry);
        assert_eq!(gone, None, "{id}");
    }
}

/// The manifest of Rust in the list Hive came with.
fn rust() -> Json {
    let list = List::carried();
    serde_json::from_str(&list.find("rust").unwrap().text).unwrap()
}

#[test]
fn an_entry_for_one_of_hives_own_may_name_another_build() {
    let server = "/languages/0/server";
    let newer = with(&rust(), &format!("{server}/version"), json!("2027-01-04"));
    let entry = one(entry_of(&newer, json!({})));
    assert_eq!((entry.carried, entry.notes.as_str()), (false, "New."));
    assert_eq!(entry.pin.unwrap().version, "2027-01-04");
    // Not right for any Hive: said, as another plugin's.
    let wrong = with(&rust(), "/languages/0/server/access", json!("all"));
    let entry = one(entry_of(&wrong, json!({})));
    assert!(!entry.carried && entry.pin.is_none());
    let why = entry.manifest.unwrap_err();
    assert!(why.starts_with("Its entry is not right: "), "{why}");
}

/// Another program, rights, files or shape are those of another version of Hive, older or newer: this
/// one has its own.
#[test]
fn an_entry_of_hives_own_for_another_hive_is_what_this_one_carries() {
    let server = "/languages/0/server";
    let version = format!("{server}/version");
    let other = |path: &str, new: Json| {
        let other = with(&rust(), path, new);
        entry_of(&with(&other, &version, json!("2027-01-04")), json!({}))
    };
    let own = shipped::manifests().find(|own| own.id == "rust").unwrap();
    let pin = crate::servers::pins()
        .into_iter()
        .find(|pin| pin.plugin == "rust");
    for entry in [
        other("/languages/0/files", json!(["*.rs", "*.toml"])),
        other(&format!("{server}/access"), json!("read")),
        other(&format!("{server}/args"), json!(["--other"])),
        other(
            &format!("{server}/existing"),
            json!([{ "program": "other" }]),
        ),
        other("/api", json!("1.99")),
        other("/schema", json!(2)),
        entry_of(&rust(), at("v1", COMMIT)),
    ] {
        let entry = one(entry);
        assert_eq!(entry.manifest.as_ref(), Ok(&own));
        assert_eq!((&entry.pin, entry.carried), (&pin, true));
        // The entry's line is about the other version.
        assert_eq!(entry.notes, "");
    }
    // Never another author's plugin.
    let newer = with(&zig("1.0.0"), "/api", json!("1.99"));
    let entry = one(entry_of(&newer, json!({})));
    assert!(!entry.carried && entry.manifest.is_err());
}

#[test]
fn a_withdrawal_reaches_the_plugin_however_its_address_is_written() {
    let gone = |versions: Json| {
        let mut more = at("v1", COMMIT);
        more["withdrawn"] =
            json!({ "date": "2026-12-30", "reason": "It\u{202e} stole.", "versions": versions });
        parse(&[entry_of(&dusk(), more)]).unwrap()
    };
    let list = gone(json!("all"));
    let git = |url: &str| PluginSource::Git {
        url: url.into(),
        reference: "v1".into(),
        commit: COMMIT.into(),
    };
    let says = list
        .withdrawn("dusk", "9.9.9", (&PluginSource::List {}, true))
        .unwrap()
        .says();
    assert!(
        says.starts_with("Withdrawn from Hive's list on 2026-12-30: It"),
        "{says}"
    );
    assert!(!says.contains('\u{202e}'));
    for url in [
        URL_OF,
        "https://github.com/x/dusk.git",
        "https://GitHub.com/X/Dusk/",
        "https://github.com:443//x/./dusk",
        "https://www.github.com/x/dusk",
        "https://github.com./x/dusk?a=1",
        "https://github.com/x/d%75sk#a",
        "https://github.com/y/../x/dusk",
        "https://github.com/../../x/dusk/z/..",
        "https://github.com/x/z/%2E%2e/dusk",
    ] {
        assert!(
            list.withdrawn("dusk", "1.0.0", (&git(url), false))
                .is_some(),
            "{url}"
        );
    }
    for url in [
        "https://github.com/y/dusk",
        "https://gitlab.com/x/dusk",
        "https://github.com/x/dusk2",
        "https://github.com/x/%zz",
        "https://github.com/x/dusk/..",
        "https://github.com/x/dusk/../dusk2",
    ] {
        assert!(
            list.withdrawn("dusk", "1.0.0", (&git(url), false))
                .is_none(),
            "{url}"
        );
    }
    // One the list installed, whatever address it has for it since.
    let before = git("https://gitlab.com/y/dusk");
    assert!(list.withdrawn("dusk", "1.0.0", (&before, true)).is_some());
    // Not the list's to speak of: another id, or the user's own folder.
    assert!(
        list.withdrawn("dawn", "1.0.0", (&git(URL_OF), false))
            .is_none()
    );
    let folder = PluginSource::Dev { path: "/x".into() };
    assert!(list.withdrawn("dusk", "1.0.0", (&folder, false)).is_none());

    let some = gone(json!(["1.0.0", "1.0.1"]));
    let of = |version: &str| {
        some.withdrawn("dusk", version, (&git(URL_OF), false))
            .is_some()
    };
    assert_eq!((of("1.0.0"), of("1.0.1"), of("1.0.2")), (true, true, false));
    assert!(some.withdrawn_server("dusk", "1.0.1").is_some());
    assert!(some.withdrawn_server("dusk", "2").is_none());
    assert!(some.withdrawn_server("dawn", "1.0.1").is_none());
}

#[test]
fn a_page_is_named_by_all_that_would_be_installed() {
    let entry = |manifest: &Json, more: Json| one(entry_of(manifest, more)).digest();
    let first = entry(&dusk(), at("v1", COMMIT));
    assert_eq!(first.len(), 32);
    assert_eq!(first, entry(&dusk(), at("v1", COMMIT)));
    let others = [
        entry(&with(&dusk(), "/version", json!("1.0.1")), at("v1", COMMIT)),
        entry(&dusk(), at("v2", COMMIT)),
        entry(&dusk(), at("v1", &"0".repeat(40))),
        entry(
            &dusk(),
            json!({ "source": { "url": "https://github.com/y/dusk", "tag": "v1", "commit": COMMIT } }),
        ),
        entry(&dusk(), json!({})),
    ];
    assert!(!others.contains(&first));
}

#[test]
fn a_date_is_a_real_day() {
    for (text, days) in [
        ("1970-01-01", 0),
        ("1970-03-01", 59),
        ("2000-02-29", 11_016),
        ("2026-12-30", 20_817),
        ("2027-01-01", 20_819),
    ] {
        assert_eq!(day(text), Some(days), "{text}");
    }
    for text in [
        "",
        "2026",
        "2026-12",
        "2026-12-32",
        "2026-13-01",
        "2026-00-10",
        "2026-12-00",
        "2026-02-29",
        "1900-02-29",
        "1969-12-31",
        "2026-12-30-1",
        "2026-1-01",
        "+026-12-30",
        "2026-04-31",
    ] {
        assert_eq!(day(text), None, "{text}");
    }
    let list = parse(&[]).unwrap();
    let made = day("2026-12-30").unwrap();
    assert_eq!(
        (list.old(made + OLD_DAYS), list.old(made + OLD_DAYS + 1)),
        (false, true)
    );
}

#[test]
fn each_refusal_says_why_in_words() {
    for (why, said) in [
        (
            Refused::NoKey,
            "This Hive has no key to check the list with, so it uses none",
        ),
        (
            Refused::Unsigned,
            "The new list is not signed by Hive, so it was not used",
        ),
        (
            Refused::TooLarge,
            "The new list is larger than 2097152 bytes, so it was not used",
        ),
        (
            Refused::Older { has: 4, got: 3 },
            "The new list is older than the one Hive has (3, not 4), so it was not used",
        ),
        (
            Refused::Changed(4),
            "The new list is not the one Hive has, but has its number (4), so it was not used",
        ),
        (
            Refused::Broken("x".into()),
            "The new list is not right, so it was not used: x",
        ),
    ] {
        assert_eq!(why.to_string(), said);
    }
}

/// The same cases each time, and nothing written beside the tests.
fn cases() -> ProptestConfig {
    ProptestConfig {
        rng_seed: RngSeed::Fixed(0x39_12),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// Mostly `right`, and what a hostile entry could say in its place.
fn mostly(right: &'static str, hostile: &'static str) -> impl Strategy<Value = String> {
    prop_oneof![8 => right, 1 => hostile]
}

/// Whatever an entry says, what is installable is right: its id, its source, its texts.
#[test]
fn what_is_installable_is_always_right() {
    let parts = (
        mostly("[a-z][a-z0-9-]{0,7}", "[A-Z0-9./ -]{0,8}"),
        mostly("[A-Z][a-z]{1,8}", ".{0,8}"),
        ".{0,400}",
        mostly(
            "https://[a-z]{1,8}\\.org/[a-z]{1,8}/[a-z.-]{1,8}",
            "(https://|http://|ext::|-)[a-z@:./?-]{0,20}",
        ),
        mostly("v[0-9]{1,3}", "[a-z0-9./ -]{0,8}"),
        mostly("[0-9a-f]{40}", "[0-9a-fA-F]{39,41}"),
    );
    let (accepted, refused, broken) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let one_more = |count: &Cell<u32>| count.set(count.get() + 1);
    let checked = TestRunner::new(cases()).run(&parts, |(id, name, notes, url, tag, commit)| {
        let mut manifest = dusk();
        manifest["id"] = json!(id);
        manifest["name"] = json!(name);
        let source =
            json!({ "source": { "url": url, "tag": tag, "commit": commit }, "notes": notes });
        let Ok(list) = parse(&[entry_of(&manifest, source)]) else {
            prop_assert!(!is_id(&id));
            one_more(&broken);
            return Ok(());
        };
        let entry = &list.entries()[0];
        prop_assert!(entry.notes.chars().count() <= NOTES_LIMIT + 1);
        prop_assert!(!entry.notes.chars().any(char::is_control));
        let Ok(manifest) = &entry.manifest else {
            one_more(&refused);
            return Ok(());
        };
        one_more(&accepted);
        let source = entry.source.as_ref().unwrap();
        prop_assert!(manifest.name.is_ascii() && !manifest.name.is_empty());
        prop_assert!(git_url(&source.url).is_ok() && is_tag(&source.tag));
        let hex = |c: char| matches!(c, '0'..='9' | 'a'..='f');
        prop_assert!(source.commit.len() == 40 && source.commit.chars().all(hex));
        prop_assert!(!source.tag.starts_with('-'));
        Ok(())
    });
    checked.unwrap();
    // Each of them often enough to mean something.
    let counts = (accepted.get(), refused.get(), broken.get());
    assert!(
        counts.0 >= 64 && counts.1 >= 16 && counts.2 >= 4,
        "{counts:?}"
    );
}

proptest! {
    #![proptest_config(cases())]

    #[test]
    fn any_bytes_are_read_or_refused(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        let _ = List::read(&bytes, unchecked);
        prop_assert!(List::read(&bytes, keys::signed).is_err());
        let mut file = b"s\n".to_vec();
        file.extend(&bytes);
        let _ = List::read(&file, unchecked);
    }

    /// The same day, whichever way it is counted.
    #[test]
    fn days_follow_one_another(n in 0i64..60_000) {
        let date = |n: i64| -> String {
            // Counted up from 1970, a year and a month at a time.
            let (mut left, mut year) = (n, 1970);
            let leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            while left >= 365 + i64::from(leap(year)) {
                left -= 365 + i64::from(leap(year));
                year += 1;
            }
            let february = 28 + i64::from(leap(year));
            let mut month = 1;
            for long in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
                if left < long {
                    break;
                }
                left -= long;
                month += 1;
            }
            format!("{year:04}-{month:02}-{:02}", left + 1)
        };
        prop_assert_eq!(day(&date(n)), Some(n));
    }

    #[test]
    fn a_repository_is_itself_again(url in "https://[a-zA-Z0-9.]{1,12}(:443)?(/[a-zA-Z0-9.%-]{0,8}){0,4}") {
        let once = repository(&url);
        prop_assert_eq!(repository(&format!("{url}/")), once);
    }
}

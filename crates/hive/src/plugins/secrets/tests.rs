//! The Keychain through a stand-in for `security` (a `sh` script that keeps its arguments and
//! input and answers as told): never the real one (CLAUDE.md rule 5). Unix only.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::*;

const LONG: Duration = Duration::from_secs(20);

/// A `security` that keeps its arguments in `args` and its input in `input`, prints `out` and
/// `err`, and exits with `status`.
fn security(dir: &Path, status: i32, out: &str, err: &str) -> Keychain {
    let program = dir.join("security");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{dir}/args'\ncat > '{dir}/input'\nprintf '{out}'\nprintf '{err}' >&2\nexit {status}\n",
        dir = dir.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Keychain { program }
}

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap()
}

#[test]
fn an_item_is_named_by_its_plugin_and_key_both_ids() {
    let named = item("dusk", "api-token").unwrap();
    assert_eq!(named, ("hive-plugin.dusk".into(), "api-token".into()));
    for (plugin, key) in [
        ("Dusk", "k"),
        ("dusk", "a b"),
        ("", "k"),
        ("dusk", "-s"),
        ("../x", "k"),
    ] {
        assert!(item(plugin, key).is_err(), "{plugin} {key}");
    }
}

#[test]
fn a_secret_is_printable_ascii_within_its_limit() {
    assert!(storable("ghp_Abc 123~"));
    assert!(storable(&"a".repeat(SECRET_LIMIT)));
    for value in ["", "é", "a\nb", "a\u{7f}", "\u{1f}"] {
        assert!(!storable(value), "{value:?}");
    }
    assert!(!storable(&"a".repeat(SECRET_LIMIT + 1)));
}

#[test]
fn a_secret_is_read_from_its_item() {
    let dir = tempfile::tempdir().unwrap();
    let found = security(dir.path(), 0, "t0k3n\\n", "");
    assert_eq!(
        found.get("dusk", "token", LONG).unwrap(),
        Some("t0k3n".into())
    );
    let args = read(dir.path(), "args");
    let expected = "find-generic-password\n-s\nhive-plugin.dusk\n-a\ntoken\n-w\n";
    assert_eq!(args, expected);
    // Nothing on its input.
    assert_eq!(read(dir.path(), "input"), "");
    let bare = security(dir.path(), 0, "bare", "");
    assert_eq!(
        bare.get("dusk", "token", LONG).unwrap(),
        Some("bare".into())
    );
    let none = security(dir.path(), 44, "", "not found");
    assert_eq!(none.get("dusk", "token", LONG).unwrap(), None);
    let locked = security(dir.path(), 51, "", "  User interaction is not allowed.\\n");
    let why = locked.get("dusk", "token", LONG).unwrap_err().to_string();
    assert_eq!(why, "the Keychain: User interaction is not allowed.");
    assert!(locked.get("Dusk", "token", LONG).is_err());
    let gone = Keychain {
        program: dir.path().join("gone"),
    };
    assert!(gone.get("dusk", "token", LONG).is_err());
}

#[test]
fn a_secret_is_written_on_securitys_input_never_its_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let kept = security(dir.path(), 0, "security> ", "");
    kept.set("dusk", "token", Some("s3cr3t \"x\"")).unwrap();
    assert_eq!(read(dir.path(), "args"), "-i\n");
    let hex: String = "s3cr3t \"x\"".bytes().map(|b| format!("{b:02x}")).collect();
    let line = format!("add-generic-password -U -s hive-plugin.dusk -a token -X {hex}\n");
    assert_eq!(read(dir.path(), "input"), line);
    assert!(!read(dir.path(), "args").contains("s3cr3t"));
    // What `security -i` says on its error output is a failure, whatever its status.
    let said = security(
        dir.path(),
        0,
        "",
        "SecKeychainItemCreateFromContent: denied",
    );
    let why = said
        .set("dusk", "token", Some("x"))
        .unwrap_err()
        .to_string();
    assert_eq!(
        why,
        "the Keychain: SecKeychainItemCreateFromContent: denied"
    );
    let failed = security(dir.path(), 1, "", "");
    assert!(failed.set("dusk", "token", Some("x")).is_err());
    // Not a secret it keeps, or not a plugin's item: nothing run.
    std::fs::remove_file(dir.path().join("args")).unwrap();
    let not = kept
        .set("dusk", "token", Some("é"))
        .unwrap_err()
        .to_string();
    assert_eq!(not, "a secret is 1 to 4096 printable ASCII characters");
    assert!(kept.set("dusk", "Token", Some("x")).is_err());
    assert!(!dir.path().join("args").exists());
    let gone = Keychain {
        program: dir.path().join("gone"),
    };
    assert!(gone.set("dusk", "token", Some("x")).is_err());
}

#[test]
fn a_secret_removed_is_deleted_found_or_not() {
    let dir = tempfile::tempdir().unwrap();
    let deleted = security(dir.path(), 0, "", "");
    deleted.set("dusk", "token", None).unwrap();
    let expected = "delete-generic-password\n-s\nhive-plugin.dusk\n-a\ntoken\n";
    assert_eq!(read(dir.path(), "args"), expected);
    security(dir.path(), 44, "", "")
        .set("dusk", "token", None)
        .unwrap();
    let failed = security(dir.path(), 51, "", "locked");
    let why = failed.set("dusk", "token", None).unwrap_err().to_string();
    assert_eq!(why, "the Keychain: locked");
    let gone = Keychain {
        program: dir.path().join("gone"),
    };
    assert!(gone.set("dusk", "token", None).is_err());
}

#[test]
fn the_systems_keychain_is_macos_own() {
    // Looked for only: nothing is read or written.
    let dir = tempfile::tempdir().unwrap();
    let there = security(dir.path(), 0, "", "").program;
    assert_eq!(Keychain::found(there.clone()).unwrap().program, there);
    assert!(Keychain::found(dir.path().join("gone")).is_none());
    assert_eq!(SECURITY, "/usr/bin/security");
}

#[test]
fn a_keychain_that_does_not_answer_in_time_is_left() {
    // A locked keychain waits on its prompt for ever: `security` is killed at the time given.
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("security");
    let marker = dir.path().join("answered");
    let script = format!("#!/bin/sh\nsleep 3\ntouch '{}'\n", marker.display());
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let slow = Keychain { program };
    let started = Instant::now();
    let late = slow
        .get("dusk", "token", Duration::from_millis(200))
        .unwrap_err();
    assert_eq!(late.kind(), io::ErrorKind::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(2));
    std::thread::sleep(Duration::from_secs(4));
    assert!(!marker.exists(), "it went on");
}

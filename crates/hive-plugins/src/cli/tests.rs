use std::io::Cursor;

use super::*;
use crate::components::{self, OK};

/// The exit code and what was said, of `args`.
fn said(args: &[&str]) -> (u8, String) {
    let args: Vec<OsString> = std::iter::once("hive-plugins")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect();
    crate::bounded(move || {
        let mut errors = Vec::new();
        let link = Link::new(Cursor::new(Vec::new()), Vec::new());
        let code = run(args, link, &mut errors);
        (code, String::from_utf8(errors).unwrap())
    })
}

#[test]
fn check_says_whether_a_component_fits() {
    let dir = tempfile::tempdir().unwrap();
    let wasm = dir.path().join("plugin.wasm");
    let path = wasm.to_str().unwrap();
    std::fs::write(&wasm, components::plugin(OK)).unwrap();
    assert_eq!(said(&["check", path]), (0, "ok\n".into()));
    std::fs::write(&wasm, b"junk").unwrap();
    let (code, why) = said(&["check", path]);
    assert_eq!(code, 1);
    assert!(
        why.starts_with("it is not a WebAssembly component: "),
        "{why}"
    );
    // At the limit, it is read; past it, never read past it.
    let file = std::fs::File::create(&wasm).unwrap();
    file.set_len(WASM_LIMIT).unwrap();
    let (code, why) = said(&["check", path]);
    assert_eq!(code, 1);
    assert!(
        why.starts_with("it is not a WebAssembly component: "),
        "{why}"
    );
    file.set_len(WASM_LIMIT + 1).unwrap();
    let too_large = format!("{path}: larger than 33554432 bytes\n");
    assert_eq!(said(&["check", path]), (1, too_large));
    let missing = dir.path().join("none.wasm");
    let (code, why) = said(&["check", missing.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(
        why.starts_with(&format!("{}: ", missing.display())),
        "{why}"
    );
    // A folder opens, but does not read.
    let (code, why) = said(&["check", dir.path().to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(
        why.starts_with(&format!("{}: ", dir.path().display())),
        "{why}"
    );
}

#[test]
fn anything_else_is_its_usage() {
    let version = format!("{}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(said(&["--version"]), (0, version));
    let usage = format!("{USAGE}\n");
    for args in [
        &[][..],
        &["host"],
        &["check"],
        &["run", "x"],
        &["host", "a"],
    ] {
        assert_eq!(said(args), (2, usage.clone()), "{args:?}");
    }
}

/// `host` caps the whole process's memory on Linux, so it runs in its own process: the tests
/// of `tests/` start the binary.
#[cfg(not(target_os = "linux"))]
#[test]
fn host_serves_the_plugin_until_its_input_ends() {
    let dir = tempfile::tempdir().unwrap();
    let wasm = dir.path().join("plugin.wasm");
    std::fs::write(&wasm, components::plugin(OK)).unwrap();
    let path = wasm.to_str().unwrap();
    assert_eq!(said(&["host", "dusk", path]), (0, String::new()));
    let (code, why) = said(&["host", "dusk", "/nonexistent/plugin.wasm"]);
    assert_eq!(code, 1);
    assert!(
        why.starts_with("hive-plugins: dusk: /nonexistent/plugin.wasm: "),
        "{why}"
    );
}

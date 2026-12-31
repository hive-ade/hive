use std::io::Cursor;

use super::*;
use crate::components::{self, OK};

/// The exit code and what was said, of `args`. Without the cap on this process's memory, which
/// other tests run in: the tests of `tests/` start the binary, which sets it.
fn said(args: &[&str]) -> (u8, String) {
    said_within(args, || Ok(()))
}

fn said_within(args: &[&str], cap: Cap) -> (u8, String) {
    let args: Vec<OsString> = std::iter::once("hive-plugins")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect();
    crate::bounded(move || {
        let mut errors = Vec::new();
        let link = Link::new(Cursor::new(Vec::new()), Vec::new());
        let code = run(args, link, &mut errors, (cap, &Fetcher::default()));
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

/// Hive's list as its one address has it (39.12f), on standard output alone.
#[test]
fn list_is_the_list_of_plugins_as_it_is_served() {
    use crate::fetch::tests::fetcher;
    use crate::https::{GLOBAL, answer, serve};
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let file = std::fs::File::create(&out).unwrap();
    let code = crate::bounded(move || {
        let server = serve(|_| answer("200 OK", &[], b"the list"));
        let link = Link::new(Cursor::new(Vec::new()), file);
        let args = ["hive-plugins", "list"].map(OsString::from).to_vec();
        let tools: (Cap, _) = (|| Ok(()), &fetcher(&server, GLOBAL));
        let mut errors = Vec::new();
        (run(args, link, &mut errors, tools), errors)
    });
    assert_eq!(code, (0, Vec::new()));
    assert_eq!(std::fs::read(&out).unwrap(), b"the list");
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
        &["fetch"],
        &["unpack", "a"],
    ] {
        assert_eq!(said(args), (2, usage.clone()), "{args:?}");
    }
}

#[test]
fn fetch_takes_only_a_download_that_passes_its_checks() {
    let sha = "0".repeat(64);
    let refused = said(&[
        "fetch",
        "/none",
        "gz",
        "1",
        &sha,
        "1",
        "x",
        "--",
        "file:///etc/passwd",
    ]);
    let why = "url: a file of registry.npmjs.org or of a github.com release";
    assert_eq!(refused, (2, format!("{why}\n{USAGE}\n")));
    // One that passes them is run: here its folder is not there, before anything is asked.
    let url = "https://registry.npmjs.org/a";
    let ran = said(&["fetch", "/none", "gz", "1", &sha, "1", "x", "--", url]);
    assert_eq!(ran, (1, String::new()));
    // The archive the app carries, the same way.
    let refused = said(&["unpack", "/none", "/none.tgz", "gz"]);
    assert_eq!(refused, (2, format!("not a download\n{USAGE}\n")));
    let ran = said(&[
        "unpack",
        "/none",
        "/none.tgz",
        "gz",
        "1",
        &sha,
        "1",
        "x",
        "--",
        url,
    ]);
    assert_eq!(ran, (1, String::new()));
}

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
    // Not even read when its memory cannot be capped.
    let refused = said_within(&["host", "dusk", path], || {
        Err(std::io::Error::other("no cap"))
    });
    assert_eq!(refused, (1, "hive-plugins: dusk: no cap\n".into()));
}

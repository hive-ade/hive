//! Fake programs for tests (32.8b, R31.1.1). Every test that writes a program and runs it
//! writes it with [`write_program`], never with `std::fs::write` and a mode, nor `std::fs::copy`.
//!
//! A test binary runs its tests on threads of one process. When one thread holds a file open for
//! writing and another forks a child, the child keeps a copy of that descriptor until it execs,
//! and running the file meanwhile fails with "Text file busy" (ETXTBSY, Linux). So the file is
//! written by a child process of its own, through a pipe: this process never opens it.
//!
//! Included by path in each crate whose tests write programs (`hive`'s unit and integration
//! tests, `hive-plugins`' tests, the app's).

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Writes `contents` to `path` (made or replaced) as a program anyone may run (mode 0755). A copy
/// of another program is `write_program(to, std::fs::read(from).unwrap())`.
pub fn write_program(path: &Path, contents: impl AsRef<[u8]>) {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(contents.as_ref()).unwrap();
    // Closed, so `cat` ends.
    drop(input);
    let status = child.wait().unwrap();
    assert!(status.success(), "{} was not written", path.display());
}

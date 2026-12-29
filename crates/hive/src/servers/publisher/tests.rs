//! Unix only: the stand-ins are `sh` scripts.
#![cfg(unix)]

use super::*;
use crate::program::write_program;

/// A `codesign` that runs `script`.
fn codesign(dir: &Path, script: &str) -> Codesign {
    let program = dir.join("codesign");
    write_program(&program, format!("#!/bin/sh\n{script}\n"));
    Codesign { program }
}

#[test]
fn codesign_checks_the_program_against_its_publishers_team() {
    assert_eq!(Codesign::default().program, Path::new("/usr/bin/codesign"));
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("args");
    // Nothing of the environment, and each argument its own.
    let script = format!("printf '%s\\n' \"$@\" \"$HOME\" > '{}'", log.display());
    let publisher = codesign(tmp.path(), &script);
    // Its path is never read as an option.
    assert_eq!(publisher.check(Path::new("-x y"), "UBF8T346G9"), Ok(()));
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "--verify\n--strict\n\
         -R=anchor apple generic and certificate leaf[subject.OU] = \"UBF8T346G9\"\n\
         --\n-x y\n\n"
    );
}

#[test]
fn a_program_codesign_refuses_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let publisher = codesign(tmp.path(), "echo 'x: not signed at all' >&2; exit 1");
    let why = publisher.check(Path::new("x"), "UBF8T346G9").unwrap_err();
    assert!(why.contains("not signed at all"), "{why}");
    // One that cannot be asked is a refusal too, never a pass.
    let missing = Codesign {
        program: tmp.path().join("none"),
    };
    assert!(missing.check(Path::new("x"), "UBF8T346G9").is_err());
}

/// The system's own: a file nobody signed is refused, and so is Apple's own program, which is
/// signed, but by no team.
#[cfg(target_os = "macos")]
#[test]
fn macos_refuses_a_file_another_signed() {
    let tmp = tempfile::tempdir().unwrap();
    let unsigned = tmp.path().join("x");
    std::fs::write(&unsigned, "x").unwrap();
    for program in [&unsigned, Path::new("/bin/ls")] {
        let checked = Codesign::default().check(program, "UBF8T346G9");
        assert!(checked.is_err(), "{}", program.display());
    }
}

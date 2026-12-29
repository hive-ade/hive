//! Unix only: the stand-ins are `sh` scripts.
#![cfg(unix)]

use super::*;
use crate::program::write_program;

/// A `codesign` that runs `script`.
fn codesign(dir: &Path, script: &str) -> Codesign {
    let program = dir.join("codesign");
    write_program(&program, format!("#!/bin/sh\n{script}\n"));
    Codesign {
        program,
        ..Codesign::default()
    }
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
fn a_refusal_is_told_apart_from_a_check_that_failed() {
    let tmp = tempfile::tempdir().unwrap();
    let ask = |publisher: &Codesign| {
        let checked = publisher.check(Path::new("x"), "UBF8T346G9");
        checked.unwrap_err()
    };
    // Not signed or changed, and signed by another.
    for code in [1, 3] {
        let script = format!("echo 'x: no' >&2; exit {code}");
        let refused = ask(&codesign(tmp.path(), &script));
        assert_eq!(refused, Unsigned::Refused("x: no".into()));
    }
    // Asked wrongly, killed, too slow or not there: nobody knows who signed it.
    let odd = ask(&codesign(tmp.path(), "echo 'x: odd' >&2; exit 2"));
    assert_eq!(odd, Unsigned::Unchecked("codesign failed: x: odd".into()));
    let killed = ask(&codesign(tmp.path(), "kill -9 $$"));
    assert!(matches!(killed, Unsigned::Unchecked(_)), "{killed:?}");
    let slow = Codesign {
        time: Duration::from_millis(100),
        ..codesign(tmp.path(), "exec sleep 60")
    };
    let slow = ask(&slow);
    assert!(matches!(slow, Unsigned::Unchecked(_)), "{slow:?}");
    let missing = Codesign {
        program: tmp.path().join("none"),
        ..Codesign::default()
    };
    let missing = ask(&missing);
    assert!(matches!(missing, Unsigned::Unchecked(_)), "{missing:?}");
}

/// The system's own `codesign`, on what every Mac has. No program there is signed with a team in
/// its certificate (Apple's own have none), so that a real publisher's passes is tried by hand; here,
/// that a really signed one passes what every pin asks besides its team, and that the whole
/// question is one `codesign` understands, answered "another's" and not "cannot tell".
#[cfg(target_os = "macos")]
#[test]
fn macos_accepts_a_signed_program_and_refuses_anothers() {
    let tmp = tempfile::tempdir().unwrap();
    let ls = Path::new("/bin/ls");
    let codesign = Codesign::default();
    assert_eq!(codesign.satisfies(ls, ANCHOR), Ok(()));
    let unsigned = tmp.path().join("x");
    std::fs::write(&unsigned, "x").unwrap();
    for program in [&unsigned, ls] {
        let refused = codesign.check(program, "UBF8T346G9").unwrap_err();
        assert!(matches!(refused, Unsigned::Refused(_)), "{refused:?}");
    }
}

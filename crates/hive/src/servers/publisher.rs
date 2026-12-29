//! Who signed a server's program (38.21a, spike §6.1): on a Mac, `codesign` checks it against
//! the publisher's Apple Team ID before the program is ever put in place. Where a download
//! names no team (rust-analyzer), its SHA-256 is the only check.
//!
//! macOS does not check these files by itself: Gatekeeper looks only at files marked as
//! quarantined, and neither Hive's client nor its unpacking marks them. Hive does not mark them
//! either (tried on 2026-12-28 with `spctl` and `codesign`): a marked program needs a
//! notarized signature, which rust-analyzer's has not (ad hoc), and what the mark would add for
//! the others, this check and the SHA-256 say already.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The system's program.
const CODESIGN: &str = "/usr/bin/codesign";
/// The longest it may take: it reads the whole program (about 100 MB).
const TIME: Duration = Duration::from_secs(60);
/// The most bytes it may print.
const OUTPUT: u64 = 64 << 10;

/// Why a program is not known to be its publisher's. It is not installed either way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsigned {
    /// Checked: it is not signed, or by another.
    Refused(String),
    /// It could not be checked: `codesign` is not there, took too long or failed itself.
    Unchecked(String),
}

/// Checks who signed a program. A trait, so the tests need no signed one.
pub trait Publisher: Send + Sync {
    /// Whether `program` is whole and signed by the team `team`; why not.
    fn check(&self, program: &Path, team: &str) -> Result<(), Unsigned>;
}

/// macOS's `codesign`.
pub struct Codesign {
    program: PathBuf,
    time: Duration,
}

impl Default for Codesign {
    fn default() -> Self {
        Self {
            program: CODESIGN.into(),
            time: TIME,
        }
    }
}

/// What a program signed by `team` satisfies: a certificate Apple issued to that team.
fn requirement(team: &str) -> String {
    format!("{ANCHOR} and certificate leaf[subject.OU] = \"{team}\"")
}

/// What any program signed with a certificate Apple issued satisfies.
const ANCHOR: &str = "anchor apple generic";

impl Codesign {
    /// Whether `program` is whole and satisfies `required`.
    fn satisfies(&self, program: &Path, required: &str) -> Result<(), Unsigned> {
        let required = format!("-R={required}");
        let args = [
            OsStr::new("--verify"),
            OsStr::new("--strict"),
            OsStr::new(&required),
            OsStr::new("--"),
            program.as_os_str(),
        ];
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .env_clear()
            .current_dir(std::env::temp_dir());
        let keep = crate::git::Stdout::Max(OUTPUT);
        let shown = [OsStr::new("--verify")];
        let ran = crate::git::ran(command, "codesign", &shown, &[], keep, self.time);
        let ran = ran.map_err(|e| Unsigned::Unchecked(e.to_string()))?;
        let said = String::from_utf8_lossy(&ran.err).trim().to_owned();
        match ran.code {
            Some(0) => Ok(()),
            // Its own two answers: not whole or not signed, and signed by another.
            Some(1 | 3) => Err(Unsigned::Refused(said)),
            _ => Err(Unsigned::Unchecked(format!("codesign failed: {said}"))),
        }
    }
}

impl Publisher for Codesign {
    fn check(&self, program: &Path, team: &str) -> Result<(), Unsigned> {
        self.satisfies(program, &requirement(team))
    }
}

#[cfg(test)]
mod tests;

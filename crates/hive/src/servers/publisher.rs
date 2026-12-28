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

/// Checks who signed a program. A trait, so the tests need no signed one.
pub trait Publisher: Send + Sync {
    /// Whether `program` is whole and signed by the team `team`; why not.
    fn check(&self, program: &Path, team: &str) -> Result<(), String>;
}

/// macOS's `codesign`.
pub struct Codesign {
    program: PathBuf,
}

impl Default for Codesign {
    fn default() -> Self {
        Self {
            program: CODESIGN.into(),
        }
    }
}

/// What a program signed by `team` satisfies: a certificate Apple issued to that team.
fn requirement(team: &str) -> String {
    format!("-R=anchor apple generic and certificate leaf[subject.OU] = \"{team}\"")
}

impl Publisher for Codesign {
    fn check(&self, program: &Path, team: &str) -> Result<(), String> {
        let required = requirement(team);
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
        let ran = crate::git::limited(command, "codesign", &shown, &[], &[0], keep, TIME);
        ran.map(drop).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;

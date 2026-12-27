//! Native Windows restores nothing (37.13): what makes a restore safe there, a file reached
//! without following a link, is not built. The history and its diffs work.

use std::io;
use std::path::Path;

use hive_protocol::{KeptFile, RestoreFile, RestoreFrom, SavedFiles};

use super::Snapshots;

const REFUSED: &str = "Restoring files is not available on native Windows";

/// A worktree: its folder and its id.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub dir: &'a Path,
    pub id: &'a str,
}

/// What a restore would do: never made here.
#[derive(Debug, Default)]
pub struct Plan {
    pub files: Vec<RestoreFile>,
    pub kept: Vec<KeptFile>,
    pub token: String,
}

/// A restore that ended: never one here.
#[derive(Debug, PartialEq, Eq)]
pub struct Done {
    pub files: u64,
    pub save: u64,
}

/// One that did not.
#[derive(Debug, PartialEq, Eq)]
pub struct Failed {
    pub message: String,
    pub files: u64,
    pub save: Option<u64>,
}

impl From<io::Error> for Failed {
    fn from(err: io::Error) -> Self {
        Self {
            message: err.to_string(),
            files: 0,
            save: None,
        }
    }
}

impl Snapshots {
    pub fn compared(&self, _: Place) -> io::Result<()> {
        Ok(())
    }

    pub fn plan(&self, _: Place, _: &RestoreFrom, _: Option<&str>) -> io::Result<Plan> {
        Err(io::Error::other(REFUSED))
    }

    pub fn restore(
        &self,
        _: Place,
        _: (&RestoreFrom, Option<&str>),
        _: &str,
        _: u64,
        _: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        Err(io::Error::other(REFUSED).into())
    }

    pub fn rewrite(
        &self,
        _: Place,
        _: &str,
        _: impl FnOnce() -> io::Result<Vec<u8>>,
        _: u64,
        _: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        Err(io::Error::other(REFUSED).into())
    }

    pub fn undo(
        &self,
        _: Place,
        _: u64,
        _: u64,
        _: &dyn Fn() -> io::Result<()>,
    ) -> Result<Option<Done>, Failed> {
        Err(io::Error::other(REFUSED).into())
    }

    pub fn saves(&self, _: Place) -> io::Result<Vec<SavedFiles>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_refused_and_nothing_is_listed() {
        let tmp = tempfile::tempdir().unwrap();
        let snapshots = Snapshots::new(tmp.path().join("snapshots"));
        let at = Place {
            dir: tmp.path(),
            id: "w",
        };
        assert!(snapshots.compared(at).is_ok());
        let from = RestoreFrom::Save { id: 1 };
        let refused = snapshots.plan(at, &from, None).unwrap_err();
        assert_eq!(refused.to_string(), REFUSED);
        let may = || Ok(());
        assert!(may().is_ok());
        let nothing = Failed {
            message: REFUSED.into(),
            files: 0,
            save: None,
        };
        let restored = snapshots.restore(at, (&from, None), "t", 1, &may);
        assert_eq!(restored, Err(nothing));
        let rewritten = snapshots.rewrite(at, "a", || Ok(Vec::new()), 1, &may);
        assert_eq!(rewritten.unwrap_err().message, REFUSED);
        let undone = snapshots.undo(at, 1, 1, &may).unwrap_err();
        assert_eq!((undone.message.as_str(), undone.save), (REFUSED, None));
        assert_eq!(snapshots.saves(at).unwrap(), []);
    }
}

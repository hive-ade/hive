//! Native Windows archives nothing (38.13): what makes it safe there, every file saved and brought
//! back as it was, is not built. A worktree is removed as before.

use std::io;
use std::path::{Path, PathBuf};

use hive_protocol::{Archive, KeptFile};

const REFUSED: &str = "Archiving worktrees is not available on native Windows";

/// The last Claude session of a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub title: String,
}

/// What archiving a worktree would keep: never made here.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub changed: u64,
    pub branch: Option<String>,
    pub not_kept: Vec<KeptFile>,
    pub more: u64,
    pub notes: Vec<String>,
    pub token: String,
}

/// What to archive.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub root: &'a Path,
    pub path: &'a Path,
    pub token: &'a str,
    pub session: Option<&'a Session>,
    pub now_ms: u64,
}

/// How an archive would come back: never one here.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Back {
    pub path: String,
    pub branch: Option<String>,
    pub resume: Option<String>,
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub struct Archives;

fn refused<T>() -> io::Result<T> {
    Err(io::Error::other(REFUSED))
}

impl Archives {
    pub fn new(_: PathBuf) -> Self {
        Self
    }

    pub fn leave(&self) {}

    pub fn sweep(&self) {}

    pub fn release_all(&self) {}

    pub fn list(&self) -> (Vec<Archive>, Option<String>) {
        (Vec::new(), None)
    }

    pub fn look(&self, _: &Path, _: &Path) -> io::Result<Look> {
        refused()
    }

    pub fn archive(
        &self,
        _: Ask,
        _: &dyn Fn() -> io::Result<()>,
        _: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        refused()
    }

    pub fn delete(&self, _: u64) -> io::Result<Option<String>> {
        refused()
    }

    pub fn project(&self, _: u64) -> io::Result<String> {
        refused()
    }

    pub fn plan(&self, _: u64, _: &Path) -> io::Result<Back> {
        refused()
    }

    pub fn restore(
        &self,
        _: u64,
        _: &Path,
        _: (&str, Option<&str>),
        _: u64,
    ) -> io::Result<Vec<String>> {
        refused()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_refused_and_nothing_is_listed() {
        let archives = Archives::new(PathBuf::new());
        archives.sweep();
        archives.release_all();
        archives.leave();
        assert_eq!(archives.list(), (Vec::new(), None));
        let at = Path::new("w");
        let ask = Ask {
            root: at,
            path: at,
            token: "t",
            session: None,
            now_ms: 1,
        };
        let done = || Ok(());
        assert!(done().is_ok());
        let answers = [
            archives.look(at, at).map(drop),
            archives.archive(ask, &done, &done),
            archives.delete(1).map(drop),
            archives.project(1).map(drop),
            archives.plan(1, at).map(drop),
            archives.restore(1, at, ("w", None), 1).map(drop),
        ];
        for answer in answers {
            assert_eq!(answer.unwrap_err().to_string(), REFUSED);
        }
    }
}

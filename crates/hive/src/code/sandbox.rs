//! macOS's sandbox for a language server that only reads (38.21b2,
//! `docs/spike/plugins-languages.md` §6.4): a server whose `access` is `read` starts in a project
//! never asked about only in here, and only Hive's own copy of it. It may read the worktree, its
//! own files and its cache, write its cache, and nothing else: no other file, no other program, no
//! network, no system service. The one thing left open is another program's arguments and
//! environment, which macOS shows to whoever has its process number.
//!
//! The profile is one fixed text ([`PROFILE`]), given to `sandbox-exec -f`; the paths are
//! parameters beside it (`-D`), never text in it, so a folder's name cannot change what it says.
//! What cannot be limited is never started: [`Sandbox::confine`] fails, and the user is asked.

pub mod caches;

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use self::caches::Caches;
use super::Stored;
use crate::paths::canonical;

/// What a server may do: §6.4's profile, word for word.
pub const PROFILE: &str = include_str!("sandbox/server.sb");
/// macOS's own.
const EXEC: &str = "/usr/bin/sandbox-exec";

/// How servers are limited on this Mac.
pub struct Sandbox {
    exec: PathBuf,
    /// `~/.hive/cache`.
    dir: PathBuf,
    /// The user's home folder, which no server may read with the project, nor `dir`: a project
    /// that holds one is asked about.
    home: Option<PathBuf>,
    /// One writes the profile at a time.
    making: Mutex<()>,
    caches: Caches,
}

/// A server limited to its worktree `root`, its own folder and its cache, ready to be started.
#[derive(Debug)]
pub struct Confined {
    exec: PathBuf,
    profile: PathBuf,
    /// Resolved, as the four parameters must be.
    program: PathBuf,
    root: PathBuf,
    folder: PathBuf,
    pub cache: PathBuf,
    /// An empty folder, its `PATH`.
    empty: PathBuf,
    /// Its folder stays while it may run.
    _stored: Arc<Stored>,
}

impl Sandbox {
    /// This computer's, its files in `dir` (`~/.hive/cache`): only on macOS, and never on a
    /// `remote` host's service.
    pub fn here(dir: PathBuf, remote: bool) -> Option<Self> {
        Self::on(std::env::consts::OS, dir, remote)
    }

    pub(super) fn on(os: &str, dir: PathBuf, remote: bool) -> Option<Self> {
        let home = std::env::var_os(crate::dirs::HOME).map(PathBuf::from);
        (os == "macos" && !remote).then(|| Self::new(EXEC.into(), dir, home))
    }

    /// One that limits with the program `exec`; the user's home folder is `home`: without it
    /// nothing says what a project holds, and none is limited.
    pub fn new(exec: PathBuf, dir: PathBuf, home: Option<PathBuf>) -> Self {
        Self {
            exec,
            home,
            making: Mutex::default(),
            caches: Caches::new(dir.join("servers")),
            dir,
        }
    }

    /// The servers' caches.
    pub fn caches(&self) -> &Caches {
        &self.caches
    }

    /// Limits the server `stored` of `(project, plugin, language)` to the worktree `root`. Fails
    /// when anything the limits stand on is not as it must be; writes to the disk.
    pub fn confine(
        &self,
        stored: Arc<Stored>,
        root: &Path,
        (project, plugin, language): (&str, &str, &str),
    ) -> io::Result<Confined> {
        let refused = |why: String| Err(io::Error::other(why));
        if !self.exec.is_file() {
            return refused(format!("{} is not there", self.exec.display()));
        }
        // The server is told the worktree's path, and through a link it could not read it.
        if canonical(root)? != root {
            return refused(format!("{} is behind a link", root.display()));
        }
        let (profile, empty) = self.files()?;
        let Some(home) = &self.home else {
            return refused("your home folder is not known".to_owned());
        };
        // One that cannot be resolved may be anywhere.
        if canonical(home)?.starts_with(root) || canonical(&self.dir)?.starts_with(root) {
            return refused(format!("{} holds your home or Hive's", root.display()));
        }
        let (program, folder) = (canonical(&stored.program)?, canonical(&stored.folder)?);
        if !program.starts_with(&folder) {
            return refused(format!("{} is not in its folder", program.display()));
        }
        let cache = self.caches.open(project, plugin, language)?;
        Ok(Confined {
            exec: self.exec.clone(),
            profile,
            program,
            root: root.to_owned(),
            folder,
            cache,
            empty,
            _stored: stored,
        })
    }

    /// The profile's file, whole and as this Hive says it, and the empty folder.
    fn files(&self) -> io::Result<(PathBuf, PathBuf)> {
        let _one = self.making.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = self.dir.join("sandbox");
        let empty = dir.join("path");
        crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(&empty)?;
        if std::fs::read_dir(&empty)?.next().is_some() {
            return Err(io::Error::other(format!(
                "{} is not empty",
                empty.display()
            )));
        }
        let profile = dir.join("server.sb");
        crate::wrapper::write_atomic(&profile, PROFILE.as_bytes(), 0o600)?;
        Ok((profile, canonical(&empty)?))
    }
}

impl Confined {
    /// The program that limits it, which starts it.
    pub fn exec(&self) -> &Path {
        &self.exec
    }

    /// Its arguments, the server's program the last: the server's own follow.
    pub fn args(&self) -> Vec<OsString> {
        let param = |name: &str, path: &Path| {
            let mut param = OsString::from(format!("{name}="));
            param.push(path);
            ["-D".into(), param]
        };
        let mut args: Vec<OsString> = vec!["-f".into(), self.profile.clone().into()];
        args.extend(param("PROGRAM", &self.program));
        args.extend(param("WORKTREE", &self.root));
        args.extend(param("SERVER", &self.folder));
        args.extend(param("CACHE", &self.cache));
        args.push(self.program.clone().into());
        args
    }

    /// Its whole environment. `PATH`: an empty folder, so a server that looks for a program finds
    /// none. `HOME` and `TMPDIR`: its cache, the only place it may write to, where a program keeps
    /// what it makes. Nothing of the service's own passes: it may hold tokens.
    pub fn env(&self) -> [(&'static str, &OsStr); 3] {
        let cache = self.cache.as_os_str();
        [
            ("PATH", self.empty.as_os_str()),
            ("HOME", cache),
            ("TMPDIR", cache),
        ]
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests;

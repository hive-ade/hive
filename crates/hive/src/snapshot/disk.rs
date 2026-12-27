//! A worktree's files as a restore reads and changes them (37.13): one at a time, each reached
//! from the worktree's folder part by part without following a link, so nothing outside it, nor a
//! repository nested in it, is ever read or written, even when a folder is swapped for a link
//! meanwhile.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use nix::errno::Errno;
use nix::fcntl::{self, AtFlags, OFlag, openat, renameat};
use nix::sys::stat::{FileStat, Mode, SFlag, fstat, fstatat, mkdirat};
use nix::unistd::{UnlinkatFlags, fsync, linkat, symlinkat, unlinkat};

use super::saves::Kept;
use crate::file::{FOLDER, PlainFiles};

/// Why a file that is no longer the one looked at is neither replaced nor deleted.
const CHANGED: &str = "it changed meanwhile";

/// What is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    File,
    Link,
    Folder,
    /// A FIFO, a socket, a device.
    Other,
}

/// What is at a path, and what tells that it is still the same, unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Seen {
    pub kind: Kind,
    /// Its permission bits.
    pub perm: u32,
    pub size: u64,
    /// The device and the file on it: one file by another name (another case) has the same.
    pub id: [i128; 2],
    /// When its content and itself last changed.
    times: [i128; 4],
}

impl Seen {
    fn of(stat: &FileStat) -> Self {
        let kind = match SFlag::from_bits_truncate(stat.st_mode & SFlag::S_IFMT.bits()) {
            SFlag::S_IFREG => Kind::File,
            SFlag::S_IFLNK => Kind::Link,
            SFlag::S_IFDIR => Kind::Folder,
            _ => Kind::Other,
        };
        Self {
            kind,
            perm: wide(stat.st_mode & 0o7777),
            size: u64::try_from(stat.st_size).unwrap_or(0),
            id: [stat.st_dev.into(), stat.st_ino.into()],
            times: [
                stat.st_mtime.into(),
                stat.st_mtime_nsec.into(),
                stat.st_ctime.into(),
                stat.st_ctime_nsec.into(),
            ],
        }
    }
}

/// Mode bits, which are `u16` on macOS and `u32` on Linux.
fn wide(mode: impl Into<u32>) -> u32 {
    mode.into()
}

/// What looking at a path found.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// Nothing, or no folder holding it.
    Missing,
    /// What is at this path, on the way to it, is no folder of the worktree's: a file, a link, or
    /// a repository of its own.
    Blocked(String),
    There(Seen),
}

/// The folder holding a path.
enum Parent {
    Open(OwnedFd),
    Missing,
    Blocked(String),
}

/// A worktree's folder.
pub(super) struct Disk {
    root: OwnedFd,
}

/// The name of `path` and its folders, from the worktree's own.
fn split(path: &str) -> (&str, impl Iterator<Item = &str>) {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    (name, folders.split('/').filter(|part| !part.is_empty()))
}

impl Disk {
    /// The worktree at `dir`.
    pub fn open(dir: &Path) -> io::Result<Self> {
        let root = PlainFiles::new(&crate::paths::canonical(dir)?)?.into_root();
        Ok(Self { root })
    }

    /// The folder holding `path`, made with the folders over it when `make`.
    fn parent(&self, path: &str, make: bool) -> io::Result<Parent> {
        // Git gives no such name; a store that was tampered with could.
        let out = |part: &str| matches!(part, "" | "." | "..") || part.eq_ignore_ascii_case(".git");
        if path.split('/').any(out) {
            return Err(io::Error::other("this name is not a file of the worktree"));
        }
        let mut fd = self.root.try_clone()?;
        let mut walked = String::new();
        for folder in split(path).1 {
            walked = if walked.is_empty() {
                folder.to_owned()
            } else {
                format!("{walked}/{folder}")
            };
            if make {
                match mkdirat(&fd, folder, Mode::from_bits_truncate(0o777)) {
                    Ok(()) | Err(Errno::EEXIST) => {}
                    Err(err) => return Err(err.into()),
                }
            }
            fd = match openat(&fd, folder, FOLDER, Mode::empty()) {
                Ok(fd) => fd,
                Err(Errno::ENOENT) => return Ok(Parent::Missing),
                // A link gives either, by the system.
                Err(Errno::ENOTDIR | Errno::ELOOP) => return Ok(Parent::Blocked(walked)),
                Err(err) => return Err(err.into()),
            };
            if stat(&fd, ".git")?.is_some() {
                return Ok(Parent::Blocked(walked));
            }
        }
        Ok(Parent::Open(fd))
    }

    /// The folder holding `path`, there already.
    fn there(&self, path: &str) -> io::Result<OwnedFd> {
        match self.parent(path, false)? {
            Parent::Open(fd) => Ok(fd),
            _ => Err(io::Error::other(CHANGED)),
        }
    }

    /// What is at `path`.
    pub fn look(&self, path: &str) -> io::Result<Look> {
        Ok(match self.parent(path, false)? {
            Parent::Missing => Look::Missing,
            Parent::Blocked(by) => Look::Blocked(by),
            Parent::Open(fd) => stat(&fd, split(path).0)?.map_or(Look::Missing, Look::There),
        })
    }

    /// The regular file at `path`, `seen` there, opened for reading.
    fn file(&self, path: &str, seen: &Seen) -> io::Result<File> {
        let flags = OFlag::O_RDONLY
            .union(OFlag::O_CLOEXEC)
            .union(OFlag::O_NOFOLLOW)
            // A FIFO put there meanwhile opens at once, then is not what was seen.
            .union(OFlag::O_NONBLOCK);
        let file = openat(self.there(path)?, split(path).0, flags, Mode::empty())?;
        same(&Seen::of(&fstat(&file)?), seen)?;
        Ok(File::from(file))
    }

    /// Copies what is at `path`, `seen` there, to the new file `to`: a file's bytes, or where a
    /// link points. Fails when it changed since, or while it was copied.
    pub fn copy(&self, path: &str, seen: &Seen, to: &Path) -> io::Result<()> {
        if seen.kind == Kind::Link {
            let target = fcntl::readlinkat(self.there(path)?, split(path).0)?;
            std::fs::write(to, target.into_vec())?;
        } else {
            let file = self.file(path, seen)?;
            crate::cow::copy_new(&crate::cow::System, file.try_clone()?, to)?;
            crate::cow::copy_attributes(&file, &File::open(to)?);
        }
        self.still(path, seen)
    }

    /// Fails unless what is at `path` is still what was `seen` there.
    pub fn still(&self, path: &str, seen: &Seen) -> io::Result<()> {
        match self.look(path)? {
            Look::There(now) => same(&now, seen),
            _ => Err(io::Error::other(CHANGED)),
        }
    }

    /// Whether what is at `path`, `seen` there, is what `kept` tells, whose bytes are in `saved`.
    pub fn holds(&self, path: &str, seen: &Seen, kept: &Kept, saved: &Path) -> io::Result<bool> {
        let link = seen.kind == Kind::Link;
        if link != kept.link {
            return Ok(false);
        }
        if link {
            let target = fcntl::readlinkat(self.there(path)?, split(path).0)?;
            return Ok(target.as_bytes() == std::fs::read(saved)?);
        }
        if seen.kind != Kind::File || seen.perm != kept.perm {
            return Ok(false);
        }
        let saved = File::open(saved)?;
        // Read whole only when they are as long: at most what a restore takes.
        if saved.metadata()?.len() != seen.size {
            return Ok(false);
        }
        let bytes = |file: File| crate::git::read_limited(&mut &file, seen.size);
        Ok(bytes(self.file(path, seen)?)? == bytes(saved)?)
    }

    /// Puts at `path` what `kept` tells, whose bytes are in `saved`, in one step: over what was
    /// `seen` there, unless it changed since, else over nothing at all. It is written beside it
    /// first, as [`temp`] names it for the restore `id`.
    pub fn put(
        &self,
        path: &str,
        seen: Option<&Seen>,
        (kept, saved): (&Kept, &Path),
        id: u64,
    ) -> io::Result<()> {
        let folder = match self.parent(path, seen.is_none())? {
            Parent::Open(fd) => fd,
            Parent::Blocked(by) => return Err(io::Error::other(format!("{by} is in the way"))),
            Parent::Missing => return Err(io::Error::other(CHANGED)),
        };
        let name = split(path).0;
        let temp = temp(id);
        if kept.link {
            let target = std::fs::read(saved)?;
            let target = OsStr::from_bytes(&target);
            if seen.is_none() {
                // Fails when there is something there.
                return Ok(symlinkat(target, &folder, name)?);
            }
            symlinkat(target, &folder, temp.as_str())?;
        }
        let placed = (|| {
            if !kept.link {
                written(&folder, &temp, kept, saved)?;
            }
            let Some(seen) = seen else {
                // Unlike a rename, fails when there is something there.
                let linked = linkat(&folder, temp.as_str(), &folder, name, AtFlags::empty());
                return placed_new(linked, || claim(&folder, &temp, name));
            };
            // ponytail: a writer between this check and the rename is lost, as in `file::save`.
            let now = stat(&folder, name)?.ok_or_else(|| io::Error::other(CHANGED))?;
            same(&now, seen)?;
            Ok(renameat(&folder, temp.as_str(), &folder, name)?)
        })();
        // Gone already when it was renamed.
        let _ = unlinkat(&folder, temp.as_str(), UnlinkatFlags::NoRemoveDir);
        placed
    }

    /// Removes what [`Disk::put`] left beside `path` when it was stopped for good.
    pub fn clear(&self, path: &str, id: u64) -> io::Result<()> {
        let folder = self.there(path)?;
        let flag = UnlinkatFlags::NoRemoveDir;
        Ok(unlinkat(&folder, temp(id).as_str(), flag)?)
    }

    /// Deletes the file or link `seen` at `path`, unless it changed since, then the folders over
    /// it that this leaves empty, as git does.
    pub fn remove(&self, path: &str, seen: &Seen) -> io::Result<()> {
        let (folder, name) = (self.there(path)?, split(path).0);
        // ponytail: what is written between this check and the next line is lost, as in `put`: no
        // system call deletes a file only if it is still the same.
        let now = stat(&folder, name)?.ok_or_else(|| io::Error::other(CHANGED))?;
        same(&now, seen)?;
        unlinkat(&folder, name, UnlinkatFlags::NoRemoveDir)?;
        let mut folder = path;
        while let Some((over, _)) = folder.rsplit_once('/') {
            // One that still holds something is not removed; the file is deleted all the same.
            if self.remove_folder(over).is_err() {
                break;
            }
            folder = over;
        }
        Ok(())
    }

    fn remove_folder(&self, path: &str) -> io::Result<()> {
        let flag = UnlinkatFlags::RemoveDir;
        Ok(unlinkat(self.there(path)?, split(path).0, flag)?)
    }
}

/// The name of the file the restore `id` writes beside each it puts in place.
fn temp(id: u64) -> String {
    format!(".hive-restore-{id}.tmp")
}

/// Whether `linked` put a new file in place; where the disk has no hard links (exFAT, some
/// network volumes), `claim` does.
pub(super) fn placed_new(
    linked: nix::Result<()>,
    claim: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    match linked {
        Err(Errno::EEXIST) => Err(Errno::EEXIST.into()),
        Err(_) => claim(),
        Ok(()) => Ok(()),
    }
}

/// Renames `temp` in `folder` to `name`, where nothing is: an empty file, made only if so, takes
/// the name first.
pub(super) fn claim(folder: &OwnedFd, temp: &str, name: &str) -> io::Result<()> {
    drop(openat(folder, name, CREATE, OWNER_ONLY)?);
    renameat(folder, temp, folder, name).map_err(|err| {
        let _ = unlinkat(folder, name, UnlinkatFlags::NoRemoveDir);
        err.into()
    })
}

/// A new file, never one that is there.
const CREATE: OFlag = OFlag::O_WRONLY
    .union(OFlag::O_CREAT)
    .union(OFlag::O_EXCL)
    .union(OFlag::O_CLOEXEC);
const OWNER_ONLY: Mode = Mode::S_IRUSR.union(Mode::S_IWUSR);

/// Writes `saved`'s bytes into the new file `temp` of `folder`, with its extended attributes, and
/// `kept`'s permissions once they are there.
fn written(folder: &OwnedFd, temp: &str, kept: &Kept, saved: &Path) -> io::Result<()> {
    let mut file = File::from(openat(folder, temp, CREATE, OWNER_ONLY)?);
    let mut saved = File::open(saved)?;
    io::copy(&mut saved, &mut file)?;
    crate::cow::copy_attributes(&saved, &file);
    crate::mode::set(&file, kept.perm)?;
    Ok(fsync(&file)?)
}

/// What is named `name` in `folder`, a link not followed.
fn stat(folder: impl AsFd, name: &str) -> io::Result<Option<Seen>> {
    match fstatat(folder, name, AtFlags::AT_SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(Seen::of(&stat))),
        Err(Errno::ENOENT) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn same(now: &Seen, seen: &Seen) -> io::Result<()> {
    if now == seen {
        return Ok(());
    }
    Err(io::Error::other(CHANGED))
}
